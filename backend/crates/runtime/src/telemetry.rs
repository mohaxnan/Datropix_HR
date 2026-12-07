//! Structured JSON logging: one JSON object per line on stdout.
//!
//! Every line has the same top-level keys:
//! `timestamp` (UTC, RFC 3339), `level`, `target`, `message`, `request_id`, `fields`.
//! `request_id` comes from the nearest enclosing span that recorded a `request_id` field. It is
//! `null` only for lines outside any request (startup, shutdown, background loops).
//!
//! Redaction (defense in depth; the rules in context/code-structure.md still apply):
//! - fields named `pii` / `pii.*` (any ASCII case) are replaced by `[REDACTED]` (`kernel::pii`);
//! - error text, meaning values recorded as `&dyn Error` and fields named like an error
//!   (`error`, `err`, `cause`, `source`, `reason`, `rejection`, `body`, `*_error`), has every
//!   quoted part (`"…"` or `` `…` ``) replaced by `[REDACTED]`. serde, axum and sqlx quote the
//!   offending input that way, so `error = %serde_err` keeps its shape but loses the value.

use std::io::Write;

use serde_json::{Map, Value};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Record};
use tracing::{Event, Id, Subscriber};
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer};

use kernel::pii::{REDACTED, is_pii_field};

/// The span field that carries the request correlation ID.
pub const REQUEST_ID_FIELD: &str = "request_id";

#[derive(Debug, thiserror::Error)]
pub enum TelemetryError {
    #[error("LOG_LEVEL is not a valid filter directive")]
    InvalidFilter,
    #[error("a global logger is already installed")]
    AlreadyInitialized,
}

/// Log targets that are switched off whatever `LOG_LEVEL` says, because their events carry raw
/// request input. axum's `tracing` feature is also disabled; this is the second guard.
pub const ALWAYS_OFF_TARGETS: [&str; 1] = ["axum::rejection"];

/// Parses `LOG_LEVEL` and appends `<target>=off` for every [`ALWAYS_OFF_TARGETS`] entry.
/// The forced directives come last, so they override a user directive for the same target.
pub fn build_filter(log_level: &str) -> Result<EnvFilter, TelemetryError> {
    let forced = ALWAYS_OFF_TARGETS
        .map(|target| format!("{target}=off"))
        .join(",");
    let directives = if log_level.trim().is_empty() {
        forced
    } else {
        format!("{log_level},{forced}")
    };
    EnvFilter::try_new(directives).map_err(|_| TelemetryError::InvalidFilter)
}

/// Installs the JSON logger on stdout for the whole process. Call once, first thing in `main`.
pub fn init(log_level: &str) -> Result<(), TelemetryError> {
    let filter = build_filter(log_level)?;
    tracing_subscriber::registry()
        .with(filter)
        .with(JsonLogLayer::new(std::io::stdout))
        .try_init()
        .map_err(|_| TelemetryError::AlreadyInitialized)
}

/// A `tracing` layer that writes one masked JSON object per event.
pub struct JsonLogLayer<W> {
    make_writer: W,
}

impl<W> JsonLogLayer<W>
where
    W: for<'w> MakeWriter<'w> + 'static,
{
    pub fn new(make_writer: W) -> Self {
        JsonLogLayer { make_writer }
    }
}

/// Masked fields recorded on a span, stored in the span's extensions.
struct SpanFields(Map<String, Value>);

