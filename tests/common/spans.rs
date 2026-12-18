//! Captures the spans a test produces, with their fields as text, by the name an
//! exporter would give them (`otel.name`, else the span's own name).

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::DefaultGuard;
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::registry::{LookupSpan, Registry};

pub type Fields = BTreeMap<String, String>;

#[derive(Clone, Default)]
pub struct Spans(Arc<Mutex<Vec<Fields>>>);

impl Spans {
    /// Captures spans on this thread, and on threads that carry its dispatcher, until
    /// the guard drops.
    pub fn capture(&self) -> DefaultGuard {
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

    fn on_close(&self, id: Id, ctx: Context<'_, S>) {
        if let Some(span) = ctx.span(&id)
            && let Some(values) = span.extensions_mut().remove::<Values>()
        {
            self.0.0.lock().unwrap().push(values.0);
        }
    }
}
