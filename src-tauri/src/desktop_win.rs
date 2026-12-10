//! The Windows desktop for `desktop.rs`: top-level windows (`EnumWindows`), pictures
//! (`PrintWindow`, the screen by `BitBlt`), mouse and keyboard (`SendInput`) and controls
//! (UI Automation). Coordinates are physical pixels: Tauri makes the process per-monitor DPI aware.
//! The small pure helpers below are tested on every system; the Win32 calls are not unit-tested.

// The pure helpers are only called by the Win32 code but tested on every system.
#![cfg_attr(not(windows), allow(dead_code))]

use crate::desktop::Desktop;
use std::sync::Arc;

/// One keyboard event pair of `type_text`: a Unicode character, or a virtual key (Enter, Tab).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stroke {
    Unicode(u16),
    Key(u16),
}

const VK_RETURN: u16 = 0x0D;
const VK_TAB: u16 = 0x09;

/// Text → strokes: new lines (`\n`, `\r\n`, `\r`) press Enter, tabs press Tab, everything else
/// goes as UTF-16 units (characters outside the BMP as two surrogates).
pub fn strokes(text: &str) -> Vec<Stroke> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push(Stroke::Key(VK_RETURN));
            }
            '\n' => out.push(Stroke::Key(VK_RETURN)),
            '\t' => out.push(Stroke::Key(VK_TAB)),
            c => {
                let mut units = [0u16; 2];
                out.extend(c.encode_utf16(&mut units).iter().map(|u| Stroke::Unicode(*u)));
            }
        }
    }
    out
}

/// Keys that need `KEYEVENTF_EXTENDEDKEY` (otherwise the numeric keypad versions are pressed).
pub fn is_extended(vk: u16) -> bool {
    matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B | 0x5C)
}

/// Mouse-wheel data for `notches` (positive = down, as in `Desktop::scroll`; Windows' positive = up).
pub fn wheel_data(notches: i32) -> i32 {
    -notches * 120
}

/// Program file name of a full image path, lower case (`C:\…\Notepad.exe` → `notepad.exe`).
pub fn app_of(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_lowercase()
}

/// GDI pixels (BGRA, alpha undefined) → RGBA, opaque.
pub fn bgra_to_rgba(mut pixels: Vec<u8>) -> Vec<u8> {
    for px in pixels.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
        px[3] = 255;
    }
    pixels
}

#[cfg(windows)]
pub fn system() -> Arc<dyn Desktop> {
    Arc::new(win::Windows)
}

#[cfg(not(windows))]
pub fn system() -> Arc<dyn Desktop> {
    Arc::new(other::Unsupported)
}

#[cfg(not(windows))]
mod other {
    use crate::desktop::{Button, Desktop, Element, Rect, WindowInfo};

    pub struct Unsupported;

    impl Desktop for Unsupported {
        fn windows(&self) -> Result<Vec<WindowInfo>, String> {
            Err(tr!("desktop.unsupported"))
        }
        fn focus(&self, _id: isize) -> Result<(), String> {
            Err(tr!("desktop.unsupported"))
        }
        fn capture(&self, _window: Option<isize>) -> Result<(image::RgbaImage, Rect), String> {
            Err(tr!("desktop.unsupported"))
        }
        fn elements(&self, _id: isize) -> Result<Vec<Element>, String> {
            Err(tr!("desktop.unsupported"))
        }
        fn click(&self, _x: i32, _y: i32, _button: Button, _double: bool) -> Result<(), String> {
            Err(tr!("desktop.unsupported"))
        }
        fn type_text(&self, _text: &str) -> Result<(), String> {
            Err(tr!("desktop.unsupported"))
        }
        fn keys(&self, _keys: &[u16]) -> Result<(), String> {
            Err(tr!("desktop.unsupported"))
        }
        fn scroll(&self, _x: i32, _y: i32, _notches: i32) -> Result<(), String> {
            Err(tr!("desktop.unsupported"))
        }
    }
}

