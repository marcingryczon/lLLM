//! Data an older build left inside the crate's `target` folder. Until 1.6.5 a copy started from
//! `target\release` (`npm run app`) or `target\debug` (`tauri dev`) kept its database, settings and
//! notes next to the executable, where `cargo clean` would take them. Such builds now use
//! `%LOCALAPPDATA%\lLLM-dev` (`config::DataSource::Dev`); the old folder is never changed or deleted.
//! The app offers to import it (`find`) while the new folder holds no conversation; the user's
//! choice is written as a marker (`request`) and carried out on the next start (`apply_pending`),
//! before the database and settings are opened: a consistent SQLite copy (`VACUUM INTO`), checked
//! by counting sessions, messages and attachments, then settings with their credential entries,
//! notes and copies. Anything already in the new folder is moved aside, never overwritten.

use crate::config::DataSource;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use ts_rs::TS;

/// The user's choice to import, carried out on the next start.
pub const MARKER: &str = "import-from.json";
const DB: &str = "lLLM.db";
const CONFIG: &str = "config.json";
const TEMP_COPY: &str = "lLLM.db.import";
/// Cargo profiles whose folders may hold an older build's data.
const PROFILES: [&str; 2] = ["release", "debug"];

/// An older data folder worth importing, for the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LegacyData {
    pub path: String,
    pub sessions: u32,
    pub messages: u32,
    pub attachments: u32,
    pub memories: u32,
}

/// What a database holds, compared before and after the copy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub sessions: u32,
    pub messages: u32,
    pub attachments: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// No import was asked for.
    Nothing,
    Imported(LegacyData),
    /// The new folder holds conversations already: nothing was changed.
    NewerData,
    /// The old folder is in use by a running copy: tried again on the next start.
    Busy(PathBuf),
    Failed(String),
}

#[derive(Serialize, Deserialize)]
struct Marker {
    from: PathBuf,
}

/// Folders an older build of this one may have used: its own, then the other Cargo profile's.
/// Only for builds in a crate's `target` (or a hand-picked folder): installs never look elsewhere.
pub fn candidates(exe_dir: &Path, source: DataSource, data_dir: &Path) -> Vec<PathBuf> {
    if !matches!(source, DataSource::Dev | DataSource::Env) || !crate::config::is_build_dir(exe_dir) {
        return Vec::new();
    }
    let mut found = vec![exe_dir.to_path_buf()];
    if let Some(parent) = exe_dir.parent() {
        for profile in PROFILES {
            let other = parent.join(profile);
            if !found.contains(&other) {
                found.push(other);
            }
        }
    }
    found.retain(|dir| dir != data_dir);
    found
}

/// Sessions, messages and attachments of a database, read without changing it. `None` = no
/// readable database there.
pub fn counts(db: &Path) -> Option<Counts> {
    if !db.is_file() {
        return None;
    }
    let conn =
        Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
    let count = |table: &str| -> Option<u32> {
        conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get::<_, i64>(0)).ok().map(|n| n as u32)
    };
    Some(Counts {
        sessions: count("sessions")?,
        messages: count("messages")?,
        attachments: count("attachments").unwrap_or(0),
    })
}

fn memories(dir: &Path) -> u32 {
    std::fs::read_dir(dir.join("memory"))
        .map(|entries| entries.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "md")).count() as u32)
        .unwrap_or(0)
}

fn describe(dir: &Path, c: Counts) -> LegacyData {
    LegacyData {
        path: dir.display().to_string(),
        sessions: c.sessions,
        messages: c.messages,
        attachments: c.attachments,
        memories: memories(dir),
    }
}

/// The older folder to offer, while the data folder holds no conversation yet: the one with
/// conversations or notes whose database changed last.
pub fn find(data_dir: &Path, candidates: &[PathBuf]) -> Option<LegacyData> {
    if counts(&data_dir.join(DB)).is_some_and(|c| c.sessions > 0) {
        return None;
    }
    let changed = |dir: &Path| std::fs::metadata(dir.join(DB)).and_then(|m| m.modified()).ok();
    candidates
        .iter()
        .filter_map(|dir| {
            let found = describe(dir, counts(&dir.join(DB)).unwrap_or_default());
            (found.sessions > 0 || found.memories > 0).then(|| (changed(dir), found))
        })
        .max_by_key(|(when, _)| *when)
        .map(|(_, found)| found)
}

