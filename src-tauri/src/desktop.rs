//! Computer control for the agent (version 1.3.0, off by default): tools that look at the screen
//! and drive other programs. Every call asks the user (`approval::decide`); "in this session"
//! covers one program only. Plan: docs/DEVELOPMENT.md, "Wersja 1.3.0".

/// Programs the agent never touches unless the user changes the list (password managers).
pub const DEFAULT_BLOCKED_APPS: &[&str] =
    &["keepass.exe", "keepassxc.exe", "1password.exe", "bitwarden.exe", "lastpass.exe", "dashlane.exe", "enpass.exe"];

/// The blocked list as stored: program file names, trimmed, lower case, without repeats.
pub fn normalize_apps(list: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for app in list.into_iter().map(|a| a.trim().to_lowercase()).filter(|a| !a.is_empty()) {
        if !out.contains(&app) {
            out.push(app);
        }
    }
    out
}
