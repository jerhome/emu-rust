//! RAII guard for process-wide environment variables set by tests.

/// Sets variables on creation and removes them on drop, also when the test body panics.
/// The caller serialises tests (a lock declared before the guard, so it is released after it).
pub struct EnvGuard(Vec<String>);

impl EnvGuard {
    pub fn set(vars: &[(&str, &str)]) -> Self {
        let mut guard = EnvGuard(Vec::new());
        for (k, v) in vars {
            // SAFETY: tests of a binary are serialised by the caller's lock; no other thread touches the environment.
            unsafe { std::env::set_var(k, v) };
            guard.0.push((*k).to_string());
        }
        guard
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        for k in &self.0 {
            // SAFETY: as in `set`; the guard is dropped before the lock guard.
            unsafe { std::env::remove_var(k) };
        }
    }
}
