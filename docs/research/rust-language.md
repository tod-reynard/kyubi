# Research: Rust language (2026-11-28)

> Research record made on 2026-11-28 by a research agent, while the
> design docs were being written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Rust language and std, 1.75 to 1.100, edition 2024: what an agent gets wrong

Primary sources read on 2026-11-28:

- `RELEASES.md` from rust-lang/rust master, every section from 1.75.0
  through 1.100.1.
- The blog.rust-lang.org announcements for 1.86 through 1.100.
- The edition-guide 2024 chapter pages, from the GitHub source.
- The Rust Reference `match-expr.md` and `if-expr.md`.
- std docs at doc.rust-lang.org/1.100.0 for `assert_matches!`,
  `cfg_select!`, `DropGuard` and `LazyLock`.
- The crates.io API, RustSec advisory-db and the rust-clippy CHANGELOG.

Labels: **[V]** means verified against a primary source; **[I]** means
inferred.

### 0. Toolchain facts for kyubi

- **1.100.1 shipped on 2026-11-27, not 2026-11-25** **[V]**. Both
  RELEASES.md and the blog URL (`/2026/11/27/Rust-1.100.1/`) give the
  27th, so the task's date is wrong.
  - Its only change fixes a library regression in which "some types were
    not inferred as having `Iterator` impls". It came from the unstable
    `const Iterator` work.
  - kyubi pins **1.100.0** to match Verus, so it does **not** get this
    fix. If an agent sees a valid `Iterator` impl rejected or not
    inferred, the toolchain is the likely cause, not the code. The skill
    should say so, and say to bump to 1.100.1 when Verus allows it
    **[I]**.
- **No edition after 2024 exists** **[V]**. The edition-guide SUMMARY
  lists none; only planning issues labelled `A-edition-2027` exist.
  Edition 2024 is current.
- **Verus inside `verus!{}` may not accept recent syntax** such as let
  chains, if-let guards, `!` in arbitrary positions or `use(source: ..)`
  **[I, unverified]**. Scope the idioms below to the non-Verus crates
  and check against Verus before using them in `kyubi-core`.

### 1. Release by release, 1.86 to 1.100

Each line lists only what matters in everyday code. Target features,
intrinsics and platform tiers are omitted.

**1.86 (2025-04-03)** **[V]**

- Trait object upcasting: `&dyn Sub` coerces to `&dyn Super`.
- `#[target_feature]` is allowed on safe fns.
- `double_negations` lint.
- `<[T]>::get_disjoint_mut` and `HashMap::get_disjoint_mut`, plus
  `_unchecked` variants and `GetDisjointMutError`.
- `Vec::pop_if`, `Once::wait`, `OnceLock::wait`,
  `{float}::next_up`/`next_down`, `NonZero::count_ones`.
- `-O` now means opt-level 3.
- Debug builds assert that raw pointers are non-null on access.

**1.87 (2025-05-15)** **[V]**

- `use(source: ..)` precise capturing is allowed on RPITIT, inside
  traits.
- Anonymous pipes: `std::io::pipe`, `PipeReader`, `PipeWriter`.
- `Vec::extract_if` and `LinkedList::extract_if`.
- `<[T]>::split_off*`, `String::extend_from_within`, `OsStr::display`.
- `TryFrom<Vec<u8>> for String`.
- `uN::cast_signed`, `iN::cast_unsigned`, `uN::is_multiple_of`,
  `unbounded_shl`/`unbounded_shr`, `iN::midpoint`.
- Inherent `str::from_utf8` and friends.
- `env::home_dir` is un-deprecated.
- `ControlFlow` is `#[must_use]`.
- `assert_eq!` and `vec!` accept `const {}`.
- Many `std::arch` intrinsics are safe to call when the target feature
  is enabled.

**1.88 (2025-06-26)** **[V]**

- Let chains (`if let A = a && let B = b && cond`) are stable,
  **edition 2024 only**.
- Naked functions: `#[unsafe(naked)]`.
- `#[cfg(true)]` and `#[cfg(false)]`.
- `Cell::update`.
- `HashMap::extract_if` and `HashSet::extract_if`.
- `<[T]>::as_chunks`, `as_rchunks` and the `_mut`/`_unchecked` variants.
- `hint::select_unpredictable`.
- `Default for *const T` and `*mut T`.
- Cargo garbage-collects its cache automatically.
- libtest `--nocapture` is deprecated in favour of `--no-capture`.

**1.89 (2025-08-07)** **[V]**

- `_` is allowed as an explicitly inferred const generic argument
  (`[0; _]`, `foo::<_>`).
- New warn-by-default `mismatched_lifetime_syntaxes` lint, which
  supersedes `elided_named_lifetimes`.
- `#[repr(u128)]`/`#[repr(i128)]`; `i128` and `u128` are allowed in
  `extern "C"`.
- `File::lock`, `lock_shared`, `try_lock`, `try_lock_shared` and
  `unlock`. These replace the `fs2`/`fs4` crates for basic locking.
- `NonZero<char>`, `Result::flatten`, `NonNull::from_ref`/`from_mut`,
  `PathBuf::leak`.
- `format_args!()` can be stored in a variable.
- `DerefMut` for `LazyCell` and `LazyLock`.
- Doctests run when cross-compiling.

**1.90 (2025-09-18)** **[V]**

- `lld` is the default linker on x86_64-unknown-linux-gnu.
- `cargo publish --workspace` for multi-package publishing.
- `uN::checked_sub_signed` and the related methods.
- `CStr`, `CString` and `Cow<CStr>` compare with each other.
- Float `floor`, `ceil`, `round` and the like are const.
- x86_64-apple-darwin is demoted to Tier 2.

**1.91 (2025-10-30)** **[V]**

- aarch64-pc-windows-msvc is Tier 1.
- `dangling_pointers_from_locals` lint.
- `semicolon_in_expressions_from_macros` is deny-by-default.
- Strict integer arithmetic: `strict_add`, `strict_sub`, `strict_mul`
  and the rest.
- `Path::file_prefix`, `PathBuf::add_extension`, `with_added_extension`.
- `Duration::from_mins` and `from_hours`.
- `str::floor_char_boundary` and `ceil_char_boundary`.
- `BTreeMap::extract_if` and `BTreeSet::extract_if`.
- `core::iter::chain`, `core::array::repeat`.
- `Ipv4Addr::from_octets`, `Ipv6Addr::from_octets`,
  `Ipv6Addr::from_segments`.
- `carrying_add`, `borrowing_sub`, `carrying_mul`.
- `PanicHookInfo::payload_as_str`.
- `Path` and `PathBuf` compare with `str` and `String`.
- `TypeId::of` is const.
- Cargo `build.build-dir` is stable.
- Panic messages print the thread ID.

