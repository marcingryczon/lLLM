//! Background processes for the agent: `start_process` starts a long-running command (a dev
//! server, a watcher) without waiting for it; its output is collected in memory, so the agent can
//! read it later (`process_output`), stop it (`stop_process`) or list it (`list_processes`).
//! Every process belongs to the session that started it and is stopped when the app exits.

use crate::client::{ToolFunctionSpec, ToolSpec};
use crate::sync::LockExt;
use crate::tools::ToolOutcome;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How many processes may run at the same time (all sessions).
pub const MAX_RUNNING: usize = 8;
/// Lines of output kept per process (older ones are dropped).
pub const MAX_LINES: usize = 2000;
/// Longest kept line.
pub const MAX_LINE_CHARS: usize = 2000;
/// Lines `process_output` returns by default / at most.
pub const DEFAULT_TAIL: usize = 60;
pub const MAX_TAIL: usize = 500;

pub const START_TOOL: &str = "start_process";
pub const TOOLS: [&str; 4] = [START_TOOL, "process_output", "stop_process", "list_processes"];

pub fn is_process_tool(name: &str) -> bool {
    TOOLS.contains(&name)
}

/// Finished processes kept for reading (the oldest finished ones go first).
const MAX_KEPT: usize = 32;

/// Output collected by the reader threads.
#[derive(Default)]
struct Lines {
    buf: VecDeque<String>,
    total: usize,
    /// Streams (stdout, stderr) that reached their end.
    closed: u8,
}

struct Proc {
    id: String,
    session_id: String,
    command: String,
    cwd: Option<String>,
    started: Instant,
    child: Child,
    /// Exit code once the process ended (`-1` when it had none, e.g. killed).
    exit: Option<i32>,
    lines: Arc<Mutex<Lines>>,
}

impl Proc {
    /// Notices that the process ended.
    fn refresh(&mut self) {
        if self.exit.is_none() {
            if let Ok(Some(status)) = self.child.try_wait() {
                self.exit = Some(status.code().unwrap_or(-1));
            }
        }
    }

    fn status(&self) -> String {
        match self.exit {
            None => tr!("procs.running-for", time = elapsed(self.started)),
            Some(code) => tr!("procs.ended", code),
        }
    }

    fn summary(&self) -> String {
        let cwd = self.cwd.as_deref().map(|c| tr!("procs.in-folder", dir = c)).unwrap_or_default();
        format!("{} · {} · {}{cwd}", self.id, self.status(), self.command)
    }
}

fn elapsed(since: Instant) -> String {
    let s = since.elapsed().as_secs();
    if s < 60 {
        format!("{s} s")
    } else {
        format!("{} min {} s", s / 60, s % 60)
    }
}

/// A process as the chat's "Procesy w tle" panel shows it.
#[derive(Debug, Clone, serde::Serialize, PartialEq, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProcessInfo {
    pub id: String,
    pub command: String,
    pub cwd: Option<String>,
    pub running: bool,
    pub exit_code: Option<i32>,
    /// Time since it started.
    #[ts(type = "number")]
    pub elapsed_ms: u64,
    /// Last non-empty line of output.
    pub last_line: Option<String>,
}

/// Background processes of all sessions (`AppState.processes`).
#[derive(Clone, Default)]
pub struct ProcessPool {
    inner: Arc<Mutex<(u32, Vec<Proc>)>>,
}

