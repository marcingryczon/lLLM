use crate::sync::LockExt;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use ts_rs::TS;

/// An MCP server registered in the configuration (`mcpServers` in JSON).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(default)]
#[ts(export)]
#[derive(Default)]
pub struct McpServer {
    pub id: String,
    pub name: String,
    /// `"stdio"` (local process) or `"sse"` (remote endpoint).
    pub transport: String,
    /// stdio only: executable to launch.
    pub command: String,
    /// stdio only: arguments passed to the command.
    pub args: Vec<String>,
    /// sse only: endpoint URL.
    pub url: String,
    /// stdio only: extra environment variables (API keys, settings) for the process.
    pub env: std::collections::BTreeMap<String, String>,
    /// stdio only: working directory (empty = the app's).
    pub cwd: String,
    /// Set by the user only (Ustawienia → MCP): this server's tools run without asking.
    pub trusted: bool,
    /// Switched off by the user (Ustawienia → MCP): the configuration stays, but the server is not
    /// started in any chat and its tools are not offered. Only the user switches it back on.
    pub disabled: bool,
}

/// Where new versions come from unless the user sets their own server: the newest GitHub release.
pub const DEFAULT_UPDATE_URL: &str = "https://github.com/marcingryczon/lLLM/releases/latest/download";

/// The update address as typed; an empty one means [`DEFAULT_UPDATE_URL`].
pub fn update_url_or_default(url: &str) -> String {
    let url = url.trim();
    if url.is_empty() { DEFAULT_UPDATE_URL } else { url }.to_string()
}

/// Payload for add/update coming from the UI (`id` is assigned on add).
#[derive(Debug, Clone, Serialize, Deserialize, Default, TS)]
#[serde(default)]
#[ts(export)]
pub struct McpServerInput {
    pub name: String,
    pub transport: String,
    pub command: String,
    pub args: Vec<String>,
    pub url: String,
    pub env: std::collections::BTreeMap<String, String>,
    pub cwd: String,
    pub trusted: bool,
    pub disabled: bool,
}

impl McpServer {
    /// Builds a server from user input, normalizing free-text fields.
    pub fn from_input(id: String, input: &McpServerInput) -> Self {
        Self {
            id,
            name: input.name.trim().to_string(),
            transport: input.transport.trim().to_ascii_lowercase(),
            command: input.command.trim().to_string(),
            args: input.args.iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect(),
            url: input.url.trim().to_string(),
            env: input
                .env
                .iter()
                .map(|(k, v)| (k.trim().to_string(), v.to_string()))
                .filter(|(k, _)| !k.is_empty())
                .collect(),
            cwd: input.cwd.trim().to_string(),
            trusted: input.trusted,
            disabled: input.disabled,
        }
    }
}

#[cfg(test)]
mod mcp_server_tests {
    use super::*;

    #[test]
    fn env_and_cwd_are_normalized_and_old_configs_load() {
        let input: McpServerInput = serde_json::from_value(serde_json::json!({
            "name": " gh ", "transport": "stdio", "command": "npx", "args": ["-y", "x"],
            "env": {" GITHUB_TOKEN ": "abc", "": "pominięte"}, "cwd": " D:/Dane "
        }))
        .unwrap();
        let s = McpServer::from_input("id".into(), &input);
        assert_eq!(s.env.get("GITHUB_TOKEN").map(String::as_str), Some("abc"));
        assert_eq!(s.env.len(), 1);
        assert_eq!(s.cwd, "D:/Dane");
        let old: McpServer =
            serde_json::from_value(serde_json::json!({"id": "1", "name": "a", "transport": "stdio", "command": "x"}))
                .unwrap();
        assert!(old.env.is_empty() && old.cwd.is_empty());
        assert!(!old.disabled, "a server saved before the switch is on");
        let off: McpServerInput =
            serde_json::from_value(serde_json::json!({"name": "a", "transport": "stdio", "disabled": true})).unwrap();
        assert!(McpServer::from_input("id".into(), &off).disabled);
    }
}

/// A saved connection (Ustawienia → Połączenie → "Profil połączenia"): picking it fills the form.
/// The key lives in the credential store, like the main API key.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct ConnectionProfile {
    /// Stable id (chats refer to it; a rename keeps it); given on load and by `SettingsPatch::apply`
    /// when empty (a profile made in the UI has none until it is saved).
    #[ts(as = "Option<String>", optional)]
    pub id: String,
    pub name: String,
    pub api_base: String,
    pub api_key: String,
    pub model: String,
    /// "Maks. długość odpowiedzi" of this server (`None` = a profile saved before 0.7.0: keep the current one).
    #[ts(type = "number | null")]
    pub max_tokens: Option<u32>,
    /// "Kontekst modelu" of this server (`None` = keep the current one; `Some(0)` = read from the server).
    #[ts(type = "number | null")]
    pub context_length: Option<u32>,
}

/// A saved prompt, inserted by typing "/name" at the start of a message (Ustawienia → Prompty).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct PromptTemplate {
    /// Without the leading "/".
    pub name: String,
    pub text: String,
}

/// A saved persona (Ustawienia → Asystenci): its prompt replaces the system prompt from the
/// settings in the sessions that use it; picking it switches the session's model and agent mode.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct Assistant {
    /// Stable id (sessions refer to it); given by `SettingsPatch::apply` when empty.
    pub id: String,
    pub name: String,
    pub prompt: String,
    /// Model to switch to; `""` = keep the session's model.
    pub model: String,
    /// Agent mode to switch to; `None` = keep the session's mode.
    #[ts(optional)]
    pub agent: Option<bool>,
    /// Temperature of its answers; `None` = the one from the settings.
    #[ts(optional)]
    pub temperature: Option<f32>,
    /// "Myślenie" level of its answers; `""` = the one picked in the mode menu.
    pub effort: String,
    /// "Mniej narzędzi" to switch to; `None` = keep the session's.
    #[ts(optional)]
    pub lean_tools: Option<bool>,
}

/// `AppSettings::backup_mode` values.
pub const BACKUP_INTERVAL: &str = "interval";
pub const BACKUP_ONCE: &str = "once";

/// Prompts a new installation starts with (editable and removable).
pub fn default_prompts() -> Vec<PromptTemplate> {
    [
        ("prompts.review-name", "prompts.review"),
        ("prompts.tests-name", "prompts.tests"),
        ("prompts.explain-name", "prompts.explain"),
        ("prompts.summarize-name", "prompts.summarize"),
    ]
    .into_iter()
    .map(|(name, text)| PromptTemplate { name: tr!(name), text: tr!(text) })
    .collect()
}

/// Levels offered by "Myślenie" for a model without its own list.
pub const DEFAULT_EFFORTS: [&str; 4] = ["none", "low", "medium", "high"];

