//! A session as a Markdown document (export from the sidebar).

use crate::db::{Message, Session};

/// The conversation as Markdown: user and assistant turns, reasoning folded in
/// `<details>`, tool calls with their output, attached files by name.
pub fn session_markdown(session: &Session, messages: &[Message], exported_at: &str) -> String {
    let mut out = format!("# {}\n\n_{}_\n", session.title.trim(), tr!("export.header", when = exported_at));
    for m in messages {
        match m.role.as_str() {
            "user" => {
                out.push_str(&format!("\n## {}\n\n", tr!("export.user")));
                out.push_str(m.content.trim());
                out.push('\n');
                if !m.attachments.is_empty() {
                    let names: Vec<_> = m.attachments.iter().map(|a| format!("`{}`", a.name)).collect();
                    out.push_str(&format!("\n{}\n", tr!("export.attachments", names = names.join(", "))));
                }
            }
            "assistant" => {
                if m.content.trim().is_empty() && m.reasoning.as_deref().unwrap_or("").trim().is_empty() {
                    continue; // a turn that only asked for tools
                }
                let speaker = m.model.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| tr!("export.assistant"));
                out.push_str(&format!("\n## {speaker}\n\n"));
                if let Some(r) = m.reasoning.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
                    let summary = tr!("export.reasoning");
                    out.push_str(&format!("<details><summary>{summary}</summary>\n\n{r}\n\n</details>\n\n"));
                }
                out.push_str(m.content.trim());
                if m.cancelled {
                    out.push_str(&format!("\n\n_({})_", tr!("export.stopped")));
                }
                out.push('\n');
            }
            "tool" => {
                let name = m.tool_name.clone().unwrap_or_else(|| tr!("export.tool-unnamed"));
                let flag = if m.is_error != 0 { format!(" ({})", tr!("export.error")) } else { String::new() };
                let heading = tr!("export.tool", name = format!("`{name}`"));
                out.push_str(&format!("\n**{heading}**{flag}\n\n{}\n", fenced(m.content.trim())));
            }
            _ => {}
        }
    }
    out
}

/// A code fence longer than any backtick run inside, so the output cannot break out.
fn fenced(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    format!("{fence}\n{text}\n{fence}")
}

/// A file name from the session title (Windows-safe, short).
/// The user's Downloads folder (the data folder when there is none).
pub fn downloads_dir() -> std::path::PathBuf {
    std::env::var_os("USERPROFILE")
        .map(|home| std::path::PathBuf::from(home).join("Downloads"))
        .filter(|d| d.is_dir())
        .unwrap_or_else(crate::data_dir)
}

pub fn file_name(title: &str, date: &str) -> String {
    let clean: String =
        title.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { ' ' }).collect();
    let words: Vec<_> = clean.split_whitespace().collect();
    let mut base = words.join("-");
    if base.is_empty() {
        base = tr!("export.file-name");
    }
    let base: String = base.chars().take(60).collect();
    format!("lLLM-{base}-{date}.md")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attachments::AttachmentInfo;

    fn m(role: &str, content: &str) -> Message {
        Message {
            id: 0,
            role: role.into(),
            content: content.into(),
            tool_calls: None,
            tool_call_id: None,
            tool_name: None,
            is_error: 0,
            timestamp: 0,
            cancelled: false,
            reasoning: None,
            reasoning_ms: None,
            model: None,
            attachments: Vec::new(),
            stats: None,
            checkpoint: None,
            context: None,
            context_files: Vec::new(),
        }
    }

    #[test]
    fn a_conversation_becomes_markdown() {
        let session = Session {
            id: "s".into(),
            title: "Indeksy SQL".into(),
            created_at: 0,
            updated_at: 0,
            project_dir: None,
            model: None,
            agent: None,
            assistant: None,
            read_only: false,
            pinned_at: None,
            ..Default::default()
        };
        let mut user = m("user", "Jak działa indeks?");
        user.attachments.push(AttachmentInfo {
            id: 1,
            name: "schemat.sql".into(),
            mime: "text/plain".into(),
            kind: "text".into(),
            size: 10,
            chars: 10,
            truncated: false,
            excerpted: false,
        });
        let tool_turn = m("assistant", "");
        let mut tool = m("tool", "wynik ``` z płotkiem");
        tool.tool_name = Some("read_file".into());
        let mut answer = m("assistant", "Przyspiesza wyszukiwanie.");
        answer.model = Some("qwen3".into());
        answer.reasoning = Some("Sprawdzam plik.".into());

        let md = session_markdown(&session, &[user, tool_turn, tool, answer], "2026-12-04 10:00");
        assert_eq!(
            md,
            "# Indeksy SQL\n\n_Eksport z lLLM · 2026-12-04 10:00_\n\
             \n## Użytkownik\n\nJak działa indeks?\n\nZałączniki: `schemat.sql`\n\
             \n**Narzędzie `read_file`**\n\n````\nwynik ``` z płotkiem\n````\n\
             \n## qwen3\n\n<details><summary>Rozumowanie</summary>\n\nSprawdzam plik.\n\n</details>\n\nPrzyspiesza wyszukiwanie.\n"
        );
        let mut cut = m("assistant", "Pół");
        cut.cancelled = true;
        let mut failed = m("tool", "x");
        failed.is_error = 1;
        let en = crate::i18n::with_language("en", || session_markdown(&session, &[m("user", "Hi"), failed, cut], "d"));
        assert_eq!(
            en,
            "# Indeksy SQL\n\n_Exported from lLLM · d_\n\n## User\n\nHi\n\n**Tool `tool`** (error)\n\n```\nx\n```\n\n## Assistant\n\nPół\n\n_(reply stopped)_\n"
        );
    }

    #[test]
    fn file_names_are_safe() {
        assert_eq!(file_name("Jak działa: indeks?", "2026-12-04"), "lLLM-Jak-działa-indeks-2026-12-04.md");
        assert_eq!(file_name("***", "d"), "lLLM-rozmowa-d.md");
        assert_eq!(crate::i18n::with_language("en", || file_name("***", "d")), "lLLM-conversation-d.md");
    }
}
