//! Artifact preview: HTML/SVG/Mermaid from a reply shown in a sandboxed frame.
//!
//! The page is served by the app's own `artifact` URI scheme, not as `srcdoc`: a
//! `srcdoc`/`data:`/`blob:` frame inherits the app's CSP (`script-src 'self'`), so
//! scripts in the preview would never run. Served this way the page gets its own
//! strict CSP ([`CSP`]): inline scripts and styles run, but nothing can be loaded
//! from or sent to the network, and the frame's `sandbox` (no `allow-same-origin`)
//! keeps it away from the app and its IPC.

use std::collections::VecDeque;

use crate::sync::LockExt;

/// How many previews are kept (oldest dropped first).
pub const MAX_ARTIFACTS: usize = 16;

/// Largest page accepted (bytes).
pub const MAX_BYTES: usize = 5 * 1024 * 1024;

/// Policy of a served preview: its own inline code and `data:`/`blob:` media only.
pub const CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
img-src data: blob:; font-src data:; media-src data: blob:; connect-src 'none'; frame-src 'none'; \
form-action 'none'; base-uri 'none'";

/// URI scheme name registered in `lib.rs`.
pub const SCHEME: &str = "artifact";

/// Address of a preview in the webview (WebView2 serves custom schemes as `http://<scheme>.localhost`).
pub fn url_for(id: &str) -> String {
    format!("http://{SCHEME}.localhost/{id}")
}

/// Pages waiting to be shown, by id.
#[derive(Default)]
pub struct ArtifactStore {
    inner: std::sync::Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    next: u64,
    pages: VecDeque<(String, String)>,
}

impl ArtifactStore {
    /// Keeps a page and returns its id.
    pub fn put(&self, html: String) -> Result<String, String> {
        if html.len() > MAX_BYTES {
            return Err(format!("Podgląd jest za duży (ponad {} MB).", MAX_BYTES / 1024 / 1024));
        }
        let mut inner = self.inner.lock_ok();
        inner.next += 1;
        let id = format!("a{}", inner.next);
        inner.pages.push_back((id.clone(), html));
        while inner.pages.len() > MAX_ARTIFACTS {
            inner.pages.pop_front();
        }
        Ok(id)
    }

    pub fn get(&self, id: &str) -> Option<String> {
        self.inner.lock_ok().pages.iter().find(|(k, _)| k == id).map(|(_, v)| v.clone())
    }
}

/// Answer of the `artifact` scheme for a request path like `/a3`.
pub fn serve(store: &ArtifactStore, path: &str) -> tauri::http::Response<Vec<u8>> {
    let id = path.trim_start_matches('/').split(['?', '#']).next().unwrap_or("");
    let builder = tauri::http::Response::builder()
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff");
    let response = match store.get(id) {
        Some(html) => builder
            .status(200)
            .header("Content-Type", "text/html; charset=utf-8")
            .header("Content-Security-Policy", CSP)
            .body(html.into_bytes()),
        None => builder
            .status(404)
            .header("Content-Type", "text/plain; charset=utf-8")
            .body(b"Podglad wygasl.".to_vec()),
    };
    response.unwrap_or_default()
}

/// File name for "Zapisz plik": `artefakt-<stamp>.<ext>` by the block's language.
pub fn file_name(kind: &str, stamp: &str) -> String {
    let ext = match kind.trim().to_ascii_lowercase().as_str() {
        "svg" => "svg",
        "mermaid" | "mmd" => "mmd",
        _ => "html",
    };
    format!("artefakt-{stamp}.{ext}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header<'a>(r: &'a tauri::http::Response<Vec<u8>>, name: &str) -> &'a str {
        r.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("")
    }

    #[test]
    fn a_stored_page_is_served_with_its_own_strict_policy() {
        let store = ArtifactStore::default();
        let id = store.put("<h1>Hej</h1>".into()).unwrap();
        let r = serve(&store, &format!("/{id}"));
        assert_eq!(r.status(), 200);
        assert_eq!(r.body(), b"<h1>Hej</h1>");
        assert!(header(&r, "Content-Type").starts_with("text/html"));
        let csp = header(&r, "Content-Security-Policy");
        assert!(csp.contains("default-src 'none'"));
        assert!(csp.contains("connect-src 'none'"));
        assert!(csp.contains("script-src 'unsafe-inline'"));
        assert!(!csp.contains("'self'"), "the preview must not load anything from the app");
        assert_eq!(header(&r, "Cache-Control"), "no-store");
    }

    #[test]
    fn an_unknown_or_expired_id_is_not_found() {
        let store = ArtifactStore::default();
        assert_eq!(serve(&store, "/a99").status(), 404);
        assert_eq!(serve(&store, "/").status(), 404);
        let first = store.put("1".into()).unwrap();
        for _ in 0..MAX_ARTIFACTS {
            store.put("x".into()).unwrap();
        }
        assert_eq!(serve(&store, &format!("/{first}")).status(), 404);
    }

    #[test]
    fn a_query_after_the_id_is_ignored() {
        let store = ArtifactStore::default();
        let id = store.put("ok".into()).unwrap();
        assert_eq!(serve(&store, &format!("/{id}?r=2")).status(), 200);
    }

    #[test]
    fn ids_are_unique_and_the_url_uses_the_webview_form() {
        let store = ArtifactStore::default();
        let a = store.put("a".into()).unwrap();
        let b = store.put("b".into()).unwrap();
        assert_ne!(a, b);
        assert_eq!(url_for("a1"), "http://artifact.localhost/a1");
    }

    #[test]
    fn a_page_over_the_limit_is_refused() {
        let store = ArtifactStore::default();
        assert!(store.put("x".repeat(MAX_BYTES + 1)).is_err());
    }

    #[test]
    fn the_file_name_follows_the_kind() {
        assert_eq!(file_name("html", "2026-12-07-1200"), "artefakt-2026-12-07-1200.html");
        assert_eq!(file_name("SVG", "s"), "artefakt-s.svg");
        assert_eq!(file_name("mermaid", "s"), "artefakt-s.mmd");
        assert_eq!(file_name("", "s"), "artefakt-s.html");
    }
}