/// The "Myślenie" levels of models whose name matches `model` (`*` = any text, case ignored).
/// A level is sent as `reasoning_effort` as written; `none` turns thinking off instead.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct ModelEfforts {
    pub model: String,
    pub levels: Vec<String>,
}

/// Levels for `model`: the first matching `model_efforts` entry, else the levels of its known
/// family (`model_family`), else [`DEFAULT_EFFORTS`] — `capability::thinking`, which the UI gets
/// through `model_capabilities`.
pub fn effort_levels_for(settings: &AppSettings, model: &str) -> Vec<String> {
    crate::capability::thinking_for(settings, &settings.model_efforts, model).levels
}

/// How many model names the "Ostatnio używane" list keeps.
pub const RECENT_MODELS: usize = 8;
/// Default system-wide shortcut of the quick-ask window ("Q" = quick). Not Ctrl+Alt+Space (Claude
/// Desktop's) and no letter that AltGr (= Ctrl+Alt) turns into a Polish character.
pub const DEFAULT_QUICK_ASK: &str = "Ctrl+Alt+Q";

/// Serialized in camelCase (the UI shape, also written to `config.json`).
/// `alias`es keep older snake_case config files loading.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct AppSettings {
    /// Base URL of the OpenAI-compatible endpoint, e.g. `http://localhost:5000/v1`.
    #[serde(alias = "api_base")]
    pub api_base: String,
    #[serde(alias = "api_key")]
    pub api_key: String,
    /// TabbyAPI admin key (loading/unloading models); kept in the credential store.
    pub admin_key: String,
    /// Model identifiers known to the endpoint (filled from `/v1/models` or typed manually).
    pub models: Vec<String>,
    /// Last-selected model (empty until the user picks one in settings).
    #[serde(default)]
    pub model: String,
    pub temperature: f32,
    #[serde(alias = "top_p")]
    pub top_p: f32,
    pub stream: bool,
    #[serde(alias = "agent_enabled")]
    pub agent_enabled: bool,
    /// The model may search the web and read pages (`web_search`, `fetch_url`). Off by default.
    pub web_search: bool,
    /// Own SearXNG instance for `web_search`; empty = DuckDuckGo.
    pub searxng_url: String,
    /// Speech-to-text server for dictation (`speech.rs`); empty = no microphone in the composer.
    pub speech_url: String,
    /// Its model; empty = the server's own.
    pub speech_model: String,
    /// Language spoken, e.g. `pl`; empty = the server recognizes it.
    pub speech_language: String,
    /// System voice for reading aloud; empty = one for the language of the text.
    pub speech_voice: String,
    /// The agent may look at the screen and drive other programs (`desktop.rs`). Off by default;
    /// every action still asks.
    pub computer_use: bool,
    /// Programs (file names, lower case) the agent never controls; lLLM itself always is.
    pub computer_blocked_apps: Vec<String>,
    /// Look for a new version on start (needs `update_url`).
    pub update_check: bool,
    /// Update server: `latest.json` or the folder holding it (http/https); empty = the default one.
    pub update_url: String,
    /// Memory between conversations: the `remember` tool and notes in every system prompt.
    pub memory_enabled: bool,
    /// For a model on this computer or the home network: describe MCP tools once it asks for them
    /// (`mcp_demand`).
    pub mcp_on_demand: bool,
    /// Summarize the older part of a conversation near the context limit (instead of dropping it).
    pub auto_compact: bool,
    /// Min-P sampling; `0` = off (not sent).
    pub min_p: f32,
    /// `1.0` = off (not sent).
    pub repetition_penalty: f32,
    /// Fixed seed for repeatable replies; `None` = random.
    pub seed: Option<i64>,
    /// How hard a reasoning model thinks: "" = server default (nothing sent), "none" (thinking
    /// off), "low", "medium", "high". Switched from the composer between messages.
    pub reasoning_effort: String,
    /// Own "Myślenie" lists per model name pattern (Ustawienia → Generowanie).
    pub model_efforts: Vec<ModelEfforts>,
    /// After the connection is lost, check again every this many ms (`0` = do not retry)…
    pub reconnect_interval_ms: u32,
    /// …for at most this many seconds (`0` = until it is back).
    pub reconnect_max_s: u32,
    /// Upper bound for a reply's length; `0` = no limit (server default). Default 0: reasoning
    /// models can spend thousands of tokens thinking before the answer starts.
    pub max_tokens: u32,
    /// Saved permissions for agent tools (Ustawienia → Uprawnienia).
    pub tool_rules: Vec<crate::approval::ToolRule>,
    /// After the first exchange the model names the session.
    pub auto_title: bool,
    /// A Windows notification when a reply ends or the agent waits for approval while the window is in the background.
    pub notifications: bool,
    /// Icon in the notification area (tray) with Pokaż / Nowa rozmowa / Szybkie pytanie / Zakończ.
    pub tray: bool,
    /// Closing the main window hides it to the tray instead of quitting (only with `tray`).
    pub close_to_tray: bool,
    /// System-wide shortcut opening the quick-ask window (`""` = none), e.g. `Ctrl+Alt+Q`.
    pub quick_ask_shortcut: String,
    /// Backups of the conversations (Ustawienia → Dane); off by default.
    pub db_backup: bool,
    /// `"interval"` = also on its own every `backup_every_hours` (first one at start);
    /// `"once"` = only from "Utwórz kopię teraz".
    pub backup_mode: String,
    /// Hours between automatic copies (at least 1).
    pub backup_every_hours: u32,
    /// Folder for the ZIP copies; `""` = `backups/` next to the config.
    pub backup_dir: String,
    /// How many copies stay (at least 1).
    pub db_backup_keep: u32,
    /// Model calls allowed in one agent run (1–200); `0` = no limit (the default).
    pub max_agent_steps: u32,
    /// Model context window in tokens; `0` = read it from `/models` (when the server reports it).
    pub context_length: u32,
    /// Prepended to every conversation as a `system` message; never stored in history.
    pub system_prompt: String,
    /// Directories the agent may read without asking (absolute paths).
    pub allowed_dirs: Vec<String>,
    /// `"dark"`, `"light"` or `"system"`.
    pub theme: String,
    /// Interface language: `"system"` (follow Windows; English when the app lacks it) or a code
    /// of `frontend/src/i18n/<code>.json` (`"pl"`, `"en"`, …).
    pub language: String,
    /// Saved connections (URL, key, model) to switch between servers.
    pub profiles: Vec<ConnectionProfile>,
    /// Saved prompts for "/" in the composer.
    pub prompts: Vec<PromptTemplate>,
    /// Personas picked per session with the composer's "Asystent" chip.
    pub assistants: Vec<Assistant>,
    /// Models picked lately, newest first (at most `RECENT_MODELS`); entries can be removed by hand.
    pub recent_models: Vec<String>,
    /// Registered MCP servers. Serialized as `mcpServers` for the TS side.
    #[serde(default, alias = "mcp_servers")]
    pub mcp_servers: Vec<McpServer>,
    /// What the user confirmed after the model check (Ustawienia → Połączenie → „Sprawdź model”).
    #[serde(default, alias = "model_checks")]
    pub model_checks: Vec<ModelCheck>,
}

