//! "Autonomiczny w projekcie": which calls run without asking because they stay in the chat's
//! folders. Everything here is an allow list: what cannot be told for sure asks the user.
//!
//! The command line is read the way the shell that runs it reads it: `cmd` on Windows ([`parse`]),
//! `sh` elsewhere ([`parse_sh`]), each with its own commands.
//!
//! This is no sandbox. A script started by an allowed command (`npm test`, a package's install
//! step) can do anything the user can; the interface says so.

use crate::stream::ToolCall;
use std::path::{Component, Path, PathBuf};

/// Whether `call` (arguments as it will run, see `gate::prepared_call`) may run without asking.
/// `dirs` are the folders of the chat, the project first. Desktop control, MCP tools, the MCP
/// servers' management and the web are never allowed here.
pub fn allows(call: &ToolCall, dirs: &[String]) -> bool {
    let roots = roots(dirs);
    if roots.is_empty() {
        return false;
    }
    let Ok(args) = serde_json::from_str::<serde_json::Value>(&call.arguments) else { return false };
    match call.name.as_str() {
        "write_file" | "edit_file" => args["path"].as_str().is_some_and(|p| {
            let p = Path::new(p);
            p.is_absolute() && real(p).is_some_and(|t| inside(&t, &roots) && !in_git_dir(&t) && !is_package_config(&t))
        }),
        crate::git::COMMIT_TOOL => {
            args["path"].as_str().is_some_and(|p| real(Path::new(p)).is_some_and(|t| inside(&t, &roots)))
        }
        // Every call of the subtask goes through the same gate.
        crate::delegate::TOOL => true,
        "run_command" | crate::procs::START_TOOL => {
            let Some(command) = args["command"].as_str() else { return false };
            let Some(cwd) = args["cwd"].as_str().filter(|c| Path::new(c).is_absolute()) else { return false };
            real(Path::new(cwd)).is_some_and(|c| inside(&c, &roots) && command_allowed(command, c, &roots))
        }
        _ => false,
    }
}

/// The folders that count as a project: existing ones, but never a whole drive or a folder that
/// holds the user's profile or Windows.
fn roots(dirs: &[String]) -> Vec<PathBuf> {
    let guarded: Vec<PathBuf> = ["USERPROFILE", "HOME", "SystemRoot"]
        .iter()
        .filter_map(std::env::var_os)
        .filter_map(|v| std::fs::canonicalize(v).ok())
        .collect();
    dirs.iter()
        .filter_map(|d| std::fs::canonicalize(d).ok())
        .filter(|d| d.parent().is_some() && !guarded.iter().any(|g| g.starts_with(d)))
        .collect()
}

fn inside(target: &Path, roots: &[PathBuf]) -> bool {
    roots.iter().any(|r| target.starts_with(r))
}

fn in_git_dir(path: &Path) -> bool {
    path.components().any(|c| {
        let name = c.as_os_str().to_string_lossy().to_lowercase();
        let name = name.trim_end_matches(['.', ' ']);
        // `.git::$INDEX_ALLOCATION` is `.git` too: a name with a stream is never taken as safe.
        name == ".git" || name == "git~1" || matches!(c, Component::Normal(_)) && name.contains(':')
    })
}

/// Settings of a package manager: they say where packages come from and which shell runs them.
fn is_package_config(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(name.trim_end_matches(['.', ' ']), ".npmrc" | ".yarnrc" | ".yarnrc.yml" | ".pnpmfile.cjs")
}

/// Where `path` (absolute) really is: links resolved for the part that exists, the rest appended.
/// `None` for `..` in the missing part or a link that leads nowhere.
fn real(path: &Path) -> Option<PathBuf> {
    let mut at = path.to_path_buf();
    let mut missing = Vec::new();
    loop {
        if let Ok(found) = std::fs::canonicalize(&at) {
            return Some(missing.iter().rev().fold(found, |p, name| p.join(name)));
        }
        // It is there, yet cannot be followed: a dangling link would be written through.
        if std::fs::symlink_metadata(&at).is_ok() {
            return None;
        }
        match at.components().next_back()? {
            Component::Normal(name) => missing.push(name.to_os_string()),
            _ => return None,
        }
        at.pop();
    }
}

/// `path` as a Unix system reaches it: each link is followed before the `..` after it, the part
/// that does not exist is kept as written. `None` for a link that leads nowhere.
fn physical(path: &Path) -> Option<PathBuf> {
    let mut at = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                at.pop();
            }
            Component::Normal(name) => {
                at.push(name);
                match std::fs::symlink_metadata(&at) {
                    Ok(_) => at = std::fs::canonicalize(&at).ok()?,
                    Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => {}
                    Err(_) => return None,
                }
            }
            other => at.push(other),
        }
    }
    Some(at)
}

/// `path` with `.` and `..` worked out without looking at the disk.
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// What joins a command to the one before it.
#[derive(Clone, Copy, PartialEq)]
enum Join {
    /// `&&`: runs only when the one before succeeded.
    Then,
    Other,
}

/// The commands of a `cmd` line: what joins each to the one before and its words (quotes removed).
/// `None` when the line uses anything whose effect cannot be read from it.
fn parse(line: &str) -> Option<Vec<(Join, Vec<String>)>> {
    // `%VAR%` expands even inside quotes; a line break starts another command. Other blanks and
    // control characters may split words differently here than in `cmd`.
    let odd = |c: char| (c.is_control() || c.is_whitespace()) && c != ' ' && c != '\t';
    // `!VAR!` expands where delayed expansion is switched on.
    if line.contains('%') || line.matches('!').count() > 1 || line.contains(odd) {
        return None;
    }
    let chars: Vec<char> = line.chars().collect();
    let mut commands = Vec::new();
    let (mut words, mut word, mut quoted, mut started, mut join) =
        (Vec::new(), String::new(), false, false, Join::Other);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            quoted = !quoted;
            started = true;
        } else if quoted {
            word.push(c);
        } else if let Some(length) = harmless_redirect(&chars[i..]).filter(|_| !started) {
            i += length;
            continue;
        } else if matches!(c, '^' | '<' | '>' | '(' | ')' | ',' | ';' | '$' | '`') {
            return None;
        } else if c.is_whitespace() || c == '&' || c == '|' {
            if started {
                words.push(std::mem::take(&mut word));
                started = false;
            }
            if c == '&' || c == '|' {
                if words.is_empty() {
                    return None;
                }
                let double = chars.get(i + 1) == Some(&c);
                commands.push((join, std::mem::take(&mut words)));
                join = if double && c == '&' { Join::Then } else { Join::Other };
                i += usize::from(double);
            }
        } else {
            word.push(c);
            started = true;
        }
        i += 1;
    }
    if quoted {
        return None;
    }
    if started {
        words.push(word);
    }
    if words.is_empty() {
        return None;
    }
    commands.push((join, words));
    Some(commands)
}

