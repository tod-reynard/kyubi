# Finding things in vstd

Where `vstd` keeps its specs, lemmas and broadcast groups at the pinned
release, and how to search it instead of guessing names. Paths are
relative to `source/vstd/` in the Verus repository at release
`release/0.2026.11.22.1ce6a59`, commit
`1ce6a59bd72713cf486a7660097fe5ac57519617`, which is the source of
crates.io `vstd 0.0.0-2026-11-22-0344` (its `Cargo.toml` at that commit
carries that version).

## Contents

- [Getting the source to search](#getting-the-source-to-search)
- [Search recipes](#search-recipes)
- [Ambient by default](#ambient-by-default)
- [Module map](#module-map)
- [Specifications of std](#specifications-of-std)
- [When vstd has no spec for what you need](#when-vstd-has-no-spec-for-what-you-need)
- [Tests as a syntax source](#tests-as-a-syntax-source)

## Getting the source to search

Search the `vstd` that the repository actually pins, not the latest one.

1. **The crate Cargo already fetched.** After any build or
   `cargo fetch`, the pinned `vstd` source is in Cargo's registry cache.
   Its location:

   ```text
   cargo metadata --format-version 1 | jq -r '.packages[] | select(.name == "vstd") | .manifest_path'
   ```

   The directory holding that `Cargo.toml` is the `vstd` source root.
   This is standard `cargo metadata` output.

2. **The pinned tree on GitHub:**
   `https://github.com/verus-lang/verus/tree/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vstd`.
   Use the release's commit, not `main`, whose docs and specs can run
   ahead of the release.

3. **The rendered docs** at
   `https://verus-lang.github.io/verus/verusdoc/vstd/` are built from
   `main`, not from the release, and show broadcast groups as plain
   functions ([broadcast_proof.md][broadcast-guide]). Use them for
   browsing; confirm names in the pinned source.

The release zip ships `libvstd.rlib` and `vstd.vir`, not the `.rs`
sources ([releases][releases]).

## Search recipes

Run these with `rg` from the `vstd` source root.

| To find | Search |
|---|---|
| A lemma about a concept | `rg -n "pub (broadcast )?proof fn lemma_\w*len" seq_lib.rs set_lib.rs` (swap `len` for `contains`, `subrange`, `insert`, `union`, ...) |
| Every broadcast group | `rg -n "pub broadcast group" .` |
| What a group contains | `rg -n -A25 "pub broadcast group group_seq_properties" seq_lib.rs` |
| A method's spec on `Seq`, `Set` or `Map` | `rg -n "pub (open\|closed\|uninterp) spec fn (push\|subrange\|filter)" seq.rs seq_lib.rs` |
| The spec of a std function | `rg -n "assume_specification.*Vec::<T, A>::push" std_specs` (see [below](#specifications-of-std)) |
| The `View` of a type | `rg -n "impl.*View for String" -A4 .` |
| An arithmetic fact | `rg -n "pub (broadcast )?proof fn lemma_" arithmetic/mul.rs arithmetic/div_mod.rs` |
| Usage examples of a lemma | the same name in `../rust_verify_test/tests/` and `../../examples/` |

A name you cannot find does not exist. The guide's LLM chapter shows a
model trying `len_mono`, `subset_len` and `len_le_of_subset` in turn
([llmforverusproof.md][llm]). None of the three is defined in `vstd` at
the pinned commit; the lemma for "a subset is no larger" is
`lemma_len_subset` in `set_lib.rs` (L1047), found with
`rg -n "fn lemma_len_\w*" set_lib.rs`.

## Ambient by default

`group_vstd_default` carries
`#[verifier::broadcast_use_by_default_when_this_crate_is_imported]`, so
every crate that imports `vstd` has these facts without a
`broadcast use`. Quoted from
[vstd.rs L113-165][vstd-default]:

```rust
#[cfg_attr(verus_keep_ghost, verifier::broadcast_use_by_default_when_this_crate_is_imported)]
pub broadcast group group_vstd_default {
    //
    // basic Verus math, types, and features
    //
    seq::group_seq_lemmas,
    seq_lib::group_seq_lib_default,
    map::group_map_lemmas,
    set::group_set_lemmas,
    imap::group_imap_lemmas,
    iset::group_iset_lemmas,
    set_lib::group_set_lib_default,
    multiset::group_multiset_axioms,
    compute::all_spec_ensures,
    function::group_function_axioms,
    laws_eq::group_laws_eq,
    laws_cmp::group_laws_cmp,
    //
    // Rust types
    //
    slice::group_slice_axioms,
    array::group_array_axioms,
    #[cfg(not(verus_verify_core))]
    string::group_string_axioms,
    raw_ptr::group_raw_ptr_axioms,
    layout::group_layout_axioms,
    mut_ref::group_mut_ref_axioms,
    //
    // core std_specs
    //
    std_specs::range::group_range_axioms,
    std_specs::bits::group_bits_axioms,
    std_specs::control_flow::group_control_flow_axioms,
    std_specs::manually_drop::group_manually_drop_axioms,
    std_specs::iter::group_iter_axioms,
    std_specs::nonzero::group_nonzero_axioms,
    //
    // std_specs for alloc (with or without std)
    //
    #[cfg(feature = "alloc")]
    std_specs::borrow::group_borrow_axioms,
    #[cfg(feature = "alloc")]
    std_specs::vec::group_vec_axioms,
    #[cfg(feature = "alloc")]
    std_specs::vecdeque::group_vec_dequeue_axioms,
    //
    // std_specs for alloc + std
    //
    #[cfg(all(feature = "alloc", feature = "std"))]
    std_specs::hash::group_hash_axioms,
    #[cfg(feature = "alloc")]
    std_specs::btree::group_btree_axioms,
}
```

**Not ambient**, and brought in with `broadcast use` where needed:

| Group | File | Holds |
|---|---|---|
| `group_seq_properties` | `seq_lib.rs` | The Dafny-prelude `Seq` lemmas: `contains`, `take`, `skip`, push, concat, update commutation, and `group_to_multiset_ensures` |
| `group_seq_lemmas_expensive` | `seq.rs` | `Seq` lemmas left out of the default for performance |
| `group_seq_extra`, `group_seq_flatten`, `group_filter_ensures` | `seq_lib.rs` | Further `Seq` facts (`group_filter_ensures` is inside `group_seq_lib_default`) |
| `group_set_properties` | `set_lib.rs` | Union, intersection and difference identities and their cardinalities, disjointness |
| `group_map_properties`, `group_map_extra`, `group_map_union` | `map_lib.rs` | `Map::new` domain and values; insert, remove and prefix facts; union facts |
| `group_multiset_properties` | `multiset.rs` | `Multiset` facts beyond the axioms |
| `group_mul_basics`, `group_mul_properties`, `group_mul_is_distributive`, `group_mul_is_commutative_and_distributive` | `arithmetic/mul.rs` | Multiplication |
| `group_div_basics`, `group_mod_basics`, `group_mod_properties`, `group_fundamental_div_mod_converse` | `arithmetic/div_mod.rs` | Division and remainder |
| `group_pow_properties` | `arithmetic/power.rs` | Exponentiation |
| `group_utf8_lib` | `utf8.rs` | UTF-8 encoding facts |

Every ambient fact is a quantifier the solver may instantiate in every
query in its scope. Use a group in the smallest scope that needs it:
inside an `assert ... by`, a proof block, or one lemma, rather than at
module level. `-V axiom-usage-info` lists the broadcast facts a
function's proof may have used ([broadcast_proof.md][broadcast-guide]).

## Module map

Lemma counts are the number of `proof fn lemma_` and `proof fn axiom_`
lines in each file at the pinned commit.

| File | Holds | Lemmas |
|---|---|---|
| `seq.rs` | `Seq<A>`: `len`, `index`, `push`, `update`, `subrange`, `add`, `new`, `take`, `skip`; its axioms; `seq!` | 65 |
| `seq_lib.rs` | `Seq` methods (`filter`, `map`, `fold_left`, `fold_right`, `to_set`, `to_multiset`, `contains`, `no_duplicates`, `sort_by`) and their lemmas; `assert_seqs_equal!` | 120 |
| `set.rs`, `set_lib.rs` | `Set<A>`: `contains`, `insert`, `remove`, `union`, `intersect`, `difference`, `len`, `finite`, `map`, `filter`; `set!`; `assert_sets_equal!` | 23, 54 |
| `map.rs`, `map_lib.rs` | `Map<K, V>`: `dom`, `index`, `insert`, `remove`, `union_prefer_right`, `restrict`, `contains_key`; `map!`; `assert_maps_equal!` | 7, 26 |
| `multiset.rs`, `multiset_lib.rs` | `Multiset<V>` | 14, 3 |
| `imap.rs`, `iset.rs` (+ `_lib`) | Possibly infinite maps and sets (`IMap`, `ISet`) | |
| `view.rs` | The `View` and `DeepView` traits; impls for references, `Box`, `Rc`, `Arc`, `Vec`, `HashMap`, `HashSet`, `Option`, `Result`, and identity views for `()`, `bool` and the integer types | 0 |
| `string.rs` | `String` and `str` specs; both view as `Seq<char>`; `is_ascii` | 0 |
| `bytes.rs` | `spec_u16/u32/u64/u128_to_le_bytes` and `_from_le_bytes`, with round-trip lemmas | 4 |
| `utf8.rs` | UTF-8 encoding and decoding specs | |
| `bits.rs` | Shifts as multiplication and division, low-bit masks | 5 |
| `math.rs` | `min`, `max`, `max3`, `clip`, `abs` spec functions | 0 |
| `relations.rs` | `injective`, `transitive`, `total_ordering`, `sorted_by`, ... over spec closures | 1 |
| `arithmetic/mul.rs`, `div_mod.rs`, `power.rs`, `power2.rs`, `logarithm.rs` | Nonlinear facts as lemmas, ported from Dafny's arithmetic library; use these instead of the nonlinear solver ([arithmetic/README.md][arith-readme]) | 33, 76, ..., 6, ... |
| `arithmetic/overflow.rs` | `CheckedU8` ... `CheckedU64`: values that keep their true value in ghost state after overflow | 0 |
| `hash_map.rs`, `hash_set.rs` | `HashMapWithView`, `HashSetWithView` wrappers | |
| `pervasive.rs` | `arbitrary`, `affirm`, `unreached`, `runtime_assert`, `assert_by_contradiction!` | |
| `prelude.rs` | What `use vstd::prelude::*` brings in: `Seq`, `Set`, `Map`, `IMap`, `ISet`, their macros, `View`, the `verus!` macro and builtins | |
| `std_specs/` | Specifications of `core`, `alloc` and `std` ([below](#specifications-of-std)) | |
| `contrib/exec_spec/` | `exec_spec_verified!` and `exec_spec_unverified!` ([crate-design.md](crate-design.md#module-shape-spec-next-to-exec)) | |
| `tokens.rs`, `invariant.rs`, `atomic*.rs`, `cell/`, `rwlock.rs`, `resource/`, `simple_pptr.rs`, `raw_ptr.rs`, `proph.rs`, `logatom.rs` | Concurrency, ghost resources, pointers, prophecy | not needed by pure sequential components |

Blank lemma counts were not tallied.

## Specifications of std

`vstd/std_specs/` attaches specs to standard-library items with
`assume_specification` and `external_type_specification`. Files at the
pinned commit: `alloc.rs`, `array.rs`, `atomic.rs`, `bits.rs`,
`borrow.rs`, `btree.rs`, `char.rs`, `clone.rs`, `cmp.rs`,
`control_flow.rs`, `convert.rs`, `core.rs`, `default.rs`, `fmt.rs`,
`hash.rs`, `iter.rs`, `manually_drop.rs`, `maybe_uninit.rs`,
`nonzero.rs`, `num.rs`, `ops.rs`, `option.rs`, `pin.rs`, `process.rs`,
`ptr.rs`, `range.rs`, `result.rs`, `slice.rs`, `smart_ptrs.rs`,
`task.rs`, `vec.rs`, `vecdeque.rs`.

- To learn what Verus knows about a std call, grep for its path in
  `std_specs/`. The `ensures` there is everything your proof can use
  about the call.
- Postconditions on `&mut` arguments use `final(...)`, for example
  `final(vec).view() == Seq::<T>::empty()` for `Vec::clear`
  (`std_specs/vec.rs` L241-244). Copy these forms, not the guide's older
  examples.
- `HashMap` and `HashSet` specs hold only under `obeys_key_model::<K>()`
  and `builds_valid_hashers::<S>()`. `std_specs/hash.rs` gives the first
  for `String`, `str`, `bool`, every integer type and some `Box`es, and
  the second for `RandomState`
  (`axiom_random_state_builds_valid_hashers`). Any other key type or
  hasher needs an `assume`.

## When vstd has no spec for what you need

1. Look for another std call that `vstd` does specify, or write the
   operation in verified code over `Vec`, `Seq` or integers.
2. If neither works, the missing spec is an assumption. It goes in the
   crate's `#[verus::trusted]` module as an `assume_specification`, with
   a comment naming the std API, why it is needed and the test that
   exercises it, and it needs a human review, recorded in the commit
   ([crate-design.md](crate-design.md#the-trusted-module)). Stop and
   raise it rather than adding it on your own.
3. A duplicate of a spec `vstd` already has is rejected by Verus.

## Tests as a syntax source

`source/rust_verify_test/tests/` exercises the newest features first,
and the guide's LLM chapter recommends it for that reason
([llmforverusproof.md][llm]). Useful files at the pinned commit:

| File | Shows |
|---|---|
| `mut_refs.rs`, `mut_refs_loops.rs`, `mut_refs_patterns.rs`, `mut_refs_slices_arrays.rs` | The current `&mut` semantics and `final` |
| `iterators.rs`, `loops.rs`, `exec_termination.rs` | `for` loops, iterator specs, `decreases` rules |
| `user_defined_type_invariants.rs` | `#[verifier::type_invariant]` and `use_type_invariant` |
| `safe_api.rs` | What `-V check-api-safety` accepts and rejects |
| `no_cheating.rs`, `no_cheating_assumptions.rs` | What `--no-cheating` rejects |
| `ext_equal.rs`, `triggers.rs`, `broadcast_forall.rs`, `overflow.rs`, `recommends.rs` | Equality, triggers, broadcast, arithmetic, recommends |
| `hash.rs`, `strings.rs`, `vec.rs`, `seqs.rs`, `maps.rs`, `sets.rs` | Collection and string specs in use |

Each test wraps its Verus code in `verus_code! { ... }` inside a
`test_verify_one_file!` macro; the code inside the braces is ordinary
Verus source. Lines marked `// FAILS` are expected to fail.

[broadcast-guide]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/broadcast_proof.md
[llm]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/llmforverusproof.md
[vstd-default]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vstd/vstd.rs#L113-L165
[arith-readme]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vstd/arithmetic/README.md
[releases]: https://github.com/verus-lang/verus/releases