/// One confirmed verdict of the model check: does `part` work for `model` on `server`?
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModelCheck {
    /// `client::normalize_api_base` of the server's address.
    pub server: String,
    pub model: String,
    pub part: crate::probe::Part,
    pub works: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            api_base: "http://localhost:5000/v1".into(),
            api_key: String::new(),
            admin_key: String::new(),
            models: Vec::new(),
            model: String::new(),
            temperature: 0.7,
            top_p: 0.95,
            stream: true,
            agent_enabled: true,
            web_search: false,
            searxng_url: String::new(),
            speech_url: String::new(),
            speech_model: String::new(),
            speech_language: String::new(),
            speech_voice: String::new(),
            computer_use: false,
            computer_blocked_apps: crate::desktop::DEFAULT_BLOCKED_APPS.iter().map(|a| a.to_string()).collect(),
            update_check: true,
            update_url: DEFAULT_UPDATE_URL.into(),
            memory_enabled: true,
            mcp_on_demand: true,
            auto_compact: true,
            max_tokens: 0,
            min_p: 0.0,
            repetition_penalty: 1.0,
            seed: None,
            reasoning_effort: String::new(),
            model_efforts: Vec::new(),
            reconnect_interval_ms: 5000,
            reconnect_max_s: 300,
            context_length: 0,
            max_agent_steps: 0,
            auto_title: true,
            notifications: true,
            tray: true,
            close_to_tray: false,
            quick_ask_shortcut: DEFAULT_QUICK_ASK.into(),
            db_backup: false,
            backup_mode: BACKUP_INTERVAL.into(),
            backup_every_hours: 24,
            backup_dir: String::new(),
            db_backup_keep: 7,
            tool_rules: Vec::new(),
            system_prompt: String::new(),
            allowed_dirs: Vec::new(),
            theme: "system".into(),
            language: "system".into(),
            profiles: Vec::new(),
            recent_models: Vec::new(),
            model_checks: Vec::new(),
            prompts: default_prompts(),
            assistants: Vec::new(),
            mcp_servers: Vec::new(),
        }
    }
}

/// Directory the program runs from (the folder chosen in the installer).
pub fn install_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The data folder of builds started from the crate's `target` (`tauri dev`, `npm run app`), under
/// `%LOCALAPPDATA%`: `cargo clean` would take anything kept next to such an executable.
pub const DEV_DATA_FOLDER: &str = "lLLM-dev";
/// Chooses the data folder by hand (tests, a second development profile); wins over every rule.
pub const DATA_DIR_VAR: &str = "LLLM_DATA_DIR";

/// Why the data folder is where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataSource {
    /// `LLLM_DATA_DIR`.
    Env,
    /// A build in the crate's `target`: `%LOCALAPPDATA%\lLLM-dev`.
    Dev,
    /// Next to the executable (installer's folder, portable copy).
    Install,
    /// The install folder is read-only: `%LOCALAPPDATA%\lLLM`.
    Fallback,
    /// macOS: Application Support.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code, reason = "built on macOS only"))]
    MacOs,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataLocation {
    pub dir: PathBuf,
    pub source: DataSource,
}

/// The data folder, worked out once per run (`resolve_data_dir`): the lock, database, settings,
/// notes, logs and copies all use the same one, even if the environment changes meanwhile.
pub fn data_location() -> &'static DataLocation {
    static AT: std::sync::OnceLock<DataLocation> = std::sync::OnceLock::new();
    AT.get_or_init(|| {
        let chosen = std::env::var_os(DATA_DIR_VAR);
        // The executable sits inside `lLLM.app`: writing there would break the code signature
        // and be lost on every update, so macOS always uses Application Support.
        #[cfg(target_os = "macos")]
        if chosen.as_ref().is_none_or(|c| c.is_empty()) {
            if let Some(home) = std::env::var_os("HOME") {
                return DataLocation { dir: macos_data_dir(Path::new(&home)), source: DataSource::MacOs };
            }
        }
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        resolve_data_dir(chosen.as_deref(), &install_dir(), &local, is_dir_writable)
    })
}

/// Where `config.json` and `lLLM.db` live (see `data_location`).
pub fn data_dir() -> PathBuf {
    data_location().dir.clone()
}

/// `LLLM_DATA_DIR` when set; a build in a crate's `target` → `<local>\lLLM-dev`; otherwise next to
/// the executable, unless that folder is not writable for this user (e.g. under Program Files) —
/// then `<local>\lLLM`, so the app still starts.
pub fn resolve_data_dir(
    chosen: Option<&std::ffi::OsStr>,
    exe_dir: &Path,
    local: &Path,
    writable: impl Fn(&Path) -> bool,
) -> DataLocation {
    if let Some(dir) = chosen.filter(|c| !c.is_empty()) {
        return DataLocation { dir: PathBuf::from(dir), source: DataSource::Env };
    }
    if is_build_dir(exe_dir) {
        return DataLocation { dir: local.join(DEV_DATA_FOLDER), source: DataSource::Dev };
    }
    let fallback = local.join("lLLM");
    let dir = choose_data_dir(exe_dir, &fallback, writable).to_path_buf();
    let source = if dir == exe_dir { DataSource::Install } else { DataSource::Fallback };
    DataLocation { dir, source }
}

/// The executable's folder is inside a Cargo build folder: some ancestor is `target` and sits
/// next to a `Cargo.toml` (`<crate>/target/release`, `<crate>/target/<triple>/debug`).
pub fn is_build_dir(exe_dir: &Path) -> bool {
    exe_dir.ancestors().take(4).any(|dir| {
        dir.file_name().is_some_and(|n| n == "target")
            && dir.parent().is_some_and(|crate_dir| crate_dir.join("Cargo.toml").is_file())
    })
}

/// `~/Library/Application Support/lLLM` — the macOS home of config, database and memory.
#[cfg_attr(not(target_os = "macos"), allow(dead_code, reason = "used by data_dir on macOS only; tested everywhere"))]
pub fn macos_data_dir(home: &Path) -> PathBuf {
    home.join("Library").join("Application Support").join("lLLM")
}

pub fn choose_data_dir<'a>(install: &'a Path, fallback: &'a Path, writable: impl Fn(&Path) -> bool) -> &'a Path {
    if writable(install) {
        install
    } else {
        fallback
    }
}

