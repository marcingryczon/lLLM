//! Undoing what an agent reply did to files ("Pokaż zmiany", "Cofnij zmiany plików"), without taking
//! work done after it. Each file of a checkpoint keeps its content from before the reply
//! (`checkpoint_files.content`) and, since 1.6.5, its content after the agent's last successful
//! write (`after_state`/`after_content`, `Db::record_after`). Comparing the disk with both tells
//! what happened since ([`Since`]): nothing (`Clean`), a later change by someone else (`Later`),
//! already back (`Back`), or — for records made before 1.6.5 — `Unknown`. Undo writes only `Clean`
//! files unless the user forces a file; a forced file's current content is kept as a copy next to
//! it. Every file is checked again right before it is written. Files are read and diffed without
//! holding the database connection.

use crate::db::Db;
use crate::diff::FileChange;
use rusqlite::params;
use serde::Serialize;
use std::path::Path;
use ts_rs::TS;

/// `after_state`: the file did not exist after the agent's last write.
pub const AFTER_ABSENT: i64 = 0;
/// `after_state`: `after_content` holds it.
pub const AFTER_KNOWN: i64 = 1;

/// What happened to a file since the reply changed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Since {
    /// As the agent left it.
    Clean,
    /// Changed since by someone else (the user, another reply, a program).
    Later,
    /// As it was before the reply (already undone, or a created file deleted again).
    Back,
    /// A record from before 1.6.5: what the agent left is not known.
    Unknown,
}

impl Since {
    pub fn word(self) -> &'static str {
        match self {
            Since::Clean => "clean",
            Since::Later => "later",
            Since::Back => "back",
            Since::Unknown => "unknown",
        }
    }
}

/// `before` = content before the reply (`None` = no file); `after` = what the agent left
/// (`None` = unknown, `Some(None)` = no file); `now` = the disk.
pub fn since(before: Option<&[u8]>, after: Option<Option<&[u8]>>, now: Option<&[u8]>) -> Since {
    if now == before {
        return Since::Back;
    }
    match after {
        Some(after) if after == now => Since::Clean,
        Some(_) => Since::Later,
        None => Since::Unknown,
    }
}

/// What "Cofnij zmiany plików" did, file by file. The set counts as undone (`complete`) only when
/// no file was skipped or failed; doing it again leaves files already back alone.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RestoreReport {
    pub restored: Vec<String>,
    /// Already as before the reply: nothing written.
    pub already: Vec<String>,
    /// Changed after the reply (or unknown): left as they are.
    pub conflicts: Vec<String>,
    pub failed: Vec<FailedFile>,
    /// Copies of the current content kept before a forced file was written.
    pub copies: Vec<String>,
    pub complete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FailedFile {
    pub path: String,
    pub error: String,
}

/// One file of a checkpoint as stored.
struct Row {
    path: String,
    before: Option<Vec<u8>>,
    after: Option<Option<Vec<u8>>>,
}

impl Row {
    fn since(&self, now: Option<&[u8]>) -> Since {
        since(self.before.as_deref(), self.after.as_ref().map(|a| a.as_deref()), now)
    }
}

fn read(path: &str) -> Option<Vec<u8>> {
    std::fs::read(path).ok()
}

/// Writes `content` to `path`; `None` removes the file.
fn put_file(path: &str, content: Option<&[u8]>) -> Result<(), String> {
    let p = Path::new(path);
    match content {
        Some(bytes) => {
            if let Some(parent) = p.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            std::fs::write(p, bytes).map_err(|e| tr!("db.cannot-write", path, e))
        }
        None if p.exists() => std::fs::remove_file(p).map_err(|e| tr!("db.cannot-delete", path, e)),
        None => Ok(()),
    }
}

/// Keeps the current content of a file about to be overwritten on purpose: `<file>.lllm-copy-<ms>`.
fn keep_copy(path: &str, now: Option<&[u8]>) -> Result<Option<String>, String> {
    let Some(bytes) = now else { return Ok(None) };
    let copy = format!("{path}.lllm-copy-{}", crate::db::now_ms());
    std::fs::write(&copy, bytes).map_err(|e| tr!("db.cannot-write", path = copy, e))?;
    Ok(Some(copy))
}

