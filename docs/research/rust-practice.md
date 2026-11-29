# Research: Rust practice (2026-11-28)

> Research record made on 2026-11-28 by a research agent, while the
> design docs were being written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Rust house style for kyubi: design and coding practice (checked 2026-11-28)

**Status.** [V] means I read the primary source: Rust's `RELEASES.md` on
master, doc.rust-lang.org 1.100.1, the stable lint page at
clippy.rust-lang.org, Clippy's `lint_configuration.md`, the crates.io
API, docs.rs, and a shallow clone of RustSec advisory-db (last commit
2026-11-28). [I] means I inferred it or it comes from general knowledge
I did not re-read. Nothing was installed. Every rule targets Rust
1.100.0 and edition 2024. `kyubi-core` and `kyubi-socks` follow the
Verus subset and the `verus` skill first; this style covers them only
where Verus allows.

---

### 0. Things that changed in 1.88–1.100 and change the style [V, RELEASES.md]

- **1.88:** let chains (`if let A = a && let B = b && cond`), edition
  2024 only. Use them in place of nested `if let`.
- **1.91:** `strict_add`, `strict_sub`, `strict_mul` and the rest of
  `strict_*` panic on overflow in every build profile. Also new:
  `core::iter::chain`, `Duration::from_mins` and `from_hours`,
  `str::floor_char_boundary` and `ceil_char_boundary`,
  `BTreeMap::extract_if`.
- **1.92:** `unused_must_use` no longer fires on
  `Result(source: (), Uninhabited)`. `RwLockWriteGuard::downgrade`.
- **1.93:** `std::fmt::from_fn`, a `Display`/`Debug` adapter that needs
  no newtype.
- **1.94:** `LazyLock::get` and `LazyCell::get`,
  `Peekable::next_if_map`, `<[T]>::array_windows`.
- **1.95:** `if let` guards on match arms. `cfg_select!`,
  `core::hint::cold_path`, `Vec::push_mut`,
  `Atomic*::update`/`try_update`, `bool: TryFrom<{integer}>`.
- **1.96:** `assert_matches!` and `debug_assert_matches!`. They need
  `use std::assert_matches;` (docs example). Also the `core::range`
  types.
- **1.97:** allow-by-default rustc lint `dead_code_pub_in_binary`. Cargo
  `build.warnings` config, which replaces `-Dwarnings` in CI.
- **1.98:** `Option::map_or_default` and `Result::map_or_default`,
  `bool::ok_or` and `ok_or_else`, `str::strip_circumfix`,
  `core::fmt::NumBuffer` with `<int>::format_into` (allocation-free
  integer formatting).
- **1.99:** `String::from_utf8_lossy_owned`,
  `LocalKey<Cell<T>>::update`. On edition 2024, members can turn off an
  inherited workspace dependency's default features.
- **1.100:** the never type `!` is stable, and `Infallible` is now a
  type alias for `!`. `str::trim_prefix`/`trim_suffix` return the input
  unchanged when the affix is absent (unlike `strip_*`, which return
  `Option`). Also `core::mem::DropGuard` (`DropGuard::new(value, f)`,
  `DropGuard::dismiss`), `Box::take`, `Arc::map`/`Rc::map`,
  `Vec::from_fn`, `bool::toggle`, and the stable `Allocator` API. Cargo
  gains a `[lints.cargo]` table with `unused_dependencies`, warn by
  default, and publish-age cooldowns
  (`resolver.incompatible-publish-age`).
- **Still unstable in 1.100.1** (std docs): `Error::sources`,
  `std::error::Report` and `Error::provide`. `try` blocks, `gen` blocks,
  default field values and `std::sync::nonpoison` have no stabilization
  entry in RELEASES.md. Do not write code that assumes any of them.
- **Older features agents underuse:**
  - `#[expect(lint, reason = "...")]` (1.81)
  - `core::error::Error` (1.81)
  - `LazyLock` (1.80)
  - `Option::is_none_or` and `use(source: ..)` precise capturing (1.82)
  - async closures (1.85)
  - trait upcasting (1.86)
  - `Vec::extract_if` (1.87)
- **Edition 2024 semantics** [V, edition guide]:
  - RPIT captures every in-scope lifetime by default. Narrow with
    `+ use(source: ..)` and delete `Captures` tricks.
  - `if let` scrutinee temporaries drop before `else`.
  - Tail-expression temporaries drop before locals.
  - `unsafe_op_in_unsafe_fn` warns by default.
  - `match` scrutinee temporaries still live for the whole `match`.
    `match m.lock().unwrap().get(k) { .. }` holds the lock in every arm.
    [I, the edition change covers `if let` only]

---

### 1. Errors

1. **Use one error type per unit of fallibility, kept in the module that
   fails. Never use a crate-wide `Error` or an `errors.rs` drawer.** A
   unit is one operation or a small group with the same failure modes
   and messages. Reason: callers can see which failures are possible,
   and modules stay extractable. Source: Sabrina Jewson, "Modular Errors
   in Rust", 2023-04-08 [V]. Her test is: "Do they have different ways
   in which they can fail? Should they show different error messages?"
   If either answer is yes, use separate types.
2. **Give errors specific names (`LoginError`, `SendError`,
   `ParseScopeFileError`), not `Error`.** Reason: 20 types named `Error`
   force aliasing at every import. Clippy `error_impl_error`
   (restriction) enforces this [V].
3. **Library crates (every `kyubi-*` lib) define errors with `thiserror`
   2. Only the `kyubi` binary and GPUI task edges use `anyhow`.**
   Reason: callers match on typed errors, and an application only
   reports. gpui-pre 0.3.14 itself depends on `anyhow ^1.0.86` [V,
   crates.io deps]. That GPUI callback signatures return
   `anyhow::Result` is [I]. matrix-sdk 0.20 uses `thiserror ^2.0.21`
   [V].
