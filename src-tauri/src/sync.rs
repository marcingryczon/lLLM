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
