//! One running copy per data folder. Two copies on one database would run scheduled tasks,
//! copies and housekeeping twice, and the second would fight the first for the quick-ask shortcut.
//! A second start (the Start-menu icon while the window sits in the tray) asks the first copy to
//! show its window and ends. Per data folder, not per app: a portable copy or the smoke test's
//! temporary copy lives next to its own data and may run beside the installed app.

use std::fs::File;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

/// Held open (and locked) by the running copy for its whole life.
const LOCK_FILE: &str = "lLLM.lock";
/// Where the running copy listens (a port on 127.0.0.1) for "show".
pub(crate) const PORT_FILE: &str = "lLLM.port";
const WAKE: &[u8] = b"show";
/// Argument of a start made by the app itself just before it ends (after choosing an import):
/// such a start waits for the lock instead of waking the copy that is closing.
pub const AFTER_RESTART: &str = "--after-restart";
/// How long a start after a restart waits for the closing copy to let go of the lock.
pub const RESTART_WAIT: Duration = Duration::from_secs(15);

pub enum Start {
    /// This copy runs; keep the guard as long as the app lives.
    First(Guard),
    /// Another copy runs on this data folder and was asked to show its window.
    Running,
    /// Another copy holds the lock but did not answer in time (still starting, or hung): this one
    /// ends without touching the data, so scheduled tasks and copies never run twice.
    NotResponding,
}

/// Keeps the lock; dropping it lets the next copy start.
pub struct Guard {
    _lock: Option<File>,
}

/// How long a second start keeps asking a copy that holds the lock to show its window (it may not
/// have written its port yet) before giving up.
pub const ANSWER_WAIT: Duration = Duration::from_secs(5);

/// Becomes the running copy of `dir`, or wakes the one that is. A folder that cannot hold the lock
/// lets this copy start (never a dead start); a copy holding the lock is never started beside.
#[cfg(test)]
pub fn claim(dir: &Path, wake: impl Fn() + Send + 'static) -> Start {
    claim_waiting(dir, wake, Duration::ZERO)
}

/// `claim`, but a lock held by another copy is first awaited for up to `wait` (a restart: the
/// copy that started this one is ending).
pub fn claim_waiting(dir: &Path, wake: impl Fn() + Send + 'static, wait: Duration) -> Start {
    claim_with(dir, wake, wait, ANSWER_WAIT)
}

fn claim_with(dir: &Path, wake: impl Fn() + Send + 'static, wait: Duration, answer_wait: Duration) -> Start {
    let lock = std::fs::create_dir_all(dir)
        .and_then(|_| File::options().create(true).truncate(false).write(true).open(dir.join(LOCK_FILE)));
    let Ok(lock) = lock else { return Start::First(Guard { _lock: None }) };
    let deadline = std::time::Instant::now() + wait;
    let mut tried = lock.try_lock();
    while matches!(tried, Err(std::fs::TryLockError::WouldBlock)) && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
        tried = lock.try_lock();
    }
    let answer_by = std::time::Instant::now() + answer_wait;
    loop {
        match tried {
            Ok(()) => {
                listen(dir, wake);
                return Start::First(Guard { _lock: Some(lock) });
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                if ask_to_show(dir) {
                    return Start::Running;
                }
                if std::time::Instant::now() >= answer_by {
                    return Start::NotResponding;
                }
                std::thread::sleep(Duration::from_millis(100));
                // The other copy may have ended meanwhile: then this one takes over, lock in hand.
                tried = lock.try_lock();
            }
            // Locking not supported here: start rather than never.
            Err(_) => return Start::First(Guard { _lock: None }),
        }
    }
}

/// Answers "show" on a port of 127.0.0.1 (never reachable from the network) named in `PORT_FILE`.
fn listen(dir: &Path, wake: impl Fn() + Send + 'static) {
    let Ok(listener) = TcpListener::bind(("127.0.0.1", 0)) else { return };
    let Ok(port) = listener.local_addr().map(|a| a.port()) else { return };
    if std::fs::write(dir.join(PORT_FILE), port.to_string()).is_err() {
        return;
    }
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut said = [0u8; 8];
            let n = stream.read(&mut said).unwrap_or(0);
            if &said[..n] == WAKE {
                wake();
            }
        }
    });
}