#[cfg(windows)]
mod win {
    use super::{app_of, bgra_to_rgba, is_extended, strokes, wheel_data, Stroke};
    use crate::desktop::{role_name, Button, Desktop, Element, Rect, WindowInfo, MAX_ELEMENTS};
    use std::time::Duration;
    use windows::core::{BOOL, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC,
        SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC, SRCCOPY,
    };
    use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_BoundingRectanglePropertyId,
        UIA_ControlTypePropertyId, UIA_IsOffscreenPropertyId, UIA_NamePropertyId,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS,
        KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, MOUSEEVENTF_LEFTDOWN,
        MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
        MOUSEEVENTF_WHEEL, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetSystemMetrics, GetWindowLongW, GetWindowRect, GetWindowTextLengthW,
        GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetCursorPos, SetForegroundWindow,
        ShowWindow, GWL_EXSTYLE, SM_CXSCREEN, SM_CYSCREEN, SW_RESTORE, WS_EX_TOOLWINDOW,
    };

    /// `PW_RENDERFULLCONTENT`: also windows drawn by DirectX/Chromium.
    const RENDER_FULL: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);
    /// Pause after focusing/clicking so the program reacts before the next step.
    const SETTLE: Duration = Duration::from_millis(120);
    /// Units per `SendInput` batch while typing (some programs drop input sent all at once).
    const TYPE_BATCH: usize = 64;

    pub struct Windows;

    fn hwnd(id: isize) -> HWND {
        HWND(id as *mut _)
    }

    fn rect_of(r: RECT) -> Rect {
        Rect { left: r.left, top: r.top, width: r.right - r.left, height: r.bottom - r.top }
    }

    fn title(h: HWND) -> String {
        // SAFETY: plain Win32 calls on a window handle; the buffer outlives the call.
        unsafe {
            let len = GetWindowTextLengthW(h);
            if len <= 0 {
                return String::new();
            }
            let mut buf = vec![0u16; len as usize + 1];
            let n = GetWindowTextW(h, &mut buf);
            String::from_utf16_lossy(&buf[..n.max(0) as usize])
        }
    }

    /// A process handle that closes itself.
    struct Process(HANDLE);

    impl Drop for Process {
        fn drop(&mut self) {
            // SAFETY: the handle came from OpenProcess/OpenProcessToken and is closed once.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    fn process_of(h: HWND) -> Option<Process> {
        let mut pid = 0u32;
        // SAFETY: pid is a valid out pointer; the handle is wrapped so it gets closed.
        unsafe {
            GetWindowThreadProcessId(h, Some(&mut pid));
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok().map(Process)
        }
    }

    fn app_name(h: HWND) -> String {
        let Some(process) = process_of(h) else { return String::new() };
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        // SAFETY: buf holds `size` units; the call writes at most that many.
        let ok =
            unsafe { QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut size) };
        if ok.is_err() {
            return String::new();
        }
        app_of(&String::from_utf16_lossy(&buf[..size as usize]))
    }

    /// Whether a process runs elevated (administrator). Input from a normal process does not reach
    /// it (UIPI) and Windows does not report that, so it is checked up front.
    fn is_elevated(process: HANDLE) -> bool {
        let mut token = HANDLE::default();
        // SAFETY: token is closed by `Process`; the buffer has the size passed in.
        unsafe {
            if OpenProcessToken(process, TOKEN_QUERY, &mut token).is_err() {
                return false;
            }
            let token = Process(token);
            let mut elevation = TOKEN_ELEVATION::default();
            let mut size = 0u32;
            GetTokenInformation(
                token.0,
                TokenElevation,
                Some(&mut elevation as *mut _ as *mut _),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut size,
            )
            .is_ok()
                && elevation.TokenIsElevated != 0
        }
    }

    fn is_listed(h: HWND) -> bool {
        // SAFETY: read-only queries of a window handle from EnumWindows.
        unsafe {
            if !IsWindowVisible(h).as_bool() || GetWindowTextLengthW(h) == 0 {
                return false;
            }
            if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
                return false;
            }
            // Cloaked = hidden by the shell (other virtual desktop, suspended store app).
            let mut cloaked = 0u32;
            let got = DwmGetWindowAttribute(
                h,
                DWMWA_CLOAKED,
                &mut cloaked as *mut _ as *mut _,
                std::mem::size_of::<u32>() as u32,
            );
            got.is_err() || cloaked == 0
        }
    }

    unsafe extern "system" fn collect(h: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `&mut Vec<HWND>` passed by `windows()` for the length of EnumWindows.
        let list = unsafe { &mut *(data.0 as *mut Vec<HWND>) };
        if is_listed(h) {
            list.push(h);
        }
        BOOL(1)
    }

    fn info(h: HWND) -> Option<WindowInfo> {
        let mut r = RECT::default();
        // SAFETY: r is a valid out pointer.
        unsafe { GetWindowRect(h, &mut r) }.ok()?;
        Some(WindowInfo { id: h.0 as isize, title: title(h), app: app_name(h), rect: rect_of(r) })
    }

    fn send(inputs: &[INPUT]) -> Result<(), String> {
        if inputs.is_empty() {
            return Ok(());
        }
        // SAFETY: a slice of fully initialised INPUT structures.
        let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent as usize == inputs.len() {
            Ok(())
        } else {
            Err(tr!("desktop.input-blocked"))
        }
    }

    fn mouse(flags: MOUSE_EVENT_FLAGS, data: i32) -> INPUT {
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 },
            },
        }
    }

    fn key(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 },
            },
        }
    }

    /// A virtual key pressed (`up` = false) or released, with its scan code.
    fn vk_event(vk: u16, up: bool) -> INPUT {
        // SAFETY: a pure lookup.
        let scan = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) } as u16;
        let mut flags = KEYBD_EVENT_FLAGS(0);
        if is_extended(vk) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if up {
            flags |= KEYEVENTF_KEYUP;
        }
        key(vk, scan, flags)
    }

    fn move_to(x: i32, y: i32) -> Result<(), String> {
        // SAFETY: moves the cursor; no pointers involved.
        unsafe { SetCursorPos(x, y) }.map_err(|_| tr!("desktop.input-blocked"))
    }

    /// Pixels of a memory DC's bitmap as an RGBA picture.
    fn read_bitmap(
        dc: HDC,
        width: i32,
        height: i32,
        draw: impl FnOnce(HDC) -> bool,
    ) -> Result<image::RgbaImage, String> {
        // SAFETY: every GDI object created here is released before returning; the pixel buffer
        // has width × height × 4 bytes, as GetDIBits is told by the header (32 bpp, top-down).
        unsafe {
            let mem = CreateCompatibleDC(Some(dc));
            let bitmap = CreateCompatibleBitmap(dc, width, height);
            let old = SelectObject(mem, bitmap.into());
            let drawn = draw(mem);
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = vec![0u8; width as usize * height as usize * 4];
            let lines = if drawn {
                GetDIBits(mem, bitmap, 0, height as u32, Some(pixels.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS)
            } else {
                0
            };
            SelectObject(mem, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(mem);
            if lines != height {
                return Err(tr!("desktop.capture-failed"));
            }
            image::RgbaImage::from_raw(width as u32, height as u32, bgra_to_rgba(pixels))
                .ok_or_else(|| tr!("desktop.capture-failed"))
        }
    }

    impl Desktop for Windows {
        fn windows(&self) -> Result<Vec<WindowInfo>, String> {
            let mut handles: Vec<HWND> = Vec::new();
            // SAFETY: the callback only runs during this call, while `handles` is alive.
            unsafe { EnumWindows(Some(collect), LPARAM(&mut handles as *mut _ as isize)) }
                .map_err(|e| tr!("desktop.shot-failed", e))?;
            Ok(handles.into_iter().filter_map(info).filter(|w| !w.app.is_empty()).collect())
        }

        fn focus(&self, id: isize) -> Result<(), String> {
            let h = hwnd(id);
            if let Some(target) = process_of(h) {
                // SAFETY: the pseudo handle of this process needs no closing.
                let own = unsafe { GetCurrentProcess() };
                if is_elevated(target.0) && !is_elevated(own) {
                    return Err(tr!("desktop.input-blocked"));
                }
            }
            // SAFETY: window calls on a handle; an Alt tap first lets this process take the
            // foreground (Windows refuses SetForegroundWindow to background processes otherwise).
            unsafe {
                if GetForegroundWindow() == h {
                    return Ok(());
                }
                if IsIconic(h).as_bool() {
                    let _ = ShowWindow(h, SW_RESTORE);
                }
                send(&[vk_event(0x12, false), vk_event(0x12, true)])?;
                let _ = SetForegroundWindow(h);
                std::thread::sleep(SETTLE);
                if GetForegroundWindow() != h {
                    return Err(tr!("desktop.focus-failed", title = title(h)));
                }
            }
            Ok(())
        }

        fn capture(&self, window: Option<isize>) -> Result<(image::RgbaImage, Rect), String> {
            // SAFETY: the screen DC is released at the end; the window DC is drawn by PrintWindow.
            unsafe {
                let screen = GetDC(None);
                let result = match window {
                    Some(id) => {
                        let h = hwnd(id);
                        if IsIconic(h).as_bool() {
                            let _ = ShowWindow(h, SW_RESTORE);
                            std::thread::sleep(SETTLE * 2);
                        }
                        let mut r = RECT::default();
                        match GetWindowRect(h, &mut r) {
                            Ok(()) => {
                                let area = rect_of(r);
                                read_bitmap(screen, area.width, area.height, |mem| {
                                    PrintWindow(h, mem, RENDER_FULL).as_bool()
                                })
                                .map(|p| (p, area))
                            }
                            Err(_) => Err(tr!("desktop.capture-failed")),
                        }
                    }
                    None => {
                        let area = Rect {
                            left: 0,
                            top: 0,
                            width: GetSystemMetrics(SM_CXSCREEN),
                            height: GetSystemMetrics(SM_CYSCREEN),
                        };
                        read_bitmap(screen, area.width, area.height, |mem| {
                            BitBlt(mem, 0, 0, area.width, area.height, Some(screen), 0, 0, SRCCOPY).is_ok()
                        })
                        .map(|p| (p, area))
                    }
                };
                ReleaseDC(None, screen);
                result
            }
        }

        fn elements(&self, id: isize) -> Result<Vec<Element>, String> {
            let fail = |e: windows::core::Error| tr!("desktop.elements-failed", e = e.message());
            // SAFETY: COM on this (blocking-pool) thread; interfaces are released when dropped.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let automation: IUIAutomation =
                    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(fail)?;
                let root = automation.ElementFromHandle(hwnd(id)).map_err(fail)?;
                let cache = automation.CreateCacheRequest().map_err(fail)?;
                for property in [
                    UIA_NamePropertyId,
                    UIA_ControlTypePropertyId,
                    UIA_BoundingRectanglePropertyId,
                    UIA_IsOffscreenPropertyId,
                ] {
                    cache.AddProperty(property).map_err(fail)?;
                }
                let condition = automation.ControlViewCondition().map_err(fail)?;
                let found = root.FindAllBuildCache(TreeScope_Descendants, &condition, &cache).map_err(fail)?;
                let mut out = Vec::new();
                for i in 0..found.Length().map_err(fail)? {
                    let Ok(e) = found.GetElement(i) else { continue };
                    if e.CachedIsOffscreen().map(|b| b.as_bool()).unwrap_or(true) {
                        continue;
                    }
                    let Some(role) = e.CachedControlType().ok().and_then(|t| role_name(t.0)) else { continue };
                    let name = e.CachedName().map(|n| n.to_string()).unwrap_or_default();
                    let Ok(r) = e.CachedBoundingRectangle() else { continue };
                    out.push(Element { role: role.into(), name: name.trim().to_string(), rect: rect_of(r) });
                    if out.len() >= MAX_ELEMENTS * 2 {
                        break;
                    }
                }
                Ok(out)
            }
        }

        fn click(&self, x: i32, y: i32, button: Button, double: bool) -> Result<(), String> {
            let (down, up) = match button {
                Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
                Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
                Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
            };
            move_to(x, y)?;
            let once = [mouse(down, 0), mouse(up, 0)];
            send(&once)?;
            if double {
                send(&once)?;
            }
            std::thread::sleep(SETTLE);
            Ok(())
        }

        fn type_text(&self, text: &str) -> Result<(), String> {
            let inputs: Vec<INPUT> = strokes(text)
                .into_iter()
                .flat_map(|s| match s {
                    Stroke::Unicode(u) => {
                        [key(0, u, KEYEVENTF_UNICODE), key(0, u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]
                    }
                    Stroke::Key(vk) => [vk_event(vk, false), vk_event(vk, true)],
                })
                .collect();
            for batch in inputs.chunks(TYPE_BATCH * 2) {
                send(batch)?;
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(())
        }

        fn keys(&self, keys: &[u16]) -> Result<(), String> {
            let mut inputs: Vec<INPUT> = keys.iter().map(|k| vk_event(*k, false)).collect();
            inputs.extend(keys.iter().rev().map(|k| vk_event(*k, true)));
            send(&inputs)?;
            std::thread::sleep(SETTLE);
            Ok(())
        }

        fn scroll(&self, x: i32, y: i32, notches: i32) -> Result<(), String> {
            move_to(x, y)?;
            send(&[mouse(MOUSEEVENTF_WHEEL, wheel_data(notches))])?;
            std::thread::sleep(SETTLE);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_becomes_unicode_strokes_with_enter_and_tab_as_keys() {
        assert_eq!(strokes("ąb"), vec![Stroke::Unicode(0x105), Stroke::Unicode(u16::from(b'b'))]);
        assert_eq!(strokes("a\r\nb\nc\rd\t"), {
            let u = |c: u8| Stroke::Unicode(u16::from(c));
            vec![
                u(b'a'),
                Stroke::Key(VK_RETURN),
                u(b'b'),
                Stroke::Key(VK_RETURN),
                u(b'c'),
                Stroke::Key(VK_RETURN),
                u(b'd'),
                Stroke::Key(VK_TAB),
            ]
        });
        assert_eq!(strokes("😀").len(), 2, "outside the BMP: two surrogates");
    }

    #[test]
    fn arrows_and_editing_keys_are_extended_letters_are_not() {
        assert!(is_extended(0x25) && is_extended(0x2E) && is_extended(0x21) && is_extended(0x5B));
        assert!(!is_extended(u16::from(b'S')) && !is_extended(0x0D) && !is_extended(0x11));
    }

    #[test]
    fn wheel_down_is_negative_for_windows() {
        assert_eq!(wheel_data(3), -360);
        assert_eq!(wheel_data(-1), 120);
    }

    #[test]
    fn the_program_is_the_lower_case_file_name() {
        assert_eq!(app_of(r"C:\Windows\System32\Notepad.EXE"), "notepad.exe");
        assert_eq!(app_of("notepad.exe"), "notepad.exe");
    }

    #[test]
    fn gdi_pixels_become_opaque_rgba() {
        assert_eq!(bgra_to_rgba(vec![1, 2, 3, 0, 10, 20, 30, 7]), vec![3, 2, 1, 255, 30, 20, 10, 255]);
    }

    /// Lists the real windows and takes a screenshot (run by hand: needs a desktop session).
    #[test]
    #[ignore]
    fn live_windows_and_screenshot() {
        let desktop = system();
        let windows = desktop.windows().unwrap();
        assert!(!windows.is_empty());
        for w in &windows {
            println!("{} | {} | {:?}", w.app, w.title, w.rect);
        }
        let (picture, area) = desktop.capture(Some(windows[0].id)).unwrap();
        println!("{}x{} of {:?}", picture.width(), picture.height(), area);
        if let Ok(path) = std::env::var("LLLM_SHOT_PATH") {
            picture.save(path).unwrap();
        }
        let elements = desktop.elements(windows[0].id).unwrap();
        println!("{} elements", elements.len());
        // Bringing an Explorer window to the front from a background process (the Alt trick).
        if let Some(w) = windows.iter().find(|w| w.app == "explorer.exe" && w.rect.left > -32000) {
            desktop.focus(w.id).unwrap();
            println!("focused {}", w.title);
        }
    }
}