**1.92 (2025-12-11)** **[V]**

- The never-type lints are deny-by-default.
- `unused_must_use` no longer fires on `Result(source: (), !)` or
  `Result(source: (), Uninhabited)`.
- `RwLockWriteGuard::downgrade`.
- `Box::new_zeroed`, `Rc::new_zeroed`, `Arc::new_zeroed` and their
  `_slice` forms.
- `btree_map::Entry::insert_entry`, `NonZero::div_ceil`.
- Unwind tables are emitted even with `panic=abort` on Linux.

**1.93 (2026-01-22)** **[V]**

- `std::fmt::from_fn` and `FromFn` build ad-hoc `Display`/`Debug` values
  from closures.
- `<[T]>::as_array` and `as_mut_array`, for slice-to-array-ref
  conversion.
- `VecDeque::pop_front_if` and `pop_back_if`.
- `String::into_raw_parts` and `Vec::into_raw_parts`.
- `Duration::from_nanos_u128`, `char::MAX_LEN_UTF8`.
- `cfg` attributes are allowed on `asm!` lines.
- The global allocator may use TLS.
- New `const_item_interior_mutations` and `function_casts_as_integer`
  lints.
- `deref_nullptr` is deny-by-default.

**1.94 (2026-03-05)** **[V]**

- `<[T]>::array_windows` and `element_offset`.
- `LazyLock::get` and `LazyCell::get`, plus `get_mut` and `force_mut`.
- `Peekable::next_if_map`.
- `f64::consts::GOLDEN_RATIO` and `EULER_GAMMA`.
- Cargo config `include`; Cargo parses TOML 1.1.
- **std macros now come through the prelude.** A crate's own
  glob-imported `matches!` and similar names become ambiguous and need
  an explicit import.
- Closure capture of patterns changed, so drop timing can differ.

**1.95 (2026-04-16)** **[V]**

- **`cfg_select!`**, which replaces `cfg-if`.
- **If-let guards** in match arms: `Some(x) if let Ok(y) = f(x) =>`.
  Guard chains with `&&` work too. The Reference's match-guard section
  has no edition admonition, while `if-expr.md` has one for let chains,
  so if-let guards are probably edition-independent **[I]**.
- `core::range` module and `core::range::RangeInclusive`.
- `core::hint::cold_path`.
- `Vec::push_mut` and `insert_mut`, and `VecDeque` and `LinkedList`
  `push_*_mut`.
- `AtomicBool`, `AtomicPtr` and integer atomics get `update` and
  `try_update`.
- `bool: TryFrom<{integer}>`.
- `Layout::repeat` and `extend_packed`.
- `irrefutable_let_patterns` no longer fires on let chains.
- JSON target specs are destabilized.

**1.96 (2026-05-28)** **[V]**

- **`assert_matches!` and `debug_assert_matches!`.** They are not in the
  prelude: write `use std::assert_matches;`.
- New `Copy` range types
  `core::range::{Range, RangeFrom, RangeToInclusive}` and their
  iterators. Range *syntax* still produces the legacy `core::ops` types;
  a future edition will switch it.
- Iteration over `NonZero` ranges.
- `From<T>` for `LazyLock` and `LazyCell`.
- `std::derive` and `core::derive` paths. These were stabilized by
  accident here and accepted in 1.98, with MSRV 1.96.
- RPITIT types that are too private are now an error.

**1.97 (2026-07-09)** **[V]**

- v0 symbol mangling is the default.
- Cargo `build.warnings` (`CARGO_BUILD_WARNINGS=deny`) replaces
  `RUSTFLAGS=-Dwarnings` in CI and does not bust the build cache.
- `resolver.lockfile-path`; `cargo -m` is short for `--manifest-path`.
- Linker output is shown as the `linker_messages` lint.
- `isolate_highest_one`, `highest_one`, `bit_width` and the other bit
  methods.
- Allow-by-default `dead_code_pub_in_binary` lint.
- `std::char` module constants and functions are deprecated; use
  `char::MAX` and the other inherent constants.
- `pin!(x)` with `x: &mut T` now gives `Pin(source: &mut &mut T)`.

**1.98 (2026-08-20)** **[V]**

- `str::substr_range` and `<[T]>::subslice_range`.
- `core::fmt::NumBuffer` and `{integer}::format_into`. These replace
  `itoa` per the blog.
- `str::strip_circumfix` and `<[T]>::strip_circumfix`.
- `bool::ok_or` and `ok_or_else`.
- `Option::map_or_default` and `Result::map_or_default`.
- `Box::as_ptr`, `Path::is_empty`, `PathBuf::into_string`.
- `String::from_utf16le` and `from_utf16be`, each with a `_lossy` form.
- `Atomic<T>::from_mut`; `f32`/`f64` `algebraic_*`.
- `std::range::legacy` module.
- `assert_eq!`/`assert_ne!` get their own temporary scope.
- `derive(PartialOrd)` takes a fast path when `Ord` is also derived,
  which breaks inconsistent impls.
- `Vars` and `VarsOs` are not `Send`/`Sync`.

**1.99 (2026-10-01)** **[V]**

- C-variadic function *definitions*.
- An attribute macro on an outlined module (`#[my_macro] mod foo;`).
- `IntoIterator for Box(source: [T; N])`.
- `Vec::from_parts`/`into_parts`, `Box::from_non_null`/`into_non_null`.
- `String::from_utf8_lossy_owned`.
- `std::fs::set_times` and `set_times_nofollow`.
- `LocalKey<Cell<T>>::update`, `VecDeque::retain_back`.
- Cargo `debug` profile, identical to `dev` for now.
- **Edition-2024 members can override an inherited `default-features`.**
  `serde = { workspace = true, default-features = false }` now works; on
  older editions it is ignored with a warning.
- Incremental compilation is off by default in CI, detected through
  `CI`.
- Legacy integer modules are fully deprecated: write `i32::MAX`, not
  `std::i32::MAX`.
- `no_mangle` on generic items is a hard error.

**1.100 (2026-11-12)** **[V]**

- **`!` is stable in every type position**, for example
  `Result(source: T, !)`. **`Infallible` is now an alias of `!`.**
  Never-type fallback is `!` on **all** editions; it was already in
  2024. The edition-guide notes that the migration lint
  `dependency_on_unit_never_type_fallback` was removed.
- **Allocator API core**: `std::alloc::Allocator`, `Global` and
  `System`, with `Box::new_in` and the rest, `Vec::new_in`,
  `Vec::with_capacity_in` and the rest. Only `Vec` and `Box` take
  allocators so far.