/// `2>&1`, `>nul`, `2>nul` as a whole word: they write no file.
fn harmless_redirect(rest: &[char]) -> Option<usize> {
    ["2>&1", "1>nul", "2>nul", ">nul"].iter().find_map(|r| {
        let n = r.chars().count();
        let same = rest.len() >= n && rest.iter().zip(r.chars()).all(|(a, b)| a.to_ascii_lowercase() == b);
        let ends = rest.get(n).is_none_or(|c| c.is_whitespace() || *c == '&' || *c == '|');
        (same && ends).then_some(n)
    })
}

fn command_allowed(line: &str, cwd: PathBuf, roots: &[PathBuf]) -> bool {
    if cfg!(windows) {
        cmd_line_allowed(line, cwd, roots)
    } else {
        sh_line_allowed(line, cwd, roots)
    }
}

/// The commands of an `sh` line, like [`parse`]. Stricter: expansions, escapes, globs and
/// grouping are refused rather than worked out.
fn parse_sh(line: &str) -> Option<Vec<(Join, Vec<String>)>> {
    let odd = |c: char| (c.is_control() || c.is_whitespace()) && c != ' ' && c != '\t';
    // The first three act inside double quotes too; `%` expands nothing here and asks as in `cmd`.
    if line.contains(['$', '`', '\\', '%']) || line.contains(odd) {
        return None;
    }
    let chars: Vec<char> = line.chars().collect();
    let mut commands = Vec::new();
    let (mut words, mut word, mut quote, mut started, mut join) = (Vec::new(), String::new(), None, false, Join::Other);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if let Some(open) = quote {
            if c == open {
                quote = None;
            } else {
                word.push(c);
            }
        } else if c == '"' || c == '\'' {
            quote = Some(c);
            started = true;
        } else if let Some(length) = null_redirect(&chars[i..]).filter(|_| !started) {
            i += length;
            continue;
        } else if matches!(c, '<' | '>' | '(' | ')' | '{' | '}' | '[' | ']' | '*' | '?' | ';' | '!' | '^' | ',')
            || (c == '#' && !started)
            // `~` at the start of a word, or of a value, is the home folder; `HEAD~1` is not.
            || (c == '~' && (!started || word.ends_with(['=', ':'])))
        {
            return None;
        } else if c == ' ' || c == '\t' || c == '&' || c == '|' {
            if started {
                words.push(std::mem::take(&mut word));
                started = false;
            }
            if c == '&' || c == '|' {
                if words.is_empty() {
                    return None;
                }
                let double = chars.get(i + 1) == Some(&c);
                // Only `&&` and `|`: after `||` or `&` a command may run in the folder a `cd`
                // was meant to leave.
                if double != (c == '&') {
                    return None;
                }
                commands.push((join, std::mem::take(&mut words)));
                join = if c == '&' { Join::Then } else { Join::Other };
                i += usize::from(double);
            }
        } else {
            word.push(c);
            started = true;
        }
        i += 1;
    }
    if quote.is_some() {
        return None;
    }
    if started {
        words.push(word);
    }
    if words.is_empty() {
        return None;
    }
    commands.push((join, words));
    Some(commands)
}

/// `2>&1` and output thrown away into `/dev/null`, as a whole word.
fn null_redirect(rest: &[char]) -> Option<usize> {
    ["2>&1", "1>/dev/null", "2>/dev/null", ">/dev/null"].iter().find_map(|r| {
        let n = r.len();
        let same = rest.len() >= n && rest.iter().zip(r.chars()).all(|(a, b)| *a == b);
        let ends = rest.get(n).is_none_or(|c| matches!(c, ' ' | '\t' | '&' | '|'));
        (same && ends).then_some(n)
    })
}

fn sh_line_allowed(line: &str, mut cwd: PathBuf, roots: &[PathBuf]) -> bool {
    let Some(commands) = parse_sh(line) else { return false };
    // A `cd` holds for what follows only in a `&&` chain from the start of the line: in a pipe it
    // runs in a subshell, and unless `&&` follows, the next command runs even when it failed.
    let mut chain = true;
    for (i, (join, words)) in commands.iter().enumerate() {
        chain &= i == 0 || *join == Join::Then;
        let program = words[0].to_lowercase();
        let args = &words[1..];
        // Only the builtin moves: `CD` is a program on a disk that ignores case.
        if words[0] == "cd" {
            let then = commands.get(i + 1).is_none_or(|(next, _)| *next == Join::Then);
            // `CDPATH` would send a relative name somewhere else.
            let [to] = args else { return false };
            if !chain || !then || std::env::var_os("CDPATH").is_some() || to.starts_with('-') {
                return false;
            }
            // `sh` takes `..` out of the text while other programs follow links first: only a
            // folder reached without links is the same for both.
            let next = lexical(&cwd.join(to));
            if !path_stays(to, &cwd, roots) || real(&next).as_deref() != Some(next.as_path()) {
                return false;
            }
            cwd = next;
            continue;
        }
        if !sh_program_allowed(&program, args, &cwd, roots) {
            return false;
        }
    }
    true
}

