//! Poison-tolerant locking. A panic while a `std::sync::Mutex` is held poisons
//! it; with `.lock().unwrap()` every later caller panics too, and a panic in a
//! sync `#[tauri::command]` closes the app silently. For caches and small
//! bookkeeping maps, serving the (possibly half-updated) value is better than
//! taking the whole app down. The database mutex does NOT use this: see
//! `commands::with_lock`, which refuses instead.

use std::sync::{Mutex, MutexGuard};

pub trait LockRecover<T> {
    /// Lock, taking the guard even if a previous holder panicked.
    fn lock_or_recover(&self) -> MutexGuard<'_, T>;
}

impl<T> LockRecover<T> for Mutex<T> {
    fn lock_or_recover(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Lock a mutex guarding the database, turning poison into an error string
/// instead of a panic (the data may be half-written, so we do not recover).
pub fn lock_or_err<T>(m: &Mutex<T>) -> Result<MutexGuard<'_, T>, String> {
    m.lock().map_err(|_| "database lock poisoned".to_string())
}

#[cfg(test)]
pub(crate) fn poison<T: Send + 'static>(m: &std::sync::Arc<Mutex<T>>) {
    let m2 = std::sync::Arc::clone(m);
    let _ = std::thread::spawn(move || {
        let _g = m2.lock().unwrap();
        panic!("poison");
    })
    .join();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn lock_or_recover_survives_poison() {
        let m = Arc::new(Mutex::new(7));
        poison(&m);
        assert!(m.lock().is_err());
        *m.lock_or_recover() += 1;
        assert_eq!(*m.lock_or_recover(), 8);
    }

    #[test]
    fn lock_or_err_reports_poison() {
        let m = Arc::new(Mutex::new(1));
        assert!(lock_or_err(&m).is_ok());
        poison(&m);
        assert_eq!(lock_or_err(&m).unwrap_err(), "database lock poisoned");
    }
}