impl ProcessPool {
    /// Starts `command` (`cmd /C`) and returns its id (`p1`, `p2`…).
    pub fn start(&self, session_id: &str, command: &str, cwd: Option<&str>) -> Result<String, String> {
        let mut g = self.inner.lock_ok();
        g.1.iter_mut().for_each(Proc::refresh);
        if g.1.iter().filter(|p| p.exit.is_none()).count() >= MAX_RUNNING {
            return Err(tr!("procs.too-many", max = MAX_RUNNING));
        }
        let mut cmd = crate::shell::command(command);
        let cwd = cwd.map(str::trim).filter(|c| !c.is_empty());
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| tr!("procs.not-started", e))?;
        let lines = Arc::new(Mutex::new(Lines::default()));
        if let Some(out) = child.stdout.take() {
            read_lines(out, lines.clone());
        }
        if let Some(err) = child.stderr.take() {
            read_lines(err, lines.clone());
        }
        g.0 += 1;
        let id = format!("p{}", g.0);
        g.1.push(Proc {
            id: id.clone(),
            session_id: session_id.to_string(),
            command: command.trim().to_string(),
            cwd: cwd.map(str::to_string),
            started: Instant::now(),
            child,
            exit: None,
            lines,
        });
        while g.1.len() > MAX_KEPT {
            match g.1.iter().position(|p| p.exit.is_some()) {
                Some(i) => drop(g.1.remove(i)),
                None => break,
            }
        }
        Ok(id)
    }

    /// Runs `f` on the session's process `id`.
    fn with<T>(&self, session_id: &str, id: &str, f: impl FnOnce(&mut Proc) -> T) -> Result<T, String> {
        let mut g = self.inner.lock_ok();
        match g.1.iter_mut().find(|p| p.id == id.trim() && p.session_id == session_id) {
            Some(p) => {
                p.refresh();
                Ok(f(p))
            }
            None => Err(tr!("procs.no-such", id)),
        }
    }

    /// Status and the last `tail` lines of output.
    pub fn output(&self, session_id: &str, id: &str, tail: usize) -> Result<String, String> {
        self.with(session_id, id, |p| {
            let l = p.lines.lock_ok();
            let mut text = p.summary();
            if l.total == 0 {
                text.push_str(&format!("\n({})", tr!("procs.no-output")));
            } else {
                let n = tail.clamp(1, MAX_TAIL).min(l.buf.len());
                text.push_str(&tr!("procs.last-lines", n, total = l.total));
                for line in l.buf.iter().skip(l.buf.len() - n) {
                    text.push('\n');
                    text.push_str(line);
                }
            }
            text
        })
    }

    /// `None` = no such process in the session; `Some(None)` = still running.
    pub fn exit_code(&self, session_id: &str, id: &str) -> Option<Option<i32>> {
        self.with(session_id, id, |p| p.exit).ok()
    }

    /// Whether the process ended and both output streams were read to the end.
    fn settled(&self, session_id: &str, id: &str) -> bool {
        self.with(session_id, id, |p| p.exit.is_some() && p.lines.lock_ok().closed >= 2).unwrap_or(true)
    }

    /// Stops the process and everything it started.
    pub fn stop(&self, session_id: &str, id: &str) -> Result<String, String> {
        self.with(session_id, id, |p| {
            if p.exit.is_some() {
                return tr!("procs.already-ended", id = p.id, status = p.status());
            }
            kill(p);
            tr!("procs.stopped", id = p.id, command = p.command)
        })
    }

    /// The session's processes, one per line.
    pub fn list(&self, session_id: &str) -> String {
        let mut g = self.inner.lock_ok();
        let rows: Vec<String> =
            g.1.iter_mut()
                .filter(|p| p.session_id == session_id)
                .map(|p| {
                    p.refresh();
                    p.summary()
                })
                .collect();
        if rows.is_empty() {
            tr!("procs.none")
        } else {
            rows.join("\n")
        }
    }

    /// The session's processes for the chat's "Procesy" panel, oldest first.
    pub fn info(&self, session_id: &str) -> Vec<ProcessInfo> {
        let mut g = self.inner.lock_ok();
        g.1.iter_mut()
            .filter(|p| p.session_id == session_id)
            .map(|p| {
                p.refresh();
                let last_line =
                    p.lines.lock_ok().buf.iter().rev().find(|l| !l.trim().is_empty()).map(|l| l.trim_end().to_string());
                ProcessInfo {
                    id: p.id.clone(),
                    command: p.command.clone(),
                    cwd: p.cwd.clone(),
                    running: p.exit.is_none(),
                    exit_code: p.exit,
                    elapsed_ms: p.started.elapsed().as_millis() as u64,
                    last_line,
                }
            })
            .collect()
    }

    /// Stops the session's processes and drops them (the session was deleted).
    pub fn forget_session(&self, session_id: &str) {
        let mut g = self.inner.lock_ok();
        for p in g.1.iter_mut().filter(|p| p.session_id == session_id) {
            p.refresh();
            if p.exit.is_none() {
                kill(p);
            }
        }
        g.1.retain(|p| p.session_id != session_id);
    }

    /// Stops every running process (app exit).
    pub fn stop_all(&self) {
        let mut g = self.inner.lock_ok();
        for p in g.1.iter_mut() {
            p.refresh();
            if p.exit.is_none() {
                kill(p);
            }
        }
    }
}

