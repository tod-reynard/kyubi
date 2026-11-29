# Modern Rust on 1.100.0, edition 2024

What Rust 1.100.0 offers, what it replaced, and what is still not
stable. Release facts are from `RELEASES.md` in rust-lang/rust
(<https://github.com/rust-lang/rust/blob/master/RELEASES.md>), the
release announcements on <https://blog.rust-lang.org/> and the edition
guide (<https://doc.rust-lang.org/edition-guide/rust-2024/>), read on
2026-11-28. A project pinned to an older toolchain cannot use what
arrived later: check the release column against its
`rust-toolchain.toml` and `rust-version`. Check anything not listed here
against `RELEASES.md` or `https://doc.rust-lang.org/<version>/std/`
before using it.

These idioms apply to ordinary Rust. Inside `verus!` the Verus subset
rules (the verus skill), and whether Verus accepts let chains, if-let
guards, `!` in type position or `use<..>` was unchecked on 2026-11-28.
Do not use them in verified crates until a verified build shows they
work.

## Contents

- [The toolchain](#the-toolchain)
- [Edition 2024 semantics](#edition-2024-semantics)
- [Stabilizations by release](#stabilizations-by-release)
- [Crates std replaced](#crates-std-replaced)
- [Idioms to default to](#idioms-to-default-to)
- [Not stable on 1.100.0](#not-stable-on-11000)

## The toolchain

- **1.100.0** was released on 2026-11-12. **1.100.1** was released on
  2026-11-27 (<https://blog.rust-lang.org/2026/11/27/Rust-1.100.1/>);
  its version string carries the build date 2026-11-25. Its only fix is
  a regression in which some types were not inferred as implementing
  `Iterator`, caused by unstable `const Iterator` work. A project pinned
  to 1.100.0 (for example because Verus names that exact toolchain) does
  not get that fix: if a valid `Iterator` impl is rejected or not
  inferred there, suspect the toolchain before the code.
- No edition after 2024 exists. The edition guide lists none; 2027 is a
  planning label.

## Edition 2024 semantics

Each is from the edition guide's 2024 chapter.

- **RPIT captures every in-scope generic and lifetime.** Delete
  `Captures<..>` tricks and `+ '_`. Narrow with `+ use<'a, T>` (1.82; in
  traits 1.87).
- **`if let` rescoping.** Temporaries in the scrutinee drop before the
  `else` branch. Since 1.91 this extends to temporaries from `pin!`,
  `format_args!`, `write!` and `writeln!`.
- **Tail-expression temporaries** drop before the block's locals.
- **`match` scrutinee temporaries are unchanged:** they live for the
  whole `match`. `match m.lock().unwrap().get(k) { .. }` holds the lock
  in every arm. Bind the value first (inferred from the guide covering
  `if let` only; Clippy's `significant_drop_in_scrutinee` is nursery).
- **Let chains** (`if let A = a && let B = b && cond`) are stable since
  1.88, in edition 2024 only.
- **Match ergonomics reservations:** `mut`, `ref` and `ref mut` on a
  binding are errors when the default binding mode is not move.
- **Unsafe:** `unsafe extern "C" { ... }` blocks (items may be marked
  `safe fn`); `#[unsafe(no_mangle)]`, `#[unsafe(export_name = ..)]`,
  `#[unsafe(link_section = ..)]`; `unsafe_op_in_unsafe_fn` warns by
  default; references to `static mut` are denied; `std::env::set_var`,
  `remove_var` and `CommandExt::before_exec` are `unsafe`.
- **Never-type fallback** is `!`, on every edition since 1.100.
- **Macros:** `$e:expr` matches `const {}` and `_`; `expr_2021` keeps
  the old behaviour.
- **Reserved:** `gen` (write `r#gen`; rand renamed `gen` to `random` for
  this reason) and guarded strings `#"..."#`.
- **Prelude** adds `Future` and `IntoFuture`. `Box<[T]>::into_iter()` by
  method call yields `T`.
- **Cargo:** `edition = "2024"` implies `resolver = "3"`
  (rust-version-aware resolution) for a package, but a virtual workspace
  must write `resolver = "3"` itself. The underscore key spellings are
  rejected.
- **Rustdoc** merges doctests; `standalone_crate` opts one out.
- **rustfmt** uses `style_edition` 2024 ([style.md](style.md)).

## Stabilizations by release

Only what matters in everyday code. Earlier baseline: `matches!` 1.42,
`available_parallelism` 1.59, `thread::scope` and `array::from_fn` 1.63,
let-else and GATs 1.65, `OnceLock`, `IsTerminal` and `is_some_and` 1.70,
`io::Error::other` 1.74.

| Release | Date | What to use |
|---|---|---|
| 1.75 | 2023-12-28 | `async fn` and RPIT in traits |
| 1.76 | 2024-02-08 | `Option::inspect`, `Result::inspect_err` (not for log-and-return); `Arc::unwrap_or_clone` |
| 1.77 | 2024-03-21 | C-string literals `c"..."`; `mem::offset_of!`; `chunk_by`; `File::create_new` |
| 1.78 | 2024-05-02 | `#[diagnostic::on_unimplemented(message = .., note = ..)]` on traits others implement (plugin and settings traits) |
| 1.79 | 2024-06-13 | Inline `const {}`; associated type bounds; `NonZero<T>` |
| 1.80 | 2024-07-25 | `LazyLock`, `LazyCell`; exclusive range patterns; `Option::take_if` |
| 1.81 | 2024-09-05 | `#[expect(lint, reason = "...")]`; `core::error::Error` |
| 1.82 | 2024-10-17 | `use<..>`; `&raw const`/`&raw mut`; `unsafe extern`; `Option::is_none_or`; `iter::repeat_n` |
| 1.83 | 2024-11-28 | `Option::get_or_insert_default`; `&mut` in `const fn` |
| 1.84 | 2025-01-09 | Resolver 3; strict-provenance APIs |
| 1.85 | 2025-02-20 | Edition 2024; async closures and `AsyncFn*` bounds; `#[diagnostic::do_not_recommend]` |
| 1.86 | 2025-04-03 | Trait-object upcasting; `get_disjoint_mut`; `Vec::pop_if`; `OnceLock::wait` |
| 1.87 | 2025-05-15 | `std::io::pipe`; `Vec::extract_if`; `cast_signed`/`cast_unsigned`; `is_multiple_of` |
| 1.88 | 2025-06-26 | Let chains; `#[cfg(true)]`/`#[cfg(false)]`; `HashMap::extract_if`; `Cell::update`; `as_chunks` |
| 1.89 | 2025-08-07 | `File::lock` and friends; `_` as a const generic argument; `Result::flatten` |
| 1.91 | 2025-10-30 | `strict_*` arithmetic; `Duration::from_mins`/`from_hours`; `floor_char_boundary`; `PathBuf::add_extension`; `BTreeMap::extract_if` |
| 1.92 | 2025-12-11 | `RwLockWriteGuard::downgrade`; `Box::new_zeroed` |
| 1.93 | 2026-01-22 | `std::fmt::from_fn`; `<[T]>::as_array`; `VecDeque::pop_front_if` |
| 1.94 | 2026-03-05 | `array_windows`; `LazyLock::get`/`force_mut`; std macros come through the prelude |
| 1.95 | 2026-04-16 | `cfg_select!`; if-let guards in match arms; `Vec::push_mut`; `Atomic*::update` |
| 1.96 | 2026-05-28 | `assert_matches!` (import it: `use std::assert_matches;`); `Copy` range types in `core::range` |
| 1.97 | 2026-07-09 | Cargo `build.warnings`; `dead_code_pub_in_binary` lint (bins only on 1.100, [lints.md](lints.md#the-workspace-lint-block)); integer `bit_width` and friends |
| 1.98 | 2026-08-20 | `Option`/`Result::map_or_default`; `bool::ok_or`; `strip_circumfix`; `fmt::NumBuffer` with `format_into`; `unsafe_code` fires on every unsafe attribute |
| 1.99 | 2026-10-01 | `String::from_utf8_lossy_owned`; `fs::set_times`; inherited `default-features = false` overrides; `std::i32::MAX`-style module constants fully deprecated |
| 1.100 | 2026-11-12 | `!` in every type position, `Infallible` an alias of `!`; the `Allocator` API for `Box` and `Vec`; `core::mem::DropGuard`; `trim_prefix`/`trim_suffix`; `Vec::from_fn`; `bool::toggle`; `Box`/`Rc`/`Arc::map`; `[lints.cargo]`; publish-age cooldowns |

Two traps in that list:

- 1.94 moved std's macros into the prelude, so a crate's own
  glob-imported macro named like a std one (`matches!`) becomes
  ambiguous and needs an explicit import.
- 1.98: `derive(PartialOrd)` takes a fast path when `Ord` is also
  derived, which breaks types whose two impls disagree.

## Crates std replaced

| Crate | Use instead | Since |
|---|---|---|
| `lazy_static`, `once_cell` | `std::sync::LazyLock`, `OnceLock`; `LazyCell`, `OnceCell` | 1.80, 1.70. Superseded, not unmaintained. Keep `once_cell` only for fallible init (`get_or_try_init`), still unstable in std. Clippy's `non_std_lazy_statics` (pedantic) flags them |
| `cfg-if` | `cfg_select!` | 1.95 |
| `static_assertions` | `const _: () = assert!(..);` or `const { assert!(..) }` | 1.79 |
| `memoffset` | `core::mem::offset_of!` | 1.77 (nested fields 1.82) |
| `num_cpus` | `std::thread::available_parallelism()` | 1.59 |
| `atty`, `is-terminal` | `std::io::IsTerminal` | 1.70. `atty` is unsound (RUSTSEC-2021-0145) |
| `home` | `std::env::home_dir` | fixed 1.85, undeprecated 1.87 |
| `scopeguard` | `core::mem::DropGuard` (`new`, `dismiss`) | 1.100 |
| `assert_matches` | `std::assert_matches!` | 1.96 |
| `itoa` | `{integer}::format_into` with `fmt::NumBuffer` | 1.98 |
| `fs2`, `fs4` for basic locking | `File::lock`, `try_lock`, `unlock` | 1.89 |
| `os_pipe` | `std::io::pipe` | 1.87 |
| `crossbeam-channel` for plain threads | `std::sync::mpsc` (absorbed crossbeam's implementation) | 1.67 |
| `async-trait` for static dispatch | native `async fn` in traits | 1.75. Still needed for `dyn` ([async.md](async.md)) |
| `allocator-api2` | `std::alloc::Allocator` | 1.100, but only `Box` and `Vec` take allocators |

## Idioms to default to

- **Control flow:** `let ... else` for early exits; let chains instead
  of nested `if let`; if-let guards for conditional arms;
  `is_none_or`/`is_some_and` instead of `map_or(true, ..)`;
  `map_or_default` instead of `.map(..).unwrap_or_default()`;
  `bool::then`, `then_some` and `ok_or`.
- **Globals:** `static X: LazyLock<T> = LazyLock::new(..)`, `OnceLock`
  for values set later. Never `static mut`.
- **Traits:** `async fn` in traits directly; trait-object upcasting
  instead of `as_any` helpers.
- **Async callbacks:** `async |x| { .. }` and `impl AsyncFn(T) -> U`
  instead of `F: Fn(T) -> Fut, Fut: Future`.
- **Uninhabited:** `!` directly (`Result<T, !>`, `let Ok(v) = res;`).
  Write `Result<T, Infallible>` only where a trait demands a `Result`;
  otherwise return `T`.
- **Compile time:** `const { .. }` for static assertions and non-`Copy`
  array repeats; `cfg_select!` for platform splits.
- **Errors:** `io::Error::other(e)`; `core::error::Error` is the same
  trait as `std::error::Error`.
- **Cleanup:** `DropGuard::new(value, |v| rollback(v))`, then
  `DropGuard::dismiss` on success.
- **Collections:** `extract_if` instead of `retain` plus a second pass;
  `get_disjoint_mut` instead of `split_at_mut` gymnastics; `pop_if`,
  `push_mut`, `array_windows`, `chunk_by`.
- **Strings:** `strip_prefix` when the caller must know whether the
  prefix was there, `trim_prefix` (1.100) when it need not;
  `floor_char_boundary` for safe truncation; `split_once`.
- **Integers:** `checked_*` on untrusted input, `saturating_*` for UI
  clamping, `strict_*` where overflow is a bug, `wrapping_*` only for
  values defined to wrap; `u64::from(x)` and `u32::try_from(x)?` rather
  than `as`; `cast_signed`/`cast_unsigned`; `i32::MAX`, never
  `std::i32::MAX`.
- **Tests:** `use std::assert_matches;` then
  `assert_matches!(v, Pat if cond)`.
- **Ranges:** write `0..n` as before. Range syntax still produces the
  legacy `core::ops` types; use `core::range::Range` only where a range
  is stored and must be `Copy`.
- **Unsafe:** `&raw const`/`&raw mut` instead of `addr_of!`;
  strict-provenance methods instead of integer casts.
- **Lint attributes:** `#[expect(lint, reason = "...")]`
  ([lints.md](lints.md)).

## Not stable on 1.100.0

Do not write these. None appears in `RELEASES.md` through 1.100 (absence
checked; tracking issues still open):

- return-type notation (`T::method(..): Send`);
- `impl Trait` in type aliases and associated types;
- `async fn` in `dyn` traits;
- default field values (`struct S { x: u8 = 1 }`);
- `gen` blocks, `try` blocks, specialization, deref patterns;
- `box` patterns, which are now a syntax error;
- `OnceLock::get_or_try_init`, non-poisoning `Mutex`;
- `Error::sources`, `Error::provide`, `std::error::Report` (std docs at
  1.100.1 mark them nightly);
- `Iterator::array_chunks`, `map_windows`, `try_collect`;
- Cargo: `profile.trim-paths` (stable in 1.101, due 2026-12-24),
  `-Zscript`, `feature-unification`; `cargo update --breaking` was
  removed from nightly altogether (use `cargo upgrade` from cargo-edit).

Merged for 1.101 and unusable on 1.100.0: `std::sync::SyncView`
(formerly `Exclusive`), `Result::into_ok`/`into_err`,
`slice::split_once`, `String::into_chars`, `CStr::display`,
`Vec::try_remove`, `#[optimize]`, funnel shifts. `{Rc,Arc}::is_unique`
was stabilized and then reverted.