/// The file commands of a Unix shell; other programs as on Windows ([`tool_program_allowed`]).
/// `find`, `sort` and `tree` are left out: their options delete, write and run programs.
fn sh_program_allowed(program: &str, args: &[String], cwd: &Path, roots: &[PathBuf]) -> bool {
    let (flags, words): (Vec<&String>, Vec<&String>) = args.iter().partition(|a| a.starts_with('-') && a.len() > 1);
    // Also the flags: `--file=x` and `-f/x` name files.
    let stays = || words_stay(args, cwd, roots);
    // Nothing that changes git's own files or where packages come from.
    let changes_safe = || {
        words.iter().all(|w| {
            let path = cwd.join(w.as_str());
            let target = real(&path).unwrap_or(path);
            !in_git_dir(&target) && !is_package_config(&target)
        })
    };
    match program {
        "echo" | "pwd" => true,
        "ls" | "cat" | "head" | "tail" | "wc" | "grep" => stays(),
        "mkdir" => !words.is_empty() && stays() && changes_safe(),
        // `-L` and `-H` copy what links point at.
        "cp" | "mv" => !words.is_empty() && !flags.iter().any(|f| f.contains(['L', 'H'])) && stays() && changes_safe(),
        // One named file or one empty folder; more than that asks.
        "rm" => {
            flags.iter().all(|f| *f == "-f")
                && matches!(words.as_slice(), [one] if !cwd.join(one.as_str()).is_dir())
                && stays()
                && changes_safe()
        }
        "rmdir" => flags.is_empty() && words.len() == 1 && stays() && changes_safe(),
        _ => tool_program_allowed(program, args, cwd, roots),
    }
}

fn cmd_line_allowed(line: &str, mut cwd: PathBuf, roots: &[PathBuf]) -> bool {
    let Some(commands) = parse(line) else { return false };
    // After `cd` into a folder that is not there yet, only `&&` keeps the rest inside it.
    let mut needs_then = false;
    for (join, words) in commands {
        if needs_then && join != Join::Then {
            return false;
        }
        let program = words[0].to_lowercase();
        let args = &words[1..];
        if matches!(program.as_str(), "cd" | "chdir" | "pushd") {
            let args: Vec<&String> = args.iter().filter(|a| !a.eq_ignore_ascii_case("/d")).collect();
            match args.as_slice() {
                [] => {}
                [to] if path_stays(to, &cwd, roots) && !to.contains(['*', '?']) => {
                    cwd = lexical(&cwd.join(to.as_str()));
                    needs_then |= !cwd.is_dir();
                }
                _ => return false,
            }
            continue;
        }
        if !program_allowed(&program, args, &cwd, roots) {
            return false;
        }
    }
    true
}

/// Whether the word `arg`, taken as a path from `cwd`, stays in the project. Words that are no
/// paths (a package name, a test filter) stay by themselves. A program may also read a path from
/// inside a word (`name=path`, a list, `@file`), so each such part has to stay too.
fn path_stays(arg: &str, cwd: &Path, roots: &[PathBuf]) -> bool {
    let after = arg.match_indices(['=', ',', ';']).map(|(at, _)| &arg[at + 1..]);
    after.chain(arg.strip_prefix('@')).all(|part| path_stays(part, cwd, roots)) && word_stays(arg, cwd, roots)
}

fn word_stays(arg: &str, cwd: &Path, roots: &[PathBuf]) -> bool {
    if arg.contains("://") || arg.starts_with('~') || arg.starts_with("\\\\") || arg.starts_with("//") {
        return false;
    }
    let bytes = arg.as_bytes();
    let drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    // `C:file` is relative to another folder of that drive; a colon elsewhere names a stream or
    // hides a path (`file:../x`).
    if drive && !matches!(bytes.get(2), Some(b'\\' | b'/')) {
        return false;
    }
    if !drive && (arg.contains(":\\") || arg.contains(":/")) {
        return false;
    }
    let dots = |part: &str| part.len() >= 2 && part.starts_with('.') && part.chars().all(|c| c == '.' || c == ' ');
    if arg.split(['\\', '/', ':', '=']).any(|part| dots(part) && part != "..") {
        return false;
    }
    if arg.split(['\\', '/', ':', '=']).any(|part| part == "..") && arg[usize::from(drive) * 2..].contains(':') {
        return false;
    }
    let joined = cwd.join(arg);
    if !cfg!(windows) {
        return physical(&joined).is_some_and(|p| inside(&p, roots));
    }
    // Links are followed where they are, so `link\..\x` is worked out before `..` is.
    let plain = lexical(&joined);
    let known = plain.ancestors().find(|a| std::fs::symlink_metadata(a).is_ok());
    inside_lexically(&plain, roots) && known.and_then(real).is_some_and(|k| inside(&k, roots))
}

