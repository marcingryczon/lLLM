//! Locks that survive a panic. Release builds unwind (so a parser panic does not end the
//! app), and a panic while a `Mutex` was held poisons it: plain `lock().unwrap()` would then
//! panic in every later command until restart. The guarded data here stays consistent
//! (single assignments / map inserts), so taking it back is safe.

use std::sync::{Mutex, MutexGuard};

pub trait LockExt<T> {
    /// Locks, recovering the data if a previous holder panicked.
    fn lock_ok(&self) -> MutexGuard<'_, T>;
}

impl<T> LockExt<T> for Mutex<T> {
    fn lock_ok(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_held_by_a_panicking_thread_is_usable_again() {
        let shared = std::sync::Arc::new(Mutex::new(1));
        let held = shared.clone();
        let _ = std::thread::spawn(move || {
            let mut value = held.lock().unwrap();
            *value = 2;
            panic!("a parser failed while holding the lock");
        })
        .join();
        assert!(shared.is_poisoned());
        assert_eq!(*shared.lock_ok(), 2, "the data written before the panic is kept");
    }
}