/// Creates and removes a probe file — the only reliable check on Windows,
/// where folder attributes do not tell whether the user may write there.
pub fn is_dir_writable(dir: &Path) -> bool {
    // A name of its own per check: two threads checking at once must not trip over each other's
    // probe (the loser would see the folder as read-only and look for the data elsewhere).
    static PROBES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = PROBES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let probe = dir.join(format!(".lllm-write-test-{}-{n}", std::process::id()));
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

impl AppSettings {
    /// The assistant with this id, if it still exists.
    pub fn assistant(&self, id: &str) -> Option<&Assistant> {
        self.assistants.iter().find(|a| a.id == id)
    }

    /// The saved profile of the connection in use: same server and key, the one with the same
    /// model first. `None` when no profile matches.
    pub fn active_profile(&self) -> Option<&ConnectionProfile> {
        let base = crate::client::normalize_api_base(&self.api_base);
        let same = |p: &&ConnectionProfile| {
            crate::client::normalize_api_base(&p.api_base) == base && p.api_key == self.api_key
        };
        let model = self.model.trim();
        self.profiles.iter().filter(same).find(|p| p.model.trim() == model).or_else(|| self.profiles.iter().find(same))
    }

    /// These settings on the connection of profile `id` (server, key and its limits when it has
    /// them); unchanged without one or when the profile is gone (the chat follows the active one).
    pub fn on_profile(&self, id: Option<&str>) -> AppSettings {
        let mut s = self.clone();
        if let Some(p) = id.and_then(|id| self.profiles.iter().find(|p| p.id == id)) {
            s.api_base = p.api_base.clone();
            s.api_key = p.api_key.clone();
            s.context_length = p.context_length.unwrap_or(s.context_length);
            s.max_tokens = p.max_tokens.unwrap_or(s.max_tokens);
        }
        s
    }

    /// Gives every profile without an id one; `true` when any was given.
    pub fn name_profiles(&mut self) -> bool {
        let mut given = false;
        for p in self.profiles.iter_mut().filter(|p| p.id.trim().is_empty()) {
            p.id = uuid::Uuid::new_v4().to_string();
            given = true;
        }
        given
    }

    /// What the user confirmed about `part` of `model` on this connection's server.
    pub fn checked(&self, model: &str, part: crate::probe::Part) -> Option<bool> {
        let server = crate::client::normalize_api_base(&self.api_base);
        self.model_checks.iter().find(|c| c.server == server && c.model == model && c.part == part).map(|c| c.works)
    }

    /// Keeps (`Some`) or forgets (`None`) the verdict about `part` of `model` on this server.
    pub fn set_check(&mut self, model: &str, part: crate::probe::Part, works: Option<bool>) {
        let server = crate::client::normalize_api_base(&self.api_base);
        self.model_checks.retain(|c| !(c.server == server && c.model == model && c.part == part));
        if let Some(works) = works {
            self.model_checks.push(ModelCheck { server, model: model.to_string(), part, works });
        }
    }

    /// Forgets every verdict about `model` on this server.
    pub fn forget_checks(&mut self, model: &str) {
        let server = crate::client::normalize_api_base(&self.api_base);
        self.model_checks.retain(|c| !(c.server == server && c.model == model));
    }

    /// Puts `model` first in `recent_models` (no duplicates, capped).
    pub fn remember_model(&mut self, model: &str) {
        let model = model.trim();
        if model.is_empty() {
            return;
        }
        self.recent_models.retain(|m| m != model);
        self.recent_models.insert(0, model.to_string());
        self.recent_models.truncate(RECENT_MODELS);
    }

    /// Load settings from `path`; missing file => defaults are persisted.
    /// Corrupt file => defaults are used and the broken file is renamed to `.bak`.
    pub fn load(path: &Path) -> AppSettings {
        if !path.exists() {
            let settings = AppSettings::default();
            let _ = save_to(path, &settings);
            return settings;
        }
        match std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str::<AppSettings>(&s).ok()) {
            Some(mut settings) => {
                settings.update_url = update_url_or_default(&settings.update_url);
                // Profiles saved before ids get them once (chats refer to them from then on).
                if settings.name_profiles() {
                    let _ = save_to(path, &settings);
                }
                settings
            }
            None => {
                let _ = rename_into_backup(path);
                let settings = AppSettings::default();
                let _ = save_to(path, &settings);
                settings
            }
        }
    }

    pub fn save(path: &Path, settings: &AppSettings) -> Result<(), String> {
        save_to(path, settings)
    }
}

fn save_to(path: &Path, settings: &AppSettings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create dir {}: {e}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    Ok(())
}

fn rename_into_backup(path: &Path) -> std::io::Result<()> {
    if path.exists() {
        let bak = path.with_extension("json.bak");
        std::fs::rename(path, bak)?;
    }
    Ok(())
}

/// In-memory holder shared across the app (guarded Mutex, values are `Send + Sync`-friendly).
/// The API key is kept in the OS credential store; `config.json` holds it only when
/// that store is unavailable.
pub struct ConfigStore {
    path: PathBuf,
    inner: Mutex<AppSettings>,
    /// Secret fields and where each lives (API key, TabbyAPI admin key).
    secrets: Vec<(SecretField, Box<dyn crate::secret::SecretStore>)>,
    /// Keys of the saved connection profiles, as one JSON object `{name: key}`.
    profile_keys: Box<dyn crate::secret::SecretStore>,
}

/// The credential-store entries of one `config.json`: API key, TabbyAPI admin key, profile keys.
pub const SECRET_KINDS: [&str; 3] = ["api-key", "admin-key", "profile-keys"];

/// The credential entry of `kind` for the settings file at `config`: named after its path, so the
/// installed app and a portable copy keep separate keys.
pub fn secret_name(kind: &str, config: &Path) -> String {
    format!("{kind}:{}", config.display())
}

/// Copies the keys of one settings file to another's entries (`legacy` import: the copied
/// `config.json` holds no keys). An entry the target already has is kept; nothing is removed.
pub fn copy_secrets(from: &Path, to: &Path, open: impl Fn(&str) -> Box<dyn crate::secret::SecretStore>) {
    for kind in SECRET_KINDS {
        let (old, new) = (open(&secret_name(kind, from)), open(&secret_name(kind, to)));
        if let (Ok(Some(key)), Ok(None)) = (old.get(), new.get()) {
            let _ = new.set(&key);
        }
    }
}

/// A settings field kept in the credential store instead of `config.json`.
type SecretField = fn(&mut AppSettings) -> &mut String;

impl ConfigStore {
    pub fn new(path: PathBuf) -> Self {
        let store = |kind: &str| -> Box<dyn crate::secret::SecretStore> {
            #[cfg(not(test))]
            return Box::new(crate::secret::KeyringSecret::new(&secret_name(kind, &path)));
            // Tests never touch the real credential store.
            #[cfg(test)]
            {
                let _ = kind;
                Box::new(crate::secret::MemorySecret::default())
            }
        };
        let [api, admin, profiles] = SECRET_KINDS.map(store);
        Self::with_all_secrets(path, api, admin, profiles)
    }

