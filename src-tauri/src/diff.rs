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
}

/// Unified diff of two texts (2 lines of context), capped at `max_lines`.
pub fn unified(before: &str, after: &str, max_lines: usize) -> String {
    let diff = similar::TextDiff::from_lines(before, after);
    let text = diff.unified_diff().context_radius(2).to_string();
    let mut lines: Vec<&str> = text.lines().collect();
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        lines.push("… (diff skrócony)");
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
    let mut change = FileChange { path: path.to_string(), status: status.into(), added: 0, removed: 0, diff: None };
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
    change
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_modified_file_counts_its_lines_and_shows_a_diff() {
        let c = file_change("C:/a.sql", Some(b"SELECT 1\nFROM a\nLIMIT 1\n"), Some(b"SELECT 1\nFROM b\nWHERE x\nLIMIT 1\n"));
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

    #[test]
    fn long_diffs_are_capped() {
        let after = "x\n".repeat(1000);
        let d = unified("", &after, 50);
        assert_eq!(d.lines().count(), 51);
        assert!(d.ends_with("… (diff skrócony)"));
    }
}