/// Tells the running copy to show its window. False = it did not answer (it may have just ended).
fn ask_to_show(dir: &Path) -> bool {
    let Some(port) = std::fs::read_to_string(dir.join(PORT_FILE)).ok().and_then(|p| p.trim().parse::<u16>().ok())
    else {
        return false;
    };
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&address, Duration::from_secs(2)).and_then(|mut stream| stream.write_all(WAKE)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn counter() -> (Arc<AtomicUsize>, impl Fn() + Send + 'static) {
        let woken = Arc::new(AtomicUsize::new(0));
        let w = woken.clone();
        (woken, move || {
            w.fetch_add(1, Ordering::SeqCst);
        })
    }

    #[test]
    fn the_second_start_wakes_the_first_and_steps_back() {
        let dir = tempfile::TempDir::new().unwrap();
        let (woken, wake) = counter();
        let first = claim(dir.path(), wake);
        assert!(matches!(first, Start::First(_)));

        let (_, never) = counter();
        assert!(matches!(claim(dir.path(), never), Start::Running));

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while woken.load(Ordering::SeqCst) == 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(woken.load(Ordering::SeqCst), 1, "the first copy shows its window");
    }

    #[test]
    fn after_the_first_copy_ends_a_new_one_starts_normally() {
        let dir = tempfile::TempDir::new().unwrap();
        let (_, wake) = counter();
        drop(claim(dir.path(), wake));
        let (_, wake) = counter();
        assert!(matches!(claim(dir.path(), wake), Start::First(_)));
    }

    #[test]
    fn other_data_folders_run_side_by_side() {
        let (a, b) = (tempfile::TempDir::new().unwrap(), tempfile::TempDir::new().unwrap());
        let (_, wa) = counter();
        let (_, wb) = counter();
        let _first = claim(a.path(), wa);
        assert!(matches!(claim(b.path(), wb), Start::First(_)));
    }

    #[test]
    fn a_folder_that_cannot_hold_the_lock_never_stops_the_start() {
        let dir = tempfile::TempDir::new().unwrap();
        let missing = dir.path().join("nie").join("ma");
        std::fs::write(dir.path().join("nie"), "plik, nie folder").unwrap();
        let (_, wake) = counter();
        assert!(matches!(claim(&missing, wake), Start::First(_)));
    }

    #[test]
    fn a_start_after_a_restart_waits_for_the_closing_copy_instead_of_waking_it() {
        let dir = tempfile::TempDir::new().unwrap();
        let (woken, wake) = counter();
        let first = claim(dir.path(), wake);
        assert!(matches!(first, Start::First(_)));
        let closing = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(first);
        });
        let (_, never) = counter();
        assert!(matches!(claim_waiting(dir.path(), never, Duration::from_secs(10)), Start::First(_)));
        closing.join().unwrap();
        assert_eq!(woken.load(Ordering::SeqCst), 0, "the closing copy was not asked to show itself");
    }

    /// A lock held as by a copy that runs (another handle of the same file).
    fn held(dir: &Path) -> File {
        let f = File::options().create(true).truncate(false).write(true).open(dir.join(LOCK_FILE)).unwrap();
        f.lock().unwrap();
        f
    }

    const SHORT: Duration = Duration::from_millis(600);

    #[test]
    fn a_held_lock_without_a_port_never_starts_a_second_copy() {
        // Probe `single_without_port` of the 1.6.5 review: the first copy has the lock but has not
        // written its port yet (or hangs). Starting would run scheduled tasks twice on one database.
        let dir = tempfile::TempDir::new().unwrap();
        let _first = held(dir.path());
        let (_, never) = counter();
        assert!(matches!(claim_with(dir.path(), never, Duration::ZERO, SHORT), Start::NotResponding));
    }

    #[test]
    fn a_stale_port_file_is_not_an_answer() {
        let dir = tempfile::TempDir::new().unwrap();
        let _first = held(dir.path());
        // A port nobody listens on any more.
        let gone = TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
        std::fs::write(dir.path().join(PORT_FILE), gone.to_string()).unwrap();
        let (_, never) = counter();
        assert!(matches!(claim_with(dir.path(), never, Duration::ZERO, SHORT), Start::NotResponding));
    }

    #[test]
    fn a_port_published_a_moment_later_still_gets_the_window_shown() {
        let dir = tempfile::TempDir::new().unwrap();
        let first = held(dir.path());
        let (woken, wake) = counter();
        let path = dir.path().to_path_buf();
        let late = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            listen(&path, wake);
            first
        });
        let (_, never) = counter();
        assert!(matches!(claim_with(dir.path(), never, Duration::ZERO, Duration::from_secs(5)), Start::Running));
        let _first = late.join().unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while woken.load(Ordering::SeqCst) == 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(woken.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_copy_that_ends_while_asked_lets_this_one_take_over_with_the_lock() {
        let dir = tempfile::TempDir::new().unwrap();
        let first = held(dir.path());
        let ending = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(first);
        });
        let (_, wake) = counter();
        let start = claim_with(dir.path(), wake, Duration::ZERO, Duration::from_secs(5));
        ending.join().unwrap();
        let Start::First(guard) = start else { panic!("expected to take over") };
        assert!(guard._lock.is_some(), "only with the lock in hand");
    }

    #[test]
    fn only_the_word_show_wakes_the_window() {
        let dir = tempfile::TempDir::new().unwrap();
        let (woken, wake) = counter();
        let _first = claim(dir.path(), wake);
        let port: u16 = std::fs::read_to_string(dir.path().join(PORT_FILE)).unwrap().trim().parse().unwrap();
        let mut other = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        std::io::Write::write_all(&mut other, b"cokolwiek").unwrap();
        drop(other);
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert_eq!(woken.load(Ordering::SeqCst), 0);
    }
}
