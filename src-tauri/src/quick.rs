//! Quick ask and the tray (mockup `Szybkie pytanie v15`): a system-wide shortcut
//! (`settings.quick_ask_shortcut`) shows a small always-on-top window (`QUICK_LABEL`, the same page
//! with `?quick`); its question goes to the main window as a new chat (`events::QUICK_ASK`). The tray
//! icon (`settings.tray`) offers Pokaż lLLM / Nowa rozmowa / Szybkie pytanie / Zakończ; with
//! `settings.close_to_tray` closing the main window only hides it. `apply` (at start and after every
//! settings save) registers the shortcut and adds, refreshes or removes the tray icon.

use crate::config::AppSettings;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri_plugin_global_shortcut::Shortcut;

use crate::ipc::{events, QuickAskPayload};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// Registers the shortcut and adds, refreshes or removes the tray icon for `settings`.
pub fn apply<R: Runtime>(app: &AppHandle<R>, settings: &AppSettings) -> Result<(), String> {
    let tray = if settings.tray {
        set_tray(app, settings)
    } else {
        let _ = app.remove_tray_by_id(TRAY_ID);
        Ok(())
    };
    let shortcuts = app.global_shortcut();
    let _ = shortcuts.unregister_all();
    let shortcut = match parse_shortcut(&settings.quick_ask_shortcut)? {
        Some(s) => shortcuts.register(s).map_err(|e| {
            log::warn!("shortcut {}: {e}", settings.quick_ask_shortcut.trim());
            taken_message(&settings.quick_ask_shortcut)
        }),
        None => Ok(()),
    };
    tray.and(shortcut)
}

/// The global shortcut was pressed: show the quick-ask window, or hide it when it is in front.
pub fn on_shortcut<R: Runtime>(app: &AppHandle<R>, state: ShortcutState) {
    if state != ShortcutState::Pressed {
        return;
    }
    if let Some(w) = app.get_webview_window(QUICK_LABEL) {
        if w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false) {
            let _ = w.hide();
            return;
        }
    }
    show_quick(app);
}

/// Shows the quick-ask window (built on first use) in the middle of the screen, focused.
pub fn show_quick<R: Runtime>(app: &AppHandle<R>) {
    let window = match app.get_webview_window(QUICK_LABEL) {
        Some(w) => w,
        None => match WebviewWindowBuilder::new(app, QUICK_LABEL, WebviewUrl::App("index.html?quick".into()))
            .title(tr!("quick.window-title"))
            .inner_size(QUICK_SIZE.0, QUICK_SIZE.1)
            .resizable(false)
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .visible(false)
            .enable_clipboard_access()
            .center()
            .build()
        {
            Ok(w) => w,
            Err(e) => {
                log::warn!("quick-ask window: {e}");
                return;
            }
        },
    };
    let _ = window.center();
    let _ = window.show();
    let _ = window.set_focus();
}

/// Brings the main window to the front (also from the tray).
pub fn show_main<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = app.get_webview_window(MAIN_LABEL) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn set_tray<R: Runtime>(app: &AppHandle<R>, settings: &AppSettings) -> Result<(), String> {
    let menu = tray_menu(app, settings).map_err(|e| e.to_string())?;
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        return tray.set_menu(Some(menu)).map_err(|e| e.to_string());
    }
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("lLLM")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match MenuAction::from_id(event.id().as_ref()) {
            Some(MenuAction::Show) => show_main(app),
            Some(MenuAction::NewChat) => {
                show_main(app);
                let _ = app.emit_to(MAIN_LABEL, events::NEW_CHAT, ());
            }
            Some(MenuAction::Quick) => show_quick(app),
            Some(MenuAction::Quit) => app.exit(0),
            None => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app).map(|_| ()).map_err(|e| e.to_string())
}

fn tray_menu<R: Runtime>(app: &AppHandle<R>, settings: &AppSettings) -> tauri::Result<Menu<R>> {
    let item = |a: MenuAction, accelerator: Option<&str>| MenuItem::with_id(app, a.id(), a.label(), true, accelerator);
    let shortcut = settings.quick_ask_shortcut.trim();
    let quick_key = (!shortcut.is_empty() && parse_shortcut(shortcut).is_ok()).then_some(shortcut);
    Menu::with_items(
        app,
        &[
            &item(MenuAction::Show, None)?,
            &item(MenuAction::NewChat, None)?,
            &item(MenuAction::Quick, quick_key)?,
            &PredefinedMenuItem::separator(app)?,
            &item(MenuAction::Quit, None)?,
        ],
    )
}

/// Quick-ask window: the question goes to the main window as a new chat.
#[tauri::command]
pub fn quick_ask(app: AppHandle, text: String) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(QUICK_LABEL) {
        let _ = w.hide();
    }
    show_main(&app);
    app.emit_to(MAIN_LABEL, events::QUICK_ASK, QuickAskPayload { text }).map_err(|e| e.to_string())
}

/// The main window starts hidden (`visible: false` in tauri.conf.json): the window-state plugin
/// moves it to where it was while nobody sees it, and it is shown once the app has drawn its first
/// frame — no white window in the middle of the screen jumping to its place. `REVEAL_FALLBACK`
/// shows it anyway if the page never says so.
static REVEALED: AtomicBool = AtomicBool::new(false);
pub const REVEAL_FALLBACK: Duration = Duration::from_secs(3);

