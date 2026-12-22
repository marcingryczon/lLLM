//! The system prompt of a request: where the model runs, its tools, the user's prompt, memory.

use super::*;

/// The agent's system prompt: with internet access on, the model is told it can search
/// (and what day it is — its training data ends earlier).
pub fn agent_prompt(prompt: String, web: bool, today: &str) -> String {
    if !web {
        return prompt;
    }
    let note = crate::web::system_note(today);
    if prompt.trim().is_empty() {
        note
    } else {
        format!("{}\n\n{note}", prompt.trim_end())
    }
}

/// What the model is told about where it runs (never stored; rebuilt for every request).
#[derive(Clone, Copy)]
pub struct Environment<'a> {
    pub model: &'a str,
    /// Today as `tools::format_local_date` writes it (no clock: the prompt must stay the same all day).
    pub today: &'a str,
    /// Agent mode: file and shell tools (and MCP).
    pub agent: bool,
    /// Internet access (`web_search`, `fetch_url`).
    pub web: bool,
    /// The `remember` tool (memory on and the reply runs with tools).
    pub remember: bool,
    /// `memory::system_note` of the saved entries (empty = nothing remembered or memory off).
    pub memory: &'a str,
    /// Names of the configured MCP servers, comma-separated ("" = none): agent mode tells the
    /// model about them and about managing them (`mcp_admin`).
    pub mcp: &'a str,
    pub project_dir: Option<&'a str>,
    /// Read-only session (chip "Tylko odczyt"): only tools that look.
    pub read_only: bool,
    /// Computer control (`settings.computer_use`, agent mode, not in subtasks).
    pub computer: bool,
    /// Autonomous session: tools run without asking, the agent finishes the task by itself.
    pub autonomous: bool,
    /// "Autonomiczny w projekcie": work in the folder runs, the rest waits for the user.
    pub in_project: bool,
    /// A subtask's session (`delegate.rs`): no `delegate_task`, no computer control.
    pub subtask: bool,
    /// "Mniej narzędzi": the core tools only (no git, processes, MCP, subtasks).
    pub lean: bool,
    /// Groups of built-in tools the chat switched off (`tools::group_of`).
    pub off: &'a [String],
}

/// The system the app runs on: (name, shell of `run_command`/`start_process`, path style) —
/// the model must not assume Windows.
pub fn host_os() -> (&'static str, &'static str, &'static str) {
    if cfg!(windows) {
        ("Windows", "cmd.exe (cmd /C)", r"C:\Users\name\file.txt")
    } else if cfg!(target_os = "macos") {
        ("macOS", "sh -c (zsh/bash syntax, no cmd.exe)", "/Users/name/file.txt")
    } else {
        ("Linux", "sh -c (bash syntax, no cmd.exe)", "/home/name/file.txt")
    }
}

