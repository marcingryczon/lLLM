//! Restoring a ZIP copy of the database (Ustawienia → Dane → „Przywróć z kopii”, plan 1.6.5 C4).
//! The copy is checked first (`inspect`): a ZIP with `backup::DB_ENTRY`, a database SQLite can
//! read, with conversations in it. `request` unpacks it next to the data and writes a marker; the
//! swap happens on the next start, before the database is opened (`apply_pending`): the database
//! in use goes aside as `lLLM.db.before-restore-<ms>` (never deleted), the copy takes its place,
//! and its scheduled tasks are paused until the user turns them on again. Settings, keys and
//! memory notes are not in a copy, so they stay as they are.

use crate::backup::DB_ENTRY;
use crate::legacy::{counts, Counts};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use ts_rs::TS;

pub const MARKER: &str = "restore-from.json";
const DB: &str = "lLLM.db";
const PENDING: &str = "lLLM.db.restore";
const CHECKED: &str = "lLLM.db.restore-check";

/// What a copy holds, shown before the user confirms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CopyInfo {
    pub path: String,
    pub sessions: u32,
    pub messages: u32,
    pub attachments: u32,
    /// When the copy was written (the file's time, ms); `None` = unknown.
    #[ts(type = "number | null")]
    pub written_ms: Option<i64>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    /// Restored; `paused` = scheduled tasks turned off, `aside` = where the database before went.
    Restored {
        info: CopyInfo,
        paused: u32,
        aside: Option<PathBuf>,
    },
    Failed(String),
}

#[derive(Serialize, Deserialize)]
struct Marker {
    info: CopyInfo,
}

fn unpack(zip: &Path, to: &Path) -> Result<(), String> {
    let not_a_copy = || crate::tr!("restore.not-a-copy");
    let file = std::fs::File::open(zip).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| not_a_copy())?;
    let mut entry = archive.by_name(DB_ENTRY).map_err(|_| not_a_copy())?;
    let mut out = std::fs::File::create(to).map_err(|e| e.to_string())?;
    std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
    Ok(())
}

/// Unpacks the copy to `to` and checks it; the file stays only when it is fine.
fn unpack_checked(zip: &Path, to: &Path) -> Result<CopyInfo, String> {
    let _ = std::fs::remove_file(to);
    let result = unpack(zip, to).and_then(|()| {
        if crate::db::damaged(to) {
            return Err(crate::tr!("restore.damaged"));
        }
        let Some(Counts { sessions, messages, attachments }) = counts(to) else {
            return Err(crate::tr!("restore.not-a-copy"));
        };
        let written_ms = std::fs::metadata(zip)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64);
        Ok(CopyInfo { path: zip.display().to_string(), sessions, messages, attachments, written_ms })
    });
    if result.is_err() {
        let _ = std::fs::remove_file(to);
    }
    result
}

/// What the copy holds, without changing anything.
pub fn inspect(zip: &Path, data_dir: &Path) -> Result<CopyInfo, String> {
    let checked = data_dir.join(CHECKED);
    let info = unpack_checked(zip, &checked);
    let _ = std::fs::remove_file(&checked);
    info
}

/// The user confirmed: the copy is unpacked and checked now, and swapped in on the next start.
pub fn request(zip: &Path, data_dir: &Path) -> Result<CopyInfo, String> {
    let info = unpack_checked(zip, &data_dir.join(PENDING))?;
    let marker = serde_json::to_string(&Marker { info: info.clone() }).map_err(|e| e.to_string())?;
    std::fs::write(data_dir.join(MARKER), marker).map_err(|e| e.to_string())?;
    Ok(info)
}

fn same(c: Counts, info: &CopyInfo) -> bool {
    (c.sessions, c.messages, c.attachments) == (info.sessions, info.messages, info.attachments)
}

/// Scheduled tasks of the restored database wait for the user (they could be long overdue).
fn pause_tasks(db: &Path) -> u32 {
    rusqlite::Connection::open(db)
        .and_then(|c| c.execute("UPDATE scheduled_tasks SET enabled = 0 WHERE enabled = 1", []))
        .map(|n| n as u32)
        .unwrap_or(0)
}