- `extern "custom"`.
- **`core::mem::DropGuard`** (`new`, `dismiss`), which replaces
  `scopeguard`.
- `mem::conjure_zst`, an unsafe constructor for zero-sized types.
- `str::trim_prefix`/`trim_suffix`, the slice forms, and
  `Path::trim_prefix`.
- `Vec::from_fn`, `bool::toggle`.
- `Box::map`, `Rc::map`, `Arc::map`, `Box::take`.
- `UnsafeCell::replace`, `impl Default for Once`.
- Cargo lint system with `[lints.cargo]` and a built-in
  `cargo::unused_dependencies` lint.
- **min-publish-age**, also called dependency cooldowns:
  `[registry] global-min-publish-age = "3 days"` in
  `.cargo/config.toml`.
- `cargo install` uses the packaged lockfile by default, so `--locked`
  is a no-op.
- New build-dir layout.
- `box` patterns are no longer syntactically allowed.
- The next trait solver is on in orphan checking. It has been on in
  coherence since 1.84, and is not global.

### 2. 1.75 to 1.85: the baseline the 2024 code style assumes

All **[V]** from RELEASES.md:

- **1.75**: `async fn` and RPIT in traits (AFIT/RPITIT);
  `Option::as_slice`.
- **1.76**: `Result::inspect` and `inspect_err`, `Option::inspect`;
  `Arc::unwrap_or_clone`/`Rc::unwrap_or_clone`;
  `std::hash::{DefaultHasher, RandomState}`; `ptr::from_ref`.
- **1.77**: C-string literals `c"..."`; `mem::offset_of!`, with nested
  fields in 1.82; recursive async fns work behind indirection;
  `slice::chunk_by`, `first_chunk`/`last_chunk`; `File::create_new`;
  `Mutex::clear_poison`; `static_mut_refs` lint.
- **1.78**: `#[diagnostic::on_unimplemented]`; AFIT impls may use
  concrete signatures; lockfile v4; the lockfile respects
  `rust-version`.
- **1.79**: inline `const {}` blocks; associated type bounds
  (`T: Iterator(source: Item: Display)`); `NonZero<T>`;
  `io::Error::downcast`; `path::absolute`; `utf8_chunks`; temporary
  lifetime extension through `if` and `match`.
- **1.80**: **`LazyLock` and `LazyCell`**; exclusive range patterns
  `a..b`; `size_of`/`align_of` in the prelude; `Option::take_if`;
  `split_at_checked`; `trim_ascii`; `IntoIterator for Box<[T]>`;
  check-cfg always on.
- **1.81**: **`#[expect(lint, reason = "...")]`**; `core::error::Error`;
  `fs::exists`; `hint::assert_unchecked`; uncaught panics in
  `extern "C"` abort; new sort implementations.
- **1.82**: **`use(source: ..)` precise capturing**; `&raw const` and
  `&raw mut`; **`unsafe extern` blocks**;
  **unsafe attributes `#[unsafe(no_mangle)]`** in all editions; patterns
  on empty types may be omitted; `Option::is_none_or`; `is_sorted`;
  `iter::repeat_n`;
  `Box::new_uninit`/`Rc::new_uninit`/`Arc::new_uninit`; float arithmetic
  in `const fn`.
- **1.83**: `&mut`, `*mut` and `&Cell` in const;
  `Option::get_or_insert_default`; `hash_map::Entry::insert_entry`; many
  new `io::ErrorKind` variants; `ControlFlow::break_value`; much of
  `Option`/`Result` is const.
- **1.84**: **MSRV-aware resolver, `resolver = "3"`**; strict-provenance
  APIs (`ptr.addr()`, `with_addr`, `map_addr`, `without_provenance`,
  `dangling`); `isqrt`; the next trait solver in coherence.
- **1.85**: **edition 2024**; **async closures** (`async || {}`,
  `AsyncFn`/`AsyncFnMut`/`AsyncFnOnce` in the prelude of every edition);
  `#[diagnostic::do_not_recommend]`; `ptr::fn_addr_eq`; `Waker::noop`;
  `FromIterator` and `Extend` for tuples up to arity 12; `midpoint`;
  `env::home_dir` fixed on Windows.

Older items agents still reach crates for: `matches!` 1.42;
`available_parallelism` 1.59; `thread::scope` and `array::from_fn` 1.63;
GATs and `let-else` 1.65; `OnceCell`, `OnceLock`, `IsTerminal` and
`Option::is_some_and` 1.70; `LocalKey::with_borrow` and `div_ceil` 1.73;
`io::Error::other` 1.74. All **[V]**.

### 3. Edition 2024 changes and migration traps

Each item is **[V]** from its edition-guide page unless marked.

- **RPIT captures everything in scope.** In 2024, `-> impl Trait`
  implicitly captures all in-scope generic and lifetime parameters. Use
  `+ use(source: 'a, T)` to narrow the capture. Delete
  `Captures(source: ..)` tricks and `+ '_` outlives tricks.
- **Tail-expression temporaries** drop *before* locals at the end of a
  block, function or closure. This fixes the old `RefCell`
  borrow-in-tail errors, but drop order can change.
- **`if let` rescoping.** Temporaries in the `if let` scrutinee drop
  before the `else` branch runs. Code that held a lock guard into `else`
  changes behaviour; code that deadlocked on
  `if let Some(x) = m.lock().get() {} else { m.lock() }` is fixed. 1.91
  extended this to temporaries from `pin!`, `format_args!`, `write!` and
  `writeln!` **[V, RELEASES.md]**.
- **Let chains** are only available in 2024, because they depend on
  if-let rescoping.
- **Match ergonomics reservations.** `mut`, `ref` and `ref mut` on a
  binding are errors when the default binding mode is not `move`. `&`
  patterns are allowed only in the fully explicit prefix of a pattern.
- **`unsafe extern "C" { ... }` is required**, and items inside can be
  marked `safe fn` or `unsafe fn`.
- **Unsafe attributes:** write `#[unsafe(no_mangle)]`,
  `#[unsafe(export_name = ..)]` and `#[unsafe(link_section = ..)]`.
  Since 1.98 the `unsafe_code` lint fires on all of them.
- **`unsafe_op_in_unsafe_fn` warns by default.** Unsafe operations
  inside an `unsafe fn` need an explicit `unsafe {}` block, with a
  `// SAFETY:` comment.
- **`static_mut_refs` is deny-by-default.** Use atomics, `Mutex`,
  `OnceLock`/`LazyLock`, or `&raw const`/`&raw mut`.