/// What the user reads after a start that carried out (or could not carry out) an import.
pub fn notice(outcome: &Outcome) -> Option<String> {
    match outcome {
        Outcome::Nothing => None,
        Outcome::Imported(d) => {
            Some(crate::tr!("legacy.imported", count = d.sessions, messages = d.messages, path = d.path))
        }
        Outcome::NewerData => Some(crate::tr!("legacy.newer-data")),
        Outcome::Busy(path) => Some(crate::tr!("legacy.busy", path = path.display())),
        Outcome::Failed(error) => Some(crate::tr!("legacy.failed", error)),
    }
}

/// Remembers the user's choice; `apply_pending` carries it out on the next start.
pub fn request(data_dir: &Path, from: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let marker = serde_json::to_string(&Marker { from: from.to_path_buf() }).map_err(std::io::Error::other)?;
    std::fs::write(data_dir.join(MARKER), marker)
}

/// True when a running copy holds the old folder's lock.
fn in_use(dir: &Path) -> bool {
    let Ok(lock) = std::fs::File::options().write(true).open(dir.join("lLLM.lock")) else { return false };
    matches!(lock.try_lock(), Err(std::fs::TryLockError::WouldBlock))
}

fn aside(path: &Path, stamp: u128) -> std::io::Result<()> {
    if path.exists() {
        let name = format!("{}.before-import-{stamp}", path.file_name().unwrap_or_default().to_string_lossy());
        std::fs::rename(path, path.with_file_name(name))?;
    }
    Ok(())
}

