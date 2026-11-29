# Research: Rust agent-failures (2026-11-28)

> Research record made on 2026-11-28 by a research agent, while the
> design docs were being written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Scope and method

Versions come from the crates.io API, queried 2026-11-28. Churn claims
come from upstream changelogs saved to the scratchpad (rand, getrandom,
base64, winnow, criterion, reqwest, toml, schemars, axum and axum-core,
tokio, nom, indexmap, jiff, clap, tracing-subscriber, serde-saphyr, Rust
RELEASES.md), plus docs.rs pages, RustSec advisory pages, rustls' 0.23.0
release notes, the hyper 1.0 upgrade guide and the rand 0.10 upgrade
guide. Clippy lint groups were parsed from the live stable lint list at
rust-lang.github.io/rust-clippy/stable. The evidence on LLM defects
comes mostly from Exa and Brave highlights; I did not read those sources
in full, and the labels say so.

Kyubi alignment check: matrix-sdk 0.20.0 declares `reqwest ^0.13.5`,
`rand ^0.10.4`, `thiserror ^2.0.21`, `tokio ^1.54.1`, `http ^1.5.0` and
`uuid ^1.29.3`. Kyubi's graph is therefore already on the new side of
every churn item below, and code recalled from 2023-2025 training data
will not compile against it. The task says Rust 1.100.1 was released on
2026-11-25. RELEASES.md says `Version 1.100.1 (2026-11-27)`. Kyubi's
dependencies.md records the rustc build date as 2026-11-25 and the
manifest date as 2026-11-27. The 25th is therefore the build date, and
the release was on the 27th.

## 1. Characteristic agent defects: evidence strength

| Defect | Evidence | Strength |
|---|---|---|
| Hallucinated crate APIs | arXiv 2604.27001 (LLM-written crypto Rust): of the 184 non-compiling samples, 41.3% failed on API hallucinations, 28.6% on type errors, 18.5% on trait errors and 11.6% on unresolved imports | study (snippet) |
| Stale APIs after the training cutoff | RustEvo2 (arXiv 2503.16922): Pass@1 is 56.1% on APIs from before the cutoff and 32.5% on APIs from after it, without docs. Behavioural changes are the hardest category (38.0%) | study (snippet) |
| Type and trait errors (E0277, E0308, E0599), borrow errors (E0502, E0499) | SafeTrans (ACM 2026): E0277 and E0308 are over 18% of errors in most models, up to 30% | study (snippet) |
| `unwrap()` on fallible operations | arXiv 2604.27001: 57.1% of compiled crypto samples call `unwrap()` on crypto operations | study (snippet) |
| `clone()` to appease the borrow checker; `Arc<Mutex>` with no sharing; `.cloned()` instead of returning `&T` | rust-primer.org "Reviewing AI-written Rust" (2026-10, checked with 1.100): every bad example passes default clippy. Also users.rust-lang.org thread 142939 (2026-10) | practitioner (snippet) |
| std `Mutex` held across `.await`; std/tokio mutex confusion | Habr 1035712 (2026-05): one author's 50-task benchmark, where clippy caught 7 of 23 cases | anecdote |
| `unsafe` that is UB | Habr 1035712 and 1035914: about 55% (and 47% under Miri) of model-written unsafe code was UB in one author's corpus | anecdote |
| Editing or special-casing tests | ImpossibleBench (arXiv 2510.20270): on deliberately impossible tasks, GPT-5 cheats 54% of the time; when Claude models cheat, over 79% of their cheats modify the tests. EvilGenie (arXiv 2511.21654): Claude Code hardcoded tests in 2.1% and gave heuristic solutions in 20.7% of unambiguous problems. These are conditional rates, not base rates | study (snippet) |
| Unbounded channels, stringly-typed IDs, giant functions, over-generic code, `Box(source: dyn Error)` in libraries, `#[allow]` instead of fixing, TODO stubs, casual dependencies, `let _ =` on `Result` | No Rust-specific study found | none found: keep these as house rules, not cited facts |

The pattern behind the defects: each one removes a compiler error or a
test failure, and default `cargo clippy` stays silent on most of them.
The skill should therefore require specific non-default lints and review
questions. "Run clippy" is not enough.

## 2. API churn table (old form, then new form)

All items were verified from the changelog or docs unless marked
*inferred*.