fn inside_lexically(path: &Path, roots: &[PathBuf]) -> bool {
    let norm = |p: &Path| p.to_string_lossy().trim_start_matches(r"\\?\").replace('\\', "/").to_lowercase();
    let path = norm(path);
    roots.iter().map(|r| norm(r)).any(|r| path == r || path.starts_with(&format!("{r}/")))
}

/// Every word that may name a file stays in the project: whole words and the values of flags.
fn words_stay(args: &[String], cwd: &Path, roots: &[PathBuf]) -> bool {
    args.iter().all(|a| {
        if a.starts_with('-') {
            match a.split_once('=') {
                Some((_, value)) => path_stays(value, cwd, roots),
                // A path glued to a short flag (`-o..\x`, `-oC:\x`, `-o/x`) cannot be taken apart,
                // and what follows the letter may name a link.
                None => {
                    !a.contains("..")
                        && !a.contains([':', '\\', '/', ',', ';', '@'])
                        && a.get(2..).filter(|_| !a.starts_with("--")).is_none_or(|rest| path_stays(rest, cwd, roots))
                }
            }
        } else {
            path_stays(a, cwd, roots)
        }
    })
}

fn has(args: &[String], any: &[&str]) -> bool {
    args.iter().any(|a| {
        let flag = a.split('=').next().unwrap_or(a).to_lowercase();
        any.contains(&flag.as_str())
    })
}

fn program_allowed(program: &str, args: &[String], cwd: &Path, roots: &[PathBuf]) -> bool {
    // Commands of `cmd` itself; they take `/x` switches.
    if matches!(
        program,
        "dir"
            | "type"
            | "findstr"
            | "find"
            | "where"
            | "echo"
            | "more"
            | "sort"
            | "tree"
            | "ver"
            | "mkdir"
            | "md"
            | "copy"
            | "move"
            | "ren"
            | "rename"
            | "del"
            | "erase"
            | "rmdir"
            | "rd"
    ) {
        return builtin_allowed(program, args, cwd, roots);
    }
    // A program named by a path could be anything.
    let program = program.strip_suffix(".cmd").or_else(|| program.strip_suffix(".exe")).unwrap_or(program);
    tool_program_allowed(program, args, cwd, roots)
}

/// Developer tools, the same on every system.
fn tool_program_allowed(program: &str, args: &[String], cwd: &Path, roots: &[PathBuf]) -> bool {
    if matches!(args, [v] if v == "--version" || v == "-v")
        && matches!(program, "node" | "npm" | "npx" | "pnpm" | "yarn" | "git" | "cargo" | "rustc" | "python" | "tsc")
    {
        return true;
    }
    let sub = args.first().map(|s| s.to_lowercase()).unwrap_or_default();
    let rest = args.get(1..).unwrap_or_default();
    match program {
        "npm" | "pnpm" | "yarn" => package_manager_allowed(program, &sub, rest, cwd, roots),
        // Only what the project already has (npx would download anything else and run it); the
        // one exception is the Vite scaffold.
        "npx" => {
            let (tool, version) = sub.split_once('@').unwrap_or((sub.as_str(), ""));
            plain_version(version)
                && (tool == "create-vite" || installed(tool, cwd, roots))
                && !(tool == "playwright" && rest.iter().any(|a| a.starts_with("install")))
                && matches!(
                    tool,
                    "tsc"
                        | "vite"
                        | "vitest"
                        | "jest"
                        | "eslint"
                        | "prettier"
                        | "ng"
                        | "playwright"
                        | "tailwindcss"
                        | "create-vite"
                )
                && tool_allowed(rest, cwd, roots)
        }
        "tsc" | "vite" | "vitest" | "jest" | "eslint" | "prettier" | "ng" => tool_allowed(args, cwd, roots),
        // A script of the project, never code given on the command line.
        "node" | "python" | "py" => {
            let script = match args {
                // With `--test`, nothing that brings code in from the command line.
                [first, rest @ ..] if program == "node" && first == "--test" => {
                    !has(rest, &["-e", "--eval", "-p", "--print", "-r", "--require", "--import", "--loader"])
                }
                [m, module, ..] if program != "node" && m == "-m" => matches!(module.as_str(), "pytest" | "unittest"),
                [first, ..] => !first.starts_with('-') && first.contains('.'),
                [] => false,
            };
            script && words_stay(args, cwd, roots)
        }
        "pytest" => words_stay(args, cwd, roots),
        "curl" => curl_reads_own_server(args),
        "cargo" => {
            matches!(sub.as_str(), "build" | "test" | "check" | "clippy" | "fmt" | "run" | "add" | "new" | "init")
                && !has(rest, &["--config", "--registry", "--index", "--git"])
                && words_stay(rest, cwd, roots)
        }
        "git" => git_allowed(&sub, rest, cwd, roots),
        _ => false,
    }
}

/// `curl` that only reads from a server on this computer: plain GET or HEAD, nothing sent,
/// nothing saved, no redirect followed. Every option not listed asks.
fn curl_reads_own_server(args: &[String]) -> bool {
    let mut urls = 0;
    let mut words = args.iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "--silent" | "--show-error" | "--include" | "--head" | "--verbose" | "--fail" => {}
            "-m" | "--max-time" | "--connect-timeout" => {
                if !words.next().is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
                    return false;
                }
            }
            "-o" | "--output" => {
                let nothing = if cfg!(windows) { "nul" } else { "/dev/null" };
                if !words.next().is_some_and(|to| to.eq_ignore_ascii_case(nothing)) {
                    return false;
                }
            }
            flags if flags.starts_with('-') => {
                if flags.len() < 2 || !flags[1..].chars().all(|c| "sSiIvf".contains(c)) {
                    return false;
                }
            }
            url if own_server(url) => urls += 1,
            _ => return false,
        }
    }
    urls > 0
}

/// An address of this computer with a port of a program the user can start (1024 and up).
fn own_server(url: &str) -> bool {
    let rest = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://")).unwrap_or(url);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    ["localhost:", "127.0.0.1:", "[::1]:"].iter().any(|host| {
        authority.strip_prefix(host).is_some_and(|port| {
            port.chars().all(|c| c.is_ascii_digit()) && port.parse::<u16>().is_ok_and(|n| n >= 1024)
        })
    })
}

/// A version or tag after `@`: no `npm:other`, `file:`, address or `user/repo` in its place.
fn plain_version(version: &str) -> bool {
    version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '^' | '~' | '*'))
}

/// Whether `tool` is among the programs installed in the project, at `cwd` or above it.
fn installed(tool: &str, cwd: &Path, roots: &[PathBuf]) -> bool {
    !tool.is_empty()
        && !tool.contains(['/', '\\', '.'])
        && cwd.ancestors().take_while(|a| inside_lexically(a, roots)).any(|a| {
            let bin = a.join("node_modules").join(".bin");
            bin.join(tool).exists() || bin.join(format!("{tool}.cmd")).exists()
        })
}

/// A package to install: a name from the registry (`name`, `@scope/name@1.2`) or a folder or
/// archive given as a local path (checked like any path). A repository (`user/repo`, `github:…`)
/// or another name behind `npm:` is somebody's code from elsewhere.
fn registry_package(spec: &str) -> bool {
    if spec.starts_with('.') || spec.ends_with(".tgz") {
        return true;
    }
    let (name, version) = match spec.char_indices().skip(1).find(|(_, c)| *c == '@') {
        Some((at, _)) => (&spec[..at], &spec[at + 1..]),
        None => (spec, ""),
    };
    let plain = |part: &str| {
        !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    };
    let named = match name.strip_prefix('@') {
        Some(scoped) => scoped.split_once('/').is_some_and(|(scope, n)| plain(scope) && plain(n)),
        None => plain(name),
    };
    // Ranges such as `>=1 <2` are quoted words.
    named && version.chars().all(|c| c.is_ascii_alphanumeric() || " .-^~*<>=|".contains(c))
}

