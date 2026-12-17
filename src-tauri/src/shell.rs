//! Shell commands of the agent (`run_command`, `start_process`): how a command line is started
//! and how its output becomes text.

use std::path::Path;
use std::process::Command;

/// The system shell running `line`: `cmd /C` on Windows (no console window), `sh -c` elsewhere.
#[cfg(windows)]
pub fn command(line: &str) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut c = Command::new("cmd");
    // `raw_arg`: `arg` would turn every `"` of the line into `\"`, which cmd does not understand.
    // `/S /C "…"` = take the outer quotes off and run the rest exactly as written.
    c.raw_arg(format!("/S /C \"{line}\""));
    c.creation_flags(CREATE_NO_WINDOW);
    with_python_utf8(&mut c);
    c
}

#[cfg(not(windows))]
pub fn command(line: &str) -> Command {
    let mut c = Command::new("sh");
    c.arg("-c").arg(line);
    with_python_utf8(&mut c);
    c
}

/// Programs that open a terminal window in `dir`, the preferred one first. The folder is only the
/// working directory, never part of a command line, so its name needs no quoting.
fn terminals(dir: &Path) -> Vec<Command> {
    let program = |name: &str, args: &[&str]| {
        let mut c = Command::new(name);
        c.args(args).current_dir(dir);
        c
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        let mut powershell = program("powershell.exe", &["-NoLogo"]);
        powershell.creation_flags(CREATE_NEW_CONSOLE);
        // Windows Terminal starts in its profile's folder unless told to stay here.
        vec![program("wt.exe", &["-d", "."]), powershell]
    }
    #[cfg(target_os = "macos")]
    {
        vec![program("open", &["-a", "Terminal", "."])]
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        ["x-terminal-emulator", "gnome-terminal", "konsole", "xterm"].iter().map(|name| program(name, &[])).collect()
    }
}