/// The change of one file with what happened since: the reply's diff (before → disk) and, when
/// changed later, the later part (what the agent left → disk).
fn change_of(row: &Row, now: Option<&[u8]>) -> FileChange {
    let mut change = crate::diff::file_change(&row.path, row.before.as_deref(), now);
    let since = row.since(now);
    change.since = since.word().into();
    if since == Since::Later {
        if let Some(after) = &row.after {
            change.later = crate::diff::file_change(&row.path, after.as_deref(), now).diff;
        }
    }
    change
}

impl Db {
    /// The files of `checkpoint_id` of this session; the connection is let go before any file is read.
    fn checkpoint_rows(&self, session_id: &str, checkpoint_id: &str, only: Option<&str>) -> Result<Vec<Row>, String> {
        let conn = self.conn();
        let known = conn
            .prepare("SELECT 1 FROM checkpoints WHERE id = ?1 AND session_id = ?2")
            .and_then(|mut s| s.exists(params![checkpoint_id, session_id]))
            .map_err(|e| e.to_string())?;
        if !known {
            return Err(tr!("db.no-checkpoint"));
        }
        let mut stmt = conn
            .prepare(
                "SELECT path, existed, content, after_state, after_content FROM checkpoint_files
                 WHERE checkpoint_id = ?1 AND (?2 IS NULL OR path = ?2) ORDER BY path",
            )
            .map_err(|e| e.to_string())?;
        let rows: Vec<Row> = stmt
            .query_map(params![checkpoint_id, only], |r| {
                let existed = r.get::<_, i64>(1)? != 0;
                let content: Option<Vec<u8>> = r.get(2)?;
                let after = match r.get::<_, Option<i64>>(3)? {
                    Some(AFTER_KNOWN) => Some(Some(r.get::<_, Option<Vec<u8>>>(4)?.unwrap_or_default())),
                    Some(_) => Some(None),
                    None => None,
                };
                Ok(Row { path: r.get(0)?, before: existed.then(|| content.unwrap_or_default()), after })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?;
        if only.is_some() && rows.is_empty() {
            return Err(tr!("db.not-in-changes"));
        }
        Ok(rows)
    }

    /// The content a file has after the agent's (or an undo's) last write to it.
    fn set_after(&self, checkpoint_id: &str, path: &str, content: Option<&[u8]>) -> Result<(), String> {
        let state = if content.is_some() { AFTER_KNOWN } else { AFTER_ABSENT };
        self.conn()
            .execute(
                "UPDATE checkpoint_files SET after_state = ?3, after_content = ?4 WHERE checkpoint_id = ?1 AND path = ?2",
                params![checkpoint_id, path, state, content],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// After a successful `write_file`/`edit_file`: what the agent left in the file (every later
    /// write of the same file in this reply replaces it; the copy from before the reply stays).
    pub fn record_after(&self, checkpoint_id: &str, path: &Path) -> Result<(), String> {
        let content = std::fs::read(path).ok();
        self.set_after(checkpoint_id, &path.display().to_string(), content.as_deref())
    }

    /// "Pokaż zmiany": what the reply changed in each file, and what happened since.
    pub fn checkpoint_changes(&self, session_id: &str, checkpoint_id: &str) -> Result<Vec<FileChange>, String> {
        let rows = self.checkpoint_rows(session_id, checkpoint_id, None)?;
        Ok(rows.iter().map(|row| change_of(row, read(&row.path).as_deref())).collect())
    }

    fn file_row(&self, session_id: &str, checkpoint_id: &str, path: &str) -> Result<Row, String> {
        self.checkpoint_rows(session_id, checkpoint_id, Some(path))?.pop().ok_or_else(|| tr!("db.not-in-changes"))
    }

    /// "Cofnij" on one hunk: that part goes back to before the reply, the rest stays. A file
    /// changed later (or of unknown state) is touched only with `force`, keeping a copy first.
    pub fn revert_hunk(
        &self,
        session_id: &str,
        checkpoint_id: &str,
        path: &str,
        header: &str,
        force: bool,
    ) -> Result<FileChange, String> {
        let row = self.file_row(session_id, checkpoint_id, path)?;
        let now = read(path);
        let since = row.since(now.as_deref());
        if matches!(since, Since::Later | Since::Unknown) && !force {
            return Err(tr!("undo.changed-later"));
        }
        let text = |b: &Option<Vec<u8>>| match b {
            None => Some(String::new()),
            Some(bytes) => String::from_utf8(bytes.clone()).ok(),
        };
        let (Some(old), Some(new)) = (text(&row.before), text(&now)) else {
            return Err(tr!("db.binary"));
        };
        let reverted = crate::diff::revert_hunk(&old, &new, header).ok_or(tr!("db.changed-since"))?;
        let copy = if force && since != Since::Clean { keep_copy(path, now.as_deref())? } else { None };
        // A file the agent created that is empty again is removed, as by "Cofnij plik".
        let content = (row.before.is_some() || !reverted.is_empty()).then_some(reverted.as_bytes());
        put_file(path, content)?;
        // The rest of the reply's change is still "as the agent left it".
        self.set_after(checkpoint_id, path, content)?;
        let row = Row { after: Some(content.map(<[u8]>::to_vec)), ..row };
        Ok(FileChange { copy, ..change_of(&row, read(path).as_deref()) })
    }

    /// "Cofnij plik": one file as it was before the reply (a created file is removed). A file
    /// changed later (or of unknown state) only with `force`, keeping a copy first.
    pub fn revert_file(
        &self,
        session_id: &str,
        checkpoint_id: &str,
        path: &str,
        force: bool,
    ) -> Result<FileChange, String> {
        let row = self.file_row(session_id, checkpoint_id, path)?;
        let now = read(path);
        let copy = match row.since(now.as_deref()) {
            Since::Back => None,
            Since::Clean => {
                put_file(path, row.before.as_deref())?;
                None
            }
            Since::Later | Since::Unknown if !force => return Err(tr!("undo.changed-later")),
            Since::Later | Since::Unknown => {
                let copy = keep_copy(path, now.as_deref())?;
                put_file(path, row.before.as_deref())?;
                copy
            }
        };
        Ok(FileChange { copy, ..change_of(&row, read(path).as_deref()) })
    }

    /// "Cofnij zmiany plików": every file of the reply back to before it — files changed later are
    /// left alone unless listed in `force`. See [`RestoreReport`].
    pub fn restore_checkpoint(
        &self,
        session_id: &str,
        checkpoint_id: &str,
        force: &[String],
    ) -> Result<RestoreReport, String> {
        self.restore_with(session_id, checkpoint_id, force, |_| {})
    }

    /// `restore_checkpoint` with a hook run right before each file is checked again and written
    /// (tests change files there, as a user could while the dialog is open).
    fn restore_with(
        &self,
        session_id: &str,
        checkpoint_id: &str,
        force: &[String],
        before_write: impl Fn(&str),
    ) -> Result<RestoreReport, String> {
        let restored: Option<bool> = self
            .conn()
            .query_row(
                "SELECT restored FROM checkpoints WHERE id = ?1 AND session_id = ?2",
                params![checkpoint_id, session_id],
                |r| r.get::<_, i64>(0).map(|v| v != 0),
            )
            .ok();
        match restored {
            None => return Err(tr!("db.no-checkpoint")),
            Some(true) => return Err(tr!("db.already-reverted")),
            Some(false) => {}
        }
        let rows = self.checkpoint_rows(session_id, checkpoint_id, None)?;
        // First the whole picture, then each file again right before it is written.
        let seen: Vec<Option<Vec<u8>>> = rows.iter().map(|row| read(&row.path)).collect();
        let mut report = RestoreReport::default();
        for (row, seen) in rows.iter().zip(seen) {
            let path = row.path.clone();
            let forced = force.contains(&path);
            match row.since(seen.as_deref()) {
                Since::Back => {
                    report.already.push(path);
                    continue;
                }
                Since::Later | Since::Unknown if !forced => {
                    report.conflicts.push(path);
                    continue;
                }
                _ => {}
            }
            before_write(&path);
            let now = read(&path);
            if now != seen {
                // Changed while undoing: never overwritten, whatever was decided.
                report.conflicts.push(path);
                continue;
            }
            let copy = if forced && row.since(now.as_deref()) != Since::Clean {
                match keep_copy(&path, now.as_deref()) {
                    Ok(copy) => copy,
                    Err(error) => {
                        report.failed.push(FailedFile { path, error });
                        continue;
                    }
                }
            } else {
                None
            };
            match put_file(&path, row.before.as_deref()) {
                Ok(()) => {
                    report.copies.extend(copy);
                    report.restored.push(path);
                }
                Err(error) => report.failed.push(FailedFile { path, error }),
            }
        }
        report.complete = report.conflicts.is_empty() && report.failed.is_empty();
        if report.complete {
            self.conn()
                .execute("UPDATE checkpoints SET restored = 1 WHERE id = ?1", params![checkpoint_id])
                .map_err(|e| e.to_string())?;
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    struct Setup {
        _tmp: TempDir,
        db: Db,
        session: String,
        dir: std::path::PathBuf,
    }

    fn setup() -> Setup {
        let tmp = TempDir::new().unwrap();
        let db = Db::open(&tmp.path().join("t.db")).unwrap();
        let session = db.create_session("x").unwrap().id;
        let dir = tmp.path().join("projekt");
        std::fs::create_dir_all(&dir).unwrap();
        Setup { _tmp: tmp, db, session, dir }
    }

    impl Setup {
        /// The agent writes `text` to `file` within checkpoint `cp` (backup first, then the record).
        fn agent_writes(&self, cp: &str, file: &Path, text: &str) {
            self.db.backup_file(&self.session, cp, file).unwrap();
            std::fs::write(file, text).unwrap();
            self.db.record_after(cp, file).unwrap();
        }
        fn restore(&self, cp: &str, force: &[&Path]) -> RestoreReport {
            let force: Vec<String> = force.iter().map(|p| p.display().to_string()).collect();
            self.db.restore_checkpoint(&self.session, cp, &force).unwrap()
        }
        fn restored_flag(&self, cp: &str) -> bool {
            self.db
                .conn()
                .query_row("SELECT restored FROM checkpoints WHERE id = ?1", [cp], |r| r.get::<_, i64>(0))
                .unwrap()
                != 0
        }
    }

    fn key(p: &Path) -> String {
        p.display().to_string()
    }
    fn text(p: &Path) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    #[test]
    fn the_state_since_the_reply_compares_the_disk_with_before_and_after() {
        let (a, b, c): (&[u8], &[u8], &[u8]) = (b"A", b"B", b"C");
        assert_eq!(since(Some(a), Some(Some(b)), Some(b)), Since::Clean);
        assert_eq!(since(Some(a), Some(Some(b)), Some(c)), Since::Later);
        assert_eq!(since(Some(a), Some(Some(b)), Some(a)), Since::Back);
        assert_eq!(since(Some(a), None, Some(c)), Since::Unknown);
        assert_eq!(since(None, Some(Some(b)), None), Since::Back, "created, then deleted again");
        assert_eq!(since(None, Some(Some(b)), Some(c)), Since::Later);
        assert_eq!(since(Some(a), Some(None), Some(c)), Since::Later, "the agent removed it, then it came back");
    }

    #[test]
    fn a_later_change_is_kept_by_undo_and_a_forced_undo_keeps_a_copy_of_it() {
        // Probe `restore_vs_later_edits`: A → B (agent) → C (user) → Cofnij.
        let s = setup();
        let f = s.dir.join("test.txt");
        std::fs::write(&f, "A").unwrap();
        s.agent_writes("cp", &f, "B");
        std::fs::write(&f, "C").unwrap();

        let r = s.restore("cp", &[]);
        assert_eq!(text(&f), "C", "the later change stays");
        assert_eq!((r.conflicts, r.complete), (vec![key(&f)], false));
        assert!(!s.restored_flag("cp"), "not marked as undone");

        let changes = s.db.checkpoint_changes(&s.session, "cp").unwrap();
        assert_eq!(changes[0].since, "later");
        let later = changes[0].later.as_deref().unwrap();
        assert!(later.contains("-B") && later.contains("+C"), "{later}");

        let r = s.restore("cp", &[&f]);
        assert_eq!(text(&f), "A");
        assert_eq!(r.restored, vec![key(&f)]);
        assert!(r.complete && s.restored_flag("cp"));
        assert_eq!(std::fs::read_to_string(&r.copies[0]).unwrap(), "C", "the user's version is kept");
    }

    #[test]
    fn without_a_later_change_undo_brings_back_the_file_from_before() {
        let s = setup();
        let f = s.dir.join("a.txt");
        std::fs::write(&f, "A").unwrap();
        s.agent_writes("cp", &f, "B");
        assert_eq!(s.db.checkpoint_changes(&s.session, "cp").unwrap()[0].since, "clean");
        let r = s.restore("cp", &[]);
        assert_eq!(text(&f), "A");
        assert!(r.complete && r.conflicts.is_empty() && r.copies.is_empty());
    }

    #[test]
    fn two_writes_of_the_agent_count_as_its_own() {
        let s = setup();
        let f = s.dir.join("a.txt");
        std::fs::write(&f, "A").unwrap();
        s.agent_writes("cp", &f, "B1");
        s.agent_writes("cp", &f, "B2");
        let r = s.restore("cp", &[]);
        assert_eq!(text(&f), "A", "the copy from before the reply stayed the first one");
        assert!(r.complete);
    }

    #[test]
    fn a_created_file_deleted_later_needs_nothing_and_one_edited_later_is_kept() {
        let s = setup();
        let gone = s.dir.join("nowy.txt");
        let edited = s.dir.join("drugi.txt");
        s.agent_writes("cp", &gone, "od agenta");
        s.agent_writes("cp", &edited, "od agenta");
        std::fs::remove_file(&gone).unwrap();
        std::fs::write(&edited, "praca użytkownika").unwrap();
        let r = s.restore("cp", &[]);
        assert_eq!(r.already, vec![key(&gone)]);
        assert_eq!(r.conflicts, vec![key(&edited)]);
        assert_eq!(text(&edited), "praca użytkownika", "never removed under the user");
    }

    #[test]
    fn a_file_changed_while_the_undo_runs_is_not_overwritten() {
        // The preview was opened, then the file changed before the write.
        let s = setup();
        let f = s.dir.join("a.txt");
        std::fs::write(&f, "A").unwrap();
        s.agent_writes("cp", &f, "B");
        let r =
            s.db.restore_with(&s.session, "cp", &[key(&f)], |p| std::fs::write(p, "w międzyczasie").unwrap()).unwrap();
        assert_eq!(text(&f), "w międzyczasie");
        assert_eq!((r.conflicts, r.complete), (vec![key(&f)], false));
    }

    #[test]
    fn a_change_made_by_a_later_reply_is_kept_when_an_earlier_one_is_undone() {
        let s = setup();
        let f = s.dir.join("a.txt");
        std::fs::write(&f, "A").unwrap();
        s.agent_writes("cp1", &f, "B");
        s.agent_writes("cp2", &f, "C");
        assert_eq!(s.restore("cp1", &[]).conflicts, vec![key(&f)]);
        assert_eq!(text(&f), "C");
        // Newest first: each undo is clean.
        assert!(s.restore("cp2", &[]).complete);
        assert_eq!(text(&f), "B");
        assert!(s.restore("cp1", &[]).complete);
        assert_eq!(text(&f), "A");
    }

    #[test]
    fn a_partly_failed_undo_reports_each_file_and_a_retry_leaves_the_done_ones_alone() {
        let s = setup();
        let (ok, locked) = (s.dir.join("a.txt"), s.dir.join("b.txt"));
        for f in [&ok, &locked] {
            std::fs::write(f, "A").unwrap();
            s.agent_writes("cp", f, "B");
        }
        let mut perms = std::fs::metadata(&locked).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&locked, perms.clone()).unwrap();

        let r = s.restore("cp", &[]);
        assert_eq!(r.restored, vec![key(&ok)]);
        assert_eq!(r.failed.iter().map(|f| f.path.clone()).collect::<Vec<_>>(), vec![key(&locked)]);
        assert!(!r.complete && !s.restored_flag("cp"));

        #[allow(clippy::permissions_set_readonly_false, reason = "a test file made writable again")]
        perms.set_readonly(false);
        std::fs::set_permissions(&locked, perms).unwrap();
        let r = s.restore("cp", &[]);
        assert_eq!(r.already, vec![key(&ok)], "not written again");
        assert_eq!(r.restored, vec![key(&locked)]);
        assert!(r.complete && s.restored_flag("cp"));
        assert!(s.db.restore_checkpoint(&s.session, "cp", &[]).is_err(), "only once");
    }

    #[test]
    fn a_record_from_before_this_version_needs_an_explicit_decision() {
        let s = setup();
        let f = s.dir.join("a.txt");
        std::fs::write(&f, "A").unwrap();
        s.db.backup_file(&s.session, "cp", &f).unwrap();
        std::fs::write(&f, "B").unwrap();
        // As stored by 1.6.1: no state after the reply.
        s.db.conn().execute("UPDATE checkpoint_files SET after_state = NULL, after_content = NULL", []).unwrap();
        assert_eq!(s.db.checkpoint_changes(&s.session, "cp").unwrap()[0].since, "unknown");
        assert_eq!(s.restore("cp", &[]).conflicts, vec![key(&f)]);
        assert_eq!(text(&f), "B");
        let r = s.restore("cp", &[&f]);
        assert_eq!(text(&f), "A");
        assert_eq!(r.copies.len(), 1);
    }

    #[test]
    fn a_single_file_changed_later_is_reverted_only_on_purpose() {
        let s = setup();
        let f = s.dir.join("a.txt");
        std::fs::write(&f, "A").unwrap();
        s.agent_writes("cp", &f, "B");
        std::fs::write(&f, "C").unwrap();
        let p = key(&f);
        let err = s.db.revert_file(&s.session, "cp", &p, false).unwrap_err();
        assert!(err.contains("później"), "{err}");
        assert_eq!(text(&f), "C");
        let done = s.db.revert_file(&s.session, "cp", &p, true).unwrap();
        assert_eq!((text(&f).as_str(), done.since.as_str()), ("A", "back"));
        assert_eq!(std::fs::read_to_string(done.copy.unwrap()).unwrap(), "C");
    }

    #[test]
    fn reverting_one_hunk_keeps_the_rest_as_the_agents_and_later_edits_block_it() {
        let s = setup();
        let f = s.dir.join("a.txt");
        std::fs::write(&f, "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\n").unwrap();
        s.agent_writes("cp", &f, "a\nB\nc\nd\ne\nf\ng\nh\ni\nJ\nk\n");
        let p = key(&f);
        let hunks = s.db.checkpoint_changes(&s.session, "cp").unwrap().remove(0).hunks;
        let after = s.db.revert_hunk(&s.session, "cp", &p, &hunks[1].header, false).unwrap();
        assert_eq!((after.hunks.len(), after.since.as_str()), (1, "clean"), "the rest is still the agent's");

        std::fs::write(&f, "a\nB\nc\nd\ne\nf\ng\nh\ni\nj\nk\nod użytkownika\n").unwrap();
        let err = s.db.revert_hunk(&s.session, "cp", &p, &after.hunks[0].header, false).unwrap_err();
        assert!(err.contains("później"), "{err}");
        let forced = s.db.revert_hunk(&s.session, "cp", &p, &after.hunks[0].header, true).unwrap();
        assert!(text(&f).ends_with("od użytkownika\n") && text(&f).starts_with("a\nb\n"), "{}", text(&f));
        assert!(forced.copy.is_some());
    }

    #[test]
    fn a_database_of_an_older_version_gets_the_new_columns_and_its_undo_asks() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("stara.db");
        let f = tmp.path().join("a.txt");
        std::fs::write(&f, "B").unwrap();
        {
            let c = rusqlite::Connection::open(&path).unwrap();
            c.execute_batch(
                "CREATE TABLE sessions (id TEXT PRIMARY KEY, title TEXT NOT NULL, created_at INTEGER NOT NULL,
                     updated_at INTEGER NOT NULL);
                 INSERT INTO sessions VALUES ('s', 't', 1, 1);
                 CREATE TABLE checkpoints (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, created_at INTEGER NOT NULL,
                     restored INTEGER NOT NULL DEFAULT 0);
                 INSERT INTO checkpoints VALUES ('cp', 's', 1, 0);
                 CREATE TABLE checkpoint_files (checkpoint_id TEXT NOT NULL, path TEXT NOT NULL,
                     existed INTEGER NOT NULL, content BLOB, PRIMARY KEY (checkpoint_id, path));",
            )
            .unwrap();
            c.execute("INSERT INTO checkpoint_files VALUES ('cp', ?1, 1, X'41')", [key(&f)]).unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(db.checkpoint_changes("s", "cp").unwrap()[0].since, "unknown");
        assert_eq!(db.restore_checkpoint("s", "cp", &[]).unwrap().conflicts, vec![key(&f)]);
        assert_eq!(text(&f), "B");
    }

    #[test]
    fn the_files_of_a_checkpoint_belong_to_its_session() {
        let s = setup();
        let f = s.dir.join("a.txt");
        s.agent_writes("cp", &f, "B");
        assert!(s.db.checkpoint_changes("inna", "cp").is_err());
        assert!(s.db.restore_checkpoint("inna", "cp", &[]).is_err());
        assert!(s.db.revert_file(&s.session, "cp", "C:/obcy.txt", false).is_err());
    }
}