/// `cmd /C` runs the real program as its child: kill the whole tree, then reap.
fn kill(p: &mut Proc) {
    crate::tools::kill_process_tree(p.child.id());
    let _ = p.child.kill();
    p.exit = Some(p.child.wait().ok().and_then(|s| s.code()).unwrap_or(-1));
}

/// Collects a stream's lines on a thread until the stream ends.
fn read_lines(stream: impl Read + Send + 'static, lines: Arc<Mutex<Lines>>) {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut raw = Vec::new();
        loop {
            raw.clear();
            match reader.read_until(b'\n', &mut raw) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let text = crate::shell::decode(&raw);
                    let line: String = text.trim_end_matches(['\r', '\n']).chars().take(MAX_LINE_CHARS).collect();
                    let mut l = lines.lock_ok();
                    l.total += 1;
                    l.buf.push_back(line);
                    if l.buf.len() > MAX_LINES {
                        l.buf.pop_front();
                    }
                }
            }
        }
        lines.lock_ok().closed += 1;
    });
}

fn spec(name: &str, description: &str, parameters: Value) -> ToolSpec {
    ToolSpec {
        r#type: "function".into(),
        function: ToolFunctionSpec { name: name.into(), description: Some(description.into()), parameters },
    }
}

pub fn tool_specs() -> Vec<ToolSpec> {
    let id = json!({ "type": "string", "description": tr!("procs.arg-id") });
    vec![
        spec(
            START_TOOL,
            &tr!("procs.start-description"),
            json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": tr!("procs.arg-command") },
                    "cwd": { "type": "string", "description": tr!("procs.arg-cwd") },
                    "wait_seconds": { "type": "integer", "description": tr!("procs.arg-wait") }
                },
                "required": ["command"]
            }),
        ),
        spec(
            "process_output",
            &tr!("procs.output-description"),
            json!({
                "type": "object",
                "properties": {
                    "id": id,
                    "lines": { "type": "integer", "description": tr!("procs.arg-lines") }
                },
                "required": ["id"]
            }),
        ),
        spec(
            "stop_process",
            &tr!("procs.stop-description"),
            json!({ "type": "object", "properties": { "id": id }, "required": ["id"] }),
        ),
        spec("list_processes", &tr!("procs.list-description"), json!({ "type": "object", "properties": {} })),
    ]
}

fn result(r: Result<String, String>) -> ToolOutcome {
    match r {
        Ok(m) => ToolOutcome::ok(m),
        Err(e) => ToolOutcome::err(e),
    }
}

