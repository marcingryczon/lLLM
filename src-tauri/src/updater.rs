//! Updates from the user's own server (Ustawienia → Aktualizacje): `tauri-plugin-updater` reads
//! `latest.json` there and installs a signed NSIS installer (signature checked against the
//! public key in `tauri.conf.json`; the private key never leaves the build machine).

use crate::sync::LockExt;
use serde::{Deserialize, Serialize};
use std::path::Path;
use ts_rs::TS;

/// A newer version found on the update server.
#[derive(Debug, Clone, Serialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AvailableUpdate {
    pub version: String,
    /// Release notes from `latest.json` (may be empty).
    pub notes: String,
    pub date: Option<String>,
}

/// Result of "Sprawdź aktualizacje".
#[derive(Debug, Clone, Serialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateStatus {
    pub current_version: String,
    /// `None` = this is the newest version.
    pub available: Option<AvailableUpdate>,
}

/// Download progress of an update (`update/progress` event).
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
}

/// "Co nowego" shown once after the app restarts on a new version.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReleaseNotes {
    pub version: String,
    pub notes: String,
}

/// CHANGELOG.md built into the app, for "Co nowego" at any time (Ustawienia → Aktualizacje).
pub const CHANGELOG: &str = include_str!("../../CHANGELOG.md");

/// The `## <version>` sections of a changelog, newest (first in the file) first.
pub fn changelog_sections(text: &str) -> Vec<ReleaseNotes> {
    let mut out: Vec<ReleaseNotes> = Vec::new();
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("## ") {
            out.push(ReleaseNotes { version: v.trim().to_string(), notes: String::new() });
        } else if let Some(last) = out.last_mut() {
            last.notes.push_str(line);
            last.notes.push('\n');
        }
    }
    for n in &mut out {
        n.notes = n.notes.trim().to_string();
    }
    out
}

/// Notes of an update being installed, kept next to the config until the new version starts.
pub const NOTES_FILE: &str = "update-notes.json";

/// Remembers the notes of the version about to be installed.
pub fn save_pending_notes(dir: &Path, version: &str, notes: &str) -> std::io::Result<()> {
    let n = ReleaseNotes { version: version.into(), notes: notes.into() };
    std::fs::write(dir.join(NOTES_FILE), serde_json::to_vec(&n).map_err(std::io::Error::other)?)
}

/// The notes of `current_version` if it was just installed by the updater (once; the file is
/// removed). Notes of another version stay until that version runs; a broken file is dropped.
pub fn take_release_notes(dir: &Path, current_version: &str) -> Option<ReleaseNotes> {
    let path = dir.join(NOTES_FILE);
    let raw = std::fs::read(&path).ok()?;
    match serde_json::from_slice::<ReleaseNotes>(&raw) {
        Ok(n) if n.version == current_version => {
            let _ = std::fs::remove_file(&path);
            Some(n)
        }
        Ok(_) => None,
        Err(_) => {
            let _ = std::fs::remove_file(&path);
            None
        }
    }
}

/// An update downloaded (signature checked) by "Pobierz", installed only when the user clicks
/// "Zainstaluj" (`AppState.staged_update`, memory only: a restart forgets it).
pub struct StagedUpdate<T> {
    slot: std::sync::Mutex<Option<(String, T)>>,
}

impl<T> Default for StagedUpdate<T> {
    fn default() -> Self {
        Self { slot: std::sync::Mutex::new(None) }
    }
}

impl<T> StagedUpdate<T> {
    /// Keeps a downloaded version (replaces an older download).
    pub fn put(&self, version: &str, payload: T) {
        *self.slot.lock_ok() = Some((version.to_string(), payload));
    }

    /// The version waiting for "Zainstaluj", if any.
    pub fn version(&self) -> Option<String> {
        self.slot.lock_ok().as_ref().map(|(v, _)| v.clone())
    }

    /// Takes the download for installing.
    pub fn take(&self) -> Option<(String, T)> {
        self.slot.lock_ok().take()
    }
}

pub fn no_server() -> String {
    tr!("updates.no-server")
}