4. **Never put `Box(source: dyn Error)` or `anyhow::Error` in a lib
   crate's public signatures.** Reason: callers cannot match on them,
   and the type loses its `Send`/`Sync` guarantees unless spelled out
   (API Guidelines C-GOOD-ERR) [V].
5. **Every error type implements `Error + Send + Sync + 'static`. Never
   use `()` as an error type.** Source: C-GOOD-ERR [V]. Use a unit
   struct when there is no payload.
6. **Display wording is concise, lowercase, with no trailing
   punctuation:** `"invalid digit found in string"`. Source: std `Error`
   docs and C-GOOD-ERR [V]. Clippy has no lint for this; reviewers check
   it.
7. **Expose a cause through `source()` *or* render it in `Display`,
   never both.** Reason: otherwise reporters print the cause twice. std
   docs: "should be either returned by the outer error's
   Error::source(), or rendered by the outer error's Display
   implementation, but not both" [V]. With thiserror,
   `#[source]`/`#[from]` fields stay out of the `#[error("...")]`
   string. `#[error(transparent)]` is only for pure wrappers.
8. **Add `#[from]` only when the variant's meaning equals "any error of
   that type here".** Reason: `From(source: io::Error)` silently
   relabels every I/O failure as, say, "reading the file". Write
   `.map_err(|e| LoadError::ReadFile { source: e })` instead (Jewson,
   "On From" [V]).
9. **Do not put `#[non_exhaustive]` on enums used only inside the
   workspace.** Reason: the attribute only binds *outside* the defining
   crate (Reference [V]). Across workspace crates it forces `_ =>` arms
   and hides the compile error you want when a variant is added. Use it
   only on types matched by code outside the workspace (none today).
10. **Give the error context at each abstraction boundary.** In app code
    that means `anyhow::Context::context`/`with_context`. In lib code it
    means a variant with fields (`path`, `acct_id`). Reason: a bare
    "file not found" from three layers down is useless [V] (Jewson,
    Problem 1).
11. **Report the whole chain once, at the edge.** Use `{:#}` for
    `anyhow::Error` [V, docs.rs]. For std errors, use a `fmt::from_fn`
    adapter that walks `iter::successors(Some(e), |e| e.source())`,
    since `Error::sources` is nightly [V]. Reason: the outer message
    alone loses the cause.
12. **Never swallow an error.** `let _ = fallible();` and `.ok();` used
    to discard are banned. Discard only through an explicit match with a
    comment saying why the error is ignorable. Enforced by clippy
    `let_underscore_must_use` and `unused_result_ok` (restriction) and
    `let_underscore_future` (suspicious, warn by default) [V]. Reason:
    silent failure is the hardest bug to find.
13. **Log an error or return it, not both.** Reason: the same failure
    would be reported N times up the stack [I, common practice].
14. **Box large error payloads.** Clippy `result_large_err` (perf, warn)
    fires above `large-error-threshold`, default 128 bytes [V]. Box the
    big variant, e.g. a wrapped `matrix_sdk::Error`; its size is [I].
    Reason: every `Result` on the happy path pays for the largest `Err`.
