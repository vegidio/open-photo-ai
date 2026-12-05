//! Tests only: the `warn` messages a piece of code logs, for the modules whose failures are logged rather than shown
//! (`update`, `links`), and everything recorded, spans included, for the analytics this crate sends ([`Recorder`]).

use std::sync::{Arc, Mutex};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

/// Held by every test that counts or reads warnings, here through [`warnings_from`] and in `settings`' own tests:
/// tracing caches per call site whether anyone listens, so a test on another thread can make a warning skip this one's
/// subscriber. One lock for all of them, since a warning one module's test reaches can be the one another's counts.
pub static WARNING: Mutex<()> = Mutex::new(());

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

/// The process's global subscriber under test: records nothing, and answers every call site that it is *sometimes*
/// interested.
///
/// Without it, a call site first reached by a test on another thread, while no test's subscriber was alive, is cached
/// as of no interest to anyone, and a test that then records on this thread can miss it. With it, every call site asks
/// the subscriber in force on each use, which is this thread's own where a test set one.
struct Undecided;

impl Subscriber for Undecided {
    fn register_callsite(&self, _: &'static Metadata<'static>) -> tracing::subscriber::Interest {
        tracing::subscriber::Interest::sometimes()
    }
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        false
    }
    fn max_level_hint(&self) -> Option<tracing::level_filters::LevelFilter> {
        Some(tracing::level_filters::LevelFilter::TRACE)
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, _: &Event<'_>) {}
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

/// Installs [`Undecided`] once per test process.
fn undecided() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = tracing::subscriber::set_global_default(Undecided);
    });
}

/// Runs `run` on this thread, answering what it returned and the `warn` messages it logged, in order.
pub fn warnings_from<T>(run: impl FnOnce() -> T) -> (T, Vec<String>) {
    undecided();
    let _serial = WARNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let warnings = Warnings::default();
    let value = tracing::subscriber::with_default(warnings.clone(), || {
        tracing::callsite::rebuild_interest_cache();
        run()
    });
    let logged = warnings.0.lock().unwrap().clone();
    (value, logged)
}

// ── Everything recorded ───────────────────────────────────────────────────────────────────────────────────────────

/// One record, as a test reads it: its level, its target, and every field as text (the message under `message`).
#[derive(Debug, Clone)]
pub struct SeenEvent {
    pub level: Level,
    pub target: String,
    pub fields: Vec<(String, String)>,
}

impl SeenEvent {
    /// The field `name`'s value, as text.
    pub fn field(&self, name: &str) -> Option<&str> {
        field(&self.fields, name)
    }
}

/// One span, as a test reads it: its name, its target, its fields as they stand now, and the span it was opened in.
#[derive(Debug, Clone)]
pub struct SeenSpan {
    pub id: u64,
    pub name: String,
    pub target: String,
    /// Every field the span declares, and the value recorded on it, if one was.
    pub declared: Vec<String>,
    pub fields: Vec<(String, String)>,
    pub parent: Option<u64>,
}

impl SeenSpan {
    /// The field `name`'s value, as text, if one was recorded.
    pub fn field(&self, name: &str) -> Option<&str> {
        field(&self.fields, name)
    }
}

fn field<'a>(fields: &'a [(String, String)], name: &str) -> Option<&'a str> {
    fields.iter().rev().find(|(field, _)| field == name).map(|(_, value)| value.as_str())
}

/// What a [`Recorder`] saw, in the order it saw it.
#[derive(Debug, Clone, Default)]
pub struct Recorded {
    pub events: Vec<SeenEvent>,
    pub spans: Vec<SeenSpan>,
}

impl Recorded {
    /// The records under `target`.
    pub fn under(&self, target: &str) -> Vec<SeenEvent> {
        self.events.iter().filter(|event| event.target == target).cloned().collect()
    }

    /// The usage events named `name`, in order.
    pub fn sent(&self, name: &str) -> Vec<SeenEvent> {
        self.under(crate::events::TARGET)
            .into_iter()
            .filter(|event| event.field("message") == Some(name))
            .collect()
    }

    /// The names of every usage event, in order.
    pub fn sent_names(&self) -> Vec<String> {
        self.under(crate::events::TARGET)
            .iter()
            .filter_map(|event| event.field("message").map(str::to_owned))
            .collect()
    }
}

#[derive(Default)]
struct State {
    next: u64,
    recorded: Recorded,
    /// The spans entered, innermost last, per thread.
    entered: std::collections::HashMap<std::thread::ThreadId, Vec<u64>>,
    /// Each span's metadata, for [`Subscriber::current_span`].
    metadata: std::collections::HashMap<u64, &'static Metadata<'static>>,
}