/// Runs one of the process tools for `session_id`.
pub async fn execute(pool: &ProcessPool, session_id: &str, name: &str, args: &Value) -> ToolOutcome {
    let id = args["id"].as_str().unwrap_or_default();
    match name {
        START_TOOL => {
            let Some(command) = args["command"].as_str().filter(|c| !c.trim().is_empty()) else {
                return ToolOutcome::err(tr!("procs.no-command"));
            };
            let id = match pool.start(session_id, command, args["cwd"].as_str()) {
                Ok(id) => id,
                Err(e) => return ToolOutcome::err(e),
            };
            let wait = args["wait_seconds"].as_u64().unwrap_or(3).min(30);
            let end = Instant::now() + Duration::from_secs(wait);
            while Instant::now() < end && !pool.settled(session_id, &id) {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            let out = pool.output(session_id, &id, DEFAULT_TAIL).unwrap_or_default();
            match pool.exit_code(session_id, &id).flatten() {
                None => ToolOutcome::ok(format!("{}\n{out}", tr!("procs.started", id))),
                Some(0) => ToolOutcome::ok(out),
                Some(_) => ToolOutcome::err(out),
            }
        }
        "process_output" => {
            let tail = args["lines"].as_u64().map_or(DEFAULT_TAIL, |n| n as usize);
            result(pool.output(session_id, id, tail))
        }
        "stop_process" => result(pool.stop(session_id, id)),
        "list_processes" => ToolOutcome::ok(pool.list(session_id)),
        other => ToolOutcome::err(tr!("procs.unknown-tool", other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Waits until `f` holds (processes start and write asynchronously).
    fn eventually(what: &str, mut f: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(15);
        while Instant::now() < end {
            if f() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("timed out waiting for: {what}");
    }

    /// Prints a line, then keeps running (a "server").
    #[cfg(windows)]
    const LONG: &str = "echo gotowe && ping -n 30 127.0.0.1 >NUL";
    #[cfg(not(windows))]
    const LONG: &str = "echo gotowe && sleep 30";
    #[cfg(windows)]
    const TWO_LINES: &str = "echo pierwsza && echo ostatnia && ping -n 30 127.0.0.1 >NUL";
    #[cfg(not(windows))]
    const TWO_LINES: &str = "echo pierwsza && echo ostatnia && sleep 30";

    #[test]
    fn a_process_runs_in_the_background_and_its_output_can_be_read() {
        let pool = ProcessPool::default();
        let id = pool.start("s1", LONG, None).unwrap();
        assert_eq!(id, "p1");
        eventually("first line", || pool.output("s1", &id, 10).unwrap().contains("gotowe"));
        let out = pool.output("s1", &id, 10).unwrap();
        assert!(out.contains("działa") && out.contains(LONG), "{out}");
        assert_eq!(pool.exit_code("s1", &id), Some(None), "still running");
        let stopped = pool.stop("s1", &id).unwrap();
        assert!(stopped.contains("p1"), "{stopped}");
        assert!(pool.exit_code("s1", &id).is_some_and(|c| c.is_some()), "stopped = exited");
        assert!(pool.output("s1", &id, 10).unwrap().contains("zakończony"));
    }

    #[test]
    fn a_finished_process_reports_its_exit_code_and_stderr() {
        let pool = ProcessPool::default();
        let id = pool.start("s1", "echo blad 1>&2 && exit 3", None).unwrap();
        eventually("exit", || pool.exit_code("s1", &id) == Some(Some(3)));
        eventually("stderr", || pool.output("s1", &id, 10).unwrap().contains("blad"));
        assert!(pool.output("s1", &id, 10).unwrap().contains("kod wyjścia 3"));
    }

    #[test]
    fn output_keeps_the_last_lines_only() {
        let pool = ProcessPool::default();
        #[cfg(windows)]
        let thirty = "for /L %i in (1,1,30) do @echo linia%i";
        #[cfg(not(windows))]
        let thirty = "for i in $(seq 1 30); do echo linia$i; done";
        let id = pool.start("s1", thirty, None).unwrap();
        eventually("exit", || pool.exit_code("s1", &id).is_some_and(|c| c.is_some()));
        eventually("all lines", || pool.output("s1", &id, 5).unwrap().contains("linia30"));
        let out = pool.output("s1", &id, 5).unwrap();
        assert!(out.contains("linia26") && !out.contains("linia25"), "{out}");
        assert!(out.contains("ostatnie 5 z 30"), "{out}");
    }

    #[test]
    fn quotes_in_the_command_reach_the_program_as_written() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(dir.path().join("moj plik.txt"), "tresc pliku").unwrap();
        let pool = ProcessPool::default();
        let read = if cfg!(windows) { "type" } else { "cat" };
        let id = pool.start("s1", &format!("{read} \"moj plik.txt\""), dir.path().to_str()).unwrap();
        eventually("the file's text", || pool.output("s1", &id, 10).unwrap().contains("tresc pliku"));
    }

    #[cfg(windows)]
    #[test]
    fn polish_letters_of_console_programs_are_readable() {
        let pool = ProcessPool::default();
        let id = pool.start("s1", "echo zażółć gęślą", None).unwrap();
        eventually("output", || pool.settled("s1", &id));
        if crate::shell::tests::oem_is_polish() {
            let out = pool.output("s1", &id, 10).unwrap();
            assert_eq!(out.lines().last(), Some("zażółć gęślą"), "{out}");
        }
    }

    #[test]
    fn the_working_folder_is_used() {
        let dir = tempfile::tempdir().unwrap();
        let pool = ProcessPool::default();
        let show_cwd = if cfg!(windows) { "cd" } else { "pwd" };
        let id = pool.start("s1", show_cwd, Some(dir.path().to_str().unwrap())).unwrap();
        let name = dir.path().file_name().unwrap().to_string_lossy().to_string();
        eventually("cwd printed", || pool.output("s1", &id, 5).unwrap().contains(&name));
    }

    #[test]
    fn processes_belong_to_their_session() {
        let pool = ProcessPool::default();
        let id = pool.start("s1", LONG, None).unwrap();
        assert!(pool.output("s2", &id, 5).is_err());
        assert!(pool.stop("s2", &id).is_err());
        assert!(pool.list("s2").contains("Brak"));
        assert!(pool.list("s1").contains("p1"));
        assert!(pool.output("s1", "p99", 5).is_err());
        pool.stop_all();
        assert!(pool.exit_code("s1", &id).is_some_and(|c| c.is_some()));
    }

    #[test]
    fn the_panel_gets_each_process_state_and_last_line() {
        let dir = tempfile::tempdir().unwrap();
        let pool = ProcessPool::default();
        let id = pool.start("s1", TWO_LINES, Some(dir.path().to_str().unwrap())).unwrap();
        let done = pool.start("s1", "exit 2", None).unwrap();
        eventually("output", || pool.info("s1").iter().any(|p| p.last_line.as_deref() == Some("ostatnia")));
        eventually("exit", || pool.info("s1").iter().any(|p| p.exit_code == Some(2)));
        let info = pool.info("s1");
        assert_eq!(
            info.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            [id.as_str(), done.as_str()],
            "oldest first"
        );
        assert!(info[0].running && info[0].exit_code.is_none());
        assert_eq!(info[0].cwd.as_deref(), dir.path().to_str());
        assert!(!info[1].running && info[1].last_line.is_none());
        assert!(pool.info("s2").is_empty());
        let v = serde_json::to_value(&info[0]).unwrap();
        assert!(v.get("lastLine").is_some() && v.get("exitCode").is_some() && v.get("elapsedMs").is_some(), "{v}");
        pool.stop_all();
    }

    #[test]
    fn deleting_a_session_stops_and_forgets_its_processes() {
        let pool = ProcessPool::default();
        let mine = pool.start("s1", LONG, None).unwrap();
        let other = pool.start("s2", LONG, None).unwrap();
        pool.forget_session("s1");
        assert_eq!(pool.exit_code("s1", &mine), None, "gone");
        assert!(pool.list("s1").contains("Brak"));
        assert_eq!(pool.exit_code("s2", &other), Some(None), "other sessions keep running");
        pool.stop_all();
    }

    #[test]
    fn at_most_max_running_processes() {
        let pool = ProcessPool::default();
        for _ in 0..MAX_RUNNING {
            pool.start("s1", LONG, None).unwrap();
        }
        let err = pool.start("s1", LONG, None).unwrap_err();
        assert!(err.contains(&MAX_RUNNING.to_string()), "{err}");
        pool.stop("s1", "p1").unwrap();
        assert!(pool.start("s1", LONG, None).is_ok(), "a stopped one frees a place");
        pool.stop_all();
    }

    #[test]
    fn specs_declare_object_parameters() {
        let specs = tool_specs();
        let names: Vec<_> = specs.iter().map(|s| s.function.name.as_str()).collect();
        assert_eq!(names, TOOLS);
        assert!(specs.iter().all(|s| s.function.parameters["type"] == "object"));
    }

    #[tokio::test]
    async fn the_tools_start_read_and_stop() {
        let pool = ProcessPool::default();
        let started = execute(&pool, "s1", START_TOOL, &json!({"command": LONG, "wait_seconds": 2})).await;
        assert!(started.ok, "{}", started.message);
        assert!(started.message.contains("p1") && started.message.contains("gotowe"), "{}", started.message);
        let read = execute(&pool, "s1", "process_output", &json!({"id": "p1", "lines": 5})).await;
        assert!(read.ok && read.message.contains("gotowe"));
        let listed = execute(&pool, "s1", "list_processes", &json!({})).await;
        assert!(listed.message.contains("p1"));
        let stopped = execute(&pool, "s1", "stop_process", &json!({"id": "p1"})).await;
        assert!(stopped.ok, "{}", stopped.message);
        let missing = execute(&pool, "s1", "process_output", &json!({"id": "p7"})).await;
        assert!(!missing.ok);
        let no_cmd = execute(&pool, "s1", START_TOOL, &json!({})).await;
        assert!(!no_cmd.ok);
    }

    #[tokio::test]
    async fn start_returns_early_when_the_process_ends() {
        let pool = ProcessPool::default();
        let t = Instant::now();
        let out = execute(&pool, "s1", START_TOOL, &json!({"command": "echo szybko", "wait_seconds": 10})).await;
        assert!(t.elapsed() < Duration::from_secs(5), "did not wait the whole time");
        assert!(out.message.contains("szybko") && out.message.contains("kod wyjścia 0"), "{}", out.message);
    }
}