/// The app, the model, the time and the tools — so the model can answer "where am I?" questions
/// and knows what it may do.
pub fn environment_note(env: &Environment) -> String {
    let mut lines = vec![
        tr!("env.app", os = host_os().0, paths = host_os().2),
        tr!("env.model-date", model = env.model, today = env.today),
        tr!("env.history"),
        tr!("env.preview"),
    ];
    let on = |group: &str| !env.off.iter().any(|g| g == group);
    let tools = match (env.agent, env.web) {
        (true, _) if env.read_only => {
            let list = if on("git") { tr!("env.agent-read-only") } else { tr!("env.agent-read-only-no-git") };
            format!("{list} {}", crate::readonly::system_note())
        }
        (true, _) if env.lean => tr!("env.agent-lean", shell = host_os().1),
        (true, _) if on("git") && on("processes") => tr!("env.agent", shell = host_os().1),
        // Without a group: the core tools, then the groups still on.
        (true, _) => {
            let mut text = tr!("env.agent-lean", shell = host_os().1);
            for line in [on("git").then(|| tr!("env.agent-git")), on("processes").then(|| tr!("env.agent-procs"))]
                .into_iter()
                .flatten()
            {
                text.push(' ');
                text.push_str(&line);
            }
            text
        }
        (false, true) => tr!("env.agent-off"),
        (false, false) if env.remember => {
            tr!("env.agent-web-off")
        }
        (false, false) => tr!("env.no-tools"),
    };
    lines.push(tools);
    let acting = env.agent && !env.read_only;
    if acting {
        lines.push(tr!("env.checkpoints"));
    }
    if acting && !env.lean {
        let servers = if env.mcp.is_empty() { tr!("env.mcp-none") } else { env.mcp.to_string() };
        if on("mcp-admin") {
            lines.push(tr!("env.mcp", servers));
        } else if !env.mcp.is_empty() {
            lines.push(tr!("env.mcp-plain", servers));
        }
    }
    if env.agent && !env.subtask && !env.lean && on("delegate") {
        lines.push(tr!("env.delegate"));
    }
    if acting && env.computer {
        lines.push(tr!("env.computer"));
    } else if acting && !env.subtask && on("computer") {
        lines.push(tr!("env.computer-off"));
    }
    // Who decides: the user for each action, or nobody (autonomous session).
    if acting && env.autonomous {
        lines.push(tr!("env.autonomous"));
    } else if acting && env.in_project {
        lines.push(tr!("env.in-project"));
    } else if acting {
        lines.push(tr!("env.approvals"));
    }
    if env.web {
        lines.push(tr!("env.web"));
    } else if env.agent {
        lines.push(tr!("env.web-off"));
    }
    if env.remember {
        lines.push(tr!("env.memory"));
    }
    if let Some(dir) = env.project_dir.filter(|d| !d.trim().is_empty()) {
        lines.push(tr!("env.project", dir));
    }
    lines.join("\n")
}

/// The whole system prompt: environment, then the user's own prompt (and project instructions),
/// then the internet note when that switch is on.
pub fn full_system_prompt(prompt: String, env: &Environment) -> String {
    let note = environment_note(env);
    let with_user = if prompt.trim().is_empty() { note } else { format!("{note}\n\n{}", prompt.trim()) };
    let today = env.today;
    let prompt = agent_prompt(with_user, env.web, today);
    if env.memory.trim().is_empty() {
        prompt
    } else {
        format!(
            "{prompt}

{}",
            env.memory.trim()
        )
    }
}

/// The enabled files of the project's `.agents` folder ("" without a project).
pub(super) fn kit_note(st: &AppState, env: &Environment) -> String {
    let Some(dir) = env.project_dir else { return String::new() };
    crate::kit::system_note(
        std::path::Path::new(dir),
        &st.db.kit_off(dir),
        env.agent,
        env.subtask || env.off.iter().any(|g| g == "delegate"),
    )
}

/// Whether this reply carries tools: an agent run, unless its only tools are memory's (agent and
/// internet off) and this server refused them for the model — then the notes stay in the prompt,
/// but `remember`/`recall` are not promised, as the request goes without them.
pub(super) fn sends_tools(settings: &AppSettings, agent_run: bool, tools_refused: bool) -> bool {
    agent_run && !(tools_refused && !settings.agent_enabled && !settings.web_search)
}

/// Saved memory for the system prompt (empty when memory is off).
pub(super) fn memory_note(st: &AppState, settings: &AppSettings) -> String {
    if settings.memory_enabled {
        crate::memory::system_note(&st.memory.list(), crate::memory::PROMPT_LIMIT)
    } else {
        String::new()
    }
}

/// The user's part of the system prompt: the session's assistant's prompt, else the one from the
/// settings (also when the assistant was deleted since).
pub fn base_prompt<'a>(settings: &'a AppSettings, assistant: Option<&str>) -> &'a str {
    assistant.and_then(|id| settings.assistant(id)).map_or(settings.system_prompt.as_str(), |a| a.prompt.as_str())
}