    #[cfg(test)]
    pub fn with_secret(path: PathBuf, secret: Box<dyn crate::secret::SecretStore>) -> Self {
        Self::with_secrets(path, secret, Box::new(crate::secret::MemorySecret::default()))
    }

    #[cfg(test)]
    pub fn with_secrets(
        path: PathBuf,
        api: Box<dyn crate::secret::SecretStore>,
        admin: Box<dyn crate::secret::SecretStore>,
    ) -> Self {
        Self::with_all_secrets(path, api, admin, Box::new(crate::secret::MemorySecret::default()))
    }

    pub fn with_all_secrets(
        path: PathBuf,
        api: Box<dyn crate::secret::SecretStore>,
        admin: Box<dyn crate::secret::SecretStore>,
        profile_keys: Box<dyn crate::secret::SecretStore>,
    ) -> Self {
        let secrets: Vec<(SecretField, Box<dyn crate::secret::SecretStore>)> =
            vec![(|s| &mut s.api_key, api), (|s| &mut s.admin_key, admin)];
        let mut settings = AppSettings::load(&path);
        let mut on_disk = settings.clone();
        let mut moved = false;
        for (field, store) in &secrets {
            let value = field(&mut settings).clone();
            if !value.is_empty() {
                // A key still in the file (older version or no credential store before): move it.
                if store.set(&value).is_ok() {
                    field(&mut on_disk).clear();
                    moved = true;
                }
            } else if let Ok(Some(key)) = store.get() {
                *field(&mut settings) = key;
            }
        }
        if settings.profiles.iter().any(|p| !p.api_key.is_empty()) {
            if store_profile_keys(profile_keys.as_ref(), &settings.profiles) {
                on_disk.profiles.iter_mut().for_each(|p| p.api_key.clear());
                moved = true;
            }
        } else if let Ok(Some(json)) = profile_keys.get() {
            let keys: std::collections::HashMap<String, String> = serde_json::from_str(&json).unwrap_or_default();
            for p in &mut settings.profiles {
                if let Some(k) = keys.get(&p.name) {
                    p.api_key = k.clone();
                }
            }
        }
        if moved {
            let _ = AppSettings::save(&path, &on_disk);
        }
        Self { path, inner: Mutex::new(settings), secrets, profile_keys }
    }

    pub fn get(&self) -> AppSettings {
        self.inner.lock_ok().clone()
    }

    /// Applies `update` to a copy, persists it and only then puts it in use; returns the new
    /// value. When the file cannot be written, the settings in use and the credential entries
    /// stay as they were.
    pub fn update<F: FnOnce(&mut AppSettings)>(&self, update: F) -> Result<AppSettings, String> {
        let mut guard = self.inner.lock_ok();
        let mut next = guard.clone();
        update(&mut next);
        let mut on_disk = next.clone();
        for (field, store) in &self.secrets {
            if store.set(field(&mut next)).is_ok() {
                field(&mut on_disk).clear();
            }
        }
        if store_profile_keys(self.profile_keys.as_ref(), &next.profiles) {
            on_disk.profiles.iter_mut().for_each(|p| p.api_key.clear());
        }
        if let Err(e) = AppSettings::save(&self.path, &on_disk) {
            let mut before = guard.clone();
            for (field, store) in &self.secrets {
                let _ = store.set(field(&mut before));
            }
            store_profile_keys(self.profile_keys.as_ref(), &before.profiles);
            return Err(e);
        }
        *guard = next;
        Ok(guard.clone())
    }
}