/// The manifest URL from the setting: `http(s)` only; an address not ending in `.json` is a
/// folder (with or without the trailing `/`, or the bare server) and means `latest.json` inside it.
pub fn manifest_url(setting: &str) -> Result<url::Url, String> {
    let raw = setting.trim();
    if raw.is_empty() {
        return Err(no_server());
    }
    let invalid = || tr!("updates.bad-url", raw);
    let mut u = url::Url::parse(raw).map_err(|_| invalid())?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        return Err(invalid());
    }
    if !u.path().to_ascii_lowercase().ends_with(".json") {
        let folder = format!("{}/latest.json", u.path().trim_end_matches('/'));
        u.set_path(&folder);
    }
    Ok(u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_notes_are_shown_once_after_the_update() {
        let dir = tempfile::tempdir().unwrap();
        save_pending_notes(dir.path(), "0.2.0", "Pamięć między rozmowami").unwrap();
        // still the old version (installer not run yet / failed): nothing to show, the file stays
        assert_eq!(take_release_notes(dir.path(), "0.1.0"), None);
        let notes = take_release_notes(dir.path(), "0.2.0").unwrap();
        assert_eq!(notes, ReleaseNotes { version: "0.2.0".into(), notes: "Pamięć między rozmowami".into() });
        assert_eq!(take_release_notes(dir.path(), "0.2.0"), None, "shown only once");
        assert_eq!(take_release_notes(dir.path(), "0.2.0"), None);
    }

    #[test]
    fn the_built_in_changelog_lists_every_version_newest_first() {
        let text = "# Zmiany\n\nWstęp.\n\n## 0.2.0\n\n- **Pamięć**\n- Druga\n\n## 0.1.0\n\n- Start\n";
        assert_eq!(
            changelog_sections(text),
            [
                ReleaseNotes { version: "0.2.0".into(), notes: "- **Pamięć**\n- Druga".into() },
                ReleaseNotes { version: "0.1.0".into(), notes: "- Start".into() },
            ]
        );
        let real = changelog_sections(CHANGELOG);
        assert!(real.iter().any(|n| n.version == "0.1.0"), "the real CHANGELOG.md is embedded");
        assert!(real.iter().all(|n| !n.notes.is_empty()));
    }

    #[test]
    fn a_downloaded_update_waits_for_the_install_click() {
        let slot: StagedUpdate<Vec<u8>> = StagedUpdate::default();
        assert_eq!(slot.version(), None);
        slot.put("0.2.0", vec![1, 2]);
        assert_eq!(slot.version().as_deref(), Some("0.2.0"));
        // a newer download replaces the older one
        slot.put("0.3.0", vec![3]);
        assert_eq!(slot.version().as_deref(), Some("0.3.0"));
        assert_eq!(slot.take(), Some(("0.3.0".to_string(), vec![3])));
        assert_eq!(slot.take(), None, "installed once");
        assert_eq!(slot.version(), None);
    }

    #[test]
    fn a_broken_notes_file_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(NOTES_FILE), "{zepsute").unwrap();
        assert_eq!(take_release_notes(dir.path(), "0.2.0"), None);
        assert!(!dir.path().join(NOTES_FILE).exists());
    }

    #[test]
    fn the_manifest_address_comes_from_the_setting() {
        assert_eq!(
            manifest_url(" https://nas.local/lllm/latest.json ").unwrap().as_str(),
            "https://nas.local/lllm/latest.json"
        );
        assert_eq!(
            manifest_url("http://192.168.1.10:8080/lllm/").unwrap().as_str(),
            "http://192.168.1.10:8080/lllm/latest.json"
        );
        assert_eq!(manifest_url("").unwrap_err(), no_server());
        // a bare server or a folder without the trailing slash is a folder too
        assert_eq!(
            manifest_url("http://192.168.100.52:8765").unwrap().as_str(),
            "http://192.168.100.52:8765/latest.json"
        );
        assert_eq!(manifest_url("http://nas/lllm").unwrap().as_str(), "http://nas/lllm/latest.json");
        assert_eq!(manifest_url("http://nas/lllm/v2.json").unwrap().as_str(), "http://nas/lllm/v2.json");
        for bad in ["ftp://serwer/latest.json", "C:/Aktualizacje/latest.json", "serwer/latest.json"] {
            assert!(manifest_url(bad).unwrap_err().contains("http"), "{bad}");
        }
    }

    #[test]
    fn update_payloads_use_camel_case() {
        let s = UpdateStatus {
            current_version: "0.1.0".into(),
            available: Some(AvailableUpdate { version: "0.2.0".into(), notes: "Nowości".into(), date: None }),
        };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["currentVersion"], "0.1.0");
        assert_eq!(v["available"]["version"], "0.2.0");
        let p = serde_json::to_value(UpdateProgress { downloaded: 5, total: Some(10) }).unwrap();
        assert_eq!(p["downloaded"], 5);
    }
}
