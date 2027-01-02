// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi's logging layer (D22, D33, D34;
//! [privacy-and-security.md](../../docs/privacy-and-security.md#logs-and-the-verified-redactor)).
//!
//! The layer turns every tracing event into a [`Record`]: time, level,
//! target, event name, the fields of the spans it is in and its own fields.
//! Every string value passes through `kyubi-core`'s redactor first: `find`
//! locates the identifiers, secrets and known server names, this module
//! computes one tag per span as a keyed BLAKE3 hash under a key drawn at
//! startup (D15's library exception: the hash needs a crypto crate and OS
//! randomness), and `apply` writes `<kind::tag>` in their place. The
//! redacted form is what every reader of a record takes. Beside it the
//! record keeps the value in the clear, for the log view alone (D155),
//! unless the core finds a credential in it (LR-13). Records go to the
//! in-memory ring; the log files take theirs from there
//! ([`crate::log_files`]).
//!
//! Before any of that, the layer drops the fields named in [`DROPPED`],
//! the SDK's device ID and identity keys and the name typed at login, from
//! events and spans alike: they reach neither the redactor nor the ring (D78,
//! Q115, D823).
//!
//! A library's warning that reports nothing wrong is kept as `debug`, and
//! only where the filter keeps that module's `debug` records
//! ([`harmless`], D772). One that says the same thing again and again is
//! written once and then counted ([`repeats`], D774). Where a library's
//! record names a device, the device is replaced ([`devices`], D775).

use std::fmt::Write as _;
use std::sync::{Arc, RwLock};

use kyubi_core::redact::{KnownServers, MAX_VALUE_BYTES, Tag};
use kyubi_matrix::account::own_users::OwnUsers;
use kyubi_platform::secret_mem::SecretKey;
use kyubi_ui::logs::{FieldValue, LogRing, LogText, Record};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record as SpanValues};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;
use zeroize::Zeroizing;

use self::repeats::Repeats;

mod devices;
mod harmless;
pub(crate) mod repeats;

/// The name stored for a dependency's event that has no written-out name.
/// tracing names such an event after its source file and line, which can
/// hold a local path, so the name is replaced.
pub(crate) const UNNAMED: &str = "(unnamed)";

/// The field names the layer drops before redacting or storing anything
/// (D78, Q115): matrix-sdk's `warn` events and its `OlmMachine` span carry
/// the device ID and its identity keys under the first three, which identify
/// the device to anyone who can query keys for the account, and the
/// redactor has no category for them. Its record of an OAuth login has the
/// new device's ID inside `scopes`
/// (`authentication/oauth/auth_code_builder.rs`, 0.20.1). Its record of a
/// password login has what the user typed as their name under `identifier`
/// (`authentication/matrix/login_builder.rs`, 0.20.1), and the redactor knows
/// a whole user ID but no localpart, email address or number typed alone
/// (D823). Its record of a remembered identity has a person's public key as
/// `master_key` (matrix-sdk-crypto's `identities/user.rs`). Matched by name in
/// every event and span, whatever the target: kyubi's own events never use
/// these names, since their fields never hold an identifier. Comparing a
/// field's name
/// with these literals stays in the shell without a core function under
/// D88 (proposed), as `HOMESERVER_URL`'s does; the tests pin both.
pub(crate) const DROPPED: [&str; 6] = [
    "device_id",
    "curve25519_key",
    "ed25519_key",
    "scopes",
    "identifier",
    "master_key",
];

/// matrix-sdk 0.20.0's debug record of the homeserver a `.well-known` names
/// carries it under this name (`client/builder/homeserver_config.rs`,
/// "Discovered the homeserver"). The SDK writes it before kyubi can read
/// the answer, so the layer takes the host from the record itself (D33).
const HOMESERVER_URL: &str = "homeserver_url";

/// Whether the layer drops `field` ([`DROPPED`]).
fn dropped(field: &Field) -> bool {
    DROPPED.contains(&field.name())
}

/// The redactor as the layer uses it: the tag key and the known server
/// names (D33: each account's homeserver host and its user ID's server).
#[derive(Clone)]
pub(crate) struct Redactor {
    /// Wiped with the last clone. Who has it and a tag can try names until
    /// one gives the tag.
    key: Arc<SecretKey>,
    known: Arc<RwLock<Vec<String>>>,
}

impl Redactor {
    /// A redactor with a fresh random tag key, so tags correlate within one
    /// run and not across runs.
    pub(crate) fn new() -> anyhow::Result<Self> {
        let key = SecretKey::filled(|key| getrandom::fill(key))
            .map_err(|e| anyhow::anyhow!("no randomness for the log key: {e}"))?;
        Ok(Self {
            key: Arc::new(key),
            known: Arc::default(),
        })
    }

    /// Adds a server name the redactor must replace.
    pub(crate) fn know(&self, name: &str) {
        let mut known = self
            .known
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !known.iter().any(|k| k.eq_ignore_ascii_case(name)) {
            known.push(name.to_owned());
        }
    }

    /// `value` as a record keeps it: redacted, and in the clear beside that
    /// where the two differ and the core finds no credential in it (LR-13,
    /// D155).
    pub(crate) fn keep(&self, value: &str) -> LogText {
        let (redacted, holds_secret) = self.redact(value);
        if holds_secret || redacted == value {
            LogText::redacted_only(redacted)
        } else {
            LogText::with_clear(redacted, clear_form(value))
        }
    }

    /// The tag of `text` under this run's key.
    fn tag(&self, text: &[u8]) -> String {
        let hash = blake3::keyed_hash(&self.key, text);
        hash.to_hex().chars().take(8).collect()
    }

    /// The redacted form of `value`, and whether `value` holds a credential.
    fn redact(&self, value: &str) -> (String, bool) {
        let names = self
            .known
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let known = KnownServers::new(&names);
        let found = kyubi_core::redact::find(value.as_bytes().to_vec(), &known);
        let holds_secret = found.holds_secret();
        let mut tags = Vec::with_capacity(found.span_count());
        for k in 0..found.span_count() {
            let text = found.text(k).unwrap_or_default();
            let hex = self.tag(text);
            // Eight hex digits always make a tag; were one refused, `apply`
            // would get one tag too few and write `<mismatch>` alone.
            if let Ok(tag) = Tag::new(&hex) {
                tags.push(tag);
            }
        }
        let redacted = kyubi_core::redact::apply(found, &tags);
        (
            String::from_utf8_lossy(&redacted).into_owned(),
            holds_secret,
        )
    }
}