/// Copies the files of `from` that `to` does not have yet (notes, copies): nothing is overwritten.
fn copy_missing(from: &Path, to: &Path) -> std::io::Result<()> {
    let Ok(entries) = std::fs::read_dir(from) else { return Ok(()) };
    std::fs::create_dir_all(to)?;
    for entry in entries.flatten() {
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_file() && !target.exists() {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Carries out an import asked for on the previous run. `copy_secrets(old config, new config)`
/// moves the credential entries named after the config's path (API, admin and profile keys).
/// Interrupted at any point it can run again: the new database replaces the old one last, and a
/// folder that already holds exactly the imported data only finishes the job.
pub fn apply_pending(data_dir: &Path, copy_secrets: impl Fn(&Path, &Path)) -> Outcome {
    let marker = data_dir.join(MARKER);
    let Ok(text) = std::fs::read_to_string(&marker) else { return Outcome::Nothing };
    let done = |outcome: Outcome| {
        let _ = std::fs::remove_file(&marker);
        outcome
    };
    let Ok(Marker { from }) = serde_json::from_str::<Marker>(&text) else {
        return done(Outcome::Failed("invalid import marker".into()));
    };
    let Some(source) = counts(&from.join(DB)) else {
        return done(Outcome::Failed(format!("no readable database in {}", from.display())));
    };
    if let Some(now) = counts(&data_dir.join(DB)).filter(|c| c.sessions > 0) {
        // Stopped after the copy took its place: finish. Otherwise the user already works here.
        return done(if now == source { Outcome::Imported(describe(&from, source)) } else { Outcome::NewerData });
    }
    if in_use(&from) {
        return Outcome::Busy(from);
    }
    match import(&from, data_dir, source, copy_secrets) {
        Ok(()) => done(Outcome::Imported(describe(&from, source))),
        Err(e) => done(Outcome::Failed(e)),
    }
}

fn import(from: &Path, data_dir: &Path, source: Counts, copy_secrets: impl Fn(&Path, &Path)) -> Result<(), String> {
    let temp = data_dir.join(TEMP_COPY);
    let _ = std::fs::remove_file(&temp);
    // One consistent copy of the database, even of a WAL file with pages not yet checkpointed.
    let copy = || -> rusqlite::Result<()> {
        let conn = Connection::open_with_flags(from.join(DB), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        conn.execute("VACUUM INTO ?1", [temp.to_string_lossy()])?;
        Ok(())
    };
    copy().map_err(|e| e.to_string())?;
    if counts(&temp) != Some(source) {
        let _ = std::fs::remove_file(&temp);
        return Err("the copy does not match the original".into());
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let io = |e: std::io::Error| e.to_string();
    if from.join(CONFIG).is_file() {
        aside(&data_dir.join(CONFIG), stamp).map_err(io)?;
        std::fs::copy(from.join(CONFIG), data_dir.join(CONFIG)).map_err(io)?;
        copy_secrets(&from.join(CONFIG), &data_dir.join(CONFIG));
    }
    copy_missing(&from.join("memory"), &data_dir.join("memory")).map_err(io)?;
    copy_missing(&from.join("backups"), &data_dir.join("backups")).map_err(io)?;
    for suffix in ["", "-wal", "-shm"] {
        aside(&data_dir.join(format!("{DB}{suffix}")), stamp).map_err(io)?;
    }
    std::fs::rename(&temp, data_dir.join(DB)).map_err(io)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use tempfile::TempDir;

    /// A data folder as an older build left it: conversations, an attachment, notes, settings, a copy.
    fn old_folder(dir: &Path, sessions: usize) {
        std::fs::create_dir_all(dir.join("memory")).unwrap();
        std::fs::create_dir_all(dir.join("backups")).unwrap();
        let db = Db::open(&dir.join(DB)).unwrap();
        for n in 0..sessions {
            let s = db.create_session(&format!("rozmowa {n}")).unwrap();
            let q = db.add_message(&s.id, "user", "pytanie", None, None, None, false).unwrap();
            db.add_message(&s.id, "assistant", "odpowiedź", None, None, None, false).unwrap();
            db.conn()
                .execute(
                    "INSERT INTO attachments (message_id, name, mime, kind, size, truncated, text, data, excerpted)
                     VALUES (?1, 'a.txt', 'text/plain', 'text', 3, 0, 'abc', NULL, 0)",
                    [q.id],
                )
                .unwrap();
        }
        drop(db);
        std::fs::write(dir.join("memory").join("notatka.md"), "# Notatka\ntekst").unwrap();
        std::fs::write(dir.join("backups").join("lLLM-2026-12-01-1200.zip"), "zip").unwrap();
        std::fs::write(dir.join(CONFIG), r#"{"model":"stary-model"}"#).unwrap();
    }

    fn build_tree() -> (TempDir, PathBuf, PathBuf) {
        let root = TempDir::new().unwrap();
        std::fs::write(root.path().join("Cargo.toml"), "[package]").unwrap();
        let release = root.path().join("target").join("release");
        std::fs::create_dir_all(&release).unwrap();
        let data = root.path().join("local").join("lLLM-dev");
        (root, release, data)
    }

    #[test]
    fn only_builds_in_target_look_for_older_data_and_both_profiles_count() {
        let (root, release, data) = build_tree();
        let debug = root.path().join("target").join("debug");
        assert_eq!(candidates(&release, DataSource::Dev, &data), vec![release.clone(), debug]);
        assert!(candidates(&release, DataSource::Install, &data).is_empty());
        assert!(candidates(Path::new("D:/Programy/lLLM"), DataSource::Dev, &data).is_empty());
        // LLLM_DATA_DIR pointing at the build folder itself: nothing to import from there.
        assert!(!candidates(&release, DataSource::Env, &release).contains(&release));
    }

    #[test]
    fn older_data_is_offered_while_the_new_folder_has_no_conversation() {
        let (_root, release, data) = build_tree();
        old_folder(&release, 2);
        let offer = find(&data, std::slice::from_ref(&release)).expect("offered");
        assert_eq!((offer.sessions, offer.messages, offer.attachments, offer.memories), (2, 4, 2, 1));
        assert_eq!(offer.path, release.display().to_string());

        // Once the user talks in the new folder, the old one is no longer offered.
        std::fs::create_dir_all(&data).unwrap();
        Db::open(&data.join(DB)).unwrap().create_session("nowa").unwrap();
        assert_eq!(find(&data, &[release]), None);
    }

    #[test]
    fn an_empty_or_missing_old_folder_is_not_offered() {
        let (_root, release, data) = build_tree();
        assert_eq!(find(&data, std::slice::from_ref(&release)), None);
        drop(Db::open(&release.join(DB)).unwrap());
        assert_eq!(find(&data, &[release]), None);
    }

    #[test]
    fn the_import_copies_everything_checks_it_and_leaves_the_old_folder_alone() {
        let (_root, release, data) = build_tree();
        old_folder(&release, 3);
        // The new folder was already used once: empty database, default settings.
        std::fs::create_dir_all(&data).unwrap();
        drop(Db::open(&data.join(DB)).unwrap());
        std::fs::write(data.join(CONFIG), r#"{"model":"nowy"}"#).unwrap();
        let before = std::fs::read(release.join(DB)).unwrap();

        request(&data, &release).unwrap();
        let moved = std::sync::Mutex::new(Vec::new());
        let outcome = apply_pending(&data, |a, b| moved.lock().unwrap().push((a.to_path_buf(), b.to_path_buf())));
        let Outcome::Imported(done) = outcome else { panic!("{outcome:?}") };
        assert_eq!((done.sessions, done.messages, done.attachments, done.memories), (3, 6, 3, 1));

        // What the next start sees (the "restart" of the plan): the same history, notes, settings.
        let db = Db::open(&data.join(DB)).unwrap();
        assert_eq!(db.list_sessions().unwrap().len(), 3);
        assert_eq!(counts(&data.join(DB)), Some(Counts { sessions: 3, messages: 6, attachments: 3 }));
        drop(db);
        assert!(data.join("memory").join("notatka.md").is_file());
        assert!(data.join("backups").join("lLLM-2026-12-01-1200.zip").is_file());
        assert!(std::fs::read_to_string(data.join(CONFIG)).unwrap().contains("stary-model"));
        assert_eq!(*moved.lock().unwrap(), vec![(release.join(CONFIG), data.join(CONFIG))]);
        // Nothing lost: what was there is kept aside.
        let kept: Vec<String> =
            std::fs::read_dir(&data).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(kept.iter().any(|n| n.starts_with("lLLM.db.before-import-")), "{kept:?}");
        assert!(kept.iter().any(|n| n.starts_with("config.json.before-import-")), "{kept:?}");
        assert!(!data.join(MARKER).exists());
        assert!(!data.join(TEMP_COPY).exists());
        // The old folder is untouched.
        assert_eq!(std::fs::read(release.join(DB)).unwrap(), before);
        assert!(release.join("memory").join("notatka.md").is_file());
    }

    #[test]
    fn the_user_reads_what_the_import_did() {
        let done =
            LegacyData { path: "D:/k/target/release".into(), sessions: 3, messages: 6, attachments: 0, memories: 1 };
        let text = notice(&Outcome::Imported(done)).unwrap();
        assert!(text.contains("3 rozmowy") && text.contains("D:/k/target/release"), "{text}");
        assert_eq!(notice(&Outcome::Nothing), None);
        assert!(notice(&Outcome::NewerData).unwrap().contains("nie zostały nadpisane"));
        let en = crate::i18n::with_language("en", || notice(&Outcome::Busy("D:/x".into())).unwrap());
        assert!(en.contains("D:/x") && en.contains("next start"), "{en}");
    }

    #[test]
    fn without_a_marker_nothing_happens() {
        let (_root, _release, data) = build_tree();
        assert_eq!(apply_pending(&data, |_, _| panic!("no secrets")), Outcome::Nothing);
    }

    #[test]
    fn conversations_made_in_the_new_folder_are_never_overwritten() {
        let (_root, release, data) = build_tree();
        old_folder(&release, 2);
        std::fs::create_dir_all(&data).unwrap();
        Db::open(&data.join(DB)).unwrap().create_session("nowsza").unwrap();
        request(&data, &release).unwrap();
        assert_eq!(apply_pending(&data, |_, _| panic!("no secrets")), Outcome::NewerData);
        let db = Db::open(&data.join(DB)).unwrap();
        assert_eq!(db.list_sessions().unwrap()[0].title, "nowsza");
        assert!(!data.join(MARKER).exists(), "asked once, not on every start");
    }

    #[test]
    fn an_import_stopped_after_the_copy_took_its_place_just_finishes() {
        let (_root, release, data) = build_tree();
        old_folder(&release, 2);
        request(&data, &release).unwrap();
        assert!(matches!(apply_pending(&data, |_, _| {}), Outcome::Imported(_)));
        // As if the marker had survived (the program ended before removing it).
        request(&data, &release).unwrap();
        assert!(matches!(apply_pending(&data, |_, _| panic!("no second copy")), Outcome::Imported(_)));
        assert_eq!(counts(&data.join(DB)).unwrap().sessions, 2);
    }

    #[test]
    fn an_import_stopped_before_the_copy_took_its_place_runs_again() {
        let (_root, release, data) = build_tree();
        old_folder(&release, 2);
        std::fs::create_dir_all(&data).unwrap();
        // A half-written copy from the interrupted run.
        std::fs::write(data.join(TEMP_COPY), "połowa").unwrap();
        request(&data, &release).unwrap();
        assert!(matches!(apply_pending(&data, |_, _| {}), Outcome::Imported(_)));
        assert_eq!(counts(&data.join(DB)).unwrap().sessions, 2);
    }

    #[test]
    fn an_old_folder_used_by_a_running_copy_waits_for_the_next_start() {
        let (_root, release, data) = build_tree();
        old_folder(&release, 1);
        let lock = std::fs::File::create(release.join("lLLM.lock")).unwrap();
        lock.lock().unwrap();
        request(&data, &release).unwrap();
        assert_eq!(apply_pending(&data, |_, _| {}), Outcome::Busy(release.clone()));
        assert!(data.join(MARKER).exists(), "kept for the next start");
        drop(lock);
        assert!(matches!(apply_pending(&data, |_, _| {}), Outcome::Imported(_)));
    }
}