15. **Panics are for bugs only:** a broken invariant the type system
    could not express (Rust Book ch. 9.3 "bad state"; BurntSushi, "Using
    unwrap() in Rust is Okay": "If a Rust program panics, then it
    signals a bug") [V]. Never panic on network, disk, user, server or
    config input. `kyubi-core` never panics at all; totality is a proved
    property (verification.md) [V].
16. **Write `expect` messages as the expectation:
    `.expect("layout should have a focused panel after init")`.**
    Source: std "Recommended Message Style", "focus on the word should"
    [V]. In lib code, prefer `expect` with a "should" message over bare
    `unwrap` (house choice).
17. **`main` returns `std::process::ExitCode` and calls
    `run() -> anyhow::Result(source: ())`.** It logs the chain and
    writes the crash or startup report itself. Reason: a GUI built with
    `windows_subsystem = "windows"` has no console, so
    `main() -> Result` printing `Debug` to stderr is invisible [I].
18. **Bound for errors that will never happen:** `!` and `Infallible`
    are now the same type (1.100) [V]. Write
    `Result(source: T, Infallible)` only where a trait demands a
    `Result`. Otherwise return `T`.

### 2. API design

1. **Newtype every identifier and unit.** Examples: `AcctId` (wraps a
   UUID), the generational `PanelId`/`NodeId` from core, `Duration`
   instead of `u64` milliseconds, and ruma's
   `OwnedRoomId`/`OwnedUserId`/`OwnedEventId` for Matrix IDs, never
   `String`. Reason: an account ID can then not be passed where a room
   ID is expected (C-NEWTYPE) [V]. ruma's owned IDs are `Box<str>` by
   default and switchable to `Arc<str>` with
   `--cfg ruma_identifiers_storage` [V, docs.rs ruma 0.18.0].
2. **Parse, don't validate.** Fields are private, and the only
   constructors are `parse`/`TryFrom`/`FromStr`/`new(..) -> Result`.
   Every holder of the type then holds a valid value (C-STRUCT-PRIVATE,
   C-VALIDATE [V]; Alexis King 2019 [V]). This matches core's
   `parse(&str) -> Result(source: Self, IdError)` (verification.md) [V].
3. **`From` only for lossless, infallible, unsurprising conversions.
   `TryFrom` for checked ones. `FromStr` for text.** Implement `From`,
   never `Into` (clippy `from_over_into`, style, warn) [V]. Reason: `?`
   and `.into()` then never hide lossy or fallible steps.
4. **Constructors.** Use plain `new` or a struct literal for up to about
   3 required parameters. Use a `bon` 3.10.3 builder
   (`#[derive(Builder)]`, or `#[builder]` on `fn new`) for more
   parameters or optional ones. Reason: bon builders are checked at
   compile time, so a missing required field is a type error, not a
   runtime one [V, docs.rs bon]. Do not use `derive_builder`, which
   checks at runtime and was last released 2024-10 [V].
5. **Derive `Default` when there is an obvious empty value.** A
   no-argument `new()` implies `Default` (clippy `new_without_default`,
   style) [V].
6. **Parameters:** `&str`, `&[T]` and `&Path` for read-only input.
   `impl Into<String>` only when the function stores the value.
   `impl AsRef<Path>` only on public entry points. Reason: the caller
   decides about allocation (C-CALLER-CONTROL) [V], and internal
   generics only add monomorphized copies [I]. Use enums or newtypes
   instead of `bool` or `Option` flags (C-CUSTOM-TYPE) [V]; clippy
   `fn_params_excessive_bools` is pedantic [V].
7. **Return `impl Iterator(source: Item = T)` instead of collecting**
   when callers usually stream the result. In edition 2024 it captures
   lifetimes implicitly; add `+ use<>` when it must not borrow [V].
   Return `Cow(source: '_, str)` only when the common case is borrowed
   and the rare case owned.
8. **`#[must_use]` goes on** guard types, builder methods returning
   `Self` (clippy `return_self_not_must_use`, pedantic [V]) and pure
   functions whose only effect is the return value. Do not enable
   `must_use_candidate`. Reason: it is noisy, and judgment beats blanket
   coverage (house choice).
9. **Every public type derives or implements `Debug`** (C-DEBUG [V];
   rustc `missing_debug_implementations`, allow-by-default [V]). A type
   holding a secret gets a manual `Debug` that redacts it, or wraps the
   value in `secrecy::SecretString` (0.10.3) [V version; I behaviour].
   `Display` is for end-user text, `Debug` for developers.
10. **Seal a trait only where an outside implementation would break an
    invariant** (C-SEALED) [V]. The trait `FeatureModule` is meant to be
    implemented, so it is not sealed.
11. **Typestate only where misuse is a real bug and there are 2–3
    states,** for example a session that is not yet logged in. Use a
    runtime `enum` for actor and connection state machines. Reason:
    typestate multiplies generic types and gets in the way of storing
    values in collections [I].
12. **`dyn` traits with async methods.** Native `async fn` in traits
    (1.75) is not dyn-compatible. A `dyn FeatureModule` that needs async
    methods returns
    `Pin<Box<dyn Future(source: Output = T) + Send + '_>>` or uses
    `async-trait` 0.1.92, which matrix-sdk already pulls in [V
    dependency; I that no dyn-async stabilization exists, since no
    release note mentions one].

### 3. Ownership

1. **Borrow first. Clone only to cross a task, thread or ownership
   boundary.** "Clone to satisfy the borrow checker" is a listed
   anti-pattern (Rust Design Patterns) [V]. Clippy: `redundant_clone`
   (nursery), `implicit_clone` (pedantic), `unnecessary_to_owned` (perf,
   warn) [V]. `string_to_string` was deprecated in 1.91 in favour of
   `implicit_clone` [V].
2. **`Arc` only where ownership is shared across tasks or threads. Write
   `Arc::clone(&x)`** (clippy `clone_on_ref_ptr`, restriction [V]).
   Reason: the clone then reads as a refcount bump, not a deep copy.
3. **No `Rc<RefCell(source: ..)>` graphs.** UI state lives in GPUI
   entities, updated through the context, and cross-view references are
   weak handles [I, GPUI convention]. Account state lives in its actor
   and is reached through messages (architecture.md) [V].
4. **Interior mutability.** Use `Cell` for `Copy` flags. Use `RefCell`
   only with borrows that never span a call that could re-enter. Use
   `Mutex` for data shared between threads. Never hold a `RefCell`
   borrow across `.await`; clippy `await_holding_refcell_ref` warns by
   default [V].
5. **Elide lifetimes.** Write `Foo<'_>` in paths (rustc
   `elided_lifetimes_in_paths` in `rust_2018_idioms` [V]). Clippy
   `needless_lifetimes` (complexity, warn) and `elidable_lifetime_names`
   (pedantic) apply [V].
6. **A `'static` bound on spawned futures means "owns its data".** Move
   owned values or `Arc`s in. Never `Box::leak` or use `static` globals
   to satisfy it [I].
7. **Globals.** Use `std::sync::LazyLock`/`OnceLock`, never
   `lazy_static` or `once_cell`. Reason: both are in std since 1.80 [V].
8. **Use `core::mem::DropGuard` (1.100) for cleanup on scope exit,
   instead of `scopeguard`** (last release 2023-07) [V].

### 4. Control flow, iterators, patterns

1. **Iterator chains for map, filter, collect pipelines. `for` loops
   when the body has side effects, `?`, `break` or several
   accumulators.** Never use `for_each` with side effects (clippy
   `needless_for_each`, pedantic [V]). Collect fallible items with
   `collect::<Result<Vec<_>, _>>()`.
2. **Use `let ... else { return ... }` for early exits.** Clippy
   `manual_let_else` (pedantic) applies [V]. Use let chains (1.88) and
   `if let` match guards (1.95) instead of nested matches [V].
3. **Matches on your own enums are exhaustive. No `_ =>`.** Reason:
   adding a variant should break the build where it must be handled.
   Clippy: `wildcard_enum_match_arm` (restriction) and
   `match_wildcard_for_single_variants` (pedantic) [V].
4. **Do not lock inside a `match` scrutinee.** Bind the needed value
   first and drop the guard. Reason: scrutinee temporaries live through
   every arm (see §0). Clippy `significant_drop_in_scrutinee` is in
   nursery [V].

### 5. Integers

1. **Untrusted or server-supplied arithmetic uses `checked_*` and
   returns an error.** Use `saturating_*` for UI clamping such as pixel
   and scroll math. Use `wrapping_*` only for hashes and counters that
   are defined to wrap. Use `strict_*` (1.91) when overflow means a bug
   [V]. Reason: debug builds panic and release builds wrap, so plain `+`
   behaves differently per profile [I, standard semantics].
2. **No `as` between integers.** Widen with `u64::from(x)`, narrow with
   `u32::try_from(x)?`. Reason: `as` truncates and changes sign
   silently. Clippy: `as_conversions` (restriction),
   `cast_possible_truncation`, `cast_sign_loss`, `cast_possible_wrap`,
   `cast_lossless` (pedantic) [V]. `as` is allowed only for float↔int in
   UI geometry, with a comment.

### 6. Strings

1. **Pick the string type by role.** `&str` for parameters. `String` for
   owned, mutable text. `Box<str>` for owned text that never changes,
   held in bulk. `Arc<str>` for text shared across tasks. GPUI's
   `SharedString` for text handed to views [I].
2. **Convert with `to_owned()`, not `to_string()`, for `&str` to
   `String`** (clippy `str_to_string`, restriction [V]). Reason:
   `to_owned()` says it is a copy, and `to_string()` reads like
   formatting.
3. **Do not `format!` on hot paths** such as render and per-event code.
   Use `write!` into a reused buffer (clippy `format_push_string`,
   pedantic [V]) or `NumBuffer`/`format_into` for numbers (1.98) [V].
   Inline format arguments: `format!("{count}")`. Clippy
   `uninlined_format_args` is **pedantic** on 1.100 stable, so enable it
   explicitly [V].
4. **Slice strings with `split_once`, `strip_prefix`, `trim_prefix`
   (1.100) or `floor_char_boundary` (1.91), never `&s[..n]` on user
   text.** Reason: byte indexing panics inside a multi-byte character.
   Clippy `string_slice` (restriction) applies [V].

### 7. Async (tokio 1.54.1, tokio-util 0.7.20)

1. **Never hold a `std::sync::MutexGuard` across `.await`.** Clippy
   `await_holding_lock` warns by default [V]. List kyubi's own guard
   types in `await-holding-invalid-types` in clippy.toml [V].
2. **Prefer `std::sync::Mutex` for plain data. Use `tokio::sync::Mutex`
   only for an I/O resource that is held across awaits.** Tokio docs:
   "it is ok and often preferred to use the ordinary Mutex from the
   standard library in asynchronous code" [V]. Prefer an actor over any
   shared mutex: a task owns the state and a handle sends it messages
   (Alice Ryhl, "Actors with Tokio") [V]. Kyubi's account actors already
   work this way.
3. **Allow `unwrap` on lock poisoning only.** Set
   `allow-unwrap-types = ["std::sync::LockResult"]` in clippy.toml [V].
   Reason: a poisoned lock means another thread already panicked.
4. **Blocking.** Keep each stretch between `.await`s under 10–100 µs
   (Ryhl, "Async: What is blocking?" [V]). Blocking I/O goes in
   `spawn_blocking`, which cannot be aborted. Bulk CPU work goes to a
   CPU pool (tokio docs [V]). UI-side CPU work goes to GPUI's background
   executor (architecture.md [V]).
5. **Branches of a looped `select!` must be cancellation-safe.** Safe:
   `mpsc::Receiver::recv`, `broadcast::Receiver::recv`,
   `watch::Receiver::changed`, `StreamExt::next`. Unsafe: `read_exact`,
   `read_to_end`, `write_all`. They lose their place in the queue:
   `Mutex::lock`, `RwLock::read`/`write`, `Semaphore::acquire`,
   `Notify::notified` (tokio docs [V]). Pin a non-safe future once
   outside the loop with `std::pin::pin!` and poll `&mut fut`, or spawn
   it [I].
6. **Structured concurrency: no detached `tokio::spawn`.** Every task
   belongs to a `JoinSet` ("When the JoinSet is dropped, all tasks in
   the JoinSet are immediately aborted" [V]) or a
   `tokio_util::task::TaskTracker`. Shut down with `CancellationToken`
   (`child_token` per account, `run_until_cancelled`, `drop_guard`) [V].
   Reason: an orphaned task outlives its account and leaks state between
   accounts.
7. **Channels are bounded.** An unbounded channel needs a comment
   proving the producer is bounded. Reason: backpressure (Ryhl actors
   post, "Backpressure and bounded channels") [V].
8. **Every network or IPC await has a deadline**
   (`tokio::time::timeout`) unless the SDK owns the timeout [I].
9. **Box futures larger than `future-size-threshold`** (default 16384
   bytes; clippy `large_futures`, pedantic) [V].
10. **Use `std::pin::pin!`, not `pin_utils::pin_mut!`.** pin-utils was
    archived on 2026-10-01 (RUSTSEC-2026-0441). Use `pin-project-lite`
    0.2.18 for projection [V].
11. **The floor is tokio 1.54.1.** 1.54.0 was yanked for an `Interval`
    use-after-free (RUSTSEC-2026-0384) [V].

### 8. Unsafe

1. **Set `unsafe_code = "deny"` in `[workspace.lints.rust]`.** A crate
   that needs unsafe confines it to one module with
   `#[expect(unsafe_code, reason = "...")]`. Use `deny`, not `forbid`,
   because `forbid` cannot be overridden locally [I].
2. **Every `unsafe` block carries a `// SAFETY:` comment, and every
   `unsafe fn` a `# Safety` section.** Clippy:
   `undocumented_unsafe_blocks` and `multiple_unsafe_ops_per_block`
   (restriction), `missing_safety_doc` (style, warn) [V].
   `unsafe_op_in_unsafe_fn` warns by default in 2024 [V].
3. **Miri needs nightly.** The pinned 1.100.0 toolchain cannot run it,
   so a separate CI job runs `cargo +nightly miri test -p <crate>` for
   any crate with unsafe [I].

### 9. Modules and visibility

1. **Default to private, then `pub(crate)`. Use `pub` only for the
   crate's API.** Enable rustc `unreachable_pub` (allow-by-default [V])
   and do not enable clippy `redundant_pub_crate` (nursery), which
   contradicts it [V].
2. **Re-export the API at the crate root. No `prelude` modules and no
   glob imports outside `use super::*` in tests.** Clippy
   `wildcard_imports` and `enum_glob_use` are pedantic [V]. Reason:
   imports say where names come from.
3. **One module-file convention: `foo.rs` plus `foo/`, no `mod.rs`.**
   Enforced by `mod_module_files` (restriction) [V]. The alternative
   1.99 lint `definition_in_module_root` [V] fits the opposite
   mod.rs-as-table-of-contents style. Pick one.
4. **The `kyubi` binary enables `dead_code_pub_in_binary` (1.97)** [V].

### 10. Documentation

1. **Lib crates warn on `missing_docs`.** Public functions carry
   `# Errors`, `# Panics` and `# Safety` sections where they apply
   (C-FAILURE [V]; clippy `missing_errors_doc`, `missing_panics_doc`
   pedantic [V]).
2. **Doc examples compile and use `?`, not `unwrap`** (C-QUESTION-MARK
   [V]). Mark side-effecting examples `no_run`, never `ignore`. Since
   1.99, attributes that apply to nothing are errors in doctests [V].
   Doctests run only for lib targets [I].
3. **Doc prose ends with a period;** clippy
   `doc_paragraphs_missing_punctuation` (restriction, 1.93) can enforce
   it [V]. Error `Display` strings do not end with one (§1.6). The two
   rules differ on purpose.

### 11. Performance basics agents get wrong

- Do not wrap a value in `Arc` or `Box` "just in case". Do not
  `collect()` only to iterate again (clippy `needless_collect`, nursery
  [V]). Pre-size with `with_capacity` when the length is known.
- Do not allocate in GPUI `render` or per-frame paths [I].
- Do not micro-optimize without a profile. Keep `clippy::perf` at warn
  (`redundant_iter_cloned`, `replace_box`, `manual_clear` and
  `useless_borrows_in_formatting` are new perf lints from 1.92–1.97)
  [V].

### 12. Logging (tracing 0.1.44, tracing-subscriber 0.3.23)

1. **Use structured fields, not interpolation:**
   `info!(acct = %acct_id, rooms = n, "sync started")`. Reason: the
   redactor and filters can see fields.
2. **Always write
   `#[instrument(skip_all, fields(acct = %self.acct_id))]`.** Reason:
   `#[instrument]` records *all* arguments by default [V], which leaks
   message bodies, tokens and MXIDs. Never use `Span::enter`/`entered`
   across `.await`; the tracing docs warn it gives "incorrect traces"
   [V]. Use `.instrument(span)` or `in_scope`.
3. **Never log secrets (tokens, keys, passphrases, recovery codes) or
   message content.** IDs only as the redactor allows
   (privacy-and-security.md: every message and field goes through the
   verified redactor) [V].
4. **GPUI logs through the `log` crate** [V, gpui-pre deps].
   tracing-subscriber's default `tracing-log` feature bridges those
   records when you call `init()` [V].
5. **No `println!`, `eprintln!` or `dbg!`.** Clippy `print_stdout`,
   `print_stderr` and `dbg_macro` (restriction) apply [V]. Exception:
   `kyubi-tor` writes its stdout protocol in one module under
   `#[expect(clippy::print_stdout, reason = "...")]`.

### 13. Testing

1. **Test behaviour through public or `pub(crate)` APIs.**
   `#[cfg(test)] mod tests` beside the code may test private functions
   of that module. Never widen visibility or add `#[cfg(test)] pub`
   hooks for tests [I, Rust Book ch. 11 convention].
2. **UI tests use the `AccountHandle` fake. `kyubi-matrix` tests run
   under `#[tokio::test]` against a mock homeserver** (architecture.md
   [V]). Tests never sleep on the wall clock: use
   `#[tokio::test(start_paused = true)]` with tokio's `test-util`
   feature [I].
3. **Tools.** `assert_matches!` from std (1.96) instead of the
   `assert_matches` crate (last released 2021) [V]. `insta` 1.49.0 for
   snapshots, `proptest` 1.12.0 for non-verified parsers and
   round-trips, `rstest` 0.29.0 for tables [V versions]. Set
   `allow-unwrap-in-tests = true` and `allow-expect-in-tests = true` in
   clippy.toml [V].
4. **Run tests with `cargo-nextest` 0.9.152** [V version].

### 14. Lint baseline

- **`[workspace.lints.clippy]`:**
  - `all`, at the default levels
  - selected pedantic lints: `cast_*`, `manual_let_else`,
    `uninlined_format_args`, `implicit_clone`,
    `return_self_not_must_use`, `missing_errors_doc`,
    `missing_panics_doc`, `large_futures`
  - restriction lints: `unwrap_used` (lib crates), `as_conversions`,
    `clone_on_ref_ptr`, `allow_attributes`,
    `allow_attributes_without_reason`, `undocumented_unsafe_blocks`,
    `multiple_unsafe_ops_per_block`, `let_underscore_must_use`,
    `unused_result_ok`, `dbg_macro`, `print_stdout`, `print_stderr`,
    `str_to_string`, `wildcard_enum_match_arm`, `error_impl_error`,
    `mod_module_files`, `string_slice`
- **`[workspace.lints.rust]`:** `unsafe_code = "deny"`,
  `unreachable_pub`, `missing_debug_implementations`,
  `rust_2018_idioms`, `unused_qualifications`, plus the existing
  `unexpected_cfgs` check-cfg for `verus_only`.
- **Suppressions:** always `#[expect(lint, reason = "...")]`, never
  `#[allow]`. Reason: the warning tells you when a suppression has
  become stale.
- **CI:** Cargo `build.warnings = "deny"` (1.97) in place of
  `RUSTFLAGS=-Dwarnings` [V].
- **Nightly-only option to avoid:** the clippy.toml option
  `may-panic-functions` drives `undocumented_may_panic_call`, which is
  master-only. It is not on the 1.100 stable list [V].

### 15. Library picks and maintenance (crates.io and RustSec, 2026-11-28) [V]

**Use:**

| Crate | Version | Released | Note |
|---|---|---|---|
| thiserror | 2.0.21 | 2026-09-23 | |
| anyhow | ≥1.0.105 | 2026-11-23 | 1.0.105 is current. Versions <1.0.103 have unsound `downcast_mut` (RUSTSEC-2026-0190) |
| bon | 3.10.3 | 2026-10-23 | MSRV 1.88 |
| tokio | 1.54.1 | | |
| tokio-util | 0.7.20 | | |
| futures | 0.3.34 | | |
| tracing | 0.1.44 | | |
| tracing-subscriber | 0.3.23 | | ≥0.3.20 fixes RUSTSEC-2025-0055 |
| jiff | 1.0.3 | 2026-11-24 | For all kyubi-owned time code |
| itertools | 0.15.0 | | Only when std lacks the adapter |
| compact_str 0.10.0 / smol_str 0.3.7 | | | Small strings, if profiling shows a need |
| derive_more | 2.1.1 | | Optional, for `From`, `Display` and `Deref` boilerplate on newtypes |
| derive-where 1.7.0 / educe 0.8.2 | | | Replace `derivative` |
| backon | 1.6.0 | | Retries |
| arc-swap | 1.9.5 | | Read-mostly shared config |
| pin-project-lite | 0.2.18 | | Pin projection |

`parking_lot` is 0.13.0 with MSRV 1.95; GPUI pulls 0.12. House default
is std locks.

**Avoid:**

- `chrono`: unmaintained, RUSTSEC-2026-0543 (2026-09-14), alternatives
  jiff or time. `humantime` is also unmaintained (RUSTSEC-2026-0542).
- `lazy_static` and `once_cell`: in std.
- `scopeguard`: use `DropGuard`.
- `pin-utils`: archived.
- `backoff`: RUSTSEC-2025-0012.
- `async-std`: discontinued, RUSTSEC-2025-0052.
- `paste`: RUSTSEC-2024-0436.
- `proc-macro-error`, and `proc-macro-error2` (RUSTSEC-2026-0173,
  2026-06-07). This matters for `kyubi-settings-macros`: emit
  diagnostics with `syn::Error` (`combine`, `to_compile_error`) or
  `manyhow` [I for the replacement].
- `smartstring` and `im`: archived 2026-05-03; use `compact_str` and
  `imbl`.
- `derivative`: RUSTSEC-2024-0388.
- `fxhash`: RUSTSEC-2025-0057; rustc-hash 2.1.3 is the maintained
  alternative.
- `instant` and `atty`.
- `static_assertions` (2019): use `const _: () = assert!(..);`.
- `derive_builder`: runtime-checked.

### Unresolved

- I checked the GPUI-specific claims (`SharedString`, entity patterns,
  anyhow in callback signatures) only against crate metadata, not
  source. The `gpui` skill should confirm them.
- I did not check whether matrix-sdk 0.20's graph pulls in `chrono`. If
  it does, cargo-deny needs an advisory exception.
- `rust-lang.github.io/rust-clippy` now 301-redirects to
  `clippy.rust-lang.org`, and its `stable/lints.json` returns 404. Lint
  groups above come from the stable HTML page.
- The Rust API Guidelines still mention `error-chain`. Their naming,
  conversion and error rules still hold, but the error-library advice is
  dated.

## Key facts

- Rust 1.100.0 (2026-11-12) stabilized the never type; Infallible is now
  a type alias to !, and never-type fallback is ! on all editions
  (read-source-or-docs)
  <https://raw.githubusercontent.com/rust-lang/rust/master/RELEASES.md>
  (1.100.0 Language and Compatibility Notes)>
- Rust 1.100.0 stabilized core::mem::DropGuard (new, dismiss),
  str::trim_prefix/trim_suffix, Box::take, Arc::map/Rc::map,
  Vec::from_fn, bool::toggle and the Allocator API; Cargo added
  [lints.cargo] with unused_dependencies (warn) and publish-age
  cooldowns (read-source-or-docs)
  <RELEASES.md 1.100.0; <https://doc.rust-lang.org/stable/core/mem/struct.DropGuard.html>;
  <https://doc.rust-lang.org/cargo/reference/lints.html>>
- let chains stabilized in 1.88 (edition 2024 only); if-let guards on
  match arms in 1.95; assert_matches!/debug_assert_matches! in 1.96
  (requires `use std::assert_matches;`) (read-source-or-docs)
  <RELEASES.md 1.88.0, 1.95.0, 1.96.0; <https://doc.rust-lang.org/stable/std/macro.assert_matches.html>>
- strict_* integer arithmetic (panics on overflow in all profiles)
  stabilized in 1.91; Option/Result::map_or_default, bool::ok_or,
  core::fmt::NumBuffer and <int>::format_into in 1.98; std::fmt::from_fn
  in 1.93 (read-source-or-docs) (source: RELEASES.md 1.91.0, 1.93.0,
  1.98.0)
- Error::sources, std::error::Report and Error::provide remain
  nightly-only in std 1.100.1 (read-source-or-docs)
  <https://doc.rust-lang.org/stable/std/error/trait.Error.html>;
  <https://doc.rust-lang.org/stable/std/error/struct.Report.html>>
- std Error docs: messages are concise lowercase sentences without
  trailing punctuation; a cause should be returned by source() or
  rendered in Display, but not both (read-source-or-docs)
  <https://doc.rust-lang.org/stable/std/error/trait.Error.html>
- C-GOOD-ERR: error types implement Error + Send + Sync (+ 'static
  useful), never use () as an error type, Display lowercase without
  trailing punctuation (read-source-or-docs)
  <https://rust-lang.github.io/api-guidelines/interoperability.html>
- Sabrina Jewson (2023-04-08): error types should be located near their
  unit of fallibility; separate types when failure modes or messages
  differ; From(source: io::Error) can implicitly add wrong meaning; be
  wary of an 'errors' module (read-source-or-docs)
  <https://sabrinajewson.org/blog/errors>
- #[non_exhaustive] only restricts code outside the defining crate
  (read-source-or-docs)
  <https://doc.rust-lang.org/reference/attributes/type_system.html>
- Tokio docs: std Mutex is ok and often preferred in async code; async
  Mutex is for holding across .await (IO resources). select! cancel-safe
  list includes mpsc/broadcast recv, watch changed, StreamExt::next; not
  safe: read_exact, read_to_end, write_all, and queue-losing
  Mutex::lock, RwLock read/write, Semaphore::acquire, Notify::notified
  (read-source-or-docs)
  <https://docs.rs/tokio/latest/tokio/sync/struct.Mutex.html>;
  <https://docs.rs/tokio/latest/tokio/macro.select.html> (tokio 1.54.1)>
- JoinSet aborts all tasks when dropped; tokio-util CancellationToken
  has child_token, run_until_cancelled, drop_guard; TaskTracker has
  close/wait/spawn (read-source-or-docs) (source: docs.rs tokio 1.54.1
  JoinSet; docs.rs tokio-util 0.7.20)
- tokio 1.54.0 was yanked for an Interval race/use-after-free
  (RUSTSEC-2026-0384); patched >= 1.54.1, which is the current release
  (read-source-or-docs) (source: rustsec/advisory-db
  crates/tokio/RUSTSEC-2026-0384.md; crates.io API)
- tracing #[instrument] records all function arguments as fields by
  default; skip_all exists; Span::enter/entered held across .await
  produce incorrect traces (read-source-or-docs)
  <https://docs.rs/tracing/latest/tracing/attr.instrument.html>;
  <https://docs.rs/tracing/latest/tracing/span/struct.Span.html>>
- chrono is flagged unmaintained (RUSTSEC-2026-0543, 2026-09-14;
  alternatives jiff, time); humantime also unmaintained
  (RUSTSEC-2026-0542); jiff 1.0.3 released 2026-11-24
  (read-source-or-docs) (source: advisory-db crates/chrono,
  crates/humantime; <https://crates.io/api/v1/crates/jiff>)
- pin-utils archived 2026-10-01 (RUSTSEC-2026-0441; use core::pin::pin!
  and pin-project-lite); proc-macro-error2 unmaintained
  (RUSTSEC-2026-0173, alternative manyhow); smartstring and im archived
  2026-05-03 (compact_str/smol_str, imbl) (read-source-or-docs) (source:
  rustsec/advisory-db)
- anyhow < 1.0.103 has unsound Error::downcast_mut (RUSTSEC-2026-0190);
  current anyhow is 1.0.105 (2026-11-23) (read-source-or-docs) (source:
  advisory-db crates/anyhow/RUSTSEC-2026-0190.md; crates.io API)
- Current versions: thiserror 2.0.21, bon 3.10.3 (MSRV 1.88), tokio-util
  0.7.20, tracing 0.1.44, tracing-subscriber 0.3.23, futures 0.3.34,
  itertools 0.15.0, parking_lot 0.13.0 (MSRV 1.95), proptest 1.12.0,
  insta 1.49.0, rstest 0.29.0, cargo-nextest 0.9.152, backon 1.6.0,
  derive_more 2.1.1, pin-project-lite 0.2.18 (read-source-or-docs)
  <https://crates.io/api/v1/crates/<name> queried 2026-11-28>
- On Clippy stable (1.100): uninlined_format_args is pedantic;
  module_name_repetitions is restriction; redundant_clone and
  needless_collect are nursery; string_to_string deprecated in 1.91
  (covered by implicit_clone); from_iter_instead_of_collect deprecated
  in 1.98; await_holding_lock and let_underscore_future are
  warn-by-default (read-source-or-docs)
  <https://clippy.rust-lang.org/stable/index.html>
- clippy.toml supports allow-unwrap-types (e.g. std::sync::LockResult),
  allow-unwrap-in-tests, allow-expect-in-tests,
  await-holding-invalid-types, future-size-threshold (default 16384),
  large-error-threshold (default 128) (read-source-or-docs)
  <https://raw.githubusercontent.com/rust-lang/rust-clippy/master/book/src/lint_configuration.md>
- gpui-pre 0.3.14 depends on anyhow and log (not tracing) and
  parking_lot 0.12; matrix-sdk 0.20.0 depends on thiserror ^2.0.21,
  tracing ^0.1.44, tokio ^1.54.1, async-trait (read-source-or-docs)
  (source: crates.io API dependencies endpoints)
- tracing-subscriber default features include tracing-log; init() then
  also initializes LogTracer so log records are bridged
  (read-source-or-docs) (source: crates.io tracing-subscriber 0.3.23
  features; docs.rs SubscriberInitExt)
- ruma 0.18 OwnedRoomId uses Box<str> internally by default, selectable
  to Arc<str> etc. via --cfg ruma_identifiers_storage
  (read-source-or-docs)
  <https://docs.rs/ruma/0.18.0/ruma/struct.OwnedRoomId.html>
- Edition 2024: RPIT captures all in-scope lifetimes by default
  (use(source: ..) to narrow); if-let scrutinee temporaries drop before
  else; unsafe_op_in_unsafe_fn warns by default (read-source-or-docs)
  <https://doc.rust-lang.org/edition-guide/rust-2024/>
- std Result::expect recommended message style: describe why you expect
  Ok, focusing on the word 'should' (read-source-or-docs)
  <https://doc.rust-lang.org/stable/std/result/enum.Result.html>
- Alice Ryhl: async code should not spend more than 10 to 100
  microseconds between .await points (read-source-or-docs)
  <https://ryhl.io/blog/async-what-is-blocking/>
- A GUI built with windows_subsystem = "windows" cannot show errors
  returned from main to stderr, so main should return ExitCode and
  report itself (inferred) (source: general Windows/Rust knowledge)

## Stale beliefs

- **Belief:** The never type `!` is unstable and Infallible is a
  separate enum **Correction:** Stabilized in Rust 1.100.0; Infallible
  is now a type alias for `!` (source: RELEASES.md 1.100.0)
- **Belief:** Use the scopeguard crate for defer/cleanup guards
  **Correction:** core::mem::DropGuard is stable since 1.100.0
  (DropGuard::new(value, f), DropGuard::dismiss)
  <https://doc.rust-lang.org/stable/core/mem/struct.DropGuard.html>
- **Belief:** Use the assert_matches crate or assert!(matches!(..))
  **Correction:** std assert_matches!/debug_assert_matches! stable since
  1.96 (import with `use std::assert_matches;`) (source: RELEASES.md
  1.96.0; std docs)
- **Belief:** Nested if-let is required; let chains are unstable
  **Correction:** Let chains stable since 1.88 in edition 2024; if-let
  guards on match arms since 1.95 (source: RELEASES.md 1.88.0, 1.95.0)
- **Belief:** chrono is the default date/time crate **Correction:**
  chrono is flagged unmaintained by RustSec (RUSTSEC-2026-0543,
  2026-09-14); use jiff 1.0.3 (or time) (source: rustsec advisory-db)
- **Belief:** Use pin_utils::pin_mut! for stack pinning **Correction:**
  pin-utils archived 2026-10-01 (RUSTSEC-2026-0441); use std::pin::pin!
  and pin-project-lite (source: rustsec advisory-db RUSTSEC-2026-0441)
- **Belief:** proc-macro-error2 is the maintained fork to use in proc
  macros **Correction:** proc-macro-error2 is unmaintained too
  (RUSTSEC-2026-0173); use syn::Error to_compile_error/combine or
  manyhow (source: rustsec advisory-db)
- **Belief:** lazy_static/once_cell for globals **Correction:** std
  LazyLock/OnceLock (LazyLock since 1.80; LazyLock::get since 1.94)
  (source: RELEASES.md)
- **Belief:** Iterate error chains with Error::sources() or print with
  std::error::Report **Correction:** Both still nightly-only in 1.100.1;
  use iter::successors over source() with fmt::from_fn (stable 1.93)
  (source: std Error and Report docs 1.100.1)
- **Belief:** Clippy lint list lives at rust-lang.github.io/rust-clippy
  with a lints.json **Correction:** It moved to clippy.rust-lang.org
  (old URL 301-redirects); stable/lints.json returns 404 (source: HTTP
  fetch 2026-11-28)
- **Belief:** uninlined_format_args is a default (style) lint
  **Correction:** On 1.100 stable it is pedantic/allow; enable it
  explicitly <https://clippy.rust-lang.org/stable/index.html>
- **Belief:** clippy::string_to_string flags String::to_string
  **Correction:** Deprecated in 1.91; clippy::implicit_clone covers it.
  from_iter_instead_of_collect deprecated in 1.98 (source: clippy stable
  lint page)
- **Belief:** Any tokio 1.x >= 1.38 is fine **Correction:** tokio 1.54.0
  yanked for Interval use-after-free (RUSTSEC-2026-0384); require >=
  1.54.1 (source: rustsec advisory-db)
- **Belief:** Always use tokio::sync::Mutex in async code
  **Correction:** Tokio docs prefer std::sync::Mutex for plain data;
  async Mutex only when the guard must be held across .await (source:
  docs.rs tokio::sync::Mutex)
- **Belief:** #[non_exhaustive] on internal enums is good hygiene
  **Correction:** It only affects other crates; inside a workspace it
  forces wildcard arms and hides missing-variant errors. Use only for
  externally matched types (source: Rust Reference, type_system
  attributes)
- **Belief:** Use RUSTFLAGS=-Dwarnings in CI **Correction:** Cargo
  build.warnings config stabilized in 1.97 for warning-free CI (source:
  RELEASES.md 1.97.0)
- **Belief:** #[instrument] is safe by default **Correction:** It
  records all arguments as fields by default; use skip_all and explicit
  fields to avoid leaking PII (source: docs.rs tracing attr.instrument)
- **Belief:** anyhow any 1.0.x is fine **Correction:** anyhow < 1.0.103
  has unsound downcast_mut (RUSTSEC-2026-0190); current is 1.0.105
  (source: rustsec advisory-db)
- **Belief:** smartstring / im are reasonable picks **Correction:** Both
  archived 2026-05-03 and flagged unmaintained; use compact_str/smol_str
  and imbl (source: rustsec advisory-db)
- **Belief:** backoff crate for retries **Correction:** backoff
  unmaintained (RUSTSEC-2025-0012); use backon 1.6.0 (source: rustsec
  advisory-db; crates.io)