/// What ends a clear value that was cut, as the redactor ends its own.
const CUT: &str = "<truncated>";

/// `value` as a record keeps it in the clear: whole, or cut at a character's
/// start so that it is no longer than the redactor lets a value be (LR-6).
fn clear_form(value: &str) -> Zeroizing<String> {
    if value.len() <= MAX_VALUE_BYTES {
        return Zeroizing::new(value.to_owned());
    }
    let end = value.floor_char_boundary(MAX_VALUE_BYTES - CUT.len());
    let mut kept = Zeroizing::new(String::with_capacity(MAX_VALUE_BYTES));
    kept.push_str(value.get(..end).unwrap_or_default());
    kept.push_str(CUT);
    kept
}

/// The span fields kept in a span's extensions, in both forms.
struct SpanFields(Vec<(String, FieldValue)>);

/// Collects an event's or a span's fields, redacting every string and
/// skipping the [`DROPPED`] ones before their value is read.
struct Collect<'a> {
    redactor: &'a Redactor,
    /// The library's module that writes the record, if it is not kyubi.
    library: Option<&'a str>,
    fields: Vec<(String, FieldValue)>,
}

/// Whether the module `target` is one of kyubi's own.
fn is_own(target: &str) -> bool {
    target
        .strip_prefix("kyubi")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['_', ':']))
}

impl<'a> Collect<'a> {
    /// Nothing yet, of a record or a span of the module `target`.
    fn of(redactor: &'a Redactor, target: &'a str) -> Self {
        Self {
            redactor,
            library: (!is_own(target)).then_some(target),
            fields: Vec::new(),
        }
    }

    /// Keeps the text `value` under `field`'s name, without the devices a
    /// library names in it (D775) and redacted.
    fn keep_text(&mut self, field: &Field, value: &str) {
        let without = self.library.and_then(|target| {
            devices::without(target, field.name(), value, |device| {
                format!("<device::{}>", self.redactor.tag(device.as_bytes()))
            })
        });
        let value = self.redactor.keep(without.as_deref().unwrap_or(value));
        self.keep(field, FieldValue::Str(value));
    }

    /// Keeps `value` under `field`'s name.
    fn keep(&mut self, field: &Field, value: FieldValue) {
        self.fields.push((field.name().to_owned(), value));
    }
}

impl Visit for Collect<'_> {
    fn record_str(&mut self, field: &Field, value: &str) {
        if dropped(field) {
            return;
        }
        // Splitting the URL is EX-5 (docs/verification.md, Exception
        // classes): the layer takes its host and chooses nothing about it.
        if field.name() == HOMESERVER_URL
            && let Ok(parts) = kyubi_matrix::account::url_parts(value, "homeserver")
        {
            self.redactor.know(&parts.host);
        }
        self.keep_text(field, value);
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if dropped(field) {
            return;
        }
        let mut text = Zeroizing::new(String::new());
        let _infallible = write!(*text, "{value:?}");
        self.keep_text(field, &text);
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        if !dropped(field) {
            self.keep(field, FieldValue::Int(value));
        }
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        if !dropped(field) {
            self.keep(field, FieldValue::Uint(value));
        }
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        if !dropped(field) {
            self.keep(field, FieldValue::Float(value));
        }
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        if !dropped(field) {
            self.keep(field, FieldValue::Bool(value));
        }
    }
}

/// The reload handle of the ring layer's filter, the `advanced.logs.filter`
/// directives.
pub(crate) type FilterHandle = tracing_subscriber::reload::Handle<
    tracing_subscriber::filter::Targets,
    tracing_subscriber::Registry,
>;

/// Kyubi's own layer: it redacts, then stores into the ring.
pub(crate) struct RingLayer {
    redactor: Redactor,
    ring: LogRing,
    filter: FilterHandle,
    own: OwnUsers,
    repeats: Repeats,
}

impl RingLayer {
    /// A layer storing into `ring` through `redactor`. `filter` is the
    /// filter it runs under and `own` the user's accounts, both for a
    /// library's harmless warnings (D772).
    pub(crate) fn new(
        redactor: Redactor,
        ring: LogRing,
        filter: FilterHandle,
        own: OwnUsers,
    ) -> Self {
        Self {
            redactor,
            repeats: Repeats::new(ring.clone()),
            ring,
            filter,
            own,
        }
    }

    /// What holds the repeated records back, whose thread `main` starts and
    /// ends (D774).
    pub(crate) fn repeats(&self) -> Repeats {
        self.repeats.clone()
    }

    /// The level a record is kept with, or none where the filter leaves it
    /// out: its own, or `debug` for a harmless warning of a library (D772).
    fn level(
        &self,
        given: Level,
        target: &str,
        fields: &[(String, FieldValue)],
        spans: &[(String, FieldValue)],
    ) -> Option<Level> {
        // `Level` orders the most urgent as the least.
        if given > Level::WARN {
            return Some(given);
        }
        let module = harmless::module(target, fields);
        if !harmless::is_harmless(module, fields, spans, &self.own, jiff::Timestamp::now()) {
            return Some(given);
        }
        // Without a filter to ask, the record stays.
        self.filter
            .with_current(|filter| filter.would_enable(module, &Level::DEBUG))
            .unwrap_or(true)
            .then_some(Level::DEBUG)
    }
}

/// The time now, in Unix milliseconds (UTC).
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The field of an account span, which names the account.
const ACCOUNT_FIELD: &str = "acct";

fn level_name(level: Level) -> &'static str {
    match level {
        Level::TRACE => "trace",
        Level::DEBUG => "debug",
        Level::INFO => "info",
        Level::WARN => "warn",
        Level::ERROR => "error",
    }
}

