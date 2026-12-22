//! Captures the spans a test produces, with their fields as text, by the name an
//! exporter would give them (`otel.name`, else the span's own name), and the log lines
//! written inside them.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex, OnceLock};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::DefaultGuard;
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::registry::{LookupSpan, Registry};

pub type Fields = BTreeMap<String, String>;

#[derive(Clone, Default)]
pub struct Spans(Arc<Mutex<Vec<Fields>>>, Arc<Mutex<Vec<Fields>>>);

impl Spans {
    /// Captures spans on this thread, and on threads that carry its dispatcher, until
    /// the guard drops.
    pub fn capture(&self) -> DefaultGuard {
        // While only one subscriber exists, tracing asks the thread that reaches a line first
        // whether anyone listens to it, and keeps the answer. Another test's thread would say
        // no for all. A second subscriber makes it ask every subscriber.
        static SECOND: OnceLock<tracing::Dispatch> = OnceLock::new();
        SECOND.get_or_init(|| tracing::Dispatch::new(Registry::default()));
        tracing::subscriber::set_default(Registry::default().with(Capture(self.clone())))
    }

    /// Closed spans with this name.
    pub fn named(&self, name: &str) -> Vec<Fields> {
        let spans = self.0.lock().unwrap();
        spans
            .iter()
            .filter(|fields| fields.get("otel.name").or(fields.get("name")).map(String::as_str) == Some(name))
            .cloned()
            .collect()
    }

    /// Every span and log line captured, as one text to search.
    pub fn text(&self) -> String {
        let spans = self.0.lock().unwrap();
        let lines = self.1.lock().unwrap();
        spans
            .iter()
            .chain(lines.iter())
            .map(|fields| format!("{fields:?}\n"))
            .collect()
    }

    /// How many log lines were captured.
    pub fn lines(&self) -> usize {
        self.1.lock().unwrap().len()
    }

    pub fn one(&self, name: &str) -> Fields {
        let mut found = self.named(name);
        assert_eq!(found.len(), 1, "expected one {name:?} span, got {found:?}");
        found.remove(0)
    }
}

struct Capture(Spans);

struct Values(Fields);

impl Visit for Values {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.0.insert(field.name().into(), format!("{value:?}"));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.insert(field.name().into(), value.into());
    }
}

impl<S: tracing::Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Capture {
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let mut values = Values(Fields::from([("name".into(), attrs.metadata().name().into())]));
        attrs.record(&mut values);
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(values);
        }
    }

    fn on_record(&self, id: &Id, record: &Record<'_>, ctx: Context<'_, S>) {
        if let Some(span) = ctx.span(id)
            && let Some(values) = span.extensions_mut().get_mut::<Values>()
        {
            record.record(values);
        }
    }

    fn on_event(&self, event: &tracing::Event<'_>, _ctx: Context<'_, S>) {
        let mut values = Values(Fields::from([("target".into(), event.metadata().target().into())]));
        event.record(&mut values);
        self.0.1.lock().unwrap().push(values.0);
    }

    fn on_close(&self, id: Id, ctx: Context<'_, S>) {
        if let Some(span) = ctx.span(&id)
            && let Some(values) = span.extensions_mut().remove::<Values>()
        {
            self.0.0.lock().unwrap().push(values.0);
        }
    }
}
