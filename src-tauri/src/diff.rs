//! What an agent reply changed in files: the backed-up original against the file now.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Longest diff shown (lines); the rest is cut with a note.
pub const MAX_DIFF_LINES: usize = 400;

/// One file of a checkpoint ("Pokaż zmiany" under the reply).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FileChange {
    pub path: String,
    /// `created` | `modified` | `deleted` | `unchanged`
    pub status: String,
    pub added: u32,
    pub removed: u32,
    /// Unified diff; `None` for binary files.
    pub diff: Option<String>,
    /// The diff in hunks, each kept or reverted on its own (empty for binary/unchanged files).
    pub hunks: Vec<DiffHunk>,
    /// What happened since the reply (`undo::Since`): `clean` | `later` | `back` | `unknown`;
    /// empty when not known here.
    #[serde(default)]
    pub since: String,
    /// When changed later: what changed after the agent (what it left → the file now).
    #[serde(default)]
    pub later: Option<String>,
    /// A copy of the current content kept before a forced undo wrote over it.
    #[serde(default)]
    pub copy: Option<String>,
}

/// One hunk of a file's diff ("Zachowaj" / "Cofnij" in "Pokaż zmiany").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DiffHunk {
    /// `@@ -a,b +c,d @@` — also its id when reverting it.
    pub header: String,
    /// The hunk as unified diff text, header line first.
    pub diff: String,
    pub added: u32,
    pub removed: u32,
}

/// Most hunks listed for one file.
pub const MAX_HUNKS: usize = 200;
const CONTEXT: usize = 2;

/// The hunks of `before` → `after` (2 lines of context, like `unified`).
pub fn hunks(before: &str, after: &str) -> Vec<DiffHunk> {
    let diff = similar::TextDiff::from_lines(before, after);
    let mut unified = diff.unified_diff();
    unified.context_radius(CONTEXT);
    unified
        .iter_hunks()
        .take(MAX_HUNKS)
        .map(|h| {
            let (mut added, mut removed) = (0, 0);
            for c in h.iter_changes() {
                match c.tag() {
                    similar::ChangeTag::Insert => added += 1,
                    similar::ChangeTag::Delete => removed += 1,
                    similar::ChangeTag::Equal => {}
                }
            }
            DiffHunk { header: h.header().to_string(), diff: h.to_string(), added, removed }
        })
        .collect()
}

/// `after` with the hunk `header` put back as it was in `before`; `None` when there is no such hunk
/// (the file changed since the list was shown).
pub fn revert_hunk(before: &str, after: &str, header: &str) -> Option<String> {
    let diff = similar::TextDiff::from_lines(before, after);
    let mut unified = diff.unified_diff();
    unified.context_radius(CONTEXT);
    let hunk = unified.iter_hunks().find(|h| h.header().to_string() == header)?;
    let target = hunk.ops().to_vec();
    let mut out = String::with_capacity(after.len());
    for op in diff.ops() {
        let reverted = op.tag() != similar::DiffTag::Equal && target.contains(op);
        if reverted {
            op.old_range().filter_map(|i| diff.old_slice(i)).for_each(|l| out.push_str(l));
        } else {
            op.new_range().filter_map(|i| diff.new_slice(i)).for_each(|l| out.push_str(l));
        }
    }
    Some(out)
}

/// Unified diff of two texts (2 lines of context), capped at `max_lines`.
pub fn unified(before: &str, after: &str, max_lines: usize) -> String {
    let diff = similar::TextDiff::from_lines(before, after);
    let text = diff.unified_diff().context_radius(2).to_string();
    let cut_note = format!("… ({})", tr!("diff.cut"));
    let mut lines: Vec<&str> = text.lines().collect();
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        lines.push(&cut_note);
    }
    lines.join("\n")
}

fn text_of(bytes: Option<&[u8]>) -> Option<Option<&str>> {
    match bytes {
        None => Some(None),
        Some(b) if b.contains(&0) => None,
        Some(b) => std::str::from_utf8(b).ok().map(Some),
    }
}