/// Saves the profiles' keys in one credential entry (empty map = entry removed); `false` when the
/// credential store is unavailable (the keys then stay in the file).
fn store_profile_keys(store: &dyn crate::secret::SecretStore, profiles: &[ConnectionProfile]) -> bool {
    let keys: std::collections::BTreeMap<&str, &str> =
        profiles.iter().filter(|p| !p.api_key.is_empty()).map(|p| (p.name.as_str(), p.api_key.as_str())).collect();
    let value = if keys.is_empty() { String::new() } else { serde_json::to_string(&keys).unwrap_or_default() };
    store.set(&value).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A credential store the test can read after handing it over.
    struct Shared(std::sync::Arc<crate::secret::MemorySecret>);
    impl crate::secret::SecretStore for Shared {
        fn get(&self) -> Result<Option<String>, String> {
            self.0.get()
        }
        fn set(&self, value: &str) -> Result<(), String> {
            self.0.set(value)
        }
    }

    #[test]
    fn a_failed_save_changes_neither_the_settings_in_use_nor_the_stored_key() {
        // Probe `settings_failed_write`.
        use crate::secret::SecretStore;
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.json");
        let key = std::sync::Arc::new(crate::secret::MemorySecret::default());
        let store = ConfigStore::with_secret(path.clone(), Box::new(Shared(key.clone())));
        store.update(|s| s.api_key = "stary".into()).unwrap();
        let before = store.get();
        std::fs::create_dir(path.with_extension("json.tmp")).unwrap(); // the file cannot be written
        assert!(store
            .update(|s| {
                s.model = "NOWY".into();
                s.api_key = "nowy".into();
            })
            .is_err());
        assert_eq!(store.get().model, before.model);
        assert_eq!(store.get().api_key, "stary");
        assert_eq!(key.get().unwrap().as_deref(), Some("stary"), "the credential store is put back");
        assert_eq!(AppSettings::load(&path).model, before.model, "the file is as it was");
    }

    #[test]
    fn effort_levels_come_from_the_first_matching_model_pattern_or_the_defaults() {
        let mut s = AppSettings::default();
        assert_eq!(effort_levels_for(&s, "gpt-oss-20b"), DEFAULT_EFFORTS);
        s.model_efforts = vec![
            ModelEfforts { model: "GPT-OSS*".into(), levels: vec!["low".into(), "medium".into(), "high".into()] },
            ModelEfforts { model: "*".into(), levels: vec!["none".into()] },
        ];
        assert_eq!(
            effort_levels_for(&s, "gpt-oss-20b"),
            ["low", "medium", "high"],
            "case-insensitive, first match wins"
        );
        assert_eq!(effort_levels_for(&s, "Qwen3-8B"), ["none"]);
    }

    #[test]
    fn threads_checking_one_folder_at_once_all_see_it_writable() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().to_path_buf();
        let threads: Vec<_> = (0..16)
            .map(|_| {
                let path = path.clone();
                std::thread::spawn(move || (0..50).all(|_| is_dir_writable(&path)))
            })
            .collect();
        assert!(threads.into_iter().all(|t| t.join().unwrap()), "a probe of another thread must not count");
        assert_eq!(std::fs::read_dir(&path).unwrap().count(), 0, "no probe left behind");
    }

    #[test]
    fn profiles_get_ids_that_stay_and_a_chat_runs_on_its_own_profile() {
        let dir = TempDir::new().unwrap();
        let path = path_in(&dir);
        // A config.json from before profile ids.
        std::fs::write(
            &path,
            r#"{"apiBase":"http://pc:5000/v1","model":"qwen","contextLength":32768,"maxTokens":0,
               "profiles":[{"name":"PC","apiBase":"http://pc:5000/v1","model":"qwen","contextLength":32768},
                           {"name":"Laptop","apiBase":"http://laptop:1234/v1","model":"gemma","contextLength":8192,"maxTokens":1024}]}"#,
        )
        .unwrap();
        let loaded = AppSettings::load(&path);
        let ids: Vec<String> = loaded.profiles.iter().map(|p| p.id.clone()).collect();
        assert!(ids.iter().all(|id| !id.is_empty()) && ids[0] != ids[1], "{ids:?}");
        assert_eq!(AppSettings::load(&path).profiles[0].id, ids[0], "ids are saved, not made again");
        assert_eq!(loaded.active_profile().map(|p| p.name.as_str()), Some("PC"));

        let laptop = loaded.on_profile(Some(&ids[1]));
        assert_eq!(
            (laptop.api_base.as_str(), laptop.context_length, laptop.max_tokens),
            ("http://laptop:1234/v1", 8192, 1024)
        );
        assert_eq!(laptop.profiles, loaded.profiles, "only the connection changes");
        // No profile, or one deleted since: the active connection.
        assert_eq!(loaded.on_profile(None), loaded);
        assert_eq!(loaded.on_profile(Some("usuniety")), loaded);
        // A profile without limits (older) keeps the current ones.
        let mut older = loaded.clone();
        older.profiles[1].context_length = None;
        older.profiles[1].max_tokens = None;
        let on_older = older.on_profile(Some(&ids[1]));
        assert_eq!((on_older.context_length, on_older.max_tokens), (32768, 0));
        // Nothing matches the connection in use: no active profile.
        let mut elsewhere = loaded.clone();
        elsewhere.api_base = "http://inny:5000/v1".into();
        assert_eq!(elsewhere.active_profile(), None);
    }

    #[test]
    fn known_families_offer_their_own_levels_unless_the_user_set_a_list() {
        let mut s = AppSettings::default();
        assert_eq!(effort_levels_for(&s, "Qwen4-35B-A3B"), ["none", "low", "high", "xhigh"]);
        assert_eq!(effort_levels_for(&s, "Qwen3.6-27B"), ["none"]);
        assert_eq!(effort_levels_for(&s, "gemma-3-27b-it"), DEFAULT_EFFORTS, "others as before");
        s.model_efforts = vec![ModelEfforts { model: "qwen4*".into(), levels: vec!["high".into()] }];
        assert_eq!(effort_levels_for(&s, "Qwen4-35B-A3B"), ["high"]);
    }
    use std::fs;
    use tempfile::TempDir;

    fn path_in(dir: &TempDir) -> PathBuf {
        dir.path().join("config.json")
    }

    #[test]
    fn missing_file_yields_defaults_and_persists() {
        let tmp = TempDir::new().unwrap();
        let p = path_in(&tmp);
        let s = AppSettings::load(&p);

        assert_eq!(s, AppSettings::default());
        assert!(p.exists(), "default config must be created");
    }

    #[test]
    fn updates_come_from_github_unless_another_server_is_set() {
        let github = "https://github.com/marcingryczon/lLLM/releases/latest/download";
        assert_eq!(AppSettings::default().update_url, github);
        let tmp = TempDir::new().unwrap();
        let p = path_in(&tmp);
        // Versions before 1.4.3 saved an empty address.
        for (saved, loaded) in [("", github), ("  ", github), ("http://nas:8080", "http://nas:8080")] {
            fs::write(&p, serde_json::json!({ "updateUrl": saved }).to_string()).unwrap();
            assert_eq!(AppSettings::load(&p).update_url, loaded);
        }
    }

    #[test]
    fn roundtrip_preserves_values() {
        let tmp = TempDir::new().unwrap();
        let p = path_in(&tmp);
        let mut s = AppSettings::default();
        s.api_base = "http://10.0.0.5:5000/v1".into();
        s.api_key = "sekret".into();
        s.models = vec!["gemma3:e4b-it-q4_K_M".into()];
        s.temperature = 0.2;
        s.theme = "dark".into();

        AppSettings::save(&p, &s).unwrap();
        let loaded = AppSettings::load(&p);
        assert_eq!(loaded, s);
    }

    #[test]
    fn mcp_servers_roundtrip_and_default_when_absent() {
        let tmp = TempDir::new().unwrap();
        let p = path_in(&tmp);
        let mut s = AppSettings::default();
        s.mcp_servers = vec![McpServer {
            id: "abc-123".into(),
            name: "Pliki lokalne".into(),
            transport: "stdio".into(),
            command: "npx".into(),
            args: vec!["-y".into(), "@modelcontextprotocol/server-filesystem".into()],
            url: String::new(),
            ..Default::default()
        }];
        s.mcp_servers.push(McpServer {
            id: "abc-456".into(),
            name: "Fetch".into(),
            transport: "sse".into(),
            command: String::new(),
            args: Vec::new(),
            url: "http://localhost:8001/sse".into(),
            ..Default::default()
        });

        AppSettings::save(&p, &s).unwrap();
        let loaded = AppSettings::load(&p);
        assert_eq!(loaded, s, "mcp servers must survive the roundtrip");

        // JSON written to disk must use the TS field name `mcpServers`.
        let raw = fs::read_to_string(&p).unwrap();
        assert!(raw.contains("\"mcpServers\""), "TS expects camelCase mcpServers");

        // Older configs without the field still load (empty list).
        let p2 = tmp.path().join("old.json");
        fs::write(&p2, r#"{"theme":"dark"}"#).unwrap();
        let old = AppSettings::load(&p2);
        assert!(old.mcp_servers.is_empty());
        assert_eq!(old.theme, "dark");
    }

    #[test]
    fn corrupt_file_is_backed_up_and_replaced() {
        let tmp = TempDir::new().unwrap();
        let p = path_in(&tmp);
        fs::write(&p, "{ definitely not json").unwrap();

        let s = AppSettings::load(&p);
        assert_eq!(s, AppSettings::default());
        assert!(p.with_extension("json.bak").exists());
        assert!(p.exists());
    }

    #[test]
    fn partial_json_fills_missing_fields_with_defaults() {
        let tmp = TempDir::new().unwrap();
        let p = path_in(&tmp);
        fs::write(&p, r#"{"api_base":"http://x:1/v1","temperature":0.1}"#).unwrap();

        let s = AppSettings::load(&p);
        assert_eq!(s.api_base, "http://x:1/v1");
        assert!(!s.api_key.is_empty() || s.api_key == String::new());
        assert_eq!(s.theme, "system");
        assert_eq!(s.language, "system", "an older config follows the system language");
        assert!(s.stream);
    }

    #[test]
    fn settings_serialize_with_camel_case_keys_for_the_ui() {
        let v = serde_json::to_value(AppSettings::default()).unwrap();
        for key in ["apiBase", "apiKey", "topP", "agentEnabled", "mcpServers"] {
            assert!(v.get(key).is_some(), "missing key {key} in {v}");
        }
        assert!(v.get("api_base").is_none());
    }

    #[test]
    fn camel_case_config_file_loads() {
        let tmp = TempDir::new().unwrap();
        let p = path_in(&tmp);
        fs::write(&p, r#"{"apiBase":"http://y:2/v1","topP":0.5,"agentEnabled":false}"#).unwrap();

        let s = AppSettings::load(&p);
        assert_eq!(s.api_base, "http://y:2/v1");
        assert_eq!(s.top_p, 0.5);
        assert!(!s.agent_enabled);
    }

    #[test]
    fn the_api_key_moves_from_the_file_to_the_credential_store() {
        use crate::secret::{MemorySecret, SecretStore};
        use std::sync::Arc;
        let tmp = TempDir::new().unwrap();
        let p = path_in(&tmp);
        let mut old = AppSettings::default();
        old.api_key = "tajny-klucz".into();
        AppSettings::save(&p, &old).unwrap();

        let secret = Arc::new(MemorySecret::default());
        let store = ConfigStore::with_secret(p.clone(), Box::new(secret.clone()));
        assert_eq!(store.get().api_key, "tajny-klucz");
        assert_eq!(secret.get().unwrap().as_deref(), Some("tajny-klucz"));
        assert!(!fs::read_to_string(&p).unwrap().contains("tajny-klucz"), "no key on disk");

        store.update(|s| s.api_key = "nowy".into()).unwrap();
        assert_eq!(secret.get().unwrap().as_deref(), Some("nowy"));
        assert!(!fs::read_to_string(&p).unwrap().contains("nowy"));

        let again = ConfigStore::with_secret(p, Box::new(secret.clone()));
        assert_eq!(again.get().api_key, "nowy", "read back from the credential store");
    }

    #[test]
    fn the_admin_key_has_its_own_credential_entry() {
        use crate::secret::{MemorySecret, SecretStore};
        use std::sync::Arc;
        let tmp = TempDir::new().unwrap();
        let p = path_in(&tmp);
        let (api, admin) = (Arc::new(MemorySecret::default()), Arc::new(MemorySecret::default()));
        let store = ConfigStore::with_secrets(p.clone(), Box::new(api.clone()), Box::new(admin.clone()));
        store
            .update(|s| {
                s.api_key = "klucz-api".into();
                s.admin_key = "klucz-admina".into();
            })
            .unwrap();
        assert_eq!(api.get().unwrap().as_deref(), Some("klucz-api"));
        assert_eq!(admin.get().unwrap().as_deref(), Some("klucz-admina"));
        let disk = fs::read_to_string(&p).unwrap();
        assert!(!disk.contains("klucz-api") && !disk.contains("klucz-admina"), "{disk}");
        let again = ConfigStore::with_secrets(p, Box::new(api), Box::new(admin));
        assert_eq!(again.get().admin_key, "klucz-admina");
    }

    #[test]
    fn connection_profiles_keep_their_api_keys_in_the_credential_store() {
        use crate::secret::{MemorySecret, SecretStore};
        use std::sync::Arc;
        let tmp = TempDir::new().unwrap();
        let p = path_in(&tmp);
        let keys = Arc::new(MemorySecret::default());
        let open = |keys: &Arc<MemorySecret>| {
            ConfigStore::with_all_secrets(
                p.clone(),
                Box::new(MemorySecret::default()),
                Box::new(MemorySecret::default()),
                Box::new(keys.clone()),
            )
        };
        let store = open(&keys);
        store
            .update(|s| {
                s.profiles = vec![
                    ConnectionProfile {
                        name: "Tabby · PC".into(),
                        api_base: "http://pc:5000/v1".into(),
                        api_key: "klucz-tabby".into(),
                        model: "qwen".into(),
                        ..Default::default()
                    },
                    ConnectionProfile {
                        name: "LM Studio".into(),
                        api_base: "http://127.0.0.1:1234/v1".into(),
                        api_key: String::new(),
                        model: String::new(),
                        ..Default::default()
                    },
                ]
            })
            .unwrap();
        let disk = fs::read_to_string(&p).unwrap();
        assert!(disk.contains("Tabby · PC") && !disk.contains("klucz-tabby"), "{disk}");
        assert!(keys.get().unwrap().unwrap().contains("klucz-tabby"));
        let again = open(&keys);
        assert_eq!(again.get().profiles[0].api_key, "klucz-tabby");
        assert_eq!(again.get().profiles[1].api_base, "http://127.0.0.1:1234/v1");
    }

    #[test]
    fn a_profile_keeps_its_own_reply_length_and_context_and_old_profiles_still_load() {
        let old: ConnectionProfile =
            serde_json::from_str(r#"{"name":"A","apiBase":"http://a/v1","apiKey":"","model":"m"}"#).unwrap();
        assert_eq!((old.max_tokens, old.context_length), (None, None));
        let p = ConnectionProfile {
            name: "B".into(),
            max_tokens: Some(32768),
            context_length: Some(262144),
            ..Default::default()
        };
        let json = serde_json::to_value(&p).unwrap();
        assert_eq!(json["maxTokens"], 32768);
        assert_eq!(json["contextLength"], 262144);
        assert_eq!(serde_json::from_value::<ConnectionProfile>(json).unwrap(), p);
    }

    #[test]
    fn recent_models_are_newest_first_without_duplicates_and_capped() {
        let mut s = AppSettings::default();
        for i in 0..10 {
            s.remember_model(&format!("m{i}"));
        }
        s.remember_model("m5");
        s.remember_model("  ");
        assert_eq!(s.recent_models.len(), RECENT_MODELS);
        assert_eq!(s.recent_models[0], "m5");
        assert_eq!(s.recent_models[1], "m9");
        assert_eq!(s.recent_models.iter().filter(|m| *m == "m5").count(), 1);
    }

    #[test]
    fn without_a_credential_store_the_key_stays_in_the_file() {
        use crate::secret::MemorySecret;
        let tmp = TempDir::new().unwrap();
        let p = path_in(&tmp);
        let store = ConfigStore::with_secret(p.clone(), Box::new(MemorySecret::broken()));
        store.update(|s| s.api_key = "k".into()).unwrap();
        assert!(fs::read_to_string(&p).unwrap().contains("\"apiKey\": \"k\""));
        let again = ConfigStore::with_secret(p, Box::new(MemorySecret::broken()));
        assert_eq!(again.get().api_key, "k");
    }

    #[test]
    fn config_store_update_persists_immediately() {
        let tmp = TempDir::new().unwrap();
        let p = path_in(&tmp);
        let store = ConfigStore::new(p.clone());

        store.update(|s| s.theme = "light".into()).unwrap();
        assert_eq!(store.get().theme, "light");

        // A brand-new store reading the same path sees the change.
        let other = ConfigStore::new(p);
        assert_eq!(other.get().theme, "light");
    }

    #[test]
    fn generation_settings_default_and_load_from_older_files() {
        let d = AppSettings::default();
        assert_eq!(d.max_tokens, 0);
        assert_eq!(d.system_prompt, "");

        let tmp = TempDir::new().unwrap();
        let p = path_in(&tmp);
        fs::write(&p, r#"{"apiBase":"http://x:1/v1"}"#).unwrap();
        let s = AppSettings::load(&p);
        assert_eq!(s.max_tokens, 0);
        assert_eq!(s.system_prompt, "");
    }

    #[test]
    fn data_stays_next_to_the_exe_when_that_folder_is_writable() {
        let install = Path::new("D:/Programy/lLLM");
        let fallback = Path::new("C:/Users/u/AppData/Local/lLLM");
        assert_eq!(choose_data_dir(install, fallback, |_| true), install);
    }

    #[test]
    fn a_read_only_install_folder_falls_back_to_local_app_data() {
        let install = Path::new("C:/Program Files/lLLM");
        let fallback = Path::new("C:/Users/u/AppData/Local/lLLM");
        assert_eq!(choose_data_dir(install, fallback, |p| p != install), fallback);
    }

    /// A crate folder (`Cargo.toml`) with `target/<profile>` — where `tauri dev` and `npm run app` start.
    fn crate_with_build(profile: &[&str]) -> (TempDir, PathBuf) {
        let root = TempDir::new().unwrap();
        fs::write(root.path().join("Cargo.toml"), "[package]").unwrap();
        let mut exe_dir = root.path().join("target");
        for p in profile {
            exe_dir = exe_dir.join(p);
        }
        fs::create_dir_all(&exe_dir).unwrap();
        (root, exe_dir)
    }

    #[test]
    fn a_build_of_the_crate_keeps_its_data_in_lllm_dev_not_in_target() {
        let local = Path::new("C:/Users/u/AppData/Local");
        for profile in [&["release"][..], &["debug"], &["x86_64-pc-windows-msvc", "release"]] {
            let (_root, exe_dir) = crate_with_build(profile);
            assert!(is_build_dir(&exe_dir), "{exe_dir:?}");
            let at = resolve_data_dir(None, &exe_dir, local, |_| true);
            assert_eq!(at.dir, local.join(DEV_DATA_FOLDER));
            assert_eq!(at.source, DataSource::Dev);
        }
    }

    #[test]
    fn a_folder_named_target_outside_a_crate_is_an_ordinary_install() {
        let root = TempDir::new().unwrap();
        let exe_dir = root.path().join("target").join("release");
        fs::create_dir_all(&exe_dir).unwrap();
        assert!(!is_build_dir(&exe_dir));
        let at = resolve_data_dir(None, &exe_dir, Path::new("C:/L"), |_| true);
        assert_eq!((at.dir, at.source), (exe_dir, DataSource::Install));
    }

    #[test]
    fn lllm_data_dir_wins_over_every_other_rule() {
        let (_root, exe_dir) = crate_with_build(&["release"]);
        let chosen = std::ffi::OsString::from("E:/dane-testu");
        let at = resolve_data_dir(Some(&chosen), &exe_dir, Path::new("C:/L"), |_| false);
        assert_eq!((at.dir, at.source), (PathBuf::from("E:/dane-testu"), DataSource::Env));
        // An empty variable is no choice.
        let empty = std::ffi::OsString::new();
        assert_eq!(resolve_data_dir(Some(&empty), &exe_dir, Path::new("C:/L"), |_| true).source, DataSource::Dev);
    }

    #[test]
    fn installs_and_portable_copies_keep_their_old_rules() {
        let install = Path::new("D:/Programy/lLLM");
        let local = Path::new("C:/Users/u/AppData/Local");
        let next_to_exe = resolve_data_dir(None, install, local, |_| true);
        assert_eq!((next_to_exe.dir, next_to_exe.source), (install.to_path_buf(), DataSource::Install));
        let read_only = resolve_data_dir(None, install, local, |_| false);
        assert_eq!((read_only.dir, read_only.source), (local.join("lLLM"), DataSource::Fallback));
    }

    #[test]
    fn an_import_moves_the_keys_to_the_entries_of_the_new_config() {
        use crate::secret::SecretStore;
        use std::collections::HashMap;
        use std::sync::Arc;
        #[derive(Clone, Default)]
        struct Vault(Arc<Mutex<HashMap<String, String>>>);
        struct Entry(Vault, String);
        impl SecretStore for Entry {
            fn get(&self) -> Result<Option<String>, String> {
                Ok(self.0 .0.lock_ok().get(&self.1).cloned())
            }
            fn set(&self, value: &str) -> Result<(), String> {
                self.0 .0.lock_ok().insert(self.1.clone(), value.into());
                Ok(())
            }
        }
        let vault = Vault::default();
        let (old, new) = (Path::new("D:/k/target/release/config.json"), Path::new("C:/L/lLLM-dev/config.json"));
        let put = |kind: &str, path: &Path, v: &str| {
            vault.0.lock_ok().insert(secret_name(kind, path), v.into());
        };
        put("api-key", old, "klucz-api");
        put("profile-keys", old, r#"{"Domowy":"k1"}"#);
        put("admin-key", old, "stary-admin");
        put("admin-key", new, "nowy-admin");
        copy_secrets(old, new, |name| Box::new(Entry(vault.clone(), name.into())));
        let got = |kind: &str| vault.0.lock_ok().get(&secret_name(kind, new)).cloned();
        assert_eq!(got("api-key").as_deref(), Some("klucz-api"));
        assert_eq!(got("profile-keys").as_deref(), Some(r#"{"Domowy":"k1"}"#));
        assert_eq!(got("admin-key").as_deref(), Some("nowy-admin"), "a key already there stays");
        assert_eq!(vault.0.lock_ok().get(&secret_name("api-key", old)).cloned().as_deref(), Some("klucz-api"));
        assert_eq!(secret_name("api-key", old), format!("api-key:{}", old.display()), "the name older versions used");
    }

    #[test]
    fn macos_data_lives_in_application_support_not_in_the_app_bundle() {
        assert_eq!(macos_data_dir(Path::new("/Users/u")), Path::new("/Users/u/Library/Application Support/lLLM"));
    }

    #[test]
    fn writability_probe_leaves_no_trace() {
        let tmp = TempDir::new().unwrap();
        assert!(is_dir_writable(tmp.path()));
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
        assert!(!is_dir_writable(&tmp.path().join("nie-istnieje")));
    }
}