/// A build or test tool: nothing that publishes, changes settings of the computer or opens the
/// server to the network.
fn tool_allowed(args: &[String], cwd: &Path, roots: &[PathBuf]) -> bool {
    !args.iter().any(|a| matches!(a.to_lowercase().as_str(), "deploy" | "publish" | "-g"))
        && !has(args, &["--global", "--host"])
        && words_stay(args, cwd, roots)
}

fn package_manager_allowed(program: &str, sub: &str, rest: &[String], cwd: &Path, roots: &[PathBuf]) -> bool {
    let elsewhere = [
        "-g",
        "--global",
        "--location",
        "--prefix",
        "--userconfig",
        "--globalconfig",
        "--cache",
        "--registry",
        "--script-shell",
        "--shell",
        "--dir",
        "-c",
        "--cwd",
        "--host",
        "--node-options",
        "--git",
    ];
    // npm also takes a shortened flag (`--globa`) and short flags put together (`-Dg`).
    let shortened = |a: &String| {
        let flag = a.split('=').next().unwrap_or(a).to_lowercase();
        match flag.strip_prefix("--") {
            Some(name) => name.len() >= 2 && elsewhere.iter().any(|e| e.starts_with(&flag)),
            None => flag.starts_with('-') && flag.contains(['g', 'c']),
        }
    };
    if has(rest, &elsewhere) || rest.iter().any(shortened) || !words_stay(rest, cwd, roots) {
        return false;
    }
    match sub {
        "" => program == "yarn",
        "install" | "i" | "add" => rest.iter().filter(|a| !a.starts_with('-')).all(|a| registry_package(a)),
        "ci" | "uninstall" | "remove" | "test" | "t" | "start" | "ls" | "list" | "outdated" | "view" | "info"
        | "build" | "lint" => true,
        // `npm init <name>` is `npm create <name>`: it downloads and runs `create-<name>`.
        "init" if rest.iter().all(|a| a.starts_with('-')) => true,
        // `-y` may stand before the name (`npm create -y vite@latest`).
        "init" | "create" => rest.iter().find(|a| !matches!(a.as_str(), "-y" | "--yes")).is_some_and(|t| {
            let (name, version) = t.split_once('@').unwrap_or((t.as_str(), ""));
            name == "vite" && plain_version(version)
        }),
        // Questions about the setup that change nothing. Of the settings only those that hold no
        // secret are read without asking.
        "ping" | "prefix" | "root" | "explain" | "why" => program == "npm" || sub == "why",
        "config" => {
            matches!(rest, [get, key] if get == "get" && matches!(key.as_str(), "registry" | "prefix" | "cache"))
        }
        "run" | "run-script" => rest.first().is_none_or(|script| {
            let s = script.to_lowercase();
            !["deploy", "publish", "release", "push"].iter().any(|w| s.contains(w))
        }),
        _ => false,
    }
}

/// Git that only reads or records work: nothing that talks to a server, rewrites history or
/// throws changes away.
fn git_allowed(sub: &str, rest: &[String], cwd: &Path, roots: &[PathBuf]) -> bool {
    if has(rest, &["--ext-diff", "--textconv", "--amend", "--no-verify"]) {
        return false;
    }
    match sub {
        "commit" => {
            // The message is text, not a path.
            let mut message = false;
            let paths: Vec<String> = rest
                .iter()
                .filter(|a| {
                    let skip = message;
                    message = matches!(a.as_str(), "-m" | "-am");
                    !skip && !a.starts_with("--message=")
                })
                .cloned()
                .collect();
            words_stay(&paths, cwd, roots)
        }
        "status" | "diff" | "log" | "show" | "add" | "init" | "rev-parse" | "ls-files" | "blame" => {
            words_stay(rest, cwd, roots)
        }
        "branch" => rest.iter().all(|a| matches!(a.as_str(), "-a" | "-v" | "--list" | "--show-current")),
        _ => false,
    }
}

