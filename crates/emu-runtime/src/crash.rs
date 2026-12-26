//! Where unit tests stop the process, refuse a rename or count the steps. Nothing outside tests.

use std::any::Any;
use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

/// A point where a killed process could stop.
#[cfg(not(test))]
pub(crate) fn step() {}

/// To be given what `catch_unwind` caught: a simulated stop goes on.
#[cfg(not(test))]
pub(crate) fn go_on(_: Box<dyn Any + Send>) {}

/// `fs::rename` of a folder of working copies.
#[cfg(not(test))]
pub(crate) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
}

/// Between two tries of a rename that was refused.
#[cfg(not(test))]
pub(crate) fn pause(wait: Duration) {
    std::thread::sleep(wait);
}

/// How long a lock held elsewhere is waited for before giving up.
#[cfg(not(test))]
pub(crate) fn patience(wait: Duration) -> Duration {
    wait
}

/// The moment another process may take a lock that goes from exclusive to shared.
#[cfg(not(test))]
pub(crate) fn between_locks() {}

#[cfg(test)]
pub(crate) fn between_locks() {
    if let Some(other) = BETWEEN_LOCKS.take() {
        other();
    }
}

#[cfg(test)]
pub(crate) struct Stopped;

#[cfg(test)]
thread_local! {
    static STEPS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static STOP_AT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// What another process does, once, at [`between_locks`].
    pub(crate) static BETWEEN_LOCKS: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    /// Renames still to refuse.
    pub(crate) static REFUSED_RENAMES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// Whether the last [`rename`] was refused by [`REFUSED_RENAMES`]: waiting then changes nothing.
    static SIMULATED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The pauses skipped after simulated refusals, added up.
    pub(crate) static SKIPPED_PAUSES: std::cell::Cell<Duration> =
        const { std::cell::Cell::new(Duration::ZERO) };
    /// Replaces the waits given to [`patience`], for a test whose lock is never released while it waits.
    pub(crate) static PATIENCE: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(crate) fn step() {
    let n = STEPS.get() + 1;
    STEPS.set(n);
    if n == STOP_AT.get() {
        // Without the panic hook. Nothing cleans up on the way: only the locks are released, as by a dead process.
        std::panic::resume_unwind(Box::new(Stopped));
    }
}

#[cfg(test)]
pub(crate) fn go_on(payload: Box<dyn Any + Send>) {
    if payload.is::<Stopped>() {
        std::panic::resume_unwind(payload);
    }
}

#[cfg(test)]
pub(crate) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    step();
    SIMULATED.set(REFUSED_RENAMES.get() > 0);
    if SIMULATED.get() {
        REFUSED_RENAMES.set(REFUSED_RENAMES.get() - 1);
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    fs::rename(from, to)
}

/// A refusal of the system (an antivirus on Windows) is still waited for.
#[cfg(test)]
pub(crate) fn pause(wait: Duration) {
    if SIMULATED.get() {
        SKIPPED_PAUSES.set(SKIPPED_PAUSES.get() + wait);
    } else {
        std::thread::sleep(wait);
    }
}

#[cfg(test)]
pub(crate) fn patience(wait: Duration) -> Duration {
    PATIENCE.get().unwrap_or(wait)
}

/// Runs `f`, killed at its `at`-th step (0: never). `None` when it was; then the steps reached.
#[cfg(test)]
pub(crate) fn stopped_at<T>(at: u32, f: impl FnOnce() -> T) -> (Option<T>, u32) {
    STEPS.set(0);
    STOP_AT.set(at);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    STOP_AT.set(0);
    let result = match result {
        Ok(value) => Some(value),
        Err(payload) if payload.is::<Stopped>() => None,
        Err(payload) => std::panic::resume_unwind(payload),
    };
    (result, STEPS.get())
}