impl<S> tracing_subscriber::Layer<S> for RingLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let mut collect = Collect::of(&self.redactor, attrs.metadata().target());
        attrs.record(&mut collect);
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(SpanFields(collect.fields));
        }
    }

    fn on_record(&self, id: &Id, values: &SpanValues<'_>, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else {
            return;
        };
        let mut collect = Collect::of(&self.redactor, span.metadata().target());
        values.record(&mut collect);
        if let Some(fields) = span.extensions_mut().get_mut::<SpanFields>() {
            fields.0.extend(collect.fields);
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        let metadata = event.metadata();
        let mut collect = Collect::of(&self.redactor, metadata.target());
        event.record(&mut collect);
        let mut spans = Vec::new();
        if let Some(scope) = ctx.event_scope(event) {
            for span in scope.from_root() {
                if let Some(fields) = span.extensions().get::<SpanFields>() {
                    spans.extend(fields.0.iter().cloned());
                }
            }
        }
        let Some(level) = self.level(
            *metadata.level(),
            metadata.target(),
            &collect.fields,
            &spans,
        ) else {
            return;
        };
        // The SDK starts tasks without the span they belong to (D775).
        if !spans.iter().any(|(name, _)| name == ACCOUNT_FIELD)
            && let Some(acct) = kyubi_matrix::account::of_this_thread()
        {
            let acct = FieldValue::text(acct.to_string());
            spans.insert(0, (ACCOUNT_FIELD.to_owned(), acct));
        }
        let name = if metadata.name().starts_with("event ") {
            UNNAMED.to_owned()
        } else {
            metadata.name().to_owned()
        };
        // `Level` orders the most urgent as the least.
        let may_repeat =
            level <= Level::WARN && !is_own(harmless::module(metadata.target(), &collect.fields));
        let record = Record {
            seq: 0,
            time_ms: now_ms(),
            level: level_name(level),
            target: metadata.target().to_owned(),
            name,
            spans,
            fields: collect.fields,
        };
        if may_repeat {
            self.repeats.push(record);
        } else {
            self.ring.push(record);
        }
    }
}

/// The ring layer's filter: `inner`, the `advanced.logs.filter` directives, except
/// that an account span is always enabled. A per-layer filter fixes a
/// span's enablement when the span opens, so without this an account span
/// opened under a stricter filter would leave every record in it without
/// its `acct`, even after the log view loosened the filter for the session
/// (D108). Its fields are the `acct-id` alone. So is the span in which the SDK
/// decrypts a message, the only one that says in which room it failed
/// (D775). Events keep `inner`'s
/// answer, but those of `notify`, the library that watches the settings
/// files: they write paths into their text, and a path can name the user.
pub(crate) struct AccountSpans<F>(pub(crate) F);

impl<F> AccountSpans<F> {
    /// Whether `metadata` is an account span's, or that of a decryption
    /// (matrix-sdk-crypto 0.20.1, `machine/mod.rs`,
    /// `decrypt_room_event_inner`).
    fn is_kept_span(metadata: &tracing::Metadata<'_>) -> bool {
        metadata.is_span()
            && (metadata.name() == kyubi_matrix::log_events::ACCOUNT_SPAN
                || (metadata.name() == "decrypt_room_event"
                    && metadata.target() == "matrix_sdk_crypto::machine"))
    }

    /// Whether `metadata` is a record of the library that watches files.
    fn is_watcher(metadata: &tracing::Metadata<'_>) -> bool {
        let target = metadata.target();
        target == "notify" || target.starts_with("notify::")
    }
}

impl<S, F> tracing_subscriber::layer::Filter<S> for AccountSpans<F>
where
    F: tracing_subscriber::layer::Filter<S>,
{
    fn enabled(&self, metadata: &tracing::Metadata<'_>, cx: &Context<'_, S>) -> bool {
        Self::is_kept_span(metadata)
            || (!Self::is_watcher(metadata) && self.0.enabled(metadata, cx))
    }

    fn callsite_enabled(
        &self,
        metadata: &'static tracing::Metadata<'static>,
    ) -> tracing::subscriber::Interest {
        if Self::is_kept_span(metadata) {
            tracing::subscriber::Interest::always()
        } else if Self::is_watcher(metadata) {
            tracing::subscriber::Interest::never()
        } else {
            self.0.callsite_enabled(metadata)
        }
    }

    fn event_enabled(&self, event: &Event<'_>, cx: &Context<'_, S>) -> bool {
        self.0.event_enabled(event, cx)
    }

    fn max_level_hint(&self) -> Option<tracing::level_filters::LevelFilter> {
        // `inner`'s hint may be below an account span's level; a hint that
        // low would let `tracing` drop the span before this filter is asked.
        None
    }

    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, cx: Context<'_, S>) {
        self.0.on_new_span(attrs, id, cx);
    }

    fn on_record(&self, id: &Id, values: &SpanValues<'_>, cx: Context<'_, S>) {
        self.0.on_record(id, values, cx);
    }

    fn on_enter(&self, id: &Id, cx: Context<'_, S>) {
        self.0.on_enter(id, cx);
    }

    fn on_exit(&self, id: &Id, cx: Context<'_, S>) {
        self.0.on_exit(id, cx);
    }

    fn on_close(&self, id: Id, cx: Context<'_, S>) {
        self.0.on_close(id, cx);
    }
}

/// The running filter of the ring's layer, behind its reload handle: the
/// log view sets `advanced.logs.filter` for the session through it (Q361, D108). A
/// filter removes records; none turns the redactor off (D34).
pub(crate) struct Reloader {
    handle: FilterHandle,
    started: String,
}

impl Reloader {
    /// A reloader over `handle`, whose run started with `started`.
    pub(crate) fn new(handle: FilterHandle, started: String) -> Self {
        Self { handle, started }
    }
}

/// `directives` as a filter, or the parser's reason.
fn parse_filter(directives: &str) -> Result<tracing_subscriber::filter::Targets, String> {
    directives
        .parse::<tracing_subscriber::filter::Targets>()
        .map_err(|e| format!("the log filter does not parse: {e}"))
}

impl kyubi_ui::logs::FilterReload for Reloader {
    fn check(&self, directives: &str) -> Result<(), String> {
        parse_filter(directives).map(|_| ())
    }

    fn reload(&self, directives: &str) -> Result<(), String> {
        let filter = parse_filter(directives)?;
        self.handle
            .reload(filter)
            .map_err(|e| format!("the log filter was not replaced: {e}"))
    }

    fn started_with(&self) -> String {
        self.started.clone()
    }
}

#[cfg(test)]
mod holds_secret_tests;
#[cfg(test)]
mod opaque_span_tests;
#[cfg(test)]
mod whole_match_tests;

#[cfg(test)]
mod tests {
    use kyubi_matrix::log_events;
    use kyubi_ui::logs::to_json;
    use tracing_subscriber::layer::SubscriberExt as _;