- **Never-type fallback** is `!`, and on all editions since 1.100.
- **Macro fragments:** `$e:expr` now matches `const {}` and `_`. Use
  `expr_2021` for the old behaviour. A missing fragment specifier is a
  hard error, unconditionally since 1.89.
- **`gen` is reserved.** Rename identifiers or use `r#gen`; the `rand`
  0.9+ API renamed `gen` to `random` for this reason **[I]**. Guarded
  strings `#"..."#` and `##` are reserved.
- **Prelude** adds `Future` and `IntoFuture`. A custom `.poll()` trait
  method can become ambiguous.
- **`Box<[T]>::into_iter()` by method call** yields `T` by value in
  2024, not `&T`.
- **Newly unsafe functions:** `std::env::set_var`,
  `std::env::remove_var` and `CommandExt::before_exec`. Call them only
  before any other thread exists, for example at the top of `main`
  before building the tokio runtime, or avoid them by passing config
  explicitly. This matters for kyubi, whose tokio runtime and GPUI start
  early **[I]**.
- **Cargo:** `edition = "2024"` implies `resolver = "3"`, which makes
  resolution `rust-version`-aware.
  - The duplicate key spellings are removed: `[project]`,
    `default_features`, `dev_dependencies`, `build_dependencies`,
    `crate_type` and `proc_macro`.
  - Since 1.99, an inherited `default-features = false` overrides the
    workspace value.
- **Rustdoc** merges doctests into one binary. Doctests that rely on
  process-global state need the `standalone_crate` attribute **[I:
  attribute name from memory; edition page not read past its summary]**.
- **Rustfmt** uses `style_edition` 2024, which sorts versions naturally
  and sorts raw identifiers differently. A separate area covers this.
- **Migration recipe:** `cargo fix --edition`, then set
  `edition = "2024"`, then `cargo fix --edition-idioms`
  **[I, standard procedure]**. kyubi is new code, so it starts on 2024
  and none of this applies.

### 4. Crates std now replaces, and when to keep them

| Crate | Replacement in std (version) | Status |
|---|---|---|
| `lazy_static`, `once_cell` (sync and unsync `Lazy`/`OnceCell`) | `LazyLock`, `LazyCell` (1.80); `OnceLock`, `OnceCell` (1.70); `LazyLock::get` (1.94) | Superseded, not unmaintained: neither has an unmaintained RustSec advisory, and `once_cell` 1.21.4 is still published. Keep `once_cell` only for fallible init (`get_or_try_init`), which std has not stabilized through 1.100. clippy `non_std_lazy_statics` (pedantic, added for 1.86) flags them. |
| `async-trait` | Native AFIT/RPITIT (1.75) | Keep it, or use `dynosaur` 0.3.1 or `trait-variant` 0.1.3, only when the trait must be used as `dyn` or callers need `Send` bounds on the returned futures. Return-type notation (`T::method(..): Send`) is **not** stable; it is absent from RELEASES.md through 1.100. |
| `cfg-if` | `cfg_select!` (1.95) | Different syntax: `pred => { .. }`, `_ =>` fallback. |
| `static_assertions` | `const { assert!(..) }` (1.79), or `const _: () = assert!(..);` | `static_assertions` 1.1.0 has had no release since 2019. |
| `memoffset` | `core::mem::offset_of!` (1.77; nested fields 1.82) | |
| `num_cpus` | `std::thread::available_parallelism()` (1.59; cgroup-aware since 1.61/1.64) | |
| `atty`, `is-terminal` | `std::io::IsTerminal` (1.70) | `atty` has RUSTSEC-2021-0145 (unsound) and RUSTSEC-2024-0375 (unmaintained). |
| `home` | `std::env::home_dir` (fixed 1.85, un-deprecated 1.87) | The `home` README says it is for Cargo and rustup internally and not intended for external use. |
| `scopeguard` (simple `defer`) | `std::mem::DropGuard` (1.100) | |
| `assert_matches` | `std::assert_matches!` (1.96; import it) | |
| `itoa` | `{integer}::format_into` with `fmt::NumBuffer` (1.98) | Per the 1.98 blog. |
| `fs2`/`fs4` for basic locking | `File::lock` and the related methods (1.89) | |
| `os_pipe` | `std::io::pipe` (1.87) | |
| `allocator-api2` | `std::alloc::Allocator` (1.100) | Partial: std only covers `Box` and `Vec`. Keep the crate for hashbrown and other collections. |
| `lazy_format`-style display helpers | `std::fmt::from_fn` (1.93) | |
| `matches` crate | `matches!` (1.42) | |

Related RustSec facts **[V]**: `paste` is unmaintained
(RUSTSEC-2024-0436; forks include `pastey`), `proc-macro-error` is
unmaintained (RUSTSEC-2024-0370; use `manyhow` or
`proc-macro2-diagnostics`), and `instant` is unmaintained
(RUSTSEC-2024-0384; use `web-time`).

### 5. Default idioms for new 2024-edition code

These apply to kyubi's non-Verus crates.

- **Control flow.**
  - Early returns use `let ... else`.
  - Nested `if let` becomes a let chain
    (`if let Some(a) = x && let Ok(b) = f(a) && b > 0 {`); clippy
    `collapsible_if` suggests these since 1.88.
  - Conditional match arms use if-let guards.
  - `Option::is_none_or` and `is_some_and` replace
    `map_or(true/false, ..)`; `map_or_default` (1.98) replaces
    `map(..).unwrap_or_default()`.
  - `bool::then`/`then_some` and `bool::ok_or` (1.98) convert a bool
    into an `Option` or `Result`.
- **Lint attributes.** Use `#[expect(lint, reason = "...")]`, not
  `#[allow]`. It warns when the expectation becomes stale, and since
  1.100 it no longer misfires on `dead_code` inside dead parents.
- **Globals.** Use `static X: LazyLock<T> = LazyLock::new(..)`, and
  `OnceLock` for values set later. Never `static mut`.
- **Traits.**
  - Write `async fn` directly in traits. Add
    `-> impl Future(source: Output = T) + Send` desugaring only where
    `Send` is needed.
  - Reach for `dynosaur` or `async-trait` only for `dyn`.
  - Trait-object upcasting (1.86) replaces `as_any`/`as_super` helper
    methods.
- **Async closures.** Write `async |x| { .. }`, and take
  `impl AsyncFn(T) -> U` instead of `F: Fn(T) -> Fut, Fut: Future`.
- **Return-position `impl Trait`.** Rely on the 2024 capture-all rule;
  add `use(source: ..)` only to *narrow* captures. Do not write `+ '_`
  or `Captures`.