fn builtin_allowed(program: &str, args: &[String], cwd: &Path, roots: &[PathBuf]) -> bool {
    // `/s`, `/b`, `/a:-d`: a switch holds no path.
    let is_switch = |a: &str| {
        let mut c = a.chars();
        c.next() == Some('/')
            && c.next().is_some_and(|x| x.is_ascii_alphabetic() || x == '?')
            && match c.next() {
                None => true,
                Some(':') => c.all(|x| x.is_ascii_alphanumeric() || x == '-'),
                Some(_) => false,
            }
    };
    if program == "echo" {
        return true;
    }
    let (switches, words): (Vec<&String>, Vec<&String>) =
        args.iter().partition(|a| is_switch(a) || (program == "findstr" && a.to_lowercase().starts_with("/c:")));
    if !words.iter().all(|w| path_stays(w, cwd, roots)) {
        return false;
    }
    // `=` separates words for `cmd` and `+` joins files in `copy`: `type a=..\x` reads two.
    if words.iter().any(|w| w.contains('=') || (program == "copy" && w.contains('+'))) {
        return false;
    }
    let reads = matches!(program, "dir" | "type" | "findstr" | "find" | "where" | "more" | "sort" | "tree" | "ver");
    // `sort` writes where `/o` says, also into git's hooks.
    if program == "sort" && args.iter().any(|a| a.starts_with('-') || a.to_lowercase().starts_with("/o")) {
        return false;
    }
    if reads {
        return true;
    }
    if words.iter().any(|w| in_git_dir(Path::new(w.as_str()))) {
        return false;
    }
    // `cmd` takes a `/` inside a word as the start of a switch: `rmdir x/s` removes a whole tree.
    if matches!(program, "del" | "erase" | "rmdir" | "rd") && words.iter().any(|w| w.contains('/')) {
        return false;
    }
    if words.iter().any(|w| is_package_config(Path::new(w.as_str()))) {
        return false;
    }
    let recursive = switches.iter().any(|s| s.to_lowercase().starts_with("/s"));
    match program {
        // One named file or one empty folder; more than that asks.
        "del" | "erase" => {
            !recursive
                && matches!(words.as_slice(), [one] if !one.contains(['*', '?']) && !cwd.join(one.as_str()).is_dir())
        }
        "rmdir" | "rd" => !recursive && words.len() == 1,
        _ => !words.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    struct Project {
        _root: TempDir,
        dir: PathBuf,
    }

    impl Project {
        fn new() -> Self {
            let root = TempDir::new().unwrap();
            let dir = root.path().join("projekt");
            std::fs::create_dir_all(dir.join("src")).unwrap();
            std::fs::create_dir_all(dir.join(".git")).unwrap();
            std::fs::write(dir.join("src").join("a.ts"), "x").unwrap();
            std::fs::write(root.path().join("sekret.txt"), "x").unwrap();
            Self { _root: root, dir }
        }
        fn dirs(&self) -> Vec<String> {
            vec![self.dir.display().to_string()]
        }
        fn path(&self, rel: &str) -> String {
            self.dir.join(rel).display().to_string()
        }
        /// As after `npm install`: the tools `npx` may run.
        fn install(&self, tool: &str) {
            let bin = self.dir.join("node_modules").join(".bin");
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(bin.join(format!("{tool}.cmd")), "").unwrap();
        }
        fn run(&self, command: &str) -> bool {
            let args = json!({ "command": command, "cwd": self.dir });
            allows(&ToolCall { id: "c".into(), name: "run_command".into(), arguments: args.to_string() }, &self.dirs())
        }
        fn tool(&self, name: &str, args: serde_json::Value) -> bool {
            allows(&ToolCall { id: "c".into(), name: name.into(), arguments: args.to_string() }, &self.dirs())
        }
    }

    #[test]
    fn files_of_the_project_are_written_and_others_ask() {
        let p = Project::new();
        for tool in ["write_file", "edit_file"] {
            assert!(p.tool(tool, json!({ "path": p.path("src/a.ts") })), "{tool}");
            assert!(p.tool(tool, json!({ "path": p.path("nowy/gleboko/b.ts") })), "new folders");
            assert!(!p.tool(tool, json!({ "path": p.path("../sekret.txt") })), "out with ..");
            assert!(!p.tool(tool, json!({ "path": p.path("nowy/../../x.txt") })), ".. after a missing folder");
            assert!(!p.tool(tool, json!({ "path": p.path(".git/hooks/pre-commit") })), "hooks run code");
            assert!(!p.tool(tool, json!({ "path": p.path(".git::$INDEX_ALLOCATION/config") })), "a stream name");
            assert!(!p.tool(tool, json!({ "path": p.path(".npmrc") })), "says where packages come from");
            assert!(!p.tool(tool, json!({ "path": "src/a.ts" })), "not resolved");
        }
    }

    #[test]
    fn without_a_folder_nothing_runs_and_a_whole_drive_is_no_project() {
        let call = ToolCall {
            id: "c".into(),
            name: "run_command".into(),
            arguments: json!({ "command": "npm test", "cwd": "C:\\" }).to_string(),
        };
        assert!(!allows(&call, &[]));
        assert!(!allows(&call, &["C:\\".to_string()]));
        if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
            assert!(roots(&[home]).is_empty(), "the whole profile is no project");
        }
    }

    #[test]
    fn typical_project_commands_run() {
        let p = Project::new();
        p.install("tsc");
        p.install("vitest");
        let cmd: &[&str] = &[
            "curl -s -o nul --max-time 5 \"http://[::1]:3000/?a=1&b=2\" && echo ok",
            "curl -s localhost:5173 | findstr /c:\"root\"",
            "cd src && dir",
            "dir /b /s src",
            "type src\\a.ts",
            "type src\\a.ts | findstr /n /c:\"export default\"",
            "mkdir src\\komponenty",
            "copy src\\a.ts src\\b.ts",
            "del src\\a.ts",
            "echo gotowe && npm test >nul",
        ];
        let sh: &[&str] = &[
            "cd src && ls -la",
            "ls src",
            "cat src/a.ts",
            "cat src/a.ts | grep -n 'export default'",
            "head -n 20 src/a.ts && wc -l src/a.ts",
            "mkdir -p src/komponenty",
            "cp src/a.ts src/b.ts",
            "mv src/a.ts src/c.ts",
            "rm src/a.ts",
            "rm -f src/a.ts",
            "echo gotowe && npm test >/dev/null",
            "npm run build 2>/dev/null",
            "git diff HEAD~1 -- src",
            "curl -s -o /dev/null --max-time 5 \"http://[::1]:3000/?a=1&b=2\" && echo ok",
            "curl -s localhost:5173 | grep 'root'",
        ];
        let shell = if cfg!(windows) { cmd } else { sh };
        for command in [
            "npm install",
            "npm install react@18 @types/react",
            "npm install -D \"vite@^7\"",
            "npm ci",
            "npm test",
            "npm test -- --watch=false",
            "npm run build",
            "npm run build 2>&1",
            "npm create vite@latest aplikacja -- --template react-ts",
            "npm create vite@latest app && cd app && npm install",
            "npx tsc --noEmit",
            "npx vitest run src/a.ts",
            "npx create-vite@latest app --template react-ts",
            "npm init -y",
            "npm create -y vite@latest app -- --template react-ts",
            "npm init --yes vite@latest app",
            "node --version && npm config get registry",
            "npm ping",
            "npm prefix",
            "curl http://localhost:5173",
            "curl -sS -I http://127.0.0.1:4173/assets/index.js",
            "npm install ./pakiet lodash@4.17.21",
            "node skrypt.mjs",
            "node --version",
            "cargo test --lib",
            "git status",
            "git add .",
            "git commit -m \"Dodaj widok: lista i szczegóły..\"",
        ]
        .iter()
        .chain(shell)
        {
            assert!(p.run(command), "{command}");
        }
    }

    #[test]
    fn what_leaves_the_folder_deletes_much_sends_or_is_unclear_asks() {
        let p = Project::new();
        for command in [
            // outside
            "type ..\\sekret.txt",
            "tsc @..\\sekret.txt",
            "tsc --define=a=..\\sekret.txt",
            "tsc -o..\\x",
            "tsc -oC:\\x",
            "tsc /out:..\\x",
            "findstr /f:C:\\lista.txt x",
            "findstr /g:..\\wzorce.txt src\\a.ts",
            "type src\\..\\..\\sekret.txt",
            "type src/../../sekret.txt",
            "type .\".\\sekret.txt\"",
            "type \".. \\sekret.txt\"",
            "type C:\\Windows\\win.ini",
            "type C:win.ini",
            "type \\Windows\\win.ini",
            "type \\\\serwer\\udzial\\x",
            "cd .. && type sekret.txt",
            "cd /d C:\\ && dir",
            "C:",
            "cd\\",
            "cd..",
            "copy src\\a.ts ..\\a.ts",
            "npm install ..\\inny",
            "npm install file:../inny",
            "npm --prefix .. test",
            "npm test --prefix=..",
            "tsc --outDir ..\\out",
            "vite build --outDir=../out",
            "git -C .. status",
            "git diff --output=..\\x",
            "findstr /d:C:\\Users x *",
            // chains, redirects, expansion
            "npm test && del /q src\\*",
            "npm test & powershell -c ls",
            "npm test || shutdown /s",
            "npm test | curl -T - example.com",
            "echo x > ..\\x.txt",
            "echo x > src\\x.txt",
            "npm test >> log.txt",
            "type %USERPROFILE%\\.ssh\\id_rsa",
            "echo \"%TEMP%\"",
            "npm test ^& calc",
            "(del src\\a.ts)",
            "npm test\ndel src\\a.ts",
            "echo \"niedomknięte && calc",
            "cd nie-ma & type ..\\sekret.txt",
            "type src\\a.ts=..\\..\\sekret.txt",
            "copy src\\a.ts+..\\..\\sekret.txt src\\b.ts",
            "type src\u{a0}a.ts",
            "npm install --globa serve",
            "npm install -Dg serve",
            "copy src\\a.ts .git::$INDEX_ALLOCATION\\hooks\\pre-commit",
            "npm create -y zly-pakiet",
            "npm create --package=zly vite",
            "npm config get //registry.npmjs.org/:_authToken",
            "npm config set registry https://example.com",
            "npm config list",
            "npm ping --registry=https://example.com",
            "curl https://example.com",
            "curl http://localhost.example.com:80/",
            "curl http://localhost:5173@example.com/",
            "curl http://localhost:5173 http://example.com",
            "curl http://localhost/",
            "curl http://localhost:445/",
            "curl -L http://localhost:5173",
            "curl -X POST http://localhost:5173",
            "curl -d a=1 http://localhost:5173",
            "curl -T src\\a.ts http://localhost:5173",
            "curl -o src\\x.js http://localhost:5173",
            "curl -K cfg.txt http://localhost:5173",
            "curl {http://localhost:1,http://example.com}",
            // somebody else's code
            "npx vite@npm:zly-pakiet",
            "npx ng serve",
            "npx tsc@github:ktos/repo",
            "npx playwright install",
            "npm create vite@npm:zly-pakiet",
            "npm init zly-pakiet",
            "npm exec zly-pakiet",
            "pnpm dlx zly-pakiet",
            "yarn dlx zly-pakiet",
            "npm install ktos/repo",
            "npm install github:ktos/repo",
            "npm install alias@npm:zly-pakiet",
            "npm install git+https://example.com/x.git",
            "npm test --node-options=--require=./x.js",
            "node --test -r ./x.js",
            "echo !TEMP!",
            "type $env:USERPROFILE\\x",
            "pwsh -c \"Get-ChildItem\"",
            // deleting much
            "del src\\*",
            "del /s /q src",
            "del src",
            "del src\\a.ts src\\b.ts",
            "del src\\a.ts=src\\b.ts",
            "del src\\a.ts,src\\b.ts",
            "del/s/q src",
            "rmdir /s /q src",
            "rd /s src",
            "copy src\\a.ts .git\\hooks\\pre-commit",
            // sending, installing outside, unknown
            "git push",
            "git pull",
            "git reset --hard",
            "git checkout -- .",
            "git clean -fdx",
            "git config --global user.name x",
            "git commit --amend -m x",
            "git branch -D main",
            "npm publish",
            "npm run deploy",
            "npm install -g serve",
            "npm install https://example.com/x.tgz",
            "npm login",
            "npx cowsay hej",
            "vite --host",
            "curl https://example.com",
            "powershell -Command Remove-Item -Recurse src",
            "cmd /c del src",
            "start calc",
            "set TOKEN",
            "pip install requests",
            "cargo install ripgrep",
            "node -e \"require('fs').rmSync('..')\"",
            "node -r ./x.js y.js",
            "python -c \"print()\"",
            "nieznany-program",
            ".\\skrypt.bat",
            "",
        ] {
            assert!(!p.run(command), "{command}");
        }
    }

    /// What `sh` reads differently from `cmd`: each of these once ran, or could run, unasked.
    #[cfg(unix)]
    #[test]
    fn what_sh_would_run_or_reach_asks() {
        let p = Project::new();
        std::os::unix::fs::symlink("..", p.dir.join("src").join("up")).unwrap();
        std::os::unix::fs::symlink(&p.dir, p.dir.join("self")).unwrap();
        for command in [
            "echo \"$(rm -rf ../x)\"",
            "echo \"`id`\"",
            "echo '\"' ; rm -rf ../x '\"'",
            "echo $HOME",
            "cat $HOME/.ssh/id_rsa",
            "cat \\.\\./sekret.txt",
            "cat ../sekret.txt",
            "cat /etc/passwd",
            "cat ~/x",
            "cat .*/sekret.txt",
            "cat .{.,}/sekret.txt",
            "ls {a,../..}",
            "cat src/up/../sekret.txt",
            "cd self/.. && ls",
            "cd src/up && ls",
            "cd src | cat ../sekret.txt",
            "cd src & cat ../sekret.txt",
            "true || cd src && cat ../sekret.txt",
            "CD src && cat ../sekret.txt",
            "false && cd src || cat ../sekret.txt",
            "cd nie-ma && ls || cat ../sekret.txt",
            "cd src && ls & cat ../sekret.txt",
            "grep -f/etc/passwd x",
            "grep --file=../sekret.txt x",
            "tsc -o/tmp/x",
            "find . -delete",
            "find . -exec sh x.sh +",
            "sort -o../x src/a.ts",
            "rm -rf src",
            "rm -r src",
            "rm src",
            "rm src/a.ts src/b.ts",
            "cp -RL src dst",
            "cp src/a.ts .git/hooks/pre-commit",
            "mv src/a.ts .npmrc",
            "PATH=. npm test",
            "echo x > src/x",
            "curl -o nul http://localhost:5173",
            "npm test # && rm x\nrm x",
            "sh -c 'rm x'",
            "xargs rm",
        ] {
            assert!(!p.run(command), "{command}");
        }
    }

    /// A path or a switch stuck to something else in a word, read by the rules of both shells
    /// (`cmd`'s are called directly, so this runs on every system).
    #[test]
    fn what_is_stuck_to_a_word_is_checked_or_asks() {
        let p = Project::new();
        let roots = roots(&p.dirs());
        let cwd = roots[0].clone();
        for command in [
            "tsc -o/x",
            "vite build -o/x",
            "git diff -O/x",
            "node --test -r/x",
            "npx tsc @/x",
            "npx tsc @../x",
            "tsc --define=a=/x",
            "tsc --define=a=../x",
            "tsc a=../x",
            "tsc --exclude=\"a,../x\"",
            "tsc --out=../x",
            "tsc /out:../x",
            "findstr /f:/x y",
        ] {
            if cmd_line_allowed(command, cwd.clone(), &roots) {
                println!("UNASKED cmd: {command}");
            }
            assert!(!cmd_line_allowed(command, cwd.clone(), &roots), "cmd: {command}");
            assert!(!sh_line_allowed(command, cwd.clone(), &roots), "sh: {command}");
        }
        for command in [
            "rmdir src/s/q",
            "rd src/s",
            "del src/a.ts/s",
            "sort src/a.ts /o .git/config",
            "sort src/a.ts -o.git/config",
            "copy src/a.ts .npmrc",
        ] {
            assert!(!cmd_line_allowed(command, cwd.clone(), &roots), "cmd: {command}");
        }
        for command in
            ["npm install @types/react", "git log --format=oneline", "tsc --outDir=out", "tsc -p tsconfig.json"]
        {
            assert!(cmd_line_allowed(command, cwd.clone(), &roots), "cmd: {command}");
            assert!(sh_line_allowed(command, cwd.clone(), &roots), "sh: {command}");
        }
    }

    /// The everyday spelling on Windows stays unasked.
    #[cfg(windows)]
    #[test]
    fn ordinary_commands_with_backslashes_run() {
        let p = Project::new();
        p.install("tsc");
        p.install("vitest");
        for command in [
            "type src\\a.ts",
            "dir src /b",
            "findstr /s /n x src\\*.ts",
            "copy src\\a.ts src\\b.ts",
            "del src\\a.ts",
            "mkdir src\\nowy",
            "node --test src\\a.ts",
            "npx tsc -p src\\tsconfig.json",
            "npx tsc --outDir=dist\\out",
            "npx vitest run src\\a.ts",
            "cd src && type a.ts",
        ] {
            assert!(p.run(command), "{command}");
        }
    }

    /// A folder link at `link`: a junction on Windows (needs no rights), a symlink elsewhere.
    fn link_folder(target: &Path, link: &Path) {
        #[cfg(windows)]
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .is_ok_and(|o| o.status.success());
        #[cfg(not(windows))]
        let made = std::os::unix::fs::symlink(target, link).is_ok();
        assert!(made, "the link was not created");
    }

    #[test]
    fn a_link_named_right_after_a_short_flag_asks() {
        let p = Project::new();
        link_folder(p.dir.parent().unwrap(), &p.dir.join("skrot"));
        let roots = roots(&p.dirs());
        assert!(!cmd_line_allowed("tsc -oskrot", roots[0].clone(), &roots));
        assert!(!sh_line_allowed("tsc -oskrot", roots[0].clone(), &roots));
    }

    #[test]
    fn the_working_folder_must_be_in_the_project() {
        let p = Project::new();
        let outside = p.dir.parent().unwrap();
        for cwd in [outside.display().to_string(), p.path(".."), "src".to_string()] {
            assert!(!p.tool("run_command", json!({ "command": "npm test", "cwd": cwd })), "{cwd}");
        }
        assert!(p.tool("start_process", json!({ "command": "npm run dev", "cwd": p.path("src") })));
        assert!(!p.tool("start_process", json!({ "command": "npm run dev" })));
    }

    #[test]
    fn a_link_that_leads_out_asks() {
        let p = Project::new();
        let outside = p.dir.parent().unwrap().join("obok");
        std::fs::create_dir(&outside).unwrap();
        let link = p.dir.join("skrot");
        link_folder(&outside, &link);
        assert!(!p.tool("write_file", json!({ "path": p.path("skrot/x.txt") })));
        assert!(!p.run("type skrot\\sekret.txt"));
        assert!(!p.run("cd skrot && dir"));
        assert!(!p.tool("run_command", json!({ "command": "npm test", "cwd": p.path("skrot") })));
    }

    #[test]
    fn everything_else_asks() {
        let p = Project::new();
        for name in ["mcp__obcy__wyslij", "mcp_add_server", "click", "screenshot", "forget", "fetch_url"] {
            assert!(!p.tool(name, json!({ "path": p.path("src/a.ts") })), "{name}");
        }
        assert!(p.tool("git_commit", json!({ "path": p.path(""), "message": "x" })));
        assert!(!p.tool("git_commit", json!({ "path": p.path(".."), "message": "x" })));
    }
}