impl<S, W> Layer<S> for JsonLogLayer<W>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    W: for<'w> MakeWriter<'w> + 'static,
{
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let mut visitor = MaskingVisitor::default();
        attrs.record(&mut visitor);
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(SpanFields(visitor.fields));
        }
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else { return };
        let mut visitor = MaskingVisitor::default();
        values.record(&mut visitor);
        let mut extensions = span.extensions_mut();
        if let Some(SpanFields(fields)) = extensions.get_mut::<SpanFields>() {
            fields.extend(visitor.fields);
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        let mut fields = Map::new();
        if let Some(scope) = ctx.event_scope(event) {
            for span in scope.from_root() {
                if let Some(SpanFields(span_fields)) = span.extensions().get::<SpanFields>() {
                    fields.extend(span_fields.iter().map(|(k, v)| (k.clone(), v.clone())));
                }
            }
        }
        let mut visitor = MaskingVisitor::default();
        event.record(&mut visitor);
        fields.extend(visitor.fields);

        let request_id = fields.remove(REQUEST_ID_FIELD).unwrap_or(Value::Null);
        let metadata = event.metadata();
        let mut line = Map::new();
        line.insert("timestamp".into(), Value::String(log_timestamp()));
        line.insert("level".into(), Value::String(metadata.level().to_string()));
        line.insert("target".into(), Value::String(metadata.target().to_owned()));
        line.insert(
            "message".into(),
            Value::String(visitor.message.unwrap_or_default()),
        );
        line.insert(REQUEST_ID_FIELD.into(), request_id);
        line.insert("fields".into(), Value::Object(fields));

        let Ok(mut bytes) = serde_json::to_vec(&Value::Object(line)) else {
            return;
        };
        bytes.push(b'\n');
        // One write per line so concurrent lines never interleave. A failed log write is
        // dropped: logging must never take the service down.
        let _ = self.make_writer.make_writer().write_all(&bytes);
    }
}

/// Log timestamps use the system time directly (not the injectable `Clock`): they record when
/// the line was written, not business time.
fn log_timestamp() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// Field names (ASCII case-insensitive) whose text values are treated as error text.
const ERROR_FIELD_NAMES: [&str; 7] = [
    "error",
    "err",
    "cause",
    "source",
    "reason",
    "rejection",
    "body",
];

fn is_error_field(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ERROR_FIELD_NAMES.contains(&lower.as_str()) || lower.ends_with("_error")
}

/// Replaces every `"…"` and `` `…` `` segment (quotes included) with `[REDACTED]`.
/// Backslash escapes inside a segment are honored; an unterminated segment is redacted to the end.
pub fn scrub_quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '"' && c != '`' {
            out.push(c);
            continue;
        }
        let closing = c;
        let mut escaped = false;
        for inner in chars.by_ref() {
            if escaped {
                escaped = false;
            } else if inner == '\\' {
                escaped = true;
            } else if inner == closing {
                break;
            }
        }
        out.push_str(REDACTED);
    }
    out
}

/// Collects fields as JSON, masking `pii` / `pii.*` fields whatever their type and scrubbing
/// quoted input out of error text.
#[derive(Default)]
struct MaskingVisitor {
    message: Option<String>,
    fields: Map<String, Value>,
}

impl MaskingVisitor {
    fn insert(&mut self, field: &Field, value: Value) {
        let name = field.name();
        if name == "message" {
            self.message = Some(match value {
                Value::String(text) => text,
                other => other.to_string(),
            });
        } else if is_pii_field(name) {
            self.fields
                .insert(name.to_owned(), Value::String(REDACTED.to_owned()));
        } else if let (true, Value::String(text)) = (is_error_field(name), &value) {
            self.fields
                .insert(name.to_owned(), Value::String(scrub_quoted(text)));
        } else {
            self.fields.insert(name.to_owned(), value);
        }
    }
}

