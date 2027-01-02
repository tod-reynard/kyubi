# Plan: internationalisation (i18n) and localisation (l10n)

Status: **proposed** (researched 2026-12-08). No code depends on this
plan yet. Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans).

## Problem and goals

Currently all user-facing strings in `kyubi-ui` and `kyubi-feature-*`
are hardcoded English literals, alongside a few fixed constants in
`kyubi-core` (`"New message"` in `notify.rs`, outbound fallback strings
in `attachment.rs`).

Old string-extraction systems (classic `gettext("Cancel")`, flat
key-value replacement) fail in three well-known ways:

1. **Missing context.** One English string maps to different words in
   other languages: `"Cancel"` on a confirmation dialog vs `"Cancel"`
   for an active download vs `"Cancel"` for a device verification;
   `"Pin"` (verb) vs `"Pin"` (noun); `"Space"` (Matrix space) vs
   `"Space"` (keyboard key); `"Close"` (button) vs `"Close"` (nearby).
2. **Grammar beyond singular/plural.** English only splits `1` vs
   `other`. Polish, Russian and Ukrainian distinguish `one`, `few`,
   `many`, `other`; Arabic has six CLDR plural forms (`zero`, `one`,
   `two`, `few`, `many`, `other`). Many languages require grammatical
   **gender**, **animacy**, or **case declension** when interpolating
   brand names, room kinds or counts.
3. **Word order around inline widgets.** Concatenating
   `"Sent by " + chip + " in " + room_link` breaks in SOV languages
   (Japanese, Korean, Turkish) and RTL languages (Arabic, Hebrew).

Goals:

1. Use **semantic message IDs** (never raw English text as lookup keys),
   with rich plural, gender and term-declension support.
2. Catch misspelled IDs, missing variables, wrong argument types and
   unused messages **at compile time** (or in CI before merge).
3. Format dates, times, relative times, numbers, lists and sort orders
   with proper locale rules — without shipping a system C++ ICU library.
