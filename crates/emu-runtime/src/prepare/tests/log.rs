//! What the crate logs.

use std::sync::{Arc, Mutex};

struct Log(Mutex<Vec<String>>);

struct Fields(Vec<String>);

impl tracing::field::Visit for Fields {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.0.push(format!("{}={value:?}", field.name()));
    }
}

impl tracing::Subscriber for Log {
    fn enabled(&self, m: &tracing::Metadata<'_>) -> bool {
        m.target().starts_with("emu_runtime")
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        let mut fields = Fields(Vec::new());
        event.record(&mut fields);
        self.0.lock().unwrap().push(fields.0.join(" "));
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

/// Runs `f` and returns the lines it logged on this thread, the fields of each joined.
pub(crate) fn logged(f: impl FnOnce()) -> Vec<String> {
    let log = Arc::new(Log(Mutex::default()));
    let here = tracing::Dispatch::new(Arc::clone(&log));
    // With a single subscriber, `tracing` asks the one of the current thread whether a message matters, for good: a
    // test without any, on another thread, would silence it here.
    let _second = tracing::Dispatch::new(Arc::clone(&log));
    tracing::dispatcher::with_default(&here, f);
    let mut lines = log.0.lock().unwrap();
    std::mem::take(&mut *lines)
}