    use super::*;

    impl Redactor {
        /// The redacted form alone.
        pub(super) fn redact_text(&self, value: &str) -> String {
            self.keep(value).redacted().to_owned()
        }
    }

    /// D155, LR-13: a value that holds a credential keeps no clear form,
    /// also where the credential starts inside another identifier's span; one
    /// the redactor leaves alone is kept once; and a long one is cut at a
    /// character's start, within the redactor's own limit.
    #[test]
    fn a_credential_keeps_no_clear_form() {
        let redactor = Redactor::new().expect("a key");
        for value in [
            "GET /sync?access_token=syt_qzsecret for @alice:example.org",
            "Authorization: Bearer syt_qzsecret",
            "#3:Authorization: Bearer syt_qzsecret",
        ] {
            let kept = redactor.keep(value);
            assert!(!kept.clear().contains("qzsecret"), "{kept:?}");
            assert_eq!(kept.clear(), kept.redacted());
        }
        let plain = redactor.keep("timed out");
        assert_eq!(
            (plain.redacted(), plain.clear()),
            ("timed out", "timed out")
        );
        let long = format!("@alice:example.org {}", "\u{e9}".repeat(MAX_VALUE_BYTES));
        let kept = redactor.keep(&long);
        assert!(kept.clear().starts_with("@alice:example.org \u{e9}"));
        assert!(kept.clear().ends_with(&format!("\u{e9}{CUT}")));
        assert!(kept.clear().len() <= MAX_VALUE_BYTES);
        assert!(!kept.redacted().contains("alice"));
    }

    /// Runs `f` under the layer, behind `directives` as `main` builds it,
    /// with `@me:hs.example.org` as the user's only account. Returns what
    /// the ring stored.
    fn capture_under(directives: &str, f: impl FnOnce()) -> Vec<Record> {
        let ring = LogRing::default();
        let redactor = Redactor::new().expect("a key");
        redactor.know("hs.example.org");
        let own = OwnUsers::new();
        own.record(
            kyubi_matrix::storage::AcctId::new_random(),
            "default",
            "@me:hs.example.org".try_into().expect("a user ID"),
        );
        let (filter, handle) =
            tracing_subscriber::reload::Layer::new(parse_filter(directives).expect("parses"));
        let subscriber =
            tracing_subscriber::registry().with(tracing_subscriber::Layer::with_filter(
                RingLayer::new(redactor, ring.clone(), handle, own),
                AccountSpans(filter),
            ));
        tracing::subscriber::with_default(subscriber, f);
        ring.since(0)
    }

    /// [`capture_under`] a filter that keeps everything.
    fn capture(f: impl FnOnce()) -> Vec<Record> {
        capture_under("trace", f)
    }