impl Visit for MaskingVisitor {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.insert(field, Value::String(value.to_owned()));
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.insert(field, Value::from(value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.insert(field, Value::from(value));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.insert(field, Value::Bool(value));
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.insert(field, Value::from(value));
    }

    fn record_error(&mut self, field: &Field, value: &(dyn std::error::Error + 'static)) {
        // Any error value is error text, whatever the field is called.
        self.insert(field, Value::String(scrub_quoted(&value.to_string())));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.insert(field, Value::String(format!("{value:?}")));
    }
}

#[cfg(feature = "test-util")]
pub use capture::CapturedLogs;

#[cfg(feature = "test-util")]
mod capture {
    use std::sync::{Arc, Mutex, PoisonError};

    use tracing_subscriber::fmt::MakeWriter;

    /// An in-memory log sink for tests: plug it into [`super::JsonLogLayer`], then read lines.
    #[derive(Clone, Default)]
    pub struct CapturedLogs(Arc<Mutex<Vec<u8>>>);

    impl CapturedLogs {
        /// Every captured line parsed as JSON. Panics on a line that is not JSON (a test failure).
        pub fn lines(&self) -> Vec<serde_json::Value> {
            self.text()
                .lines()
                .map(|line| {
                    serde_json::from_str(line).unwrap_or_else(|_| panic!("not JSON: {line}"))
                })
                .collect()
        }

        /// The raw captured text.
        pub fn text(&self) -> String {
            let bytes = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            String::from_utf8_lossy(&bytes).into_owned()
        }
    }

    impl std::io::Write for CapturedLogs {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> MakeWriter<'a> for CapturedLogs {
        type Writer = CapturedLogs;

        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use tracing_subscriber::layer::SubscriberExt;

    use super::*;
    use kernel::Pii;

    /// A synthetic value shaped like a Saudi national ID (not a real person's).
    const FAKE_NATIONAL_ID: &str = "1000000001";

    fn capture<F: FnOnce()>(f: F) -> CapturedLogs {
        let logs = CapturedLogs::default();
        let subscriber = tracing_subscriber::registry().with(JsonLogLayer::new(logs.clone()));
        tracing::subscriber::with_default(subscriber, f);
        logs
    }

    #[test]
    fn pii_never_appears_in_logs() {
        let logs = capture(|| {
            let span = tracing::info_span!(
                "http_request",
                request_id = "req-1",
                pii.email = "someone@example.com"
            );
            let _entered = span.enter();
            tracing::info!(pii.national_id = FAKE_NATIONAL_ID, "employee looked up");
            tracing::info!(pii.national_id = %FAKE_NATIONAL_ID, pii.salary = 1_250_000_i64, "display form");
            tracing::info!(employee = ?Pii::new(FAKE_NATIONAL_ID), "wrapped value");
            tracing::info!(holder = %Pii::new(FAKE_NATIONAL_ID), "wrapped display");
        });
        let text = logs.text();
        assert!(!text.contains(FAKE_NATIONAL_ID), "PII leaked: {text}");
        assert!(
            !text.contains("someone@example.com"),
            "PII leaked from span: {text}"
        );
        assert!(!text.contains("1250000"), "PII number leaked: {text}");
        let lines = logs.lines();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0]["fields"]["pii.national_id"], REDACTED);
        assert_eq!(lines[0]["fields"]["pii.email"], REDACTED);
        assert_eq!(lines[2]["fields"]["employee"], REDACTED);
    }

    #[test]
    fn every_line_has_the_standard_keys_and_request_id_from_the_span() {
        let logs = capture(|| {
            tracing::info!("outside any request");
            let outer = tracing::info_span!("http_request", request_id = "req-42");
            let _outer = outer.enter();
            let inner = tracing::debug_span!("service_call", step = 2_u64);
            let _inner = inner.enter();
            tracing::warn!(attempt = 3_i64, "inside nested span");
        });
        let lines = logs.lines();
        assert_eq!(lines.len(), 2);
        for line in &lines {
            for key in [
                "timestamp",
                "level",
                "target",
                "message",
                "request_id",
                "fields",
            ] {
                assert!(line.get(key).is_some(), "missing {key} in {line}");
            }
        }
        assert_eq!(lines[0]["request_id"], Value::Null);
        assert_eq!(lines[1]["request_id"], "req-42");
        assert_eq!(lines[1]["level"], "WARN");
        assert_eq!(lines[1]["message"], "inside nested span");
        assert_eq!(lines[1]["fields"]["attempt"], 3);
        assert_eq!(lines[1]["fields"]["step"], 2);
    }

    #[test]
    fn fields_recorded_later_on_a_span_are_included_and_masked() {
        let logs = capture(|| {
            let span = tracing::info_span!(
                "http_request",
                request_id = "req-7",
                status = tracing::field::Empty,
                pii.phone = tracing::field::Empty
            );
            span.record("status", 200_u64);
            span.record("pii.phone", "0500000000");
            let _entered = span.enter();
            tracing::info!("done");
        });
        let text = logs.text();
        assert!(!text.contains("0500000000"));
        let line = &logs.lines()[0];
        assert_eq!(line["fields"]["status"], 200);
        assert_eq!(line["fields"]["pii.phone"], REDACTED);
    }

    #[test]
    fn pii_field_names_are_matched_case_insensitively() {
        let logs = capture(|| {
            tracing::info!(pii = FAKE_NATIONAL_ID, "bare pii field");
            tracing::info!(PII.national_id = FAKE_NATIONAL_ID, "upper case");
            tracing::info!(Pii.Email = %FAKE_NATIONAL_ID, "mixed case");
        });
        assert!(!logs.text().contains(FAKE_NATIONAL_ID), "{}", logs.text());
        let lines = logs.lines();
        assert_eq!(lines[0]["fields"]["pii"], REDACTED);
        assert_eq!(lines[1]["fields"]["PII.national_id"], REDACTED);
    }

    #[test]
    fn serde_error_text_never_carries_the_input() {
        #[derive(Debug, serde::Deserialize)]
        #[allow(dead_code)]
        struct Probe {
            n: u64,
        }
        let string_err = serde_json::from_str::<Probe>(r#"{"n":"1000000001"}"#).unwrap_err();
        let number_err = serde_json::from_str::<String>("1000000001").unwrap_err();
        assert!(
            string_err.to_string().contains(FAKE_NATIONAL_ID),
            "probe premise"
        );
        assert!(
            number_err.to_string().contains(FAKE_NATIONAL_ID),
            "probe premise"
        );

        let logs = capture(|| {
            tracing::warn!(error = %string_err, "display in error field");
            tracing::warn!(cause = ?string_err, "debug in cause field");
            tracing::warn!(Parse_Error = %number_err, "suffix _error, odd case");
            let as_dyn: &(dyn std::error::Error + 'static) = &string_err;
            tracing::warn!(detail = as_dyn, "recorded as dyn Error under any name");
        });
        let text = logs.text();
        assert!(
            !text.contains(FAKE_NATIONAL_ID),
            "serde input leaked: {text}"
        );
        let lines = logs.lines();
        assert_eq!(lines.len(), 4);
        let shown = lines[0]["fields"]["error"].as_str().unwrap();
        assert!(
            shown.contains("invalid type") && shown.contains(REDACTED),
            "{shown}"
        );
    }

    #[test]
    fn scrub_quoted_cases() {
        let cases = [
            ("no quotes", "no quotes"),
            (
                r#"string "abc", expected u64"#,
                "string [REDACTED], expected u64",
            ),
            ("integer `1000000001`", "integer [REDACTED]"),
            (r#"esc "a\"b" end"#, "esc [REDACTED] end"),
            (r#"open "unterminated"#, "open [REDACTED]"),
            ("", ""),
        ];
        for (input, expected) in cases {
            assert_eq!(scrub_quoted(input), expected, "input: {input}");
        }
    }

    #[test]
    fn rejection_target_stays_off_even_when_trace_is_requested() {
        for level in ["trace", "trace,axum::rejection=trace", "axum=trace"] {
            let logs = CapturedLogs::default();
            let subscriber = tracing_subscriber::registry()
                .with(build_filter(level).unwrap())
                .with(JsonLogLayer::new(logs.clone()));
            tracing::subscriber::with_default(subscriber, || {
                tracing::trace!(target: "axum::rejection", body = FAKE_NATIONAL_ID, "rejected");
                tracing::trace!(target: "axum::routing", "kept");
            });
            let text = logs.text();
            assert!(!text.contains(FAKE_NATIONAL_ID), "level {level}: {text}");
            assert!(
                text.contains("kept"),
                "level {level} must keep other targets: {text}"
            );
        }
    }

    #[test]
    fn invalid_filter_is_rejected() {
        assert!(matches!(
            init("info,=bad=="),
            Err(TelemetryError::InvalidFilter)
        ));
    }
}