/// A subscriber that keeps every record and span, their fields, and which span each was opened in.
#[derive(Clone, Default)]
pub struct Recorder(Arc<Mutex<State>>);

impl Recorder {
    /// What it saw so far.
    pub fn recorded(&self) -> Recorded {
        self.0.lock().unwrap().recorded.clone()
    }

    fn current(state: &State) -> Option<u64> {
        state.entered.get(&std::thread::current().id()).and_then(|stack| stack.last().copied())
    }
}

/// Every field a visitor is shown, as text.
struct Fields(Vec<(String, String)>);

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.push((field.name().to_string(), value.to_string()));
    }
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.0.push((field.name().to_string(), format!("{value:?}")));
    }
}

impl Subscriber for Recorder {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, attributes: &Attributes<'_>) -> Id {
        let mut fields = Fields(Vec::new());
        attributes.record(&mut fields);
        let mut state = self.0.lock().unwrap();
        state.next += 1;
        let id = state.next;
        let parent = if let Some(parent) = attributes.parent() {
            Some(parent.into_u64())
        } else if attributes.is_contextual() {
            Self::current(&state)
        } else {
            None
        };
        let metadata = attributes.metadata();
        state.metadata.insert(id, metadata);
        state.recorded.spans.push(SeenSpan {
            id,
            name: metadata.name().to_string(),
            target: metadata.target().to_string(),
            declared: metadata.fields().iter().map(|field| field.name().to_string()).collect(),
            fields: fields.0,
            parent,
        });
        Id::from_u64(id)
    }
    fn record(&self, span: &Id, values: &Record<'_>) {
        let mut fields = Fields(Vec::new());
        values.record(&mut fields);
        let mut state = self.0.lock().unwrap();
        if let Some(seen) = state.recorded.spans.iter_mut().find(|seen| seen.id == span.into_u64()) {
            seen.fields.extend(fields.0);
        }
    }
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    /// The span this thread is in, so `Span::current()` answers as the application's subscriber does.
    fn current_span(&self) -> tracing_core::span::Current {
        let state = self.0.lock().unwrap();
        match Self::current(&state).and_then(|id| state.metadata.get(&id).map(|metadata| (id, *metadata))) {
            Some((id, metadata)) => tracing_core::span::Current::new(Id::from_u64(id), metadata),
            None => tracing_core::span::Current::none(),
        }
    }
    fn event(&self, event: &Event<'_>) {
        let mut fields = Fields(Vec::new());
        event.record(&mut fields);
        let metadata = event.metadata();
        self.0.lock().unwrap().recorded.events.push(SeenEvent {
            level: *metadata.level(),
            target: metadata.target().to_string(),
            fields: fields.0,
        });
    }
    fn enter(&self, span: &Id) {
        let mut state = self.0.lock().unwrap();
        state.entered.entry(std::thread::current().id()).or_default().push(span.into_u64());
    }
    fn exit(&self, span: &Id) {
        let mut state = self.0.lock().unwrap();
        if let Some(stack) = state.entered.get_mut(&std::thread::current().id())
            && let Some(at) = stack.iter().rposition(|entered| *entered == span.into_u64())
        {
            stack.remove(at);
        }
    }
}

/// Runs `run` on this thread under a [`Recorder`], answering what it saw and what `run` returned.
pub fn recorded<T>(run: impl FnOnce() -> T) -> (Recorded, T) {
    let recording = Recording::start();
    let value = run();
    let seen = recording.recorder.recorded();
    (seen, value)
}

/// A [`Recorder`] that is this thread's subscriber until the value is dropped, for a test that awaits (a GPUI test)
/// and so cannot hand its body to [`recorded`].
pub struct Recording {
    pub recorder: Recorder,
    // Dropped in this order: the subscriber first, then the lock the other recording tests wait on.
    _default: tracing::subscriber::DefaultGuard,
    _serial: std::sync::MutexGuard<'static, ()>,
}

impl Recording {
    pub fn start() -> Self {
        undecided();
        let serial = WARNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let recorder = Recorder::default();
        let default = tracing::subscriber::set_default(recorder.clone());
        tracing::callsite::rebuild_interest_cache();
        Self { recorder, _default: default, _serial: serial }
    }

    /// What it saw so far.
    pub fn recorded(&self) -> Recorded {
        self.recorder.recorded()
    }
}