    /// D770: a state is logged where it is another than before, not at each
    /// report of the sync service.
    #[test]
    fn a_state_is_logged_where_it_changes() {
        use kyubi_core::account_state::SyncReport;
        use kyubi_matrix::account::actor::StateCell;

        let (events, mut published) = tokio::sync::mpsc::unbounded_channel();
        let cell = StateCell::starting(events);
        let records = capture(|| {
            for report in [
                SyncReport::Offline,
                SyncReport::Offline,
                SyncReport::Error,
                SyncReport::Error,
            ] {
                let _stepped = cell.sync_reported(report);
            }
        });
        let names: Vec<&str> = records.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, [log_events::ACCOUNT_STATE_CHANGED; 2]);
        let told = std::iter::from_fn(|| published.try_recv().ok()).count();
        assert_eq!(told, 5, "the window is still told each time");
    }

    /// D770: the default filter keeps what failed and leaves out the same
    /// event where it went well.
    #[test]
    fn the_default_filter_keeps_a_failure_and_not_a_routine_step() {
        let default = kyubi_settings::groups::Log::default().filter;
        let records = capture_under(&default, || {
            for (ok, outcome) in [(true, "written"), (false, "failed")] {
                log_events::ended!(
                    ok, debug | warn,
                    name: log_events::LAYOUT_WRITTEN,
                    outcome,
                    superseded = 0_usize
                );
            }
        });
        let kept: Vec<(&str, &str)> = records.iter().map(|r| (r.level, r.name.as_str())).collect();
        assert_eq!(kept, [("warn", log_events::LAYOUT_WRITTEN)]);
    }

    /// What libraries warn of though nothing is wrong, each beside the
    /// records most like it that do report something (D772). The texts are
    /// those of the locked versions.
    fn harmless_and_real() {
        let font = |family: &str| {
            format!(
                "failed to load font Font {{ family: \"{family}\", features: FontFeatures, \
                 fallbacks: None, weight: FontWeight(400.0), style: Normal }}: not found"
            )
        };
        // As the `log` crate's records arrive.
        for family in ["gpui-kit-font-that-is-not-installed", "Iosevka"] {
            tracing::warn!(target: "log", { "log.target" = "gpui::text_system" }, "{}", font(family));
        }
        // The probe's name from elsewhere is not the probe.
        let probe = font("gpui-kit-font-that-is-not-installed");
        tracing::warn!(target: "log", { "log.target" = "gpui::window" }, "{probe}");
        for (user_id, error) in [
            ("@bot:hs.example.org", "MissingSigningKey"),
            ("@bot:hs.example.org", "VerificationError"),
            ("@me:hs.example.org", "MissingSigningKey"),
        ] {
            tracing::warn!(
                target: "matrix_sdk_crypto::identities::manager",
                ?user_id,
                device_id = ?"QZDEVICE",
                error = %error,
                "Rejecting a previously unseen device",
            );
        }
        tracing::warn!(
            target: "matrix_sdk_crypto::identities::manager",
            error = %"MissingSigningKey",
            "Rejecting a previously unseen device",
        );
        for (status, kind) in [
            ("404", "NotFound"),
            ("404", "Unrecognized"),
            ("500", "Unknown"),
        ] {
            tracing::error!(
                target: "matrix_sdk::http_client",
                "Error while sending request: Api(Server(MatrixError(Error {{ status_code: \
                 {status}, body: Standard(StandardErrorBody {{ kind: {kind}, message: \"\" }}) }})))"
            );
        }
        tracing::warn!(
            target: "matrix_sdk_base::room::room_info",
            "Unable to get the room version rules, defaulting to rules for room version 11"
        );
        for error in ["", " Http(NotFound)"] {
            tracing::warn!(
                target: "matrix_sdk::event_cache::redecryptor",
                "Failed to redecrypt an event despite receiving a room key or request to \
                 redecrypt{error}"
            );
        }
        tracing::warn!(
            target: "matrix_sdk::http_client::native",
            "Error Reqwest(reqwest::Error {{ kind: Request }}) received, will retry in 1s"
        );
        for (status, wait) in [(502, "500ms"), (502, "16.5s"), (429, "7200s")] {
            tracing::warn!(
                target: "matrix_sdk::http_client::native",
                "Error Api(Server(MatrixError(Error {{ status_code: {status} }}))) received, \
                 will retry in {wait}"
            );
        }
        for path in ["sync?timeout=0", "rooms/!qz/messages?dir=b", "keys/upload"] {
            tracing::error!(
                target: "matrix_sdk::http_client",
                "Error while sending request: Reqwest(reqwest::Error {{ kind: Request, url: \
                 \"https://hs.example.org/_matrix/client/v3/{path}\" }})"
            );
        }
        for part in ["room list", "encryption"] {
            tracing::error!(
                target: "matrix_sdk_ui::sync_service",
                "Error while processing {part} in sync service: SlidingSync(..)"
            );
        }
        for why in ["SlidingSync's internal channel is broken", "timed out"] {
            tracing::warn!(
                target: "matrix_sdk_ui::sync_service",
                "unable to stop encryption sync: {why}"
            );
        }
        tracing::warn!(
            target: "matrix_sdk_crypto::machine",
            "Received an unexpected encrypted to-device event"
        );
        for text in [
            "Timeline item not found, can't update send state",
            "We looked for a local item, but it transitioned to remote.",
        ] {
            tracing::warn!(target: "matrix_sdk_ui::timeline::controller", "{text}");
        }
    }

    /// D772: under the default filter a library's harmless warnings are
    /// left out, and the real ones beside them stay as they are.
    #[test]
    fn a_harmless_warning_of_a_library_is_left_out() {
        let default = kyubi_settings::groups::Log::default().filter;
        let records = capture_under(&default, harmless_and_real);
        // The level, and what tells each from the harmless one beside it.
        let real = [
            ("warn", "\"Iosevka\"", ""),
            (
                "warn",
                "gpui-kit-font-that-is-not-installed",
                "gpui::window",
            ),
            ("warn", "VerificationError", "@bot:hs.example.org"),
            ("warn", "MissingSigningKey", "@me:hs.example.org"),
            ("warn", "MissingSigningKey", ""),
            ("error", "kind: Unrecognized", ""),
            ("error", "status_code: 500", ""),
            ("warn", "redecrypt Http(NotFound)", ""),
            ("warn", "will retry in 7200s", ""),
            ("error", "/keys/upload", ""),
            ("warn", "unable to stop encryption sync: timed out", ""),
            ("warn", "We looked for a local item", ""),
        ];
        assert_eq!(records.len(), real.len(), "{records:?}");
        for (record, (level, one, other)) in records.iter().zip(real) {
            let values: Vec<&str> = ["message", "log.target", "user_id", "error"]
                .iter()
                .filter_map(|name| harmless::text(&record.fields, name))
                .collect();
            let values = values.join("|");
            assert_eq!(record.level, level, "{values}");
            assert!(values.contains(one) && values.contains(other), "{values}");
        }
    }

    /// D772: where the filter keeps the `debug` records of the library, its
    /// harmless warnings are there as such, and only of that library.
    #[test]
    fn a_harmless_warning_is_a_debug_record_where_those_are_kept() {
        let records = capture_under("warn,gpui=debug", harmless_and_real);
        let debug: Vec<&str> = records
            .iter()
            .filter(|r| r.level == "debug")
            .map(|r| r.target.as_str())
            .collect();
        assert_eq!(debug, ["log"], "the font alone, of the four");
        let all = capture(harmless_and_real);
        assert_eq!(all.len(), 27, "none is lost");
        assert_eq!(all.iter().filter(|r| r.level == "debug").count(), 15);
    }

    /// D1433: a message without a key is a warning for a week after it was
    /// sent, and so is one whose time nobody knows. Another failure to decrypt
    /// an old message stays a warning.
    #[test]
    fn an_old_message_without_a_key_is_left_out() {
        let default = kyubi_settings::groups::Log::default().filter;
        let now = jiff::Timestamp::now();
        let hours_ago = |hours| {
            // As the SDK writes it.
            let sent = now - jiff::SignedDuration::from_hours(hours);
            sent.strftime("%Y-%m-%dT%H:%M:%S.%3fZ").to_string()
        };
        let no_key = "Can't find the room key to decrypt the event, withheld code: None";
        let too_early = "The message was encrypted using an unknown message index, first known \
                         index 2, index of the message 0";
        let broken = "The room key used to decrypt the message is broken";
        let records = capture_under(&default, || {
            for (at, (sent, error)) in [
                (hours_ago(7 * 24 - 1), no_key),
                (hours_ago(7 * 24 + 1), no_key),
                (hours_ago(9_000), too_early),
                (hours_ago(1), too_early),
                (hours_ago(9_000), broken),
                ("no time".to_owned(), no_key),
                (hours_ago(-48), no_key),
            ]
            .iter()
            .enumerate()
            {
                let span = tracing::info_span!(
                    target: "matrix_sdk_crypto::machine",
                    "decrypt_room_event",
                    room_id = %format!("!qz{at}:hs.example.org"),
                    origin_server_ts = tracing::field::Empty,
                );
                span.record("origin_server_ts", sent);
                let _entered = span.enter();
                tracing::warn!(
                    target: "matrix_sdk_crypto::machine",
                    "Failed to decrypt a room event: {error}"
                );
            }
        });
        let kept: Vec<&str> = records
            .iter()
            .filter_map(|r| harmless::text(&r.spans, "room_id"))
            .filter_map(|room| room.strip_prefix("!qz")?.split(':').next())
            .collect();
        assert_eq!(kept, ["0", "3", "4", "5", "6"], "{records:?}");
    }

    /// D1433: devices without one-time keys are other people's business, and
    /// a warning where one of them is the user's own.
    #[test]
    fn a_device_of_ones_own_without_keys_is_a_warning() {
        let default = kyubi_settings::groups::Log::default().filter;
        for (people, warns) in [
            (vec!["@alice:hs.example.org"], false),
            (vec!["@alice:hs.example.org", "@me:hs.example.org"], true),
            (vec![], true),
        ] {
            let records = capture_under(&default, || missing_one_time_keys(&people));
            assert_eq!(!records.is_empty(), warns, "{people:?}");
        }
        let many: Vec<String> = (0..2_000)
            .map(|n| format!("@a{n}:hs.example.org"))
            .collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let records = capture_under(&default, || missing_one_time_keys(&many));
        assert_eq!(records.len(), 1, "a list that was cut says not whose");
    }

    /// The devices whose one-time keys ran out, as matrix-sdk-crypto 0.21.0
    /// logs them (`session_manager/sessions.rs`).
    fn missing_one_time_keys(people: &[&str]) {
        let missing_devices_by_user: std::collections::BTreeMap<_, _> = people
            .iter()
            .map(|user| {
                let devices = std::collections::BTreeSet::from(["QZPHONE", "QZLAPTOP"]);
                (*user, devices)
            })
            .collect();
        tracing::warn!(
            target: "matrix_sdk_crypto::session_manager::sessions",
            ?missing_devices_by_user,
            "Tried to create new Olm sessions, but the signed one-time key was missing for some \
             devices",
        );
    }

    /// D775: a library's record names no device, neither in what the log file
    /// takes nor in what the log view shows, but it still tells one from
    /// another and says whose they are. kyubi's own fields stay as they are.
    #[test]
    fn a_library_names_no_device() {
        let records = capture(|| {
            let span = tracing::info_span!(
                target: "matrix_sdk_crypto::machine",
                "decrypt_room_event",
                room_id = "!qzroom:hs.example.org",
                session_id = tracing::field::Empty,
                sender_key = tracing::field::Empty,
            );
            span.record("session_id", "QZSESSION");
            span.record("sender_key", "QZKEY");
            let _entered = span.enter();
            missing_one_time_keys(&["@alice:hs.example.org"]);
            tracing::warn!(target: "matrix_sdk_crypto::gossiping::machine", device = "QZPHONE");
            tracing::warn!(target: "kyubi_matrix::account", device = "unverified");
        });
        for record in &records {
            for json in [to_json(record), kyubi_ui::logs::to_json_clear(record)] {
                let json = json.to_string();
                for secret in ["QZPHONE", "QZLAPTOP", "QZSESSION", "QZKEY"] {
                    assert!(!json.contains(secret), "{secret} in {json}");
                }
            }
        }
        let devices = harmless::text(&records[0].fields, "missing_devices_by_user");
        let devices = devices.expect("the field");
        assert_eq!(devices.matches("<device::").count(), 2, "{devices}");
        assert!(devices.contains("@alice:hs.example.org"), "{devices}");
        let phone = harmless::text(&records[1].fields, "device").expect("the field");
        assert!(devices.contains(phone), "the same device, the same tag");
        assert_eq!(
            harmless::text(&records[2].fields, "device"),
            Some("unverified")
        );
    }

    /// D774, D775: under the default filter a burst of messages without a key
    /// is one record for each room it is in, which names the room; and what a
    /// library says twice is one record, but what kyubi says twice is two.
    #[test]
    fn a_burst_is_one_record_for_each_room() {
        let default = kyubi_settings::groups::Log::default().filter;
        let records = capture_under(&default, || {
            for event in 0..20_u32 {
                let room = if event % 2 == 0 { "!qza" } else { "!qzb" };
                let span = tracing::info_span!(
                    target: "matrix_sdk_crypto::machine",
                    "decrypt_room_event",
                    room_id = %format!("{room}:hs.example.org"),
                    event_id = %format!("$qz{event}:hs.example.org"),
                );
                let _entered = span.enter();
                tracing::warn!(
                    target: "matrix_sdk_crypto::machine",
                    "Failed to decrypt a room event: Can't find the room key to decrypt the \
                     event, withheld code: None"
                );
            }
            for _ in 0..2 {
                missing_one_time_keys(&["@me:hs.example.org"]);
            }
            for _ in 0..2 {
                tracing::warn!(name: log_events::ACCOUNT_SEND_FAILED, reason = "timeout");
            }
        });
        let rooms: Vec<&str> = records
            .iter()
            .filter_map(|r| harmless::text(&r.spans, "room_id"))
            .collect();
        assert_eq!(rooms, ["!qza:hs.example.org", "!qzb:hs.example.org"]);
        assert_eq!(records.len(), 5, "{records:?}");
    }

    /// D775: a record without a span, on a thread of an account's runtime,
    /// names the account.
    #[test]
    fn a_task_without_a_span_names_its_account() {
        let acct = kyubi_matrix::storage::AcctId::new_random();
        let records = capture(|| {
            tracing::warn!(target: "matrix_sdk::client", "no account");
            kyubi_matrix::account::this_thread_is_of(acct);
            tracing::warn!(target: "matrix_sdk::client", "no span");
        });
        let accounts: Vec<Option<&str>> = records.iter().map(Record::account).collect();
        assert_eq!(accounts, [None, Some(acct.to_string().as_str())]);
    }

    /// D22, D33: identifiers and known server names in a string field are
    /// replaced before the record is stored; the span's `acct` stays.
    #[test]
    fn string_values_are_redacted_before_they_are_stored() {
        let records = capture(|| {
            let span = tracing::span!(
                Level::INFO,
                log_events::ACCOUNT_SPAN,
                acct = "acct-00000000-0000-4000-8000-000000000000"
            );
            let _entered = span.enter();
            tracing::warn!(
                name: log_events::ACCOUNT_SEND_FAILED,
                reason = "via hs.example.org: @alice:hs.example.org in !xyzzy:hs.example.org"
            );
        });
        assert_eq!(records.len(), 1);
        let record = &records[0];
        assert_eq!(record.name, "account.send_failed");
        assert_eq!(record.level, "warn");
        let (name, FieldValue::Str(text)) = &record.fields[0] else {
            panic!("reason is a string field");
        };
        assert_eq!(name, "reason");
        assert_eq!(
            text.clear(),
            "via hs.example.org: @alice:hs.example.org in !xyzzy:hs.example.org",
            "the log view's form (D155)"
        );
        let text = text.redacted();
        // Each secret has a letter outside hex, so the keyed hash in a
        // placeholder can never spell it by chance.
        for secret in ["alice", "xyzzy", "hs.example.org"] {
            assert!(!text.contains(secret), "{secret} was redacted");
        }
        assert!(text.contains("<user::"), "the user ID became a placeholder");
        assert!(
            text.contains("<server::"),
            "the known server became a placeholder: {text}"
        );
        assert_eq!(
            record.spans,
            vec![(
                "acct".to_owned(),
                FieldValue::text("acct-00000000-0000-4000-8000-000000000000")
            )]
        );
    }

    /// D108: a session filter loosened after an account span opened under
    /// a stricter one still tags the records in it with the account, and
    /// going back to the run's own filter drops them again. Through the
    /// reload handle `main` builds, not a fake.
    #[test]
    fn a_reloaded_filter_keeps_the_account_span() {
        use kyubi_ui::logs::FilterReload as _;

        const ACCT: &str = "acct-00000000-0000-4000-8000-000000000000";
        let ring = LogRing::default();
        let redactor = Redactor::new().expect("a key");
        let (filter, handle) =
            tracing_subscriber::reload::Layer::new(parse_filter("warn").expect("parses"));
        let reloader = Reloader::new(handle.clone(), "warn".to_owned());
        let subscriber =
            tracing_subscriber::registry().with(tracing_subscriber::Layer::with_filter(
                RingLayer::new(redactor, ring.clone(), handle, OwnUsers::new()),
                AccountSpans(filter),
            ));
        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::span!(Level::INFO, log_events::ACCOUNT_SPAN, acct = ACCT);
            let _entered = span.enter();
            tracing::debug!(name: log_events::ACCOUNT_STATE_CHANGED, state = "before");
            reloader.reload("debug").expect("reloads");
            tracing::debug!(name: log_events::ACCOUNT_STATE_CHANGED, state = "during");
            reloader
                .reload(&reloader.started_with())
                .expect("reloads back");
            tracing::debug!(name: log_events::ACCOUNT_STATE_CHANGED, state = "after");
            tracing::warn!(name: log_events::ACCOUNT_SEND_FAILED, reason = "after");
        });
        let records = ring.since(0);
        let shown: Vec<(&str, Option<&str>)> =
            records.iter().map(|r| (r.level, r.account())).collect();
        assert_eq!(shown, [("debug", Some(ACCT)), ("warn", Some(ACCT))]);
    }

    /// The library that watches the settings files writes their paths into
    /// its records, so none is kept, at any filter; another crate's are.
    #[test]
    fn the_file_watchers_records_are_not_kept() {
        let ring = LogRing::default();
        let redactor = Redactor::new().expect("a key");
        let (filter, handle) =
            tracing_subscriber::reload::Layer::new(parse_filter("trace").expect("parses"));
        let subscriber =
            tracing_subscriber::registry().with(tracing_subscriber::Layer::with_filter(
                RingLayer::new(redactor, ring.clone(), handle, OwnUsers::new()),
                AccountSpans(filter),
            ));
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!(name: log_events::ACCOUNT_SEND_FAILED, target: "notify", "told");
            tracing::warn!(name: log_events::ACCOUNT_SEND_FAILED, target: "notify::inotify", "told");
            tracing::warn!(name: log_events::ACCOUNT_SEND_FAILED, target: "notifying", "told");
        });
        assert_eq!(ring.since(0).len(), 1);
    }

    /// LR-9 (Q114, D78): through the layer's redactor, a `!` or a `$`
    /// before a space keeps the text after it, and an opaque ID's span
    /// ends at the space after it (`opaque_span_tests` has the table).
    #[test]
    fn an_opaque_ids_span_ends_at_a_space() {
        let redactor = Redactor::new().expect("a key");
        redactor.know("hs.example.org");
        for value in ["failed! retrying in 5s", "cost $ 5"] {
            assert_eq!(redactor.redact_text(value), value);
        }
        let text = redactor.redact_text("sent $qzEvent9 then !qzRoom7\tok");
        assert!(text.starts_with("sent <event::"), "{text}");
        assert!(text.contains("> then <room::"), "{text}");
        assert!(text.ends_with(">\tok"), "{text}");
        assert!(!text.contains("qz"), "{text}");
    }

    /// D78, Q115: the layer drops exactly the SDK's `device_id`,
    /// `curve25519_key`, `ed25519_key` and (B255) `scopes` fields, in the shapes matrix-sdk
    /// 0.20.0 gives them: debug-formatted fields of a `warn` event
    /// (`identities/manager.rs`), and fields an `OlmMachine` span declares
    /// empty and records later (`machine/mod.rs`, `from_builder`). Neither
    /// name nor value reaches a record, in its fields, its spans or its
    /// JSON line; the event's other fields stay, redacted as before.
    #[test]
    fn the_sdks_device_id_and_key_fields_are_dropped() {
        assert_eq!(
            DROPPED,
            [
                "device_id",
                "curve25519_key",
                "ed25519_key",
                "scopes",
                "identifier",
                "master_key"
            ]
        );
        // Each seeded value holds letters outside hex, so no tag can spell it.
        let seeded = [
            "QZDEVICEXYZ",
            "curvekeyzzqq",
            "edkeyqqzz",
            "strdevicewvu",
            "SCOPEDEVICEQ",
        ];
        let records = capture(|| {
            let span = tracing::info_span!(
                target: "matrix_sdk_crypto::machine",
                "from_builder",
                user_id = tracing::field::Empty,
                device_id = tracing::field::Empty,
                ed25519_key = tracing::field::Empty,
                curve25519_key = tracing::field::Empty,
            );
            span.record("user_id", tracing::field::display("@alice:hs.example.org"))
                .record("device_id", tracing::field::display("QZDEVICEXYZ"))
                .record("ed25519_key", tracing::field::display("edkeyqqzz"))
                .record("curve25519_key", tracing::field::display("curvekeyzzqq"));
            let _entered = span.enter();
            tracing::warn!(
                target: "matrix_sdk_crypto::identities::manager",
                user_id = ?"@alice:hs.example.org",
                device_id = ?"QZDEVICEXYZ",
                curve25519_key = ?"curvekeyzzqq",
                ed25519_key = ?"edkeyqqzz",
                "Our own device might have been deleted"
            );
            tracing::warn!(target: "matrix_sdk_crypto", device_id = "strdevicewvu", count = 1_u64);
            tracing::info!(
                target: "matrix_sdk::authentication::oauth::auth_code_builder",
                scopes = ?["urn:matrix:client:device:SCOPEDEVICEQ"],
                "Authorizing scope via the OAuth 2.0 Authorization Code flow"
            );
        });
        assert_eq!(records.len(), 3);
        for record in &records {
            for (name, _) in record.fields.iter().chain(&record.spans) {
                assert!(!DROPPED.contains(&name.as_str()), "{name} was dropped");
            }
            let line = to_json(record).to_string();
            for value in seeded {
                assert!(!line.contains(value), "{value} reached the record");
            }
            assert!(!line.contains("alice"), "the user ID is still redacted");
            let names = |list: &[(String, FieldValue)]| -> Vec<String> {
                list.iter().map(|(name, _)| name.clone()).collect()
            };
            assert_eq!(names(&record.spans), ["user_id"], "the span keeps the rest");
        }
        let names: Vec<&str> = records[0].fields.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["message", "user_id"], "the event keeps the rest");
        assert_eq!(
            records[1].fields,
            vec![("count".to_owned(), FieldValue::Uint(1))]
        );
    }

    /// D823: what the user typed as their name at a login reaches no record,
    /// neither its fields nor the values the log view keeps in the clear. The
    /// event is matrix-sdk 0.20.1's (`login_builder.rs`, "Logging in"), whose
    /// field holds one of the SDK's `UserIdentifier` shapes; the homeserver
    /// beside it stays, redacted.
    #[test]
    fn the_name_typed_at_login_is_dropped() {
        for typed in [
            r#"Some(Matrix(MatrixUserIdentifier { user: "qzlocal" }))"#,
            r#"Some(Email(EmailUserIdentifier { address: "qzlocal@example.org" }))"#,
            r#"Some(Msisdn(MsisdnUserIdentifier { number: "qzlocal" }))"#,
        ] {
            let records = capture(|| {
                tracing::info!(
                    target: "matrix_sdk::authentication::matrix::login_builder",
                    homeserver = "https://hs.example.org/",
                    identifier = %typed,
                    "Logging in"
                );
            });
            let [record] = &records[..] else {
                unreachable!("one record");
            };
            let names: Vec<&str> = record.fields.iter().map(|(n, _)| n.as_str()).collect();
            assert_eq!(names, ["message", "homeserver"]);
            assert!(!format!("{record:?}").contains("qzlocal"));
            assert!(!to_json(record).to_string().contains("qzlocal"));
        }
    }

    /// D33, LR-8: a known homeserver's host is redacted inside the URL of a
    /// request's record, in the shapes matrix-sdk and reqwest give it: a
    /// span's `uri` and an error's debug text. An address with dots is a
    /// server name like another.
    #[test]
    fn a_known_host_is_redacted_inside_a_request_url() {
        let redactor = Redactor::new().expect("a key");
        redactor.know("127.0.0.1");
        redactor.know("qz.example.org");
        for (value, host) in [
            ("http://127.0.0.1:8008/_matrix/client/versions", "127.0.0.1"),
            (
                "Reqwest(reqwest::Error { kind: Request, url: \"https://qz.example.org/_matrix/client/v3/login\" })",
                "qz.example.org",
            ),
        ] {
            let text = redactor.redact_text(value);
            assert!(!text.contains(host), "{text}");
            assert!(text.contains("://<server::"), "{text}");
        }
    }

    /// D33: the SDK's record of a discovered homeserver comes before kyubi
    /// can name the host, so the layer learns it from the record: the host
    /// is redacted there and in every record after it.
    #[test]
    fn a_discovered_homeserver_is_redacted_from_its_own_record_on() {
        let records = capture(|| {
            let discovered = String::from("https://qzdelegated.example.net:8448");
            tracing::debug!(homeserver_url = discovered, "Discovered the homeserver");
            tracing::debug!(uri = "https://qzdelegated.example.net:8448/_matrix/client/versions");
        });
        assert_eq!(records.len(), 2);
        for record in &records {
            let line = to_json(record).to_string();
            assert!(!line.contains("qzdelegated"), "{line}");
            assert!(line.contains("<server::"), "{line}");
        }
    }

    /// A dependency's event without a written-out name is stored without
    /// tracing's file-and-line name, which can hold a local path.
    #[test]
    fn unnamed_events_carry_no_source_path() {
        let records = capture(|| tracing::info!(count = 3));
        assert_eq!(records[0].name, UNNAMED);
    }

    /// D22: the outline of a log file shows names and types and no value,
    /// and `--show FIELD` adds that field's values only.
    #[test]
    fn the_outline_holds_no_values() {
        let records = capture(|| {
            let span = tracing::span!(
                Level::INFO,
                log_events::ACCOUNT_SPAN,
                acct = "acct-seeded-span"
            );
            let _entered = span.enter();
            tracing::info!(name: log_events::ACCOUNT_STATE_CHANGED, state = "seeded-state-value");
            tracing::info!(name: log_events::ACCOUNT_TIMELINE_OPENED, rows = 424_242_u64);
        });
        let file =
            std::env::temp_dir().join(format!("kyubi-outline-test-{}.jsonl", std::process::id()));
        let lines: Vec<String> = records.iter().map(|r| to_json(r).to_string()).collect();
        std::fs::write(&file, lines.join("\n")).expect("the fixture log is written");
        let outline = crate::log_files::printed(&[&file.to_string_lossy()]);
        for seeded in ["seeded-state-value", "424242", "acct-seeded-span"] {
            assert!(!outline.contains(seeded), "the outline shows no value");
        }
        for shown in [
            "account.state_changed",
            "account.timeline_opened",
            "\"name\":\"state\"",
            "\"type\":\"string\"",
            "\"type\":\"number\"",
            "\"name\":\"acct\"",
        ] {
            assert!(outline.contains(shown), "the outline shows {shown}");
        }
        let shown = crate::log_files::printed(&[&file.to_string_lossy(), "--show", "state"]);
        assert!(
            shown.contains("seeded-state-value"),
            "--show state shows it"
        );
        assert!(!shown.contains("424242") && !shown.contains("acct-seeded-span"));
        let _removed = std::fs::remove_file(&file);
    }
}