4. Strictly uphold
   **[D23](../architecture.md#decision-records) / D16 / `AT-5`**:
   nothing sent on the Matrix wire or over HTTP ever leaks the user's UI
   language.

## Research findings: Rust ecosystem

Two complementary technologies dominate modern Rust localisation:

1. **Message formatting: Project Fluent (`.ftl`)** — designed by Mozilla
   specifically for asymmetric localisation.
   - Every entry has a **semantic identifier**
     (`dialog-cancel = Cancel`, `tasks-cancel-transfer = Cancel`,
     `key-space = Space`, `spaces-title = Spaces`), eliminating
     collisions by construction.

   - Translators write the selectors *their language* needs without
     changing Rust code or adding fake variables to English:

     ```ftl
     # $count (Number) - Number of unread messages in the room.
     room-unread-count = { $count ->
         [one] 1 unread message
        *[other] { $count } unread messages
     }

     # Message with attributes: keeps visible label and screen-reader label together.
     device-rename-input =
         .label = Device name
         .placeholder = Leave blank for no name
         .aria-label = Public device display name

     # Reusable term with grammatical case variants (e.g. in Polish/German):
     -brand-name = Kyubi
     ```

   - Pure, non-Turing-complete syntax with expansion caps
     (`MAX_PLACEABLES`) — safe against billion-laughs DoS when loading
     community `.ftl` files at runtime.

   - First-class support in Weblate, Mozilla Pontoon and Crowdin.

   - **Unicode MessageFormat 2 (MF2)** is the newer Unicode standard
     successor to ICU MessageFormat 1 (`mf2` 3.0.0 on crates.io), but
     its Rust ecosystem and translator tooling remain much smaller than
     Fluent's today.
2. **Locale data (dates, times, numbers, lists, collation): ICU4X
   (`icu`)** — pure Rust, built by the Unicode Consortium (v2.4.0 ships
   Unicode 18 and CLDR 49 data baked in, zero C/C++ dependencies).
   Notice `deny.toml` **already allows `Unicode-3.0`** (line 56),
   because `icu_*` crates are already in Kyubi's lockfile transitively!

### Crate comparison (checked via crates.io API, 2026-12-08)

| Crate | Version (date) | MSRV | Recent dl | Licence | Compile-time checks | Grammar / context | Fit for Kyubi |
|---|---|---|---|---|---|---|---|
| `fluent` / `fluent-bundle` | `0.17.0` / `0.16.0` (2025-05) | `1.67.0` | 8.35M / 10.6M | `Apache-2.0 OR MIT` | Runtime engine | Full Fluent (plurals, selectors, terms, attributes, bidi) | **Core engine** |
| `fluent-syntax` | `0.12.0` (2025-05-22) | `1.64.0` | 10.7M | `Apache-2.0 OR MIT` | Parser / AST | Full Fluent AST | Useful for CI validator or tiny internal codegen |
| `i18n-embed` + `i18n-embed-fl` | `0.16.0` (2025-07-09) / `0.10.1` (2026-07-23) | unset | 5.83M / 5.71M | `MIT` | **`fl!()` checks ID + required variable names** against fallback `.ftl` | Full Fluent; per-crate loaders | **Safest proven default** |
| `fluent-typed` | `0.10.1` (2026-11-07) | `1.88` | 4.6k | `MIT` | **Generated typed Rust functions** (ID, arg count, **arg types**, unused key warnings, `(Element)` rich splits) | Full Fluent | Strongest compile-time safety; small download count (audit carefully) |
| `es-fluent` | `0.22.0` (2026-11-24) | `1.99` | 12.3k | `MIT OR Apache-2.0` | Rust-derive-first (`#[derive(EsFluent)]`), checks fallback `.ftl` | Full Fluent; great for Rust enums | Rapid churn (`0.22`); fits `1.100.0` MSRV |
| `fluent-templates` | `0.15.1` (2026-08-05) | `1.70.0` | 382k | `MIT/Apache-2.0` | **None** (runtime string keys) | Full Fluent | Reject as primary call-site API |
| `icu` (ICU4X) | `2.4.0` (2026-10-22) | `1.88` | 1.23M | `Unicode-3.0` | Typed Rust APIs | Dates, times, numbers, lists, collation, plurals (CLDR 49) | **Recommended companion** to Fluent |
| `sys-locale` | `0.3.2` (2024-11-01) | `1.56` | 19.4M | `MIT OR Apache-2.0` | n/a | Reads OS active BCP-47 locale | **Recommended** for `language = "system"` |
| `unic-langid` | `0.9.6` (2025-05-09) | unset | 13.4M | `MIT OR Apache-2.0` | Validated BCP-47 tags | Locale negotiation | Used by Fluent & `i18n-embed` |
| `mf2` | `3.0.0` (2026-10-08) | `1.88` | 4.4k | `MIT AND Unicode-3.0` | `tr!()` build-script check | Unicode MessageFormat 2 | Watch long-term; immature tooling today |
| `rust-i18n` | `4.2.4` (2026-09-29) | unset | 2.67M | `MIT` | Key check only (YAML) | Weak (no asymmetric gender/case/terms) | Reject |
| `rosetta-i18n` | `0.1.4` (2026-08-06) | unset | 19.7k | `ISC` | Generated functions | Minimal JSON; no Fluent grammar | Reject |
| `gettext-rs` | `0.9.0` (2026-11-29) | unset | 818k | `MIT` | None by default | Source-string keyed (needs manual `pgettext`); C lib on Windows | Reject |

### Subtle Fluent pitfall: bidi isolation marks (`FSI` / `PDI`)

By default, `fluent-bundle` wraps every interpolated variable in Unicode
bidirectional isolation characters: `U+2068` (First Strong Isolate) and
`U+2069` (Pop Directional Isolate), via `set_use_isolating(true)`.

- **Good for display:** an Arabic or Hebrew username inside an English
  sentence (`"\u{2068}أحمد\u{2069} reacted to your message"`) will not
  flip punctuation backwards.
- **Gotchas to handle deliberately:**
  1. Plain string equality checks in tests fail if they omit `U+2068` /
     `U+2069`.
  2. Some fonts / platform text shapers render tofu boxes or stray
     spaces for invisible isolate marks — test against GPUI's `font-kit`
     / DirectWrite / CoreText / Cosmic-Text path on all three platforms.
  3. Screen readers on UIA / AT-SPI occasionally misread isolates inside
     accessible attributes; verify with `kyubi-ctl a11y` and keep an
     explicit helper policy for `aria_label` vs display text.

## Recommended design

### Architecture and crate boundaries

Create a tiny pure-formatting shell crate `crates/kyubi-i18n/` (or
module inside `kyubi-ui` + thin trait in `kyubi-feature-api`):

- **Engine:** Project Fluent (`fluent-bundle` 0.16 / `fluent-syntax`
  0.12) + `unic-langid` 0.9.6 + `sys-locale` 0.3.2 + selective ICU4X 2.4
  sub-crates (`icu_datetime`, `icu_decimal`, `icu_list`, `icu_collator`
  — never the whole kitchen-sink blob if compile time/size hurts).
- **Compile-time typed facade (two viable picks):**
  - *Option 1 (lowest supply-chain risk):* `i18n-embed` 0.16 +
    `i18n-embed-fl` 0.10.1 plus a small CI validator script over
    `fluent-syntax` checking: (a) valid FTL parse for every locale, (b)
    every variable used in a translation exists in the `en` fallback
    message, (c) unused fallback keys, (d) no forbidden HTML/control
    characters, and (e) duplicate/empty IDs.
  - *Option 2 (strongest type safety + inline GPUI elements):* either
    `fluent-typed` 0.10.1 (after `cargo vet` audit) **or** a ~250-line
    in-repo build script built on `fluent-syntax` 0.12 generating typed
    Rust functions with `Number` / `String` / `Element` slots! Because
    GPUI renders trees of elements (not HTML strings), splitting a
    message around `(Element)` slots preserves natural word order in
    every language without `unsafe` string slicing
    (`clippy::string_slice` is warned/denied in Kyubi!).
- **Modular per-crate `.ftl` files** (matching D10):
  - `locales/<lang>/core-ui.ftl` (workspace, chrome, dialogs, composer,
    timeline, accessibility)
  - `locales/<lang>/settings.ftl` (setting labels, descriptions, scope
    names)
  - `locales/<lang>/errors.ftl` (user-facing error sentences for typed
    `kyubi-core` / `HostError` enums)
  - `crates/kyubi-feature-<name>/locales/<lang>/<name>.ftl` (each
    feature module owns and bundles its own translations; deleting the
    module crate deletes its strings too!).
- **Fallback chain:**
  `user/system locale -> generic language (e.g. de-AT -> de) -> en`
  (embedded in the binary via `include_str!` / `rust-embed` so zero
  runtime file missing crashes can happen).
- **Optional user locale overrides:** allow dropping `.ftl` files into
  `<config>/locales/<lang>/` (size-capped, e.g. ≤ 1 MiB per file,
  hot-reloaded like settings/themes) so translators can test a live
  translation without recompiling Rust!

### Strict separation of UI language from `kyubi-core`, wire traffic and logs

| Surface | Localised? | Why |
|---|---|---|
| Visible UI labels, buttons, menus, tooltips, command palette titles & descriptions, error text, desktop notifications | **Yes** | User-facing chrome (palette fuzzy search should also match canonical English action IDs/titles as a secondary field so docs & muscle memory still work!) |
| AccessKit `aria_label` / descriptions / live-region announcements | **Yes** | Screen readers must speak the user's language (`kyubi-ctl a11y` tests pin `appearance.language = "en"` explicitly) |
| **`kyubi-core` (`verus!{}`)** | **No** — returns typed enums only | `kyubi-core` stays `vstd`-only with zero string/i18n dependency (D15). Replace `notify.rs`'s hardcoded `"New message"` (`NT-2`) with `NotificationBody::GenericPlaceholder \| NotificationBody::Plain(String)` so Verus still proves encrypted rooms only emit `GenericPlaceholder` while `kyubi-ui` formats `notify-generic-body`! |
| **Outbound Matrix wire text** (`kyubi_core::attachment::generated_text`: `"Voice message"`, `"Location"`, `"The poll has ended."`, poll fallback, neutral filenames `image.jpg`) | **NEVER** (fixed English) | **[D23](../architecture.md#decision-records), D16, `AT-5`**: localising outbound generated text reveals the sender's language and shrinks their anonymity set |
| **HTTP headers (`Accept-Language`)** | **NEVER sent** | **D23**: must match `matrix-rust-sdk` defaults |
| **Tracing logs (`tracing` event names & field names)** | **NEVER** | **D22**: structured outlines stay stable ASCII constants |
| **`accessibility_id`, `key_context`, action names (`workspace::Split`), automation `Snapshot` enum tags** | **NEVER** | **D25**: stable machine contracts independent of locale |
| **Settings files & JSON Schemas** | Keys **never**; UI labels **yes** | `settings.toml` keys remain canonical English; `settings.schema.json` keeps English defaults (optionally localised descriptions on demand) |
| **Timezone formatting** | Local UI display only; wire uses UTC ISO-8601 | Never insert locale-formatted dates into outbound message bodies ([privacy-and-security.md](../privacy-and-security.md#timezone-in-content)) |

Enforce the wire barrier statically: `kyubi-matrix` and `kyubi-net` do
**not** depend on `kyubi-i18n` at all!

### Settings and live switching

- New setting `appearance.language` (string, default `"system"`, accepts
  `"system"` or any valid BCP-47 tag such as `"en"`, `"de"`, `"ja"`,
  `"pl"`, `"qps-ploc"` in dev builds; max scope `application` initially,
  or `profile`).
- Changing `appearance.language` updates a GPUI `Global` (`LocaleState`)
  and calls `cx.refresh_windows()`, repainting every view live without
  restarting accounts or disrupting sync.
- Keystroke names (`ctrl`, `shift`, `space`, `enter`) stay careful: map
  display names cleanly (`key-space` vs `spaces-noun`) while keeping
  keymap files strictly canonical GPUI English tokens.

### Message-ID naming conventions & translator comments

Require every `.ftl` entry to follow `<domain>-<widget>-<role>`:

- Good: `dialog-account-remove-cancel = Cancel`,
  `tasks-row-cancel = Cancel`, `verification-sas-cancel = Cancel`.
- Bad: `common-cancel = Cancel` reused blindly across unrelated
  dialogs/verbs! (Share only identical *role + grammar* strings, never
  homographs.)
- Require translator comments (`# ...`) above every message that takes
  variables or is shorter than 3 words, explaining part of speech, UI
  placement and width constraint (e.g.
  `# Button label in narrow dock; max ~12 chars`).

### Quality gates: pseudolocalisation & RTL check

- **Dev/CI pseudolocale `qps-ploc`**: generated mechanically from `en`
  `.ftl` files (preserving Fluent syntax & `{ $var }` placeholders!),
  turning `Cancel` into `[!! Ĉàñĉéļ ~~~ !!]` (~35% length expansion for
  German/Finnish/Russian). Launching
  `kyubi --set appearance.language=qps-ploc` immediately catches:
  1. any leftover hardcoded English string (no brackets!);
  2. truncated buttons, narrow dock overflow, or clipped headers;
  3. bad Unicode font fallback.
- **RTL readiness (honest limit):** GPUI + Taffy's layout mirroring for
  right-to-left locales (`ar`, `he`, `fa`) is **not yet tested** on
  `gpui-pre` 0.3.14. Before advertising RTL locales as supported, run a
  spike checking Taffy `flex_row` mirroring, text alignment, cursor
  movement in `gpui-component` inputs, and bidi isolate rendering.

## Phased implementation plan

1. **Phase 1 — Infrastructure & wire-barrier check.** Choose
   `i18n-embed-fl` vs `fluent-typed` vs internal `fluent-syntax`
   codegen; add `kyubi-i18n` (no edge from `kyubi-matrix`/`kyubi-net`!);
   add `appearance.language`; replace `kyubi_core::notify`'s hardcoded
   `"New message"` string with a typed variant; add `.ftl` CI validation
   recipe (`just l10n-check`).
2. **Phase 2 — Extract `en` catalogue & pseudolocale.** Migrate
   `kyubi-ui` and `kyubi-feature-*` strings module by module (chrome &
   actions, dialogs, errors, settings, accessibility labels); pin `en`
   in live `kyubi-ctl` a11y tests; verify zero unbracketed strings under
   `qps-ploc`.
3. **Phase 3 — Locale formatting via ICU4X.** Route timeline timestamps,
   relative times, byte sizes, unread number grouping, list separators
   and room/member list collation through ICU4X 2.4.
4. **Phase 4 — Community translations & RTL spike.** Add translation
   guide (Weblate/Pontoon ready), runtime `<config>/locales/` reload for
   translators, and test bidi/RTL layout under `gpui-pre`.

## Candidate open questions

1. Prefer **`i18n-embed` + `i18n-embed-fl`** (5.8M recent dl, checks IDs
   and arg names), **`fluent-typed`** (4.6k recent dl, typed Rust
   functions + `(Element)` splits), or a
   **small in-repo codegen script** on `fluent-syntax` (10.7M recent dl,
   zero extra third-party macro crate)?
2. Should `appearance.language` have max scope `application` (matching
   `appearance.colours.mode`) or `profile`?
3. When switching away from English, should the command palette still
   match English command titles alongside localised titles?
   (Recommended: yes, ranked below exact localised matches.)
4. Should the repository enable a second real locale (e.g. one with
   complex plurals or longer words like German or Polish) early as a
   living smoke test alongside `qps-ploc`?

## Sources

Checked **2026-12-08**:

- Project Fluent Rust (`fluent-rs`):
  <https://github.com/projectfluent/fluent-rs>
- `fluent-typed` docs (structured `(Element)` messages & bidi):
  <https://docs.rs/fluent-typed/latest/fluent_typed/guide/structured_messages/index.html>
- `es-fluent` docs: <https://docs.rs/es-fluent/latest/es_fluent/>
- `i18n-embed` Fluent loader (`set_use_isolating`):
  <https://docs.rs/i18n-embed/latest/src/i18n_embed/fluent.rs.html>
- ICU4X changelog (2.4, Unicode 18 / CLDR 49):
  <https://raw.githubusercontent.com/unicode-org/icu4x/main/CHANGELOG.md>
- `mf2` docs (Unicode MessageFormat 2 for Rust):
  <https://docs.rs/mf2/latest/mf2/>
- Crates.io API (2026-12-08): `fluent` 0.17.0, `fluent-bundle` 0.16.0,
  `fluent-syntax` 0.12.0, `fluent-templates` 0.15.1, `i18n-embed`
  0.16.0, `i18n-embed-fl` 0.10.1, `fluent-typed` 0.10.1, `es-fluent`
  0.22.0, `icu` 2.4.0, `icu_plurals` 2.4.0, `sys-locale` 0.3.2,
  `unic-langid` 0.9.6, `mf2` 3.0.0, `rust-i18n` 4.2.4, `rosetta-i18n`
  0.1.4, `gettext-rs` 0.9.0.
- Local code: `deny.toml` (`Unicode-3.0`),
  `crates/kyubi-core/src/notify.rs`,
  [privacy-and-security.md](../privacy-and-security.md#file-names-bodies-and-generated-text).
