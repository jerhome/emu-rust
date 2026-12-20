//! RAII guard for process-wide environment variables set by tests.

use std::ffi::OsString;

/// Sets variables on creation and restores them on drop (their previous value, or removed if they had none),
/// also when the test body panics.
/// The caller serialises tests (a lock declared before the guard, so it is released after it).
pub struct EnvGuard(Vec<(String, Option<OsString>)>);

impl EnvGuard {
    pub fn set(vars: &[(&str, &str)]) -> Self {
        let mut guard = EnvGuard(Vec::new());
        for (k, v) in vars {
            guard.0.push(((*k).to_string(), std::env::var_os(k)));
            // SAFETY: tests of a binary are serialised by the caller's lock; no other thread touches the environment.
            unsafe { std::env::set_var(k, v) };
        }
        guard
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        // Reverse order, so a variable set twice ends with its original value.
        for (k, old) in self.0.drain(..).rev() {
            if let Some(v) = old {
                // SAFETY: as in `set`; the guard is dropped before the lock guard.
                unsafe { std::env::set_var(&k, v) };
            } else {
                // SAFETY: as in `set`; the guard is dropped before the lock guard.
                unsafe { std::env::remove_var(&k) };
            }
        }
    }
}