/// Opens a terminal window in `dir` (the user's own, not the agent's).
pub fn open_terminal(dir: &Path) -> std::io::Result<()> {
    let mut last = std::io::ErrorKind::NotFound.into();
    for mut terminal in terminals(dir) {
        match terminal.spawn() {
            Ok(_) => return Ok(()),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Python writes to a pipe in the system code page and stops with an error on a character
/// outside it (an emoji); the user's own setting wins.
fn with_python_utf8(c: &mut Command) {
    if std::env::var_os("PYTHONIOENCODING").is_none() {
        c.env("PYTHONIOENCODING", "utf-8");
    }
}

/// Output of a program as text. Each line is UTF-8 (git, node, cargo…) or, on Windows, one of
/// the system code pages: the console one (cmd itself, net, PowerShell) or the window one.
pub fn decode(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    bytes.split_inclusive(|b| *b == b'\n').map(decode_line).collect()
}

#[cfg(not(windows))]
fn decode_line(line: &[u8]) -> String {
    String::from_utf8_lossy(line).into_owned()
}

#[cfg(windows)]
fn decode_line(line: &[u8]) -> String {
    use windows::Win32::Globalization::{CP_ACP, CP_OEMCP};
    if let Ok(text) = std::str::from_utf8(line) {
        return text.to_string();
    }
    match (from_code_page(line, CP_OEMCP), from_code_page(line, CP_ACP)) {
        (Some(oem), Some(ansi)) => pick(line, oem, ansi),
        (Some(text), None) | (None, Some(text)) => text,
        (None, None) => String::from_utf8_lossy(line).into_owned(),
    }
}

/// Which of the two readings of `line` is text. The console code page, unless it puts symbols
/// inside words where the window one has letters (symbols between letters).
#[cfg(windows)]
fn pick(line: &[u8], oem: String, ansi: String) -> String {
    const H: u8 = 0xC4; // `─` and `═` of console tables: two in a row are never letters
    const HH: u8 = 0xCD;
    let drawn = line.windows(2).any(|w| w == [H, H] || w == [HH, HH]);
    let (o, a): (Vec<char>, Vec<char>) = (oem.chars().collect(), ansi.chars().collect());
    if drawn || o.len() != a.len() {
        return oem;
    }
    let letter = |i: Option<usize>| i.and_then(|i| o.get(i)).is_some_and(|c| c.is_ascii_alphabetic());
    let broken = (0..o.len()).any(|i| {
        !o[i].is_ascii()
            && !o[i].is_alphabetic()
            && a[i].is_alphabetic()
            && (letter(i.checked_sub(1)) || letter(Some(i + 1)))
    });
    if broken {
        ansi
    } else {
        oem
    }
}

#[cfg(windows)]
fn from_code_page(bytes: &[u8], page: u32) -> Option<String> {
    use windows::Win32::Globalization::{MultiByteToWideChar, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
    if bytes.is_empty() {
        return Some(String::new());
    }
    // One byte never becomes more than one UTF-16 unit.
    let mut wide = vec![0u16; bytes.len()];
    // SAFETY: both buffers are slices; the function writes at most `wide.len()` units.
    let n = unsafe { MultiByteToWideChar(page, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, Some(&mut wide)) };
    (n > 0).then(|| String::from_utf16_lossy(&wide[..n as usize]))
}

/// Keeps the start and the end of a long text (the end of a command's output holds its errors
/// and summary); `note(n)` says how many characters were left out in the middle.
pub fn clip_middle(text: &str, max: usize, note: impl Fn(usize) -> String) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_string();
    }
    let head = max / 3;
    let tail = max - head;
    let at = |n: usize| text.char_indices().nth(n).map_or(text.len(), |(i, _)| i);
    format!("{}\n{}\n{}", &text[..at(head)], note(count - max), &text[at(count - tail)..])
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Whether this computer's console code page has Polish letters (852).
    #[cfg(windows)]
    pub fn oem_is_polish() -> bool {
        from_code_page(&[0xBE], windows::Win32::Globalization::CP_OEMCP).as_deref() == Some("ż")
    }

    #[test]
    fn utf8_output_is_left_alone() {
        assert_eq!(decode("zażółć ✓ 🙂\nb".as_bytes()), "zażółć ✓ 🙂\nb");
        assert_eq!(decode(b""), "");
    }

    #[cfg(windows)]
    #[test]
    fn each_line_is_read_in_its_own_encoding() {
        if !oem_is_polish() {
            return;
        }
        let oem = b"Nie mo\xBEna odnale\xAB\x86 pliku\r\n"; // cp852
        let ansi = b"za\xBF\xF3\xB3\xE6 g\xEA\x9Cl\xB9\r\n"; // cp1250
        let tree = b"\xC3\xC4\xC4\xC4src\r\n\xB3   plik\r\n"; // cp852 box drawing
        let mut all = "łąka\r\n".as_bytes().to_vec();
        all.extend_from_slice(oem);
        all.extend_from_slice(ansi);
        all.extend_from_slice(tree);
        assert_eq!(decode(&all), "łąka\r\nNie można odnaleźć pliku\r\nzażółć gęślą\r\n├───src\r\n│   plik\r\n");
    }

    #[test]
    fn a_long_text_keeps_its_start_and_end() {
        let note = |n: usize| format!("[{n}]");
        assert_eq!(clip_middle("krótki", 10, note), "krótki");
        assert_eq!(clip_middle("ąbcdefghij", 6, note), "ąb\n[4]\nghij");
    }

    #[test]
    fn a_terminal_starts_in_the_folder_whatever_its_name_is() {
        let dir = Path::new("D:/Projekty/dziwna; nazwa \"x\" & calc");
        let found = terminals(dir);
        assert!(!found.is_empty());
        for c in found {
            assert_eq!(c.get_current_dir(), Some(dir));
            assert!(c.get_args().all(|a| !a.to_string_lossy().contains("calc")), "{c:?}");
        }
    }
}
