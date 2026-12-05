//! Updates from the user's own server (Ustawienia → Aktualizacje): `tauri-plugin-updater` reads
//! `latest.json` there and installs a signed NSIS installer (signature checked against the
//! public key in `tauri.conf.json`; the private key never leaves the build machine).

use serde::Serialize;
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

pub const NO_SERVER: &str = "Ustaw adres serwera aktualizacji w Ustawieniach → Aktualizacje.";

/// The manifest URL from the setting: `http(s)` only; a folder address (ending with `/`)
/// means `latest.json` inside it.
pub fn manifest_url(setting: &str) -> Result<url::Url, String> {
    let raw = setting.trim();
    if raw.is_empty() {
        return Err(NO_SERVER.into());
    }
    let raw = if raw.ends_with('/') { format!("{raw}latest.json") } else { raw.to_string() };
    match url::Url::parse(&raw) {
        Ok(u) if matches!(u.scheme(), "http" | "https") && u.host_str().is_some() => Ok(u),
        _ => Err(format!("Adres serwera aktualizacji musi zaczynać się od http:// lub https:// (podano „{}”).", setting.trim())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manifest_address_comes_from_the_setting() {
        assert_eq!(manifest_url(" https://nas.local/lllm/latest.json ").unwrap().as_str(), "https://nas.local/lllm/latest.json");
        assert_eq!(manifest_url("http://192.168.1.10:8080/lllm/").unwrap().as_str(), "http://192.168.1.10:8080/lllm/latest.json");
        assert_eq!(manifest_url("").unwrap_err(), NO_SERVER);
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
