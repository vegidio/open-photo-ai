//! Tests only: the `warn` messages a piece of code logs, for the modules whose failures are logged rather than shown
//! (`update`, `links`).

use std::sync::{Arc, Mutex};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

/// Held by every test that reads warnings through [`warnings_from`], for the reason `settings`' `LOAD_WARNING` gives:
/// tracing caches per call site whether anyone listens, so a test on another thread can make a warning skip this one's
/// subscriber.
static WARNING: Mutex<()> = Mutex::new(());

/// The `warn` messages emitted while it is the default subscriber.
#[derive(Default, Clone)]
struct Warnings(Arc<Mutex<Vec<String>>>);

impl Subscriber for Warnings {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, event: &Event<'_>) {
        struct Message(String);
        impl Visit for Message {
            fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0 = format!("{value:?}");
                }
            }
        }
        if *event.metadata().level() == Level::WARN {
            let mut message = Message(String::new());
            event.record(&mut message);
            self.0.lock().unwrap().push(message.0);
        }
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

/// Runs `run` on this thread, answering what it returned and the `warn` messages it logged, in order.
pub fn warnings_from<T>(run: impl FnOnce() -> T) -> (T, Vec<String>) {
    let _serial = WARNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let warnings = Warnings::default();
    let value = tracing::subscriber::with_default(warnings.clone(), || {
        tracing::callsite::rebuild_interest_cache();
        run()
    });
    let logged = warnings.0.lock().unwrap().clone();
    (value, logged)
}