/// True only the first time it is asked for this flag.
fn first_time(flag: &AtomicBool) -> bool {
    !flag.swap(true, Ordering::SeqCst)
}

/// Shows the main window the first time it is called; later calls do nothing (no focus stealing).
pub fn reveal_main<R: Runtime>(app: &AppHandle<R>) {
    if first_time(&REVEALED) {
        show_main(app);
    }
}

/// The app has drawn its first frame.
#[tauri::command]
pub fn window_ready(app: AppHandle) {
    reveal_main(&app);
}

/// Quick-ask window: Esc.
#[tauri::command]
pub fn hide_quick_ask(app: AppHandle) {
    if let Some(w) = app.get_webview_window(QUICK_LABEL) {
        let _ = w.hide();
    }
}

pub const MAIN_LABEL: &str = "main";
pub const QUICK_LABEL: &str = "quick";
pub const TRAY_ID: &str = "lllm";
/// Size of the quick-ask window (logical pixels).
pub const QUICK_SIZE: (f64, f64) = (640.0, 118.0);

/// Entries of the tray menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    Show,
    NewChat,
    Quick,
    Quit,
}

impl MenuAction {
    pub const ALL: [MenuAction; 4] = [MenuAction::Show, MenuAction::NewChat, MenuAction::Quick, MenuAction::Quit];

    pub fn id(self) -> &'static str {
        match self {
            MenuAction::Show => "show",
            MenuAction::NewChat => "new-chat",
            MenuAction::Quick => "quick",
            MenuAction::Quit => "quit",
        }
    }

    pub fn label(self) -> String {
        match self {
            MenuAction::Show => tr!("tray.show"),
            MenuAction::NewChat => tr!("tray.new-chat"),
            MenuAction::Quick => tr!("tray.quick"),
            MenuAction::Quit => tr!("tray.quit"),
        }
    }

    pub fn from_id(id: &str) -> Option<MenuAction> {
        MenuAction::ALL.into_iter().find(|a| a.id() == id)
    }
}

/// The shortcut to register: `None` when the field is empty, an error (in Polish, for the UI)
/// when the text is not a shortcut.
pub fn parse_shortcut(text: &str) -> Result<Option<Shortcut>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    text.parse::<Shortcut>().map(Some).map_err(|_| tr!("quick.not-a-shortcut", text))
}

/// Windows gives a global shortcut to one program only (Claude Desktop, for one, takes Ctrl+Alt+Space).
pub fn taken_message(shortcut: &str) -> String {
    tr!("quick.shortcut-taken", shortcut = shortcut.trim())
}

/// Closing the main window only hides it (there must be a tray icon to bring it back).
pub fn hides_on_close(settings: &AppSettings) -> bool {
    settings.tray && settings.close_to_tray
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_main_window_is_shown_once() {
        let flag = AtomicBool::new(false);
        assert!(first_time(&flag));
        assert!(!first_time(&flag), "a second call (the fallback after the page said so) does nothing");
    }

    #[test]
    fn shortcuts_parse_and_an_empty_field_means_none() {
        assert!(parse_shortcut("Ctrl+Alt+Space").unwrap().is_some());
        assert!(parse_shortcut(" ctrl+shift+L ").unwrap().is_some(), "case and spaces do not matter");
        assert!(parse_shortcut("").unwrap().is_none());
        assert!(parse_shortcut("   ").unwrap().is_none());
        let err = parse_shortcut("Ctrl+Nic").unwrap_err();
        assert!(err.contains("Ctrl+Nic") && err.contains("nie jest skrótem"), "{err}");
    }

    #[test]
    fn the_default_shortcut_parses_and_avoids_polish_altgr_letters_and_claude_desktop() {
        let default = crate::config::DEFAULT_QUICK_ASK;
        assert!(parse_shortcut(default).unwrap().is_some());
        // AltGr = Ctrl+Alt on a Polish keyboard: Ctrl+Alt+<letter> must not steal ą ć ę ł ń ó ś ź ż.
        let key = default.rsplit('+').next().unwrap().to_ascii_uppercase();
        assert!(!["A", "C", "E", "L", "N", "O", "S", "X", "Z"].contains(&key.as_str()), "{default}");
        assert_ne!(default, "Ctrl+Alt+Space", "Claude Desktop uses it");
    }

    #[test]
    fn a_taken_shortcut_gets_a_plain_message() {
        let m = taken_message(" Ctrl+Alt+Space ");
        assert_eq!(
            m,
            "skrót Ctrl+Alt+Space zajmuje już inny program (np. Claude Desktop) — wpisz inny w Ustawienia → Interfejs"
        );
    }

    #[test]
    fn closing_hides_only_with_the_tray_icon_on() {
        let mut s = AppSettings::default();
        assert!(!hides_on_close(&s), "default: closing quits");
        s.close_to_tray = true;
        assert!(hides_on_close(&s));
        s.tray = false;
        assert!(!hides_on_close(&s), "no icon to bring the window back");
    }

    #[test]
    fn tray_menu_ids_round_trip() {
        for a in MenuAction::ALL {
            assert_eq!(MenuAction::from_id(a.id()), Some(a));
        }
        assert_eq!(MenuAction::from_id("nope"), None);
        assert_eq!(MenuAction::Quit.label(), "Zakończ");
        let en: Vec<String> = crate::i18n::with_language("en", || MenuAction::ALL.map(|a| a.label()).to_vec());
        assert_eq!(en, ["Show lLLM", "New chat", "Quick question", "Quit"]);
    }
}