- **Uninhabited errors.** Use `!` directly (`Result(source: T, !)`,
  `let Ok(v) = res;`); `Infallible` is the same type now.
- **Compile-time code.**
  - Inline `const { .. }` for array-repeat operands of non-`Copy` types
    and for static assertions.
  - `cfg_select!` for platform splits.
  - `#[cfg(false)]` instead of `#[cfg(any())]`.
- **Errors.** `core::error::Error` is the same trait as
  `std::error::Error`, available in `no_std`. `io::Error::other(e)`
  replaces `io::Error::new(ErrorKind::Other, e)`; clippy has
  `io_other_error`.
- **Cleanup.** `DropGuard::new(v, |v| ..)` plus `DropGuard::dismiss`
  gives rollback-on-error.
- **Collections.**
  - `extract_if` (Vec 1.87, HashMap and HashSet 1.88, BTree 1.91)
    instead of `retain` loops that need the removed items.
  - `get_disjoint_mut` instead of `split_at_mut` gymnastics.
  - `pop_if`, `array_windows`, `as_chunks`, `chunk_by`,
    `split_off_first`.
  - `Vec::push_mut` returns `&mut T` to the new element.
- **Strings.**
  - `strip_prefix`/`strip_suffix` when the caller must know whether the
    affix was there.
  - `trim_prefix`/`trim_suffix` (1.100) when it need not.
  - `strip_circumfix` (1.98), `floor_char_boundary` for safe truncation,
    `substr_range`.
- **Integers.** `div_ceil`, `isqrt`, `midpoint`, `is_multiple_of`,
  `cast_signed`/`cast_unsigned` instead of `as`, `strict_*` when
  overflow must panic in release, and `i32::MAX` rather than
  `std::i32::MAX`, which is deprecated since 1.99.
- **Tests.** `assert_matches!(v, Pat if cond)` after
  `use std::assert_matches;`.
- **Ranges.** Write `0..n` as before. Use `core::range::Range` only
  where a range is *stored* and must be `Copy`, and take
  `impl RangeBounds` in public APIs.
- **Unsafe code.** `unsafe extern` blocks, `#[unsafe(...)]` attributes,
  an explicit `unsafe {}` inside `unsafe fn`, `&raw const`/`&raw mut`
  instead of `addr_of!`, and strict-provenance methods instead of
  integer casts.
- **Paths and time.** `Duration::from_mins`/`from_hours`,
  `PathBuf::add_extension`, `Path::file_prefix`.

### 6. Not stable on 1.100: do not emit these

Each item is absent from RELEASES.md through 1.100 **[I]**.

- Return-type notation.
- `impl Trait` in type aliases and associated types (TAIT/ATPIT).
- `async fn` in `dyn` traits.
- Default field values (`struct S { x: u8 = 1 }`).
- `gen` blocks.
- Deref patterns and `box` patterns. `box` patterns are now a syntax
  error.
- Specialization.
- `try` blocks.
- `OnceLock::get_or_try_init`.
- Non-poisoning `Mutex`.
- `Iterator::array_chunks`, `map_windows` and `try_collect`.
- The next trait solver globally.

**Merged for 1.101 but not released**
**[V, merged PRs with milestone 1.101.0]**:

- `std::sync::SyncView`, formerly `Exclusive` (PR #163366).
- `Result::into_ok` and `into_err`.
- `slice::split_once`.
- `String::into_chars`.
- `CStr::display`.
- `Vec::try_remove`.
- The `#[optimize]` attribute.
- funnel shifts.

`{Rc,Arc}::is_unique` was stabilized and then reverted (PR #166400). An
agent writing for 1.100.0 must not use any of these.

### 7. Clippy and lints that enforce the above

These come from the rust-clippy CHANGELOG; the lints.json page returned
404, so the lint list itself was not read **[V, CHANGELOG]**:

- `non_std_lazy_statics` (pedantic, 1.86).
- `legacy_numeric_constants` (style, 1.79).
- `manual_let_else`.
- `collapsible_if`, which understands let chains since 1.88.
- `unnecessary_map_or`, `manual_is_variant_and`, `manual_div_ceil`,
  `manual_midpoint`, `manual_repeat_n`, `manual_inspect`,
  `manual_ok_err`, `io_other_error`.
- `allow_attributes_without_reason`.
- `incompatible_msrv`. Set `rust-version = "1.100"` so it and resolver 3
  work.

rustc lints worth denying: `unsafe_op_in_unsafe_fn`,
`missing_unsafe_on_extern`, `unsafe_attr_outside_unsafe` and
`rust_2024_compatibility` **[I: lint names from memory]**.

### Key facts

- Rust 1.100.1 was released 2026-11-27 (not 11-25); its only change
  fixes a regression where valid Iterator impls were not inferred,
  caused by the unstable const Iterator work. kyubi's 1.100.0 pin lacks
  this fix. (read-source-or-docs)
  <https://raw.githubusercontent.com/rust-lang/rust/master/RELEASES.md> ;
  <https://blog.rust-lang.org/2026/11/27/Rust-1.100.1/>>
- 1.100.0 (2026-11-12) stabilized the never type in all positions, made
  core::convert::Infallible an alias of !, and changed never-type
  fallback to ! on all editions; the
  dependency_on_unit_never_type_fallback lint was removed
  (read-source-or-docs) (source: RELEASES.md 1.100.0; blog
  2026/11/12/Rust-1.100.0; edition-guide
  rust-2024/never-type-fallback.md)
- 1.100.0 stabilized the core Allocator API (std::alloc::Allocator,
  Global, System; Box::new_in etc., Vec::new_in/with_capacity_in etc.);
  only Vec and Box accept custom allocators so far (read-source-or-docs)
  (source: RELEASES.md 1.100.0; blog 1.100.0)
- 1.100.0 stabilized core::mem::DropGuard (new, dismiss),
  mem::conjure_zst, str/slice/Path trim_prefix/trim_suffix,
  Vec::from_fn, bool::toggle, Box/Rc/Arc::map, Box::take,
  UnsafeCell::replace, Default for Once, extern "custom"
  (read-source-or-docs) (source: RELEASES.md 1.100.0;
  doc.rust-lang.org/1.100.0/std/mem/struct.DropGuard.html)
- 1.100 Cargo: [lints.cargo] table and cargo::unused_dependencies lint;
  min-publish-age dependency cooldowns via [registry]
  global-min-publish-age = "3 days" in .cargo/config.toml (override with
  CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow); cargo install uses
  packaged lockfile by default; new build-dir layout
  (read-source-or-docs) (source: RELEASES.md 1.100.0; blog 1.100.0)
- 1.100 compat: box patterns no longer syntactically allowed; closures
  capture more precisely in if let; next trait solver enabled by default
  in orphan checking (in coherence since 1.84) (read-source-or-docs)
  (source: RELEASES.md 1.100.0, 1.84.0)
- 1.99.0 (2026-10-01): C-variadic function definitions; #[my_macro] mod
  foo;; IntoIterator for Box(source: [T;N]); Vec::from_parts/into_parts;
  Box::from_non_null/into_non_null; String::from_utf8_lossy_owned;
  fs::set_times; LocalKey<Cell<T>>::update; VecDeque::retain_back;
  legacy integer modules (std::i32::MAX) fully deprecated; edition-2024
  members can override inherited default-features; incremental off in CI
  (read-source-or-docs) (source: RELEASES.md 1.99.0)
- 1.98.0 (2026-08-20): str::substr_range, [T]::subslice_range,
  core::fmt::NumBuffer + {integer}::format_into (blog says it can
  replace itoa), strip_circumfix, bool::ok_or/ok_or_else,
  Option/Result::map_or_default, Box::as_ptr, Path::is_empty,
  PathBuf::into_string, String::from_utf16le/be(_lossy), algebraic float
  ops, std::range::legacy; {core,std}::derive accepted (MSRV 1.96)
  (read-source-or-docs) (source: RELEASES.md 1.98.0; blog 1.98.0)
- 1.97.0 (2026-07-09): v0 symbol mangling default; Cargo build.warnings
  / CARGO_BUILD_WARNINGS=deny replaces RUSTFLAGS=-Dwarnings without
  cache invalidation; linker_messages lint shows linker output; integer
  bit_width/highest_one/lowest_one/isolate_*; std::char constants
  deprecated; dead_code_pub_in_binary allow-by-default lint
  (read-source-or-docs) (source: RELEASES.md 1.97.0; blog 1.97.0)
- 1.96.0 (2026-05-28): assert_matches! and debug_assert_matches! (not in
  prelude; `use std::assert_matches;`); core::range::{Range, RangeFrom,
  RangeToInclusive} Copy range types (range syntax still yields legacy
  types); From<T> for LazyLock/LazyCell; NonZero range iteration
  (read-source-or-docs) (source: RELEASES.md 1.96.0; blog 1.96.0;
  doc.rust-lang.org/1.100.0/std/macro.assert_matches.html)
- 1.95.0 (2026-04-16): cfg_select! macro (cfg-if replacement, works in
  item and expression position); if-let guards in match arms incl. &&
  guard chains; core::range module + RangeInclusive;
  core::hint::cold_path; Vec::push_mut/insert_mut and
  VecDeque/LinkedList push_*_mut; Atomic*::update/try_update; bool:
  TryFrom<integer> (read-source-or-docs) (source: RELEASES.md 1.95.0;
  blog 1.95.0; doc.rust-lang.org/1.100.0/std/macro.cfg_select.html;
  reference match-expr.md)
- If-let guards appear not to be edition-gated: the Reference
  match-guard section has no edition admonition while if-expr.md has an
  EDITION-2024 note for let chains (inferred) (source:
  rust-lang/reference src/expressions/match-expr.md and if-expr.md)
- 1.94.0 (2026-03-05): <[T]>::array_windows, element_offset,
  LazyLock/LazyCell::get/get_mut/force_mut, Peekable::next_if_map,
  GOLDEN_RATIO/EULER_GAMMA; Cargo config include and TOML 1.1; std
  macros now imported via prelude (glob-imported same-named macros
  become ambiguous) (read-source-or-docs) (source: RELEASES.md 1.94.0)
- 1.93.0 (2026-01-22): std::fmt::from_fn/FromFn,
  <[T]>::as_array/as_mut_array, VecDeque::pop_front_if/pop_back_if,
  String/Vec::into_raw_parts, Duration::from_nanos_u128,
  char::MAX_LEN_UTF8; deref_nullptr deny-by-default
  (read-source-or-docs) (source: RELEASES.md 1.93.0)
- 1.92.0 (2025-12-11): never-type lints deny-by-default; unused_must_use
  ignores Result(source: (), !); RwLockWriteGuard::downgrade;
  Box/Rc/Arc::new_zeroed; btree_map::Entry::insert_entry
  (read-source-or-docs) (source: RELEASES.md 1.92.0)
- 1.91.0 (2025-10-30): aarch64-pc-windows-msvc Tier 1; strict_* integer
  ops; Path::file_prefix; PathBuf::add_extension;
  Duration::from_mins/from_hours;
  str::floor_char_boundary/ceil_char_boundary;
  BTreeMap/BTreeSet::extract_if; core::iter::chain; core::array::repeat;
  Ipv4Addr/Ipv6Addr::from_octets; Cargo build.build-dir stable
  (read-source-or-docs) (source: RELEASES.md 1.91.0)
- 1.90.0 (2025-09-18): lld default on x86_64-unknown-linux-gnu; cargo
  multi-package publishing; u{n}::checked_sub_signed etc.;
  CStr/CString/Cow<CStr> comparisons (read-source-or-docs) (source:
  RELEASES.md 1.90.0)
- 1.89.0 (2025-08-07): `_` as inferred const generic argument;
  mismatched_lifetime_syntaxes warn-by-default lint (supersedes
  elided_named_lifetimes);
  File::lock/lock_shared/try_lock/try_lock_shared/unlock;
  Result::flatten; NonZero<char>; repr(u128/i128); DerefMut for
  LazyCell/LazyLock; cross-compiled doctests (read-source-or-docs)
  (source: RELEASES.md 1.89.0; blog 1.89.0)
- 1.88.0 (2025-06-26): let chains stabilized in edition 2024 only; naked
  functions; cfg(true)/cfg(false); Cell::update;
  HashMap/HashSet::extract_if; <[T]>::as_chunks/as_rchunks;
  hint::select_unpredictable; Cargo automatic cache GC
  (read-source-or-docs) (source: RELEASES.md 1.88.0; edition-guide
  let-chains.md)
- 1.87.0 (2025-05-15): use(source: ..) precise capturing in trait
  RPITIT; std::io::pipe; Vec/LinkedList::extract_if; slice split_off*;
  cast_signed/cast_unsigned; is_multiple_of; unbounded_shl/shr; inherent
  str::from_utf8; env::home_dir undeprecated; ControlFlow #[must_use]
  (read-source-or-docs) (source: RELEASES.md 1.87.0)
- 1.86.0 (2025-04-03): trait object upcasting; safe #[target_feature]
  fns; get_disjoint_mut on slices and HashMap; Vec::pop_if;
  OnceLock::wait; Once::wait; next_up/next_down; double_negations lint;
  -O means opt-level=3 (read-source-or-docs) (source: RELEASES.md
  1.86.0)
- 1.85.0 (2025-02-20): edition 2024 stable; async closures (AsyncFn* in
  prelude of all editions); #[diagnostic::do_not_recommend];
  ptr::fn_addr_eq; Waker::noop; tuple FromIterator/Extend up to arity
  12; env::home_dir Windows fix (read-source-or-docs) (source:
  RELEASES.md 1.85.0)
- 1.84.0: Cargo MSRV-aware resolver and resolver v3 stabilized; strict
  provenance APIs; isqrt; next-gen trait solver in coherence
  (read-source-or-docs) (source: RELEASES.md 1.84.0)
- 1.82.0: use<'lt> precise capturing; &raw const/&raw mut; unsafe extern
  blocks; unsafe attributes opt-in; Option::is_none_or; is_sorted;
  iter::repeat_n; Box/Rc/Arc::new_uninit; omit patterns for empty types;
  float arithmetic in const fn (read-source-or-docs) (source:
  RELEASES.md 1.82.0)
- 1.81.0: #[expect] lint attribute (RFC 2383); core::error; fs::exists;
  hint::assert_unchecked; abort on uncaught panic in extern "C"
  (read-source-or-docs) (source: RELEASES.md 1.81.0)
- 1.80.0: LazyCell and LazyLock; exclusive range patterns;
  size_of/align_of in prelude; Option::take_if; split_at_checked;
  trim_ascii; IntoIterator for Box<[T]>; check-cfg always enabled
  (read-source-or-docs) (source: RELEASES.md 1.80.0)
- 1.79.0: inline const blocks; associated type bounds; NonZero<T>;
  path::absolute; io::Error::downcast; temporary lifetime extension
  through if/match (read-source-or-docs) (source: RELEASES.md 1.79.0)
- 1.77.0: C-string literals; mem::offset_of!; async recursion with
  indirection; chunk_by; first_chunk; File::create_new; static_mut_refs
  lint (read-source-or-docs) (source: RELEASES.md 1.77.0)
- 1.75.0: async fn and return-position impl Trait in traits stabilized
  (read-source-or-docs) (source: RELEASES.md 1.75.0)
- Older baseline: matches! 1.42, available_parallelism 1.59,
  thread::scope and array::from_fn 1.63, let-else and GATs 1.65,
  OnceLock/OnceCell/IsTerminal/is_some_and 1.70, io::Error::other 1.74
  (read-source-or-docs) (source: RELEASES.md)
- Edition 2024 changes: RPIT captures all in-scope params; if-let
  temporary scope; let chains; tail-expr temporary scope; match
  ergonomics reservations; unsafe extern; unsafe attributes
  (export_name, link_section, no_mangle); unsafe_op_in_unsafe_fn warn;
  static_mut_refs deny; macro expr fragment matches const/_ (expr_2021
  for old); gen reserved; #".."# and ## reserved; prelude adds Future
  and IntoFuture; Box<[T]> into_iter by value;
  set_var/remove_var/before_exec unsafe; resolver 3; Cargo key-name
  cleanups; combined doctests; rustfmt style edition
  (read-source-or-docs) (source: edition-guide src/SUMMARY.md and
  rust-2024/*.md)
- No edition newer than 2024 exists in the edition guide as of
  2026-11-28 (read-source-or-docs)
  <https://raw.githubusercontent.com/rust-lang/edition-guide/master/src/SUMMARY.md>
- std::sync::Exclusive was renamed SyncView and stabilized in PR #163366
  with milestone 1.101.0, so it is not available on 1.100
  (read-source-or-docs) (source: rust-lang/rust issue #98407 and
  PR #163366 via GitHub API)
- Merged for 1.101.0 (unreleased): SyncView, Result::into_ok/into_err,
  slice_split_once, String::into_chars, CStr::display,
  Vec::try_remove, #[optimize], funnel shifts, ptr_cast_slice;
  {Rc,Arc}::is_unique was reverted (read-source-or-docs) (source: GitHub
  search: merged PRs milestone:1.101.0 'stabilize')
- Return type notation (#109417), TAIT (#63063), default field values
  (#132162), specialization (#31844), deref patterns (#87121) remain
  unstable; none appears in RELEASES.md through 1.100 (inferred)
  (source: GitHub tracking issues; RELEASES.md)
- atty has RUSTSEC-2021-0145 and RUSTSEC-2024-0375 (unmaintained;
  replacement std::io::IsTerminal since 1.70) (read-source-or-docs)
  (source: rustsec/advisory-db crates/atty)
- once_cell (1.21.4) and lazy_static (1.5.1) have no unmaintained
  advisories; they are superseded by std, not unmaintained
  (read-source-or-docs) (source: crates.io API; rustsec/advisory-db)
- paste unmaintained (RUSTSEC-2024-0436, alternative pastey);
  proc-macro-error unmaintained (RUSTSEC-2024-0370, alternatives
  manyhow, proc-macro2-diagnostics); instant unmaintained
  (RUSTSEC-2024-0384, use web-time) (read-source-or-docs) (source:
  rustsec/advisory-db)
- The home crate README says it is maintained by the Cargo team for
  Cargo/rustup and not intended for external use; it now forwards to
  std::env::home_dir (read-source-or-docs)
  <https://raw.githubusercontent.com/rust-lang/cargo/master/crates/home/README.md>
- Current crate versions: async-trait 0.1.92, dynosaur 0.3.1,
  trait-variant 0.1.3, cfg-if 1.0.5, static_assertions 1.1.0 (2019),
  num_cpus 1.17.0, is-terminal 0.4.17, itoa 1.0.19, assert_matches 1.5.0
  (2021), scopeguard 1.2.0, memoffset 0.9.1, allocator-api2 0.4.0
  (read-source-or-docs) <crates.io API /api/v1/crates/<name>>
- clippy non_std_lazy_statics added to pedantic in the 1.86 cycle;
  legacy_numeric_constants added to style in 1.79; collapsible_if
  recognizes let_chains since 1.88 (read-source-or-docs) (source:
  rust-clippy CHANGELOG.md (lints.json URL returned 404))
- Async fn in traits is still not dyn-compatible on 1.100;
  async-trait/dynosaur remain needed for dyn use (inferred) (source:
  absence from RELEASES.md 1.75-1.100)
- Whether the pinned Verus release accepts let chains, if-let guards, !
  types or use(source: ..) inside verus! blocks was not checked
  (inferred) (source: not researched)

### Stale beliefs

- **Belief:** Use lazy_static! or once_cell::sync::Lazy for global
  statics **Correction:** Use std::sync::LazyLock (1.80) or OnceLock
  (1.70). Keep once_cell only for fallible get_or_try_init, which is
  still unstable in std. Clippy's pedantic non_std_lazy_statics lint
  flags the old crates. (source: RELEASES.md 1.70/1.80; clippy
  CHANGELOG)
- **Belief:** Async fn in traits needs #[async_trait] **Correction:**
  Native async fn in traits has been stable since 1.75. Use async-trait,
  dynosaur or trait-variant only for dyn dispatch or Send-bound needs;
  return type notation is still unstable. (source: RELEASES.md 1.75; RTN
  issue #109417 open)
- **Belief:** Let chains are unstable, or work in every edition
  **Correction:** Stable since 1.88, but only in edition 2024. If-let
  guards in match arms are stable since 1.95. (source: RELEASES.md
  1.88/1.95; edition-guide let-chains.md)
- **Belief:** The never type ! cannot be named outside fn return types;
  use Infallible **Correction:** Since 1.100, ! is stable everywhere,
  Infallible is an alias of !, and never-type fallback is ! on all
  editions. (source: RELEASES.md 1.100; blog 1.100)
- **Belief:** Custom allocators need nightly or allocator-api2
  **Correction:** The Allocator trait, Global and System are stable
  since 1.100, with Box::new_in, Vec::new_in and related constructors.
  Other collections still lack allocator parameters. (source:
  RELEASES.md 1.100; blog 1.100)
- **Belief:** Use the cfg-if crate for platform-specific code
  **Correction:** Use std's cfg_select! (1.95). (source: RELEASES.md
  1.95; std docs)
- **Belief:** Use the scopeguard crate or a hand-written Drop guard
  **Correction:** core::mem::DropGuard::new(value, closure) with
  DropGuard::dismiss (1.100). (source: RELEASES.md 1.100; blog 1.100)
- **Belief:** Write assert!(matches!(..)) or depend on the
  assert_matches crate **Correction:** Use std::assert_matches! (1.96).
  It is not in the prelude and needs `use std::assert_matches;`.
  (source: RELEASES.md 1.96; std docs)
- **Belief:** Use itoa for fast integer formatting **Correction:**
  {integer}::format_into with core::fmt::NumBuffer (1.98) performs
  comparably, per the 1.98 blog post. (source: blog 1.98)
- **Belief:** std::env::home_dir is deprecated and wrong; use the home
  or dirs crate **Correction:** Fixed on Windows in 1.85 and
  un-deprecated in 1.87. The home crate says it is not for external use.
  (source: RELEASES.md 1.85/1.87; home README)
- **Belief:** Use atty or is-terminal to detect a TTY **Correction:**
  Use std::io::IsTerminal (1.70). atty is unsound and unmaintained
  (RUSTSEC-2021-0145, RUSTSEC-2024-0375). (source: rustsec advisory-db)
- **Belief:** Use num_cpus for the CPU count **Correction:**
  std::thread::available_parallelism() (1.59; cgroup-aware). (source:
  RELEASES.md 1.59/1.61/1.64)
- **Belief:** Use static_assertions or memoffset **Correction:** const {
  assert!(..) } blocks (1.79) and core::mem::offset_of! (1.77; nested
  fields 1.82). (source: RELEASES.md 1.77/1.79/1.82)
- **Belief:** Return-position impl Trait needs + '_ or a Captures trick
  to capture lifetimes **Correction:** In edition 2024, RPIT captures
  all in-scope generics and lifetimes. Use + use(source: ..) to narrow
  captures (1.82; in traits 1.87). (source: edition-guide
  rpit-lifetime-capture.md; RELEASES.md 1.82/1.87)
- **Belief:** #[no_mangle] and extern "C" {} are written plainly
  **Correction:** Edition 2024
  requires #[unsafe(no_mangle)], #[unsafe(export_name)], #[unsafe(link_section)]
  and unsafe extern "C" { ... } blocks, whose items may be marked safe
  fn. (source: edition-guide unsafe-attributes.md, unsafe-extern.md)
- **Belief:** std::env::set_var is a safe function **Correction:** It is
  unsafe in edition 2024, as are remove_var and before_exec. Call them
  only before other threads start. (source: edition-guide
  newly-unsafe-functions.md)
- **Belief:** #[allow(lint)] is the way to silence a lint
  **Correction:** Prefer #[expect(lint, reason = "...")] (1.81). It
  warns when the lint no longer fires. (source: RELEASES.md 1.81)
- **Belief:** Async callbacks take F: Fn() -> Fut, Fut: Future
  **Correction:** Async closures and the AsyncFn/AsyncFnMut/AsyncFnOnce
  bounds are stable since 1.85 and in the prelude. (source: RELEASES.md
  1.85)
- **Belief:** std::sync::Exclusive or SyncView, Result::into_ok and
  slice::split_once are usable **Correction:** Merged for 1.101.0 and
  not released; they cannot be used on the pinned 1.100.0. (source:
  GitHub merged PRs milestone 1.101.0)
- **Belief:** Deny warnings in CI with RUSTFLAGS=-Dwarnings
  **Correction:** Use Cargo build.warnings / CARGO_BUILD_WARNINGS=deny
  (1.97). It does not invalidate the build cache. (source: RELEASES.md
  1.97; blog 1.97)
- **Belief:** Use std::i32::MAX and the other module constants
  **Correction:** Legacy integer modules are fully deprecated since
  1.99; write i32::MAX. The std::char module constants are deprecated
  since 1.97. (source: RELEASES.md 1.97/1.99)
- **Belief:** Range types like a..b should be replaced with new
  core::range types **Correction:** Range syntax still produces the
  legacy core::ops types. Use core::range::Range (1.96) only where a
  stored Copy range is needed, and take impl RangeBounds in APIs.
  (source: blog 1.96)
- **Belief:** Workspace-inherited dependencies cannot turn off
  default-features **Correction:** Since 1.99, edition-2024 members can
  set default-features = false on a workspace = true dependency.
  (source: RELEASES.md 1.99; edition-guide
  cargo-inherited-default-features.md)
- **Belief:** Rust 2024 is the newest edition with a 2027 edition
  available **Correction:** Edition 2024 is the latest; no later edition
  is in the edition guide as of 2026-11-28. (source: edition-guide
  SUMMARY.md)
- **Belief:** The never-type fallback change is edition-2024-specific
  **Correction:** Since 1.100, the fallback is ! on all editions and the
  migration lint was removed. (source: edition-guide
  never-type-fallback.md)