/// `before` = the backup (`None`: the file did not exist), `after` = the file now (`None`: gone).
pub fn file_change(path: &str, before: Option<&[u8]>, after: Option<&[u8]>) -> FileChange {
    let status = match (before, after) {
        (None, None) => "unchanged",
        (None, Some(_)) => "created",
        (Some(_), None) => "deleted",
        (Some(a), Some(b)) if a == b => "unchanged",
        _ => "modified",
    };
    let mut change = FileChange {
        path: path.to_string(),
        status: status.into(),
        added: 0,
        removed: 0,
        diff: None,
        hunks: Vec::new(),
        since: String::new(),
        later: None,
        copy: None,
    };
    if status == "unchanged" {
        return change;
    }
    let (Some(old), Some(new)) = (text_of(before), text_of(after)) else { return change };
    let (old, new) = (old.unwrap_or(""), new.unwrap_or(""));
    for op in similar::TextDiff::from_lines(old, new).iter_all_changes() {
        match op.tag() {
            similar::ChangeTag::Insert => change.added += 1,
            similar::ChangeTag::Delete => change.removed += 1,
            similar::ChangeTag::Equal => {}
        }
    }
    change.diff = Some(unified(old, new, MAX_DIFF_LINES));
    change.hunks = hunks(old, new);
    change
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_modified_file_counts_its_lines_and_shows_a_diff() {
        let c = file_change(
            "C:/a.sql",
            Some(b"SELECT 1\nFROM a\nLIMIT 1\n"),
            Some(b"SELECT 1\nFROM b\nWHERE x\nLIMIT 1\n"),
        );
        assert_eq!((c.status.as_str(), c.added, c.removed), ("modified", 2, 1));
        let d = c.diff.unwrap();
        assert!(d.contains("\n-FROM a\n+FROM b\n+WHERE x\n"), "{d}");
        assert!(d.starts_with("@@"), "no ---/+++ header: {d}");
    }

    #[test]
    fn created_deleted_and_unchanged_files() {
        let c = file_change("n.md", None, Some(b"# T\ntekst\n"));
        assert_eq!((c.status.as_str(), c.added, c.removed), ("created", 2, 0));
        let c = file_change("n.md", Some(b"a\nb\n"), None);
        assert_eq!((c.status.as_str(), c.added, c.removed), ("deleted", 0, 2));
        let c = file_change("n.md", Some(b"a\n"), Some(b"a\n"));
        assert_eq!((c.status.as_str(), c.diff), ("unchanged", None));
        let c = file_change("n.md", None, None);
        assert_eq!(c.status, "unchanged", "created and removed again");
    }

    #[test]
    fn binary_files_have_no_diff() {
        let c = file_change("x.png", Some(&[0x89, 0x50, 0, 1]), Some(&[0x89, 0x50, 0, 2]));
        assert_eq!((c.status.as_str(), c.diff), ("modified", None));
    }

    const OLD: &str = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\n";
    const NEW: &str = "a\nB\nc\nd\ne\nf\ng\nh\ni\nJ\nJ2\nk\n";

    #[test]
    fn a_diff_splits_into_hunks_with_their_own_counts() {
        let hs = hunks(OLD, NEW);
        assert_eq!(hs.len(), 2, "{hs:?}");
        assert_eq!(hs[0].header, "@@ -1,4 +1,4 @@");
        assert_eq!((hs[0].added, hs[0].removed), (1, 1));
        assert!(hs[0].diff.starts_with("@@ -1,4 +1,4 @@\n a\n-b\n+B\n"), "{}", hs[0].diff);
        assert_eq!((hs[1].added, hs[1].removed), (2, 1));
        let c = file_change("x.txt", Some(OLD.as_bytes()), Some(NEW.as_bytes()));
        assert_eq!(c.hunks, hs, "a file change carries its hunks");
    }

    #[test]
    fn reverting_one_hunk_keeps_the_others() {
        let hs = hunks(OLD, NEW);
        let back = revert_hunk(OLD, NEW, &hs[1].header).unwrap();
        assert_eq!(back, "a\nB\nc\nd\ne\nf\ng\nh\ni\nj\nk\n");
        let back = revert_hunk(OLD, NEW, &hs[0].header).unwrap();
        assert_eq!(back, "a\nb\nc\nd\ne\nf\ng\nh\ni\nJ\nJ2\nk\n");
        assert_eq!(revert_hunk(OLD, NEW, "@@ -9,9 +9,9 @@"), None, "a hunk that is not there");
    }

    #[test]
    fn windows_line_endings_survive_a_revert() {
        let old = "a\r\nb\r\nc\r\n";
        let new = "a\r\nX\r\nc\r\n";
        let h = &hunks(old, new)[0];
        assert_eq!(revert_hunk(old, new, &h.header).unwrap(), old);
    }

    #[test]
    fn long_diffs_are_capped() {
        let after = "x\n".repeat(1000);
        let d = unified("", &after, 50);
        assert_eq!(d.lines().count(), 51);
        assert!(d.ends_with("… (diff skrócony)"));
    }
}