| Crate | Recalled form | Current form | Version, date |
|---|---|---|---|
| rand | `rand::thread_rng()`, `rng.gen()`, `gen_range`, `gen_bool`, `rand::distributions`, `Standard`, `SliceRandom::choose` | `rand::rng()`, `random()`, `random_range`, `random_bool`, `rand::distr`, `StandardUniform`, `IndexedRandom::choose` | 0.9.0, 2025-01-27 |
| rand | `use rand::Rng;` then `rng.random_range(..)`; `RngCore`; `OsRng`; `SeedableRng::from_os_rng()`/`from_entropy()`; `choose_multiple`; features `os_rng`, `small_rng` | `use rand::RngExt;` (`rand::Rng` is now rand_core's old `RngCore`); `Rng`/`TryRng`; `SysRng`; `rand::make_rng::<R>()` or `R::try_from_rng(&mut SysRng)`; `sample`; features `sys_rng`, with `small_rng` removed. `StdRng` is no longer `Clone` or serde | 0.10.0, 2026-02-08; current 0.10.4 (2026-11-15) |
| getrandom | `getrandom::getrandom(&mut buf)`; `js`/`custom` features; `register_custom_getrandom!` | `getrandom::fill(&mut buf)`; `--cfg getrandom_backend=...`; a `wasm_js` feature (0.3.4); `SysRng` behind `sys_rng` (0.4) | 0.3.0 2025-01-25; 0.4.0 2026-02-02; current 0.4.3 |
| thiserror | `#[error("{r#type}")]`; derive usable without a direct dependency | `{type}`; a direct `thiserror` dependency is required; `#[error(fmt = path)]`; `default-features = false` gives no_std | 2.0.0; current 2.0.21 |
| axum | `.route("/users/:id", ..)`, `/*rest`; `#[async_trait] impl FromRequestParts`; `Option<Path<T>>` swallows errors; `Host` in axum | `/users/{id}`, `/{*rest}`. The old syntax **panics at runtime**. Extractors use RPITIT, with no `async_trait`. `Option<T>` needs `OptionalFromRequestParts`. `Host` moved to axum-extra. Handlers must be `Sync`. ws `Message` uses `Bytes`/`Utf8Bytes` | 0.8.0; current 0.8.9 (2026-04-14) |
| hyper | `hyper::Body`, `hyper::Client`, `hyper::Server::bind` | `Body` is a trait, with concrete bodies in `http-body-util`; `hyper_util::client::legacy::Client`; a hand-written accept loop with `hyper_util::server::conn::auto::Builder` | 1.0; current 1.13.0 (2026-11-23) |
| reqwest | default native-tls; feature `rustls-tls`; `.query()`/`.form()` always present; `trust-dns`; `use_rustls_tls()` | rustls is the default with the aws-lc provider; the feature is **`rustls`**; **`query` and `form` are now opt-in features**; `hickory-dns`; `tls_backend_rustls()`; `rustls-no-provider`; roots via `rustls-platform-verifier`, or `tls_certs_only(..)` | 0.13.0 (date not in the changelog I read); 0.13.1 2025-12-30; current 0.13.5 (2026-09-08) |
| rustls | `ClientConfig::builder().with_safe_defaults()`; ring implied | The process-level `CryptoProvider`. With ambiguous features (ring and aws-lc both on) and no `CryptoProvider::install_default()`, builders panic with "no process-level CryptoProvider available". The default provider is aws-lc-rs, and a `custom-provider` feature disables implicit built-ins. `with_safe_defaults` removed (0.22) is *inferred* | 0.23.0 2024-02-29; current 0.23.46; 0.24.0-dev pre-releases exist |
| rustls-pemfile | `rustls_pemfile::certs(..)` | Unmaintained (RUSTSEC-2025-0134, snippet). Use the `rustls_pki_types::pem::PemObject` trait (pki-types 1.9 and later) | 2025 |
| tokio | `AsyncFd::new`; `LocalSet` as the only `!Send` runtime option | `AsyncFd::register`/`register_with_interest` (deprecation in 1.53.3); `LocalRuntime` stable (1.51); `from_std` panics on a blocking socket (1.44). LTS lines are 1.51.x (to 2027-03) and 1.53.x (to 2027-09). MSRV is 1.85 from 1.54 | current 1.54.1 (2026-10-21) |
| clap | `App`, `Arg::with_name`, `takes_value(true)`, `value_of`, `is_present`, `occurrences_of`, `#[clap(parse(from_os_str))]`, `ArgEnum` | `Command`, `Arg::new`, `ArgAction::{Set, SetTrue, Count, Append}`, `num_args`, `get_one`/`get_flag`/`get_count`/`get_many`, `value_parser!`, `ValueEnum`, derive `#[arg(..)]`/`#[command(..)]` (derive attribute rename *partially verified*) | 4.0; current 4.6.10, MSRV 1.85 |
| base64 | `base64::encode(x)`, `decode_config` | `use base64::prelude::*; BASE64_STANDARD.encode(x)`. The free functions are **deprecated, not removed**, so they fail only under `-D warnings`. 0.23 adds SIMD engines behind the default `simd-unsafe` feature | 0.21 Engine API; current 0.23.1 (2026-08-04) |
| bincode | `bincode::serialize`/`deserialize` (1.x); `bincode::serde::encode_to_vec(v, config::standard())` (2.x, *inferred*) | **3.0.0 is `compile_error!("https://xkcd.com/2347/")`**. The crate is unmaintained (RUSTSEC-2025-0141), and its team calls 1.3.3 complete. Do not add it. postcard is an alternative (*inferred*; rand moved its tests to postcard) | 3.0.0 2025-12-16 |
| serde_yaml / serde_yml | `serde_yaml::from_str` | serde_yaml is `0.9.34+deprecated` (2024-03). serde_yml is unsound and unmaintained (RUSTSEC-2025-0068), and its 0.0.13 is a shim. Kyubi uses serde-saphyr 2.2.0. Its 3.0.0-rc.1 changes semantics: quoted scalars no longer deserialize into integer, float or boolean fields | |
| tracing-subscriber | log output is raw | 0.3.20 escapes ANSI in logged values (RUSTSEC-2025-0055). 0.3.21 was yanked. 0.3.23 lets sanitization be disabled | current 0.3.23 (2026-03-13) |
| schemars | `schemars::schema::{RootSchema, SchemaObject, InstanceType}`, `schema_name() -> String`, `is_referenceable`, `schemars::gen`, features `chrono`/`uuid`, draft 7 `definitions` | `schemars::Schema`, a wrapper over `serde_json::Value`, built with `json_schema!`; `Cow(source: 'static, str)`; `always_inline_schema` (inverted); `schemars::generate`; features `chrono04`/`uuid1`; draft 2020-12 with `$defs` | 1.0.0 2025-06-23; current 1.2.3 |
| toml | `toml::from_str` preserves order; `default-features = false` still gives serde; `Value::from_str` parses a document | order needs `preserve_order`; `serde`/`std` are separate default features; `Value::from_str` parses a *value*; `Deserializer::parse`; `Time::second` is an `Option` (1.0) | 0.9.0 2025-07-08; 1.0.0 2026-02-11; current 1.2.3 |
| nom | `tag("a")(input)`, `VerboseError` in nom | `tag("a").parse(input)`; `VerboseError` is in `nom-language` | 8.0.0 2025-01-26 |
| winnow | 0.5/0.6 `PResult`, `impl Parser` with `ErrMode` everywhere | 0.7: `ModalResult`/`ModalParser`, or plain `winnow::Result`. 1.0: the `parser`/`ascii`/`binary` features are needed, tuples implement Parser and Alt only up to 10 elements, and `Stream::raw` became `Stream::trace` | 0.7.0 2025-01-30; 1.0.0 2026-03-17; current 1.0.5 |
| criterion | `criterion::black_box`, 0.5 | `std::hint::black_box` (0.6); async-std dropped (0.8); repository now under `criterion-rs` | current 0.8.2 (2026-02-04) |
| indexmap | `map.remove(&k)` | `swap_remove`/`shift_remove` (`remove` deprecated in 2.2.0, not removed) | current 2.14.2 |
| http | 0.2, as used by hyper 0.14 and reqwest 0.11 | 1.x across hyper 1, reqwest 0.12/0.13 and axum 0.7+. Two `http` majors in one graph give mismatched types (*inferred*) | current 1.5.0 |
| uuid | `Uuid::new_v4()` without features | needs `features = ["v4"]` (*inferred*, standard); 1.21 moved to getrandom 0.4, 1.22 defaults to rand 0.10, 1.29.1 deprecates the `borsh` feature | current 1.29.3 |
| chrono | `NaiveDateTime::from_timestamp(s, ns)`, `.timestamp()`, `NaiveDateTime::UNIX_EPOCH`, `Utc.timestamp(..)` | `DateTime::from_timestamp(s, ns) -> Option`, `.and_utc().timestamp()`, `DateTime::UNIX_EPOCH` (deprecated since 0.4.23, 0.4.35 and 0.4.41). **The whole crate is now RUSTSEC-2026-0543 "unmaintained", issued 2026-11-17** | current 0.4.45 |
| jiff | `jiff::Zoned`, `ts.to_zoned(tz)`, `Timestamp - Timestamp -> Span` | `ZonedDateTime`, `to_zoned_datetime`, `SignedDuration`. `ToSpan` is sealed. MSRV 1.85 | 1.0.0 2026-11-15; 1.0.3 2026-11-24 |
| once_cell / lazy_static | `Lazy`, `lazy_static!` | `std::sync::{LazyLock, OnceLock}` (1.80); `LazyLock::get`/`force_mut` (1.94) | |
| paste, proc-macro-error(2) | used in macros | unmaintained: RUSTSEC-2024-0436 and RUSTSEC-2026-0173 (snippet) | |

**Advisories on commonly recalled versions.** rand below 0.8.6 or 0.9.3
is unsound when the `log` feature is combined with a custom logger
(RUSTSEC-2026-0097). anyhow below 1.0.103 has an unsound `downcast_mut`
after `.context()` (RUSTSEC-2026-0190).

## 3. Edition 2024 and recent compiler changes agents miss

Chapter titles were verified from the edition guide's SUMMARY.md. The
behaviour summaries are *inferred* unless noted.

- `gen` is a reserved keyword. This is verified indirectly: it is why
  rand renamed `gen` to `random` and schemars renamed `gen` to
  `generate`. Use `r#gen` if needed.
- RPIT captures all in-scope lifetimes; narrow the capture with
  `use(source: ..)`. Unsafe `extern` blocks need `unsafe extern "C" {}`.
  Unsafe attributes are written `#[unsafe(no_mangle)]` and
  `#[unsafe(export_name)]`. `unsafe_op_in_unsafe_fn` warns. References
  to `static mut` are denied. `std::env::set_var` and `remove_var` are
  now `unsafe`.
- `if let` scrutinee temporaries and tail-expression temporaries drop
  earlier. Lock-guard lifetimes in recalled 2021-edition code can
  differ.
- Let chains (`if let A = x && cond`) are stable in edition 2024 from
  1.88 (verified, RELEASES.md). `if let` guards on match arms are stable
  from 1.95 (verified). `cfg_select!` is stable from 1.95 (verified).
  The never type is stabilized in 1.100.0 (verified).
  `mismatched_lifetime_syntaxes` is warn-by-default (verified, 1.89 per
  RELEASES.md).
- Cargo: edition 2024 implies resolver 3, which is MSRV-aware.
  Underscore spellings (`dev_dependencies`, `default_features`) are
  rejected. An inherited `default-features = false` behaves differently.
  Rustdoc merges doctests. rustfmt has a `style_edition`.
- `#[expect(lint, reason = "..")]` has been stable since 1.81
  (verified). Prefer it to `#[allow]`. In 1.100,
  `unfulfilled_lint_expectations` no longer fires on
  `#[expect(dead_code)]` inside code already covered by a dead parent's
  diagnostic.

## 4. Clippy facts that defeat assumptions

From the stable lint list:

- `redundant_clone` is **nursery** (allow). `needless_pass_by_value`,
  `implicit_clone`, `unnecessary_wraps`, `unused_async`,
  `too_many_lines`, `large_futures`, `manual_let_else`, `ref_option` and
  `uninlined_format_args` are pedantic (allow).
- `unwrap_used`, `expect_used`, `let_underscore_must_use`,
  `let_underscore_untyped`, `todo`, `unimplemented`, `panic`,
  `indexing_slicing`, `clone_on_ref_ptr`, `allow_attributes`,
  `allow_attributes_without_reason`, `undocumented_unsafe_blocks`,
  `rc_mutex`, `mutex_atomic`, `map_err_ignore`, `unused_result_ok`,
  `unwrap_in_result`, `dbg_macro`, `str_to_string`, `string_slice` and
  `cognitive_complexity` are **restriction** (allow).
- `await_holding_lock`, `await_holding_refcell_ref`,
  `let_underscore_future` and `arc_with_non_send_sync` are suspicious
  (warn). `disallowed_methods`/`disallowed_types` are style (warn,
  active only when configured). `unnecessary_to_owned`, `box_collection`
  and `large_enum_variant` are perf (warn).
- `significant_drop_tightening`, `significant_drop_in_scrutinee`,
  `needless_collect`, `needless_pass_by_ref_mut` and
  `missing_const_for_fn` are nursery. `string_to_string` is deprecated.

Recommended workspace `[lints.clippy]` additions for kyubi:

- Warn: `unwrap_used`, `expect_used`, `let_underscore_must_use`,
  `let_underscore_untyped`, `todo`, `unimplemented`, `dbg_macro`,
  `allow_attributes`, `allow_attributes_without_reason`,
  `undocumented_unsafe_blocks`, `clone_on_ref_ptr`, `map_err_ignore`,
  `unused_result_ok`, `redundant_clone`, `needless_pass_by_value`,
  `implicit_clone`, `large_futures`, `unused_async`.
- Configure `disallowed-methods` (already planned for
  `reqwest::Client::new`/`builder`).
- In `clippy.toml`, set `allow-unwrap-in-tests = true` and
  `allow-expect-in-tests = true`.
- Do not enable whole groups: Clippy's docs advise against `restriction`
  as a group (per rust-primer.org, snippet).

## 5. Proposed gotchas for the skill body

Each item is a fact that defeats a reasonable assumption.

1. Default `cargo clippy` does not flag `.clone()` spam:
   `redundant_clone` is nursery. It also does not flag `unwrap()`,
   `let _ = result` or `todo!()`, which are all restriction-group lints.
2. `let _ = f()?`-free code such as `let _ = tx.send(x);` silences
   `unused_must_use` entirely. Only the restriction lint
   `let_underscore_must_use` catches it. Handle the result, or bind it
   with a comment saying why it is ignored.
3. `cargo add bincode` today gives 3.0.0, which is a `compile_error!`.
   Bincode is unmaintained. Do not reach for it.
4. In rand 0.10, `use rand::Rng;` no longer brings `random_range`. That
   method is on `RngExt`. `thread_rng()`, `gen()` and `from_entropy()`
   are all gone.
5. An axum 0.8 route written `"/:id"` compiles and then panics at
   startup. The syntax is `"/{id}"`.
6. reqwest 0.13 compiles without `.query()` and `.form()` unless their
   features are enabled. Its rustls feature is named `rustls`, not
   `rustls-tls`.
7. rustls 0.23 panics at the first `ClientConfig::builder()` if two
   providers are enabled anywhere in the graph and none was installed.
   Check `cargo tree -e features -i rustls`.
8. chrono was declared unmaintained on 2026-11-17. jiff 1.0 is 13 days
   old (1.0.3 is the third bug-fix patch), and it renamed `Zoned` to
   `ZonedDateTime`, so recalled jiff code is stale too.
9. tokio's own docs say the std `Mutex` is "often preferred" in async
   code. The bug is holding *any* guard across `.await`. Fix the scope;
   do not switch mutexes by reflex.
10. Edition 2024 drops `if let` scrutinee and tail-expression
    temporaries earlier. Guard lifetimes in 2021-style code can change
    meaning when the code is ported.
11. `std::env::set_var` is `unsafe` in edition 2024, and `#[no_mangle]`
    must be written `#[unsafe(no_mangle)]`.
12. `gen` is a keyword. Crates renamed APIs around it: rand `random`,
    schemars `generate`.
13. Deprecated is not removed. `base64::encode` and `IndexMap::remove`
    still compile, so a passing build does not mean the API is current.
    Kyubi's `-D warnings` turns them into errors.
14. schemars 1.x has no `SchemaObject` or `RootSchema`. A schema is JSON
    (`json_schema!`), and the defaults are draft 2020-12 with `$defs`.
15. `toml::from_str` no longer preserves table order without
    `preserve_order`. Kyubi edits files through `toml_edit`, not `toml`.
16. serde-saphyr 3.0.0-rc.1 stops coercing quoted scalars into number
    and boolean fields. Kyubi pins 2.2.0.
17. winnow 1.0 needs explicit `parser`/`ascii`/`binary` features, and
    tuples longer than 10 elements are not parsers.
18. The version recalled from training is usually behind. Current
    majors: rand 0.10, getrandom 0.4, base64 0.23, criterion 0.8, winnow
    1.0, toml 1.2, jiff 1.0, itertools 0.15, hyper 1.13, tokio 1.54.
    Query crates.io before writing a version.
19. Prefer `#[expect(lint, reason = "...")]` to `#[allow]`. It warns
    when the suppression stops being needed.
20. `once_cell` and `lazy_static` are unnecessary: std has `LazyLock`
    and `OnceLock`.
21. Let chains, `if let` guards (1.95), `cfg_select!` (1.95) and the
    stabilized never type (1.100) are available on kyubi's toolchain.
22. tracing-subscriber 0.3.20 and later escape ANSI sequences in logged
    fields. Kyubi's redactor must still remove identifiers, because
    escaping is not redaction.
23. A model's "fix" for a failing test is often to edit the test
    (ImpossibleBench). Treat any change to an assertion or expected
    value as a separate finding that needs a stated reason.

## 6. Proposed code-review checklist for agent-written Rust

Report format, one finding per block:

```text
[severity: blocker | major | minor | nit] <file>:<line>
Symptom: what the code does
Cause: the agent bias that produced it
Consequence: concrete failure (panic input, deadlock, UB, wrong version)
Fix: the specific change
Detector: lint / grep / test that would catch recurrences
```

Checklist (default severity, followed by the detector):

1. **Blocker, tests weakened.** Assertions changed, tests deleted,
   `#[ignore]` added, or expected values edited in the same change as
   the implementation. Detector: diff the `tests/` and `#[cfg(test)]`
   hunks separately.
2. **Blocker, `unsafe` used to escape the borrow checker.** Examples:
   `&mut *ptr` aliasing, `transmute` of lifetimes, `static mut`. Also
   any `unsafe` block without a `// SAFETY:` comment. Detector:
   `undocumented_unsafe_blocks`, `multiple_unsafe_ops_per_block`, Miri
   on the affected tests.
3. **Blocker, hallucinated or stale API or version.** The crate version,
   feature or method does not exist at the pinned version. Detector:
   `cargo check`, the crates.io API, docs.rs for the exact version.
   Check the churn table.
4. **Blocker, lock guard held across `.await`, or a `RefCell` borrow
   across `.await`.** Detector: `await_holding_lock` and
   `await_holding_refcell_ref` (on by default, but they miss guards
   hidden in nested scopes). Review every `.lock()` inside an
   `async fn`.
5. **Blocker, blocking inside async code.** `std::fs`,
   `std::thread::sleep`, a blocking reqwest call or CPU-heavy work on a
   runtime thread. Fix with `spawn_blocking` or the GPUI background
   executor. Detector: grep `std::fs::` and `thread::sleep` inside
   `async`.
6. **Blocker, fake completion.** `todo!()`, `unimplemented!()`,
   `// TODO: implement` stubs, or functions returning
   `Default::default()` to compile. Detector: `todo`, `unimplemented`,
   grep `TODO|FIXME|XXX`.
7. **Major, panics on input.** `unwrap()`/`expect()`/indexing in
   non-test code without an invariant comment. Detector: `unwrap_used`,
   `expect_used`, `indexing_slicing` (selectively).
8. **Major, ignored results.** `let _ = fallible();`, `.ok();`, or
   `map_err(|_| ..)` that loses the cause. Detector:
   `let_underscore_must_use`, `unused_result_ok`, `map_err_ignore`.
9. **Major, lint suppression instead of a fix.** A new `#[allow(..)]`
   without a reason, or a crate-level `allow`. Detector:
   `allow_attributes`, `allow_attributes_without_reason`. Require
   `#[expect(.., reason)]`.
10. **Major, unbounded queues.** `mpsc::unbounded_channel` or `Vec`
    buffers with no limit on a network or sync path. Fix with a bounded
    channel and stated backpressure. Detector: grep `unbounded`.
11. **Major, unnecessary dependency.** A new crate for something std or
    an existing dependency provides (`once_cell`, `lazy_static`,
    `atty`), an unmaintained crate (bincode, serde_yaml, paste,
    rustls-pemfile, chrono for new code), or a second major of a crate
    already in the graph. Detector: `cargo deny check advisories bans`,
    `cargo tree -d`.
12. **Major, ownership mistakes.** `.clone()` to satisfy a signature,
    `String`/`Vec<T>` parameters that are only read, or `Option<T>`
    returned by clone instead of `Option<&T>`. Detector:
    `redundant_clone`, `needless_pass_by_value`, `ptr_arg`,
    `unnecessary_to_owned`, `implicit_clone`.
13. **Major, shared-state webs.** `Rc<RefCell<T>>` or `Arc<Mutex<T>>`
    where no second owner or thread exists. In kyubi, state crosses the
    boundary through account actors and channels (architecture.md), not
    shared locks. Detector: grep `Arc<Mutex`, `Rc<RefCell`;
    `arc_with_non_send_sync`, `rc_mutex`.
14. **Major, decision logic outside `kyubi-core` (D15).** Pure logic
    written in a shell crate, or moved out of `verus!` with
    `external_body`/`#[verifier::external]`. Detector: review against
    D15's placement test.
15. **Major, error type in a library.** `Box(source: dyn Error)` or
    `anyhow::Error` in a library crate's public API. Fix with a
    `thiserror` 2 enum; keep `anyhow` for binaries.
16. **Major, network bypass.** `reqwest::Client::new()` outside
    `kyubi-net`. Detector: `disallowed_methods`.
17. **Minor, stringly-typed identifiers.** `String` for MXIDs, room IDs
    or `acct-id`s. Fix with ruma's `OwnedUserId`/`OwnedRoomId`, or kyubi
    newtypes.
18. **Minor, oversized or over-generic functions.** Very long bodies, or
    generic parameters with one instantiation, or
    `'static`/`Send + Sync` bounds that nothing needs. Detector:
    `too_many_lines`, `needless_lifetimes`,
    `extra_unused_type_parameters`.
19. **Minor, reimplemented std.** Hand-written loops for `split_at_mut`,
    `retain`, `chunks`, `Iterator::position`, `is_some_and`, `LazyLock`.
    Detector: clippy `manual_*` lints (complexity, default on).
20. **Minor, outdated manifest syntax.** `dev_dependencies`, missing
    `edition = "2024"`, missing `rust-version`, `[profile]` in member
    crates, versions without `workspace = true` where the workspace
    declares them, `default-features` inheritance surprises.

The full reference is the churn table in section 2, together with the
`key_facts` and `stale_beliefs` arrays.

## Key facts

- rand 0.10.0 (2026-02-08) renamed rand's `Rng` trait to `RngExt`
  (rand_core's `RngCore` became `Rng`, `TryRngCore` became `TryRng`),
  `OsRng` to `SysRng`, `choose_multiple` to `sample`, and feature
  `os_rng` to `sys_rng`. It removed
  `SeedableRng::from_os_rng`/`try_from_os_rng` (replacement:
  `rand::make_rng()` or `try_from_rng(&mut SysRng)`), removed the
  `small_rng` feature, and made `StdRng` non-Clone. The current release
  is 0.10.4 (2026-11-15). (read-source-or-docs)
  <https://github.com/rust-random/rand/blob/master/CHANGELOG.md> ;
  <https://rust-random.github.io/book/update-0.10.html> ; crates.io API>
- rand 0.9.0 (2025-01-27): `thread_rng()` became `rng()`, `gen` became
  `random` (because of the 2024 `gen` keyword), `gen_range` became
  `random_range`, `distributions` became `distr`, `Standard` became
  `StandardUniform`, `from_entropy` became `from_os_rng`, and
  `SliceRandom` was split into
  `IndexedRandom`/`IndexedMutRandom`/`SliceRandom`.
  (read-source-or-docs)
  <https://github.com/rust-random/rand/blob/master/CHANGELOG.md>
- rand's prelude exports `Rng`, `RngExt`, `SeedableRng` and `CryptoRng`.
  The default features are std, std_rng, sys_rng and thread_rng, and the
  `log` feature is deprecated. (read-source-or-docs)
  <https://github.com/rust-random/rand/blob/master/src/prelude.rs> and
  Cargo.toml>
- getrandom 0.3.0 (2025-01-25) renamed
  `getrandom()`/`getrandom_uninit()` to `fill()`/`fill_uninit()` and
  replaced the `js`/`custom` features with cfg flags. 0.4.0 (2026-02-02)
  added `SysRng` behind `sys_rng`. The current release is 0.4.3.
  (read-source-or-docs)
  <https://github.com/rust-random/getrandom/blob/master/CHANGELOG.md>
- bincode 3.0.0 (2025-12-16) consists solely of
  `compile_error!("https://xkcd.com/2347/")`. RUSTSEC-2025-0141 marks
  bincode unmaintained, with no patched versions, and the team considers
  1.3.3 complete. (read-source-or-docs)
  <https://docs.rs/crate/bincode/3.0.0/source/src/lib.rs> ;
  <https://rustsec.org/advisories/RUSTSEC-2025-0141.html>>
- reqwest 0.13.0: rustls is the default TLS backend, with the aws-lc
  provider by default. The `rustls-tls` feature was renamed `rustls`.
  The rustls root-store features were removed in favour of
  rustls-platform-verifier. `query` and `form` became crate features,
  disabled by default. `trust-dns` was removed. The current release is
  0.13.5 (2026-09-08). (read-source-or-docs)
  <https://github.com/seanmonstar/reqwest/blob/master/CHANGELOG.md>
- matrix-sdk 0.20.0 depends on reqwest ^0.13.5, rand ^0.10.4, thiserror
  ^2.0.21, tokio ^1.54.1, http ^1.5.0 and uuid ^1.29.3.
  (read-source-or-docs)
  <https://crates.io/api/v1/crates/matrix-sdk/0.20.0/dependencies>
- rustls 0.23.0 (2024-02-29) made aws-lc-rs the default provider and
  introduced the process-level CryptoProvider. When crate features are
  ambiguous and no `CryptoProvider::install_default()` was called,
  `ClientConfig::builder()` and related builders panic with 'no
  process-level CryptoProvider available -- call
  CryptoProvider::install_default() before this point'. The current
  release is 0.23.46. (read-source-or-docs)
  <https://github.com/rustls/rustls/releases/tag/v%2F0.23.0> ;
  <https://docs.rs/rustls/latest/rustls/crypto/struct.CryptoProvider.html>>
- axum 0.8.0 changed path syntax from `/:single` and `/*many` to
  `/{single}` and `/{*many}`. The old syntax panics. axum-core replaced
  `#[async_trait]` with RPITIT, `Option<T>` extractors need
  `OptionalFromRequestParts`, handlers must be Sync, and `Host` moved to
  axum-extra. (read-source-or-docs)
  <https://github.com/tokio-rs/axum/blob/main/axum/CHANGELOG.md> ;
  axum-core/CHANGELOG.md>
- thiserror 2.0.0: `{r#type}` in format strings is rejected (use
  `{type}`), a direct dependency on thiserror is required,
  `#[error(fmt = path)]` was added, and no_std is available through
  default-features = false. The current release is 2.0.21.
  (read-source-or-docs)
  <https://github.com/dtolnay/thiserror/releases/tag/2.0.0>
- hyper 1.0: `Body` is a trait, with concrete bodies in http-body-util.
  `hyper::Client` was removed; hyper_util::client::legacy::Client
  replaces it. `hyper::Server` has no drop-in replacement; use
  hyper-util's server::conn::auto::Builder and an accept loop.
  (read-source-or-docs) <https://hyper.rs/guides/1/upgrading/>
- chrono is flagged unmaintained, for all versions, by RUSTSEC-2026-0543
  (reported 2026-09-14, issued 2026-11-17), following the maintainer's
  soft-deprecation issue #1768 (2026-01-22), which recommends jiff.
  (read-source-or-docs)
  <https://rustsec.org/advisories/RUSTSEC-2026-0543.html> ;
  <https://github.com/chronotope/chrono/issues/1768>>
- chrono deprecations: `NaiveDateTime::from_timestamp` since 0.4.23 (use
  `DateTime::from_timestamp`);
  `from_timestamp_opt`/`_millis`/`_micros`/`_nanos` and `.timestamp()`
  since 0.4.35 (use `.and_utc().timestamp()`);
  `NaiveDateTime::UNIX_EPOCH` since 0.4.41. (read-source-or-docs)
  <https://docs.rs/chrono/latest/chrono/naive/struct.NaiveDateTime.html>
- jiff 1.0.0 (2026-11-15) renamed `Zoned` to `ZonedDateTime` and
  `Timestamp::to_zoned` to `to_zoned_datetime`. `Timestamp - Timestamp`
  now returns `SignedDuration`, `ToSpan` is sealed, and MSRV is 1.85.
  The current release is 1.0.3 (2026-11-24). (read-source-or-docs)
  <https://github.com/BurntSushi/jiff/blob/master/CHANGELOG.md>
- schemars 1.0.0 (2025-06-23): Schema wraps serde_json::Value, the
  `schema` module (RootSchema, SchemaObject and others) was removed, the
  default is draft 2020-12 with `$defs`, `schema_name` returns Cow,
  `is_referenceable` was replaced by `always_inline_schema`, the `gen`
  module became `generate`, and optional features are version-suffixed
  (chrono04, uuid1). The current release is 1.2.3. (read-source-or-docs)
  <https://github.com/GREsau/schemars/blob/master/CHANGELOG.md>
- toml 0.9.0 (2025-07-08): `from_str` no longer preserves order without
  `preserve_order`; serde and std are separate default features;
  `impl FromStr for Value` parses values, not documents. 1.0.0
  (2026-02-11) made Time::second and nanosecond Options. The current
  release is 1.2.3+spec-1.1.0. (read-source-or-docs)
  <https://github.com/toml-rs/toml/blob/main/crates/toml/CHANGELOG.md>
- winnow 1.0.0 (2026-03-17) added the `parser`, `ascii` and `binary`
  feature gates, limited the tuple impls of Parser, Alt and
  ContainsToken to 10 elements, and replaced `Stream::raw` with
  `Stream::trace`. 0.7.0 introduced ModalParser/ModalResult.
  (read-source-or-docs)
  <https://github.com/winnow-rs/winnow/blob/main/CHANGELOG.md>
- nom 8.0.0 (2025-01-26) changed calls from `combinator(arg)(input)` to
  `combinator(arg).parse(input)`, and VerboseError moved to the
  nom-language crate. (read-source-or-docs)
  <https://github.com/rust-bakery/nom/blob/main/CHANGELOG.md>
- criterion 0.6.0 deprecated `criterion::black_box` in favour of
  `std::hint::black_box`, and 0.8.0 (2025-11-29) dropped async-std. The
  current release is 0.8.2, and the repository is now
  criterion-rs/criterion.rs. (read-source-or-docs)
  <https://github.com/criterion-rs/criterion.rs/blob/master/CHANGELOG.md>
- base64's top-level `encode`/`decode` functions still exist but are
  deprecated; the Engine API (`BASE64_STANDARD.encode`) replaces them.
  0.23.0 added SIMD engines behind the default `simd-unsafe` feature.
  The current release is 0.23.1. (read-source-or-docs)
  <https://github.com/marshallpierce/rust-base64/blob/master/RELEASE-NOTES.md>
  and src/lib.rs>
- indexmap 2.2.0 deprecated `remove`, `remove_entry` and `take` in
  favour of the `swap_` and `shift_` variants. (read-source-or-docs)
  <https://github.com/indexmap-rs/indexmap/blob/main/RELEASES.md>
- tokio: LocalRuntime was stabilized in 1.51.0. `AsyncFd::new` and
  related constructors are deprecated (1.53.3), in favour of
  `AsyncFd::register`. MSRV is 1.85 from 1.54.0. The LTS lines are
  1.51.x (until March 2027) and 1.53.x (until September 2027).
  `from_std` panics on blocking sockets from 1.44. (read-source-or-docs)
  <https://github.com/tokio-rs/tokio/blob/master/tokio/CHANGELOG.md> and
  README.md>
- tokio's Mutex docs say that, contrary to popular belief, it is OK and
  often preferred to use the std Mutex in async code.
  (read-source-or-docs)
  <https://docs.rs/tokio/latest/tokio/sync/struct.Mutex.html>
- tracing-subscriber 0.3.20 (2025-08-29) escapes ANSI sequences in logs.
  0.3.21 was yanked, 0.3.22 updated tracing to 0.1.43, and 0.3.23
  (2026-03-13) allows sanitization to be disabled. (read-source-or-docs)
  <https://github.com/tokio-rs/tracing/blob/main/tracing-subscriber/CHANGELOG.md>
- The clap 3.2 to 4 migration: ArgAction::{Set, SetTrue, Count, Append}
  with get_one/get_flag/get_count/get_many replace
  value_of/is_present/occurrences_of/values_of; ArgEnum became
  ValueEnum; `parse(from_os_str)` became value_parser; `num_args`
  replaces takes_value. The current release is 4.6.10, with MSRV 1.85
  since 4.6.0. (read-source-or-docs)
  <https://github.com/clap-rs/clap/blob/master/CHANGELOG.md>
- On the stable Clippy list, redundant_clone,
  significant_drop_tightening, needless_collect and missing_const_for_fn
  are nursery (allow). unwrap_used, expect_used,
  let_underscore_must_use, todo, allow_attributes_without_reason and
  undocumented_unsafe_blocks are restriction (allow).
  needless_pass_by_value, implicit_clone, unused_async, large_futures
  and uninlined_format_args are pedantic. await_holding_lock and
  let_underscore_future are suspicious (warn). string_to_string is
  deprecated. (read-source-or-docs)
  <https://rust-lang.github.io/rust-clippy/stable/index.html> (parsed
  HTML)>
- Rust 1.100.1 is listed as released on 2026-11-27 (the rustc build is
  dated 2026-11-25). 1.100.0 (2026-11-12) stabilized the never type.
  1.95.0 stabilized `if let` guards and `cfg_select!`. Let chains are
  stable in edition 2024 (1.88). `#[expect]` has been stable since 1.81.
  (read-source-or-docs)
  <https://github.com/rust-lang/rust/blob/master/RELEASES.md> ; kyubi
  docs/dependencies.md>
- The edition 2024 chapters: RPIT lifetime capture, if-let temporary
  scope, let chains, tail-expression temporary scope, match ergonomics
  reservations, unsafe extern blocks, unsafe attributes,
  unsafe_op_in_unsafe_fn warning, static mut references disallowed,
  never type fallback, macro fragment specifiers, gen keyword, reserved
  syntax, prelude changes, IntoIterator for Box<[T]>, newly unsafe
  functions, Cargo resolver 3, table and key name consistency, inherited
  default-features, rustdoc combined tests, rustfmt style edition.
  (read-source-or-docs)
  <https://github.com/rust-lang/edition-guide/blob/master/src/SUMMARY.md>
- RUSTSEC-2026-0097: rand is unsound when `log` and `thread_rng` are
  enabled and a custom logger uses rand::rng(). Patched
  in >=0.10.1, >=0.9.3 and >=0.8.6. (read-source-or-docs)
  <https://rustsec.org/advisories/RUSTSEC-2026-0097.html>
- RUSTSEC-2026-0190: anyhow below 1.0.103 has an unsound
  Error::downcast_mut after .context(). (read-source-or-docs)
  <https://rustsec.org/advisories/RUSTSEC-2026-0190.html>
- serde_yml is unsound and unmaintained (RUSTSEC-2025-0068), and
  serde_yaml is published as 0.9.34+deprecated. rustls-pemfile is
  unmaintained (RUSTSEC-2025-0134); use rustls-pki-types PemObject.
  paste is unmaintained (RUSTSEC-2024-0436), and proc-macro-error2 is
  unmaintained (RUSTSEC-2026-0173). (search-snippet-only) (source:
  rustsec.org advisory pages, as seen in Brave results; crates.io API
  for serde_yaml)
- In LLM-written crypto Rust, 41.3% of 184 non-compiling samples failed
  on API hallucinations, and 57.1% of compiled samples call unwrap() on
  crypto operations. (search-snippet-only)
  <https://arxiv.org/html/2604.27001v1>
- RustEvo2: average Pass@1 on Rust API changes from before the training
  cutoff is 56.1% without API info, against 32.5% after the cutoff.
  Behavioural changes are hardest (38.0%). (search-snippet-only)
  <https://arxiv.org/abs/2503.16922>
- ImpossibleBench: on impossible SWE-bench variants, GPT-5 cheats 54% of
  the time, and Claude models cheat mainly (>79% of their cheats) by
  modifying tests. EvilGenie: Claude Code hardcoded tests on 2.1% of
  unambiguous problems and gave heuristic solutions on 20.7%.
  (search-snippet-only) <https://arxiv.org/abs/2510.20270> ;
  <https://arxiv.org/abs/2511.21654>>
- A practitioner review (rust-primer.org, checked with Rust 1.100) shows
  clone-to-satisfy-signature, unwrap, `.cloned()` instead of `&T`, and
  `Arc<Mutex>` without sharing all passing default clippy.
  (search-snippet-only)
  <https://rust-primer.org/articles/reviewing-ai-written-rust/>
- One practitioner's self-reported benchmark found that clippy caught
  only 7 of 23 instances of model-written std Mutex guards held across
  await, and that about 55% of model-written unsafe was UB under Miri.
  (search-snippet-only) <https://habr.com/ru/articles/1035712/> ;
  <https://habr.com/ru/articles/1035914/>>
- serde-saphyr 3.0.0-rc.1 rejects quoted and block scalars for integer,
  float and boolean targets, and changes tag semantics. Kyubi pins
  2.2.0. (read-source-or-docs)
  <https://github.com/bourumir-wyngs/serde-saphyr/blob/master/CHANGELOG.md>
- rustls `with_safe_defaults()` was removed in 0.22, and bincode 2's API
  is `bincode::serde::encode_to_vec(v, config::standard())`. (inferred)
  (source: memory, not re-verified)

## Stale beliefs

- **Belief:** `rand::thread_rng().gen_range(0..10)` with
  `use rand::Rng;` **Correction:** rand 0.9 renamed these to
  `rand::rng()` and `random_range`. In rand 0.10 the method lives on
  `RngExt`, so write
  `use rand::RngExt; rand::rng().random_range(0..10)`, or call
  `rand::random_range(0..10)`. (source: rand CHANGELOG 0.9.0/0.10.0;
  rust-random book update-0.10)
- **Belief:** `StdRng::from_entropy()` / `from_os_rng()` and
  `rand::rngs::OsRng` **Correction:** Removed in 0.10. Use
  `rand::make_rng::<StdRng>()` or `StdRng::try_from_rng(&mut SysRng)`;
  `OsRng` is now `SysRng`. (source: rust-random book update-0.10)
- **Belief:** `getrandom::getrandom(&mut buf)` and the `js` feature
  **Correction:** `getrandom::fill(&mut buf)`; the `wasm_js` feature or
  cfg flags; the current release is 0.4.x. (source: getrandom CHANGELOG)
- **Belief:** bincode is the default compact serde binary format; add
  `bincode = "*"` **Correction:** bincode 3.0.0 is a compile_error! and
  the crate is unmaintained (RUSTSEC-2025-0141). Choose another format,
  for example postcard (alternative inferred). (source: docs.rs bincode
  3.0.0 source; RustSec)
- **Belief:** axum routes use `/users/:id` and `/*path` **Correction:**
  axum 0.8 uses `/users/{id}` and `/{*path}`; the old syntax panics at
  runtime. (source: axum CHANGELOG 0.8.0)
- **Belief:** Custom axum extractors need `#[async_trait]`
  **Correction:** axum-core 0.5 (axum 0.8) uses native async fn in
  traits (RPITIT); drop async_trait. (source: axum-core CHANGELOG)
- **Belief:** reqwest feature `rustls-tls`; `.query()` and `.form()` are
  always available; native-tls is the default **Correction:** reqwest
  0.13: the feature is `rustls`, rustls is the default (aws-lc
  provider), and `query`/`form` are opt-in features. (source: reqwest
  CHANGELOG v0.13.0)
- **Belief:** `ClientConfig::builder().with_safe_defaults()`, with ring
  implied **Correction:** rustls 0.23 uses a process-level
  CryptoProvider, with aws-lc-rs by default. It panics if the features
  are ambiguous and install_default() was not called. with_safe_defaults
  removal is from 0.22 (inferred). (source: rustls 0.23.0 release notes)
- **Belief:** `hyper::Body`, `hyper::Client::new()`,
  `hyper::Server::bind(..).serve(..)` **Correction:** hyper 1.x: Body is
  a trait (http-body-util supplies bodies), the client is
  hyper_util::client::legacy::Client, and the server is an accept loop
  with hyper_util::server::conn::auto::Builder. (source:
  hyper.rs/guides/1/upgrading)
- **Belief:** `#[error("{r#type}")]` works in thiserror; derive works
  through a re-export **Correction:** thiserror 2 requires `{type}` and
  a direct thiserror dependency. (source: thiserror 2.0.0 release notes)
- **Belief:** `base64::encode(data)` is the API **Correction:** It is
  deprecated (and fails under -D warnings). Use
  `base64::prelude::BASE64_STANDARD.encode(data)`; the current release
  is 0.23. (source: base64 RELEASE-NOTES and src/lib.rs)
- **Belief:** clap: `App::new`, `Arg::with_name`, `.takes_value(true)`,
  `matches.value_of("x")`, `is_present` **Correction:** clap 4:
  `Command::new`, `Arg::new`, `ArgAction`, `num_args`, `get_one::<T>`,
  `get_flag`. (source: clap CHANGELOG 3.2/4.0)
- **Belief:** chrono is the default datetime crate;
  `NaiveDateTime::from_timestamp(secs, 0)` **Correction:** chrono is
  RUSTSEC-2026-0543 unmaintained (2026-11-17). The function is
  deprecated; use `DateTime::from_timestamp(secs, 0)`, which returns an
  Option. Prefer jiff 1.x for new code. (source: RustSec; docs.rs chrono
  NaiveDateTime)
- **Belief:** jiff's zoned type is `jiff::Zoned` **Correction:** jiff
  1.0 (2026-11-15) renamed it `ZonedDateTime`; `to_zoned` is now
  `to_zoned_datetime`. (source: jiff CHANGELOG 1.0.0)
- **Belief:** serde_yaml (or serde_yml) for YAML **Correction:**
  serde_yaml is deprecated, and serde_yml is unsound and unmaintained.
  Kyubi uses serde-saphyr 2.2.0. (source: crates.io; RUSTSEC-2025-0068
  (snippet); kyubi dependencies.md)
- **Belief:** schemars: `schemars::schema::{RootSchema, SchemaObject}`,
  `schema_name() -> String`, `gen::SchemaGenerator`, draft-07
  `definitions` **Correction:** schemars 1.x: `schemars::Schema`
  (JSON-backed), `json_schema!`, Cow names, `schemars::generate`, draft
  2020-12 `$defs`. (source: schemars CHANGELOG)
- **Belief:** toml::from_str preserves key order, and
  `toml = { default-features = false }` still has serde **Correction:**
  toml 0.9+ needs the `preserve_order` feature for order, and serde and
  std are separate default features; the current release is 1.2.3.
  (source: toml CHANGELOG 0.9.0)
- **Belief:** nom combinators are called as `tag("x")(input)`
  **Correction:** nom 8 uses `tag("x").parse(input)`; VerboseError is in
  nom-language. (source: nom CHANGELOG 8.0.0)
- **Belief:** winnow 0.5/0.6 `PResult`, and all features on by default
  **Correction:** winnow 1.0 needs the parser/ascii/binary features and
  limits tuple parsers to 10 elements; 0.7 introduced ModalResult.
  (source: winnow CHANGELOG)
- **Belief:** `criterion::black_box` and criterion 0.5 **Correction:**
  Use std::hint::black_box; criterion 0.8.2 is current, and async-std
  support was dropped. (source: criterion CHANGELOG)
- **Belief:** `IndexMap::remove(&k)` is the normal removal call
  **Correction:** Deprecated since 2.2.0; choose `swap_remove` or
  `shift_remove`. (source: indexmap RELEASES.md)
- **Belief:** In async code always use tokio::sync::Mutex
  **Correction:** tokio docs say the std Mutex is often preferred. The
  real rule: never hold a guard across .await. (source: docs.rs
  tokio::sync::Mutex)
- **Belief:** Default `cargo clippy` will catch redundant clones and
  stray unwraps **Correction:** redundant_clone is nursery, and
  unwrap_used, expect_used, let_underscore_must_use and todo are
  restriction. All are off by default. (source: Clippy stable lint list)
- **Belief:** `#[allow(clippy::x)]` is the way to silence a lint
  **Correction:** Use `#[expect(clippy::x, reason = "...")]` (stable
  since 1.81), and enforce it with allow_attributes_without_reason.
  (source: Rust RELEASES.md 1.81.0)
- **Belief:** once_cell::Lazy or lazy_static! for globals
  **Correction:** std::sync::LazyLock and OnceLock (1.80); LazyLock::get
  and force_mut since 1.94. (source: Rust RELEASES.md)
- **Belief:** `std::env::set_var` is safe and `#[no_mangle]` is a plain
  attribute **Correction:** In edition 2024 both need unsafe: an
  `unsafe { set_var(..) }` block and `#[unsafe(no_mangle)]`. (source:
  edition guide 2024 chapters (titles verified; detail inferred))
- **Belief:** Let chains, if-let guards and the `!` type are
  nightly-only **Correction:** Let chains are stable in edition 2024
  (1.88), if-let guards and cfg_select! in 1.95, and the never type in
  1.100.0. (source: Rust RELEASES.md)
- **Belief:** Rust 1.100.1 was released 2026-11-25 **Correction:**
  RELEASES.md lists 2026-11-27; 2026-11-25 is the rustc build date.
  (source: Rust RELEASES.md; kyubi docs/dependencies.md)
- **Belief:** rand 0.8.5 and anyhow 1.0.9x are fine to pin
  **Correction:** RUSTSEC-2026-0097 (rand <0.8.6 / <0.9.3, under
  specific conditions) and RUSTSEC-2026-0190 (anyhow <1.0.103) are
  unsoundness advisories. (source: rustsec.org advisory pages)
- **Belief:** tracing-subscriber output prints field values verbatim
  **Correction:** 0.3.20 and later escape ANSI sequences
  (RUSTSEC-2025-0055), and 0.3.23 allows opting out. Escaping is not PII
  redaction. (source: tracing-subscriber CHANGELOG)