/// The settings for one session: its own agent mode (chip "Agent" in the composer) wins over the default.
/// The settings as this session uses them: its agent mode, its assistant's temperature and thinking.
pub(super) fn with_session_mode(
    mut settings: AppSettings,
    session_agent: Option<bool>,
    assistant: Option<&str>,
) -> AppSettings {
    if let Some(on) = session_agent {
        settings.agent_enabled = on;
    }
    if let Some(a) = assistant.and_then(|id| settings.assistant(id)).cloned() {
        settings.temperature = a.temperature.unwrap_or(settings.temperature);
        if !a.effort.is_empty() {
            settings.reasoning_effort = a.effort;
        }
    }
    settings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_knows_where_it_runs() {
        let env = Environment {
            model: "Qwen4-35B",
            today: "2026-12-05 (sobota)",
            agent: false,
            web: false,
            remember: false,
            memory: "",
            mcp: "",
            project_dir: None,
            read_only: false,
            computer: false,
            autonomous: false,
            in_project: false,
            subtask: false,
            lean: false,
            off: &[],
        };
        let note = environment_note(&env);
        assert!(note.contains("lLLM Desktop") && note.contains(host_os().0), "{note}");
        assert!(note.contains("Qwen4-35B") && note.contains("2026-12-05 (sobota)"), "{note}");
        assert!(note.contains("bez narzędzi"), "plain chat: {note}");
        assert!(!note.contains("folder projektu"), "{note}");
        let en = crate::i18n::with_language("en", || environment_note(&env));
        assert!(en.starts_with("You are running in lLLM Desktop") && en.contains("without tools"), "{en}");

        let note =
            environment_note(&Environment { agent: true, web: true, project_dir: Some(r"D:\Projekty\lLLM"), ..env });
        assert!(note.contains("read_file") && note.contains("run_command"), "agent tools named: {note}");
        assert!(note.contains("git_status") && note.contains("git_commit"), "git tools named: {note}");
        assert!(note.contains("start_process") && note.contains("process_output"), "background processes: {note}");
        assert!(note.contains("update_plan"), "plan tool: {note}");
        assert!(note.contains("mcp_add_server") && note.contains("mcp_list_servers"), "managing MCP: {note}");
        let with_servers = environment_note(&Environment { agent: true, mcp: "blender, fs", ..env });
        assert!(with_servers.contains("blender, fs"), "{with_servers}");
        assert!(!environment_note(&env).contains("mcp_add_server"), "plain chat has no MCP tools");
        assert!(note.contains("internet"), "{note}");
        assert!(note.contains(r"D:\Projekty\lLLM"), "{note}");

        assert!(!note.contains("focus_window"), "computer control is off: {note}");
        assert!(note.contains("„Sterowanie komputerem”"), "the model can ask for computer control: {note}");
        assert!(note.contains("delegate_task"), "subtasks: {note}");
        assert!(note.contains("Cofnij zmiany plików"), "changes can be undone: {note}");
        assert!(!note.contains("autonomicznie"), "{note}");
        assert!(note.contains("czekają na zgodę"), "approvals: {note}");
        let auto = environment_note(&Environment { agent: true, autonomous: true, ..env });
        assert!(auto.contains("autonomicznie"), "{auto}");
        assert!(!auto.contains("czekają na zgodę"), "autonomous: nothing waits: {auto}");
        let offline = environment_note(&Environment { agent: true, ..env });
        assert!(offline.contains("„Internet”"), "the model can ask for internet access: {offline}");
        let lean = environment_note(&Environment { agent: true, lean: true, ..env });
        assert!(lean.contains("read_file") && lean.contains("run_command") && lean.contains("update_plan"), "{lean}");
        for gone in ["git_status", "start_process", "mcp_add_server", "delegate_task"] {
            assert!(!lean.contains(gone), "fewer tools does not name {gone}: {lean}");
        }
        assert!(lean.len() < note.len(), "a shorter note");
        // Groups switched off for the chat are not named, and nobody is asked to turn them on.
        let off: Vec<String> = ["git", "processes", "mcp-admin", "delegate", "computer"].map(String::from).to_vec();
        let trimmed = environment_note(&Environment { agent: true, mcp: "blender", off: &off, ..env });
        assert!(trimmed.contains("read_file") && trimmed.contains("blender"), "{trimmed}");
        for gone in ["git_status", "start_process", "mcp_add_server", "delegate_task", "„Sterowanie komputerem”"] {
            assert!(!trimmed.contains(gone), "switched off, so not named ({gone}): {trimmed}");
        }
        let git_only = vec!["processes".to_string()];
        let some = environment_note(&Environment { agent: true, off: &git_only, ..env });
        assert!(some.contains("git_commit") && !some.contains("start_process"), "{some}");
        let reading = environment_note(&Environment { agent: true, read_only: true, off: &off, ..env });
        assert!(reading.contains("read_file") && !reading.contains("git_status"), "{reading}");
        let child = environment_note(&Environment { agent: true, subtask: true, ..env });
        assert!(!child.contains("delegate_task") && !child.contains("„Sterowanie komputerem”"), "{child}");
        for plain in [environment_note(&env), note.clone()] {
            assert!(plain.contains("mermaid") && plain.contains("html"), "artifact preview: {plain}");
        }
        let computer = environment_note(&Environment { agent: true, computer: true, ..env });
        assert!(computer.contains("focus_window") && computer.contains("screenshot"), "{computer}");
        assert!(!computer.contains("„Sterowanie komputerem”"), "{computer}");
        let ro_computer = environment_note(&Environment { agent: true, computer: true, read_only: true, ..env });
        assert!(!ro_computer.contains("focus_window"), "read-only has no computer control: {ro_computer}");

        let ro = environment_note(&Environment { agent: true, read_only: true, ..env });
        assert!(ro.contains(&crate::readonly::system_note()), "{ro}");
        assert!(ro.contains("read_file") && ro.contains("git_diff"), "{ro}");
        assert!(!ro.contains("mcp_add_server"), "read-only cannot change servers: {ro}");
        assert!(
            !ro.contains("write_file") && !ro.contains("run_command") && !ro.contains("git_commit"),
            "no write tools named: {ro}"
        );
    }

    #[test]
    fn the_system_prompt_stays_the_same_all_day_so_the_server_can_reuse_its_cache() {
        // Servers (llama.cpp, TabbyAPI, LM Studio) reuse the work done on an unchanged prefix of the
        // conversation; a clock in the system prompt changed it on every message.
        use chrono::TimeZone;
        let tz = chrono::FixedOffset::east_opt(3600).unwrap();
        let morning = crate::tools::format_local_date(&tz.with_ymd_and_hms(2026, 12, 5, 8, 1, 2).unwrap());
        let evening = crate::tools::format_local_date(&tz.with_ymd_and_hms(2026, 12, 5, 23, 59, 59).unwrap());
        assert_eq!(morning, "2026-12-05 (sobota)");
        let env = |today| Environment {
            model: "m",
            today,
            agent: true,
            web: true,
            remember: true,
            memory: "",
            mcp: "",
            project_dir: None,
            read_only: false,
            computer: false,
            autonomous: false,
            in_project: false,
            subtask: false,
            lean: false,
            off: &[],
        };
        let a = full_system_prompt("Bądź zwięzły.".into(), &env(&morning));
        assert_eq!(a, full_system_prompt("Bądź zwięzły.".into(), &env(&evening)));
        assert!(a.contains("2026-12-05 (sobota)") && !a.contains("08:01"), "{a}");
        assert!(a.contains("get_local_time"), "the model knows where to get the exact time: {a}");
    }

    #[test]
    fn a_sessions_assistant_replaces_the_system_prompt_from_the_settings() {
        let mut s = AppSettings { system_prompt: "Odpowiadaj po polsku.".into(), ..AppSettings::default() };
        s.assistants.push(crate::config::Assistant {
            id: "rec".into(),
            name: "Recenzent".into(),
            prompt: "Recenzuj kod.".into(),
            ..Default::default()
        });
        assert_eq!(base_prompt(&s, Some("rec")), "Recenzuj kod.");
        assert_eq!(base_prompt(&s, None), "Odpowiadaj po polsku.");
        assert_eq!(
            base_prompt(&s, Some("usunięty")),
            "Odpowiadaj po polsku.",
            "a deleted assistant falls back to the settings"
        );
    }

    #[test]
    fn memory_tools_refused_by_the_server_are_not_promised_but_the_notes_stay() {
        let mut s = AppSettings { memory_enabled: true, agent_enabled: false, web_search: false, ..Default::default() };
        assert!(sends_tools(&s, true, false), "memory alone still offers remember/recall");
        assert!(!sends_tools(&s, true, true), "refused for this server and model: a plain reply with the notes");
        assert!(!sends_tools(&s, false, false), "a plain chat never has tools");
        s.agent_enabled = true;
        assert!(sends_tools(&s, true, true), "the agent needs its tools: the refusal is shown, not hidden");
        s.agent_enabled = false;
        s.web_search = true;
        assert!(sends_tools(&s, true, true), "internet needs its tools too");
    }

    #[test]
    fn remembered_notes_reach_every_conversation() {
        let env = Environment {
            model: "m",
            today: "t",
            agent: false,
            web: false,
            remember: false,
            memory: "",
            mcp: "",
            project_dir: None,
            read_only: false,
            computer: false,
            autonomous: false,
            in_project: false,
            subtask: false,
            lean: false,
            off: &[],
        };
        assert!(!environment_note(&env).contains("remember"), "plain chat without memory tool");
        let with = Environment { remember: true, memory: "## Pamięć\n\n### Kot\nFilemon", ..env };
        let note = environment_note(&with);
        assert!(note.contains("remember"), "the model knows it can save: {note}");
        assert!(!note.contains("bez narzędzi"), "{note}");
        assert!(!note.contains("   "), "no stray run of spaces from a broken line continuation: {note}");
        let p = full_system_prompt("Bądź zwięzły.".into(), &with);
        assert!(p.contains("Bądź zwięzły.") && p.ends_with("### Kot\nFilemon"), "memory after the user's prompt: {p}");
    }

    #[test]
    fn the_environment_note_comes_before_the_users_system_prompt() {
        let env = Environment {
            model: "m",
            today: "t",
            agent: false,
            web: false,
            remember: false,
            memory: "",
            mcp: "",
            project_dir: None,
            read_only: false,
            computer: false,
            autonomous: false,
            in_project: false,
            subtask: false,
            lean: false,
            off: &[],
        };
        let p = full_system_prompt("Bądź zwięzły.".into(), &env);
        assert!(p.starts_with(&environment_note(&env)), "{p}");
        assert!(p.ends_with("\n\nBądź zwięzły."), "{p}");
        let web = Environment { agent: false, web: true, ..env };
        assert!(full_system_prompt(String::new(), &web).contains("web_search"), "the web note stays");
    }

    #[test]
    fn with_internet_the_system_prompt_tells_the_model_it_can_search() {
        let p = agent_prompt("Bądź zwięzły.".into(), true, "2026-12-04");
        assert!(p.starts_with("Bądź zwięzły.\n\n"));
        assert!(p.contains("web_search") && p.contains("2026-12-04"));
        assert_eq!(agent_prompt("Bądź zwięzły.".into(), false, "2026-12-04"), "Bądź zwięzły.");
        assert_eq!(agent_prompt(String::new(), true, "d"), crate::web::system_note("d"));
    }

    #[test]
    fn a_session_agent_mode_overrides_the_default_from_the_settings() {
        let mut s = AppSettings::default();
        s.agent_enabled = true;
        assert!(!with_session_mode(s.clone(), Some(false), None).agent_enabled);
        assert!(with_session_mode(s.clone(), None, None).agent_enabled, "no choice in the session = the default");
        s.agent_enabled = false;
        assert!(with_session_mode(s, Some(true), None).agent_enabled);
    }

    #[test]
    fn an_assistant_brings_its_temperature_and_thinking_level() {
        let mut s = AppSettings { temperature: 0.7, reasoning_effort: "low".into(), ..AppSettings::default() };
        let assistant = |id: &str, temperature, effort: &str| crate::config::Assistant {
            id: id.into(),
            name: id.into(),
            temperature,
            effort: effort.into(),
            ..Default::default()
        };
        s.assistants = vec![assistant("rec", Some(0.1), "high"), assistant("plain", None, "")];
        let of = |id| {
            let used = with_session_mode(s.clone(), None, id);
            (used.temperature, used.reasoning_effort)
        };
        assert_eq!(of(Some("rec")), (0.1, "high".to_string()));
        assert_eq!(of(Some("plain")), (0.7, "low".to_string()), "nothing set = from the settings");
        assert_eq!(of(Some("usunięty")), (0.7, "low".to_string()));
        assert_eq!(of(None), (0.7, "low".to_string()));
    }
}