/// Carries out a restore asked for on the previous run (see the module note). Stopped at any
/// point it can run again: the copy takes the database's place last.
pub fn apply_pending(data_dir: &Path) -> Outcome {
    let marker = data_dir.join(MARKER);
    let Ok(text) = std::fs::read_to_string(&marker) else { return Outcome::Nothing };
    let done = |outcome: Outcome| {
        let _ = std::fs::remove_file(&marker);
        let _ = std::fs::remove_file(data_dir.join(PENDING));
        outcome
    };
    let Ok(Marker { info }) = serde_json::from_str::<Marker>(&text) else {
        return done(Outcome::Failed("invalid restore marker".into()));
    };
    let (pending, db) = (data_dir.join(PENDING), data_dir.join(DB));
    if !counts(&pending).is_some_and(|c| same(c, &info)) {
        // Stopped after the copy took its place: finish. Otherwise the unpacked copy is gone.
        if !pending.exists() && counts(&db).is_some_and(|c| same(c, &info)) {
            let paused = pause_tasks(&db);
            return done(Outcome::Restored { info, paused, aside: None });
        }
        return done(Outcome::Failed(crate::tr!("restore.copy-gone")));
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let mut aside = None;
    for suffix in ["", "-wal", "-shm"] {
        let path = data_dir.join(format!("{DB}{suffix}"));
        if path.exists() {
            let to = data_dir.join(format!("{DB}{suffix}.before-restore-{stamp}"));
            if let Err(e) = std::fs::rename(&path, &to) {
                return done(Outcome::Failed(e.to_string()));
            }
            if suffix.is_empty() {
                aside = Some(to);
            }
        }
    }
    if let Err(e) = std::fs::rename(&pending, &db) {
        return done(Outcome::Failed(e.to_string()));
    }
    let paused = pause_tasks(&db);
    done(Outcome::Restored { info, paused, aside })
}

/// The start notice.
pub fn notice(outcome: &Outcome) -> Option<String> {
    match outcome {
        Outcome::Nothing => None,
        Outcome::Restored { info, paused, aside } => {
            let mut text = crate::tr!("restore.done", count = info.sessions, messages = info.messages);
            if *paused > 0 {
                text = format!("{text} {}", crate::tr!("restore.tasks-paused", count = *paused));
            }
            if let Some(path) = aside {
                text = format!("{text} {}", crate::tr!("restore.aside", path = path.display()));
            }
            Some(text)
        }
        Outcome::Failed(error) => Some(crate::tr!("restore.failed", error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use tempfile::TempDir;

    fn chats(db: &Db, n: usize) {
        for i in 0..n {
            let s = db.create_session(&format!("rozmowa {i}")).unwrap();
            db.add_message(&s.id, "user", "pytanie", None, None, None, false).unwrap();
        }
    }

    fn task(db: &Db) {
        db.conn()
            .execute(
                "INSERT INTO scheduled_tasks (id, name, prompt, days, time, since_ms) VALUES ('t', 'x', 'y', '', '08:00', 0)",
                [],
            )
            .unwrap();
    }

    fn at() -> chrono::NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 19).unwrap().and_hms_opt(12, 0, 0).unwrap()
    }

    /// The plan's check: a synthetic database restored on a fresh profile keeps what the copy
    /// had; the database in use is kept aside and the copy's tasks wait for the user.
    #[test]
    fn a_copy_comes_back_on_the_next_start_and_the_database_before_is_kept_aside() {
        let data = TempDir::new().unwrap();
        let db = Db::open(&data.path().join(DB)).unwrap();
        chats(&db, 2);
        task(&db);
        let zip = crate::backup::backup_now(&db, &data.path().join("backups"), at(), 5).unwrap();
        chats(&db, 1); // what the user did after the copy
        let info = inspect(&zip, data.path()).unwrap();
        assert_eq!((info.sessions, info.messages), (2, 2));
        assert!(info.written_ms.is_some());
        assert!(!data.path().join(MARKER).exists(), "looking changes nothing");

        assert_eq!(request(&zip, data.path()).unwrap(), info);
        drop(db); // the app closes and starts again
        let Outcome::Restored { info: done, paused, aside } = apply_pending(data.path()) else { panic!() };
        assert_eq!((done, paused), (info.clone(), 1));
        let aside = aside.expect("the database before");
        assert_eq!(counts(&aside).unwrap().sessions, 3, "kept, not deleted");

        let db = Db::open(&data.path().join(DB)).unwrap();
        assert_eq!(db.list_sessions().unwrap().len(), 2);
        let enabled: i64 = db.conn().query_row("SELECT enabled FROM scheduled_tasks", [], |r| r.get(0)).unwrap();
        assert_eq!(enabled, 0, "the copy's task waits for the user");
        drop(db);
        assert!(!data.path().join(MARKER).exists() && !data.path().join(PENDING).exists());
        assert_eq!(apply_pending(data.path()), Outcome::Nothing, "done once");
        let text = notice(&Outcome::Restored { info: info.clone(), paused: 1, aside: Some(aside) }).unwrap();
        assert!(text.contains("2") && text.contains("before-restore"), "{text}");
    }

    #[test]
    fn a_file_that_is_not_a_copy_is_refused_and_nothing_changes() {
        let data = TempDir::new().unwrap();
        let db = Db::open(&data.path().join(DB)).unwrap();
        chats(&db, 1);
        let text = data.path().join("notatka.zip");
        std::fs::write(&text, "to nie jest zip").unwrap();
        let other = data.path().join("inny.zip");
        {
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&other).unwrap());
            zip.start_file("cos.txt", zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut zip, b"x").unwrap();
            zip.finish().unwrap();
        }
        let broken = data.path().join("zepsuty.zip");
        {
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&broken).unwrap());
            zip.start_file(DB_ENTRY, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut zip, &[7u8; 4096]).unwrap();
            zip.finish().unwrap();
        }
        for file in [&text, &other, &broken] {
            let error = request(file, data.path()).unwrap_err();
            assert!(!error.is_empty(), "{file:?}");
            assert!(inspect(file, data.path()).is_err());
        }
        assert!(!data.path().join(MARKER).exists() && !data.path().join(PENDING).exists());
        assert_eq!(apply_pending(data.path()), Outcome::Nothing);
        assert_eq!(db.list_sessions().unwrap().len(), 1);
    }

    #[test]
    fn a_restore_stopped_after_the_swap_only_finishes() {
        let data = TempDir::new().unwrap();
        let db = Db::open(&data.path().join(DB)).unwrap();
        chats(&db, 2);
        task(&db);
        let zip = crate::backup::backup_now(&db, &data.path().join("backups"), at(), 5).unwrap();
        request(&zip, data.path()).unwrap();
        drop(db);
        // The copy took the database's place, then the app was cut off.
        std::fs::remove_file(data.path().join(DB)).unwrap();
        std::fs::rename(data.path().join(PENDING), data.path().join(DB)).unwrap();
        let Outcome::Restored { paused, aside, .. } = apply_pending(data.path()) else { panic!() };
        assert_eq!((paused, aside), (1, None));
        assert!(!data.path().join(MARKER).exists());
    }
}
