# Verus syntax cheat sheet

Every block below is quoted from upstream Verus at release
`release/0.2026.11.22.1ce6a59`, commit
`1ce6a59bd72713cf486a7660097fe5ac57519617`, unless its label says
otherwise. Labels use three words:

- **Quoted**: copied verbatim from the linked lines of a file that
  upstream compiles and tests (`examples/`, `vstd/`,
  `rust_verify_test/tests/`).
- **Quoted, guide prose**: copied from a code block written inline in a
  guide page. Upstream does not compile these, and two of them were
  found stale; each is used only where no compiled source exists.
- **Adapted**: quoted with the stated change.

All Verus code sits inside `verus! { ... }` with `use vstd::prelude::*;`
at the top of the file ([cargo_verus.md][cargo-guide]). Code outside the
macro is plain Rust and is external to Verus.

## Contents

- [Function modes](#function-modes)
- [Spec function visibility and bodies](#spec-function-visibility-and-bodies)
- [Contracts](#contracts)
- [Mutable references in contracts](#mutable-references-in-contracts)
- [Recursion and decreases](#recursion-and-decreases)
- [Loops](#loops)
- [View and the @ operator](#view-and-the--operator)
- [Ghost and tracked state](#ghost-and-tracked-state)
- [Quantifiers and triggers](#quantifiers-and-triggers)
- [Spec operators](#spec-operators)
- [assert, assert by, and prover modes](#assert-assert-by-and-prover-modes)
- [opaque, reveal, fuel](#opaque-reveal-fuel)
- [broadcast lemmas and groups](#broadcast-lemmas-and-groups)
- [Extensional equality](#extensional-equality)
- [Overflow-free exec arithmetic](#overflow-free-exec-arithmetic)
- [Type invariants](#type-invariants)
- [Trusted code: external_body, assume_specification, external_type_specification](#trusted-code)
- [Attributes worth knowing](#attributes-worth-knowing)

## Function modes

`exec` (the default) is compiled; `proof` is a lemma and is erased;
`spec` is a pure mathematical function and is erased. Exec code calls
proof and spec code only inside `proof { ... }` blocks. Quoted from
[syntax.rs L17-66][syn-modes]:

```rust
/// functions may be declared exec (default), proof, or spec, which contain
/// exec code, proof code, and spec code, respectively.
///   - exec code: compiled, may have requires/ensures
///   - proof code: erased before compilation, may have requires/ensures
///   - spec code: erased before compilation, no requires/ensures, but may have recommends
/// exec and proof functions may name their return values inside parentheses, before the return type
fn my_exec_fun(x: u32, y: u32) -> (sum: u32)
    requires
        x < 100,
        y < 100,
    ensures
        sum < 200,
{
    x + y
}

proof fn my_proof_fun(x: int, y: int) -> (sum: int)
    requires
        x < 100,
        y < 100,
    ensures
        sum < 200,
{
    x + y
}

spec fn my_spec_fun(x: int, y: int) -> int
    recommends
        x < 100,
        y < 100,
{
    x + y
}

/// exec code cannot directly call proof functions or spec functions.
/// However, exec code can contain proof blocks (proof { ... }),
/// which contain proof code.
/// This proof code can call proof functions and spec functions.
fn test_my_funs(x: u32, y: u32)
    requires
        x < 100,
        y < 100,
{
    // my_proof_fun(x, y); // not allowed in exec code
    // let u = my_spec_fun(x, y); // not allowed exec code
    proof {
        let u = my_spec_fun(x as int, y as int);  // allowed in proof code
        my_proof_fun(u / 2, y as int);  // allowed in proof code
    }
}
```

Calling a proof function from exec code outside a `proof` block fails
with ``cannot call function `NAME` with mode proof``, where `NAME` is
the function's path
([modes.rs L2065][modes-err]).

## Spec function visibility and bodies

A `pub` spec function must say whether its body is visible outside the
module (`open`) or not (`closed`). Quoted from
[syntax.rs L68-73][syn-open]:

```rust
/// spec functions with pub or pub(...) must specify whether the body of the function
/// should also be made publicly visible (open function) or not visible (closed function).
pub open spec fn my_pub_spec_fun1(x: int, y: int) -> int {
    // function and body visible to all
    x / 2 + y / 2
}
```

Quoted from [syntax.rs L87-90][syn-closed]:

```rust
pub closed spec fn my_pub_spec_fun4(x: int, y: int) -> int {
    // function visible to all, body visible to module
    x / 2 + y / 2
}
```

A spec function with no body is uninterpreted. Quoted from
[syntax.rs L549][syn-uninterp]:

```rust
uninterp spec fn my_uninterpreted_fun1(i: int, j: int) -> int;
```

## Contracts

`requires` and `ensures` take comma-separated boolean spec expressions;
name the return value in the signature to mention it. Spec functions
take `recommends`, not `requires`. A `returns` clause states the exact
return value. Quoted from
[bst_map_type_invariant.rs L288-300][bst-get]:

```rust
// ANCHOR: get
impl<V> TreeMap<V> {
// ANCHOR: get_signature
    pub fn get(&self, key: u64) -> Option<&V>
        returns
            (if self@.dom().contains(key) { Some(&self@[key]) } else { None }),
// ANCHOR_END: get_signature
    {
        proof { use_type_invariant(&*self); }
        Node::<V>::get_from_optional(&self.root, key)
    }
}
// ANCHOR_END: get
```

## Mutable references in contracts

In a postcondition, `*final(x)` is the value at return and `*old(x)` the
value at entry. In `requires`, `*x` is the entry value. A bare `*x` in
`ensures` is rejected ("to dereference a mutable reference parameter in
a postcondition, disambiguate by wrapping it in either `old` or
`final`", [rust_to_vir_expr.rs L5148][mutref-err]). Quoted, guide prose,
from
[migration-mut-ref.md L80-85][mutref-mig]:

```rust
fn test(a: &mut u8)
    requires *a < 255,
    ensures *final(a) == *old(a) + 1
{
    *a = *a + 1;
}
```

On `&mut self` methods, `old(self)` and `final(self)` are used without
`*`. Quoted from [bst_map_type_invariant.rs L146-158][bst-insert]:

```rust
    pub fn insert(&mut self, key: u64, value: V)
        ensures
            final(self)@ == old(self)@.insert(key, value),
// ANCHOR_END: insert_signature
    {
        proof { use_type_invariant(&*self); }
        let mut root = None;
        std::mem::swap(&mut root, &mut self.root);
        Node::<V>::insert_into_optional(&mut root, key, value);
        self.root = root;
    }
```

The current `swap` specification, quoted from
[vstd/std_specs/core.rs L177-183][core-swap]. The guide pages
`reference-assume-specification.md` and
`calling-unverified-from-verified.md` show an outdated `*a == *old(b)`
version of this; do not copy those.

```rust
pub assume_specification<T>[ core::mem::swap::<T> ](a: &mut T, b: &mut T)
    ensures
        *final(a) == *old(b),
        *final(b) == *old(a),
    opens_invariants none
    no_unwind
;
```

## Recursion and decreases

Recursive spec, proof and exec functions need `decreases`. Several
expressions are ordered lexicographically. Quoted from
[syntax.rs L97-122][syn-rec]:

```rust
/// Recursive functions must have decreases clauses so that Verus can verify that the functions
/// terminate.
fn test_rec(x: u64, y: u64)
    requires
        0 < x < 100,
        y < 100 - x,
    decreases x,
{
    if x > 1 {
        test_rec(x - 1, y + 1);
    }
}

/// Multiple decreases clauses are ordered lexicographically, so that later clauses may
/// increase when earlier clauses decrease.
spec fn test_rec2(x: int, y: int) -> int
    decreases x, y,
{
    if y > 0 {
        1 + test_rec2(x, y - 1)
    } else if x > 0 {
        2 + test_rec2(x - 1, 100)
    } else {
        3
    }
}
```

The missing-clause errors are "recursive function must have a
`decreases` clause" and "loop must have a `decreases` clause".

## Loops

**`while` with `invariant` and `decreases`.** The loop body sees only
what the invariant states, so the function's precondition
`triangle(n as nat) <= u32::MAX` is repeated. Quoted from
[recursion.rs L217-241][rec-loop]:

```rust
// ANCHOR: loop
fn loop_triangle(n: u32) -> (sum: u32)
    requires
        triangle(n as nat) <= u32::MAX,
    ensures
        sum == triangle(n as nat),
{
    let mut sum: u32 = 0;
    let mut idx: u32 = 0;
    while idx < n
        invariant
            idx <= n,
            sum == triangle(idx as nat),
            triangle(n as nat) <= u32::MAX,
        decreases n - idx,
    {
        idx = idx + 1;
        assert(sum + idx <= u32::MAX) by {
            triangle_is_monotonic(idx as nat, n as nat);
        }
        sum = sum + idx;
    }
    sum
}
// ANCHOR_END: loop
```

**Loops with `break`.** `invariant_except_break` holds at the top of
each iteration but not at a `break`; the loop's `ensures` holds after it
exits. Quoted from
[recursion.rs L271-296][rec-break]:

```rust
fn loop_triangle_break(n: u32) -> (sum: u32)
    ensures
        sum == triangle(n as nat) || (sum == 0xffff_ffff && triangle(n as nat) > u32::MAX),
{
    let mut sum: u32 = 0;
    let mut idx: u32 = 0;
    while idx < n
        invariant_except_break
            idx <= n,
            sum == triangle(idx as nat),
        ensures
            sum == triangle(n as nat) || (sum == 0xffff_ffff && triangle(n as nat) > u32::MAX),
        decreases n - idx,
    {
        idx = idx + 1;
        if sum as u64 + idx as u64 > u32::MAX as u64 {
            proof {
                triangle_is_monotonic(idx as nat, n as nat);
            }
            sum = 0xffff_ffff;
            break;
        }
        sum = sum + idx;
    }
    sum
}
```

**`for` with a named iterator.** `r_iter.index()` counts items produced
so far; `r_iter.seq()` is the whole (prophetic) sequence the iterator
will yield. A `for` over a range needs no `decreases`; the macro inserts
one ([exec_termination.rs L234-247][test-for-decreases]). An iterator
whose spec gives no `decrease()` measure, such as an infinite one, needs
`#[verifier::exec_allows_no_decreases_clause]`
([iterators.rs L325-332][it-inf]); that attribute drops the termination
check, so avoid it unless the loop is meant to run forever. Quoted from
[iterators.rs L205-221][it-range]:

```rust
// ANCHOR: build_range
fn build_range(n: u32) -> (v: Vec<u32>)
    ensures
        v.len() == n,
        forall|i: int| 0 <= i < n ==> v[i] == i,
{
    let mut v: Vec<u32> = Vec::new();
    for i in r_iter: 0..n
        invariant
            v.len() == r_iter.index(),
            forall|j: int| 0 <= j < v.len() ==> v[j] == r_iter.seq()[j],
    {
        v.push(i);
    }
    v
}
// ANCHOR_END: build_range
```

**`for` over references.** `v.iter()` yields `&T`, so `iter.seq()` is a
`Seq<&T>`; dereference elements, or call `.unref()` on the sequence.
Quoted from
[iterators.rs L237-250][it-rev]:

```rust
fn test_reversed(v: &Vec<u8>) -> (w: Vec<u8>)
    ensures
        w@ == v@.reverse(),
{
    let mut w: Vec<u8> = Vec::new();
    for x in iter: v.iter().rev()
        invariant
            w.len() == iter.index(),
            forall|i: int| 0 <= i < w.len() ==> w@[i] == *iter.seq()[i],
    {
        w.push(*x);
    }
    w
}
```

The names `iter.cur`, `iter@`, `.pos`, `.elements` and `.keys` belong to
the removed interface ([migration-iterators.md][it-mig]).

**Loop isolation.** `#[verifier::loop_isolation(false)]` on a function
or loop lets the body see facts about variables the loop does not
mutate. Keep the default (`true`) and restate what the body needs in the
invariant, so the invariant documents every fact the body relies on.
Described in [while.md][while-guide] and
[reference-attributes.md][attrs].

## View and the @ operator

`x@` is `x.view()`. `Vec<T>` views as `Seq<T>`, `String` and `str` as
`Seq<char>` ([vstd/string.rs L38-39, L350-351][vstd-string]). A type of
your own implements `View` with an `open spec fn view`, usually defined
through a `closed` spec function. Quoted from
[bst_map_type_invariant.rs L36-48][bst-view]:

```rust
impl<V> TreeMap<V> {
    pub closed spec fn as_map(self) -> Map<u64, V> {
        Node::<V>::optional_as_map(self.root)
    }
}

impl<V> View for TreeMap<V> {
    type V = Map<u64, V>;

    open spec fn view(&self) -> Map<u64, V> {
        self.as_map()
    }
}
```

The trait itself, from [vstd/view.rs L10-14][vstd-view]:

```rust
pub trait View {
    type V;

    spec fn view(&self) -> Self::V;
}
```

## Ghost and tracked state

`let ghost` declares an erased local; `Ghost<T>` and `Tracked<T>` carry
ghost or tracked values through exec signatures, and `x@` unwraps them.
Quoted from
[syntax.rs L416-432][syn-ghost]:

```rust
fn test_ghost(x: u32, y: u32)
    requires
        x < 100,
        y < 100,
{
    let ghost u: int = my_spec_fun(x as int, y as int);
    let ghost mut v = u + 1;
    assert(v == x + y + 1);
    proof {
        v = v + 1;  // proof code may assign to ghost mut variables
    }
    let ghost w = {
        let temp = v + 1;
        temp + 1
    };
    assert(w == x + y + 4);
}
```

A ghost parameter of an exec function, unwrapped in the pattern. Quoted
from [syntax.rs L475-482][syn-ghost-param] (signature only):

```rust
fn test_ghost_unwrap(
    x: u32,
    Ghost(y): Ghost<u32>,
)  // unwrap so that y has typ u32, not Ghost<u32>
    requires
        x < 100,
        y < 100,
{
```

A tracked mutable parameter, with the new postcondition form. Quoted
from
[syntax.rs L517-530][syn-tracked]:

```rust
fn test_tracked_mut(Tracked(g): Tracked<&mut int>)
    ensures
        *final(g) == *old(g) + 1,
{
    proof {
        *g = *g + 1;
    }
}

fn test_call_ghost_mut() {
    let tracked mut g = 10int;
    test_tracked_mut(Tracked(&mut g));
    assert(g == 11);
}
```

Pure sequential components rarely need tracked state. A capability token
there is an exec struct with private fields
([crate-design.md](crate-design.md#capability-tokens)).

## Quantifiers and triggers

`forall|x: T| ...` and `exists|x: T| ...` use closure syntax. The solver
instantiates a `forall` only when a term matching its trigger appears.
Mark the trigger with `#[trigger]`; for several trigger terms use
`#![trigger a, b]`. Quoted from [quants.rs L80-99][q-trig]:

```rust
// ANCHOR: test_use_forall_succeeds1
proof fn test_use_forall_succeeds1(s: Seq<int>)
    requires
        5 <= s.len(),
        forall|i: int| 0 <= i < s.len() ==> #[trigger] is_even(s[i]),
{
    assert(is_even(s[3]));  // triggers is_even(s[3])
    assert(s[3] % 2 == 0);  // succeeds, because previous line already instantiated the forall
}
// ANCHOR_END: test_use_forall_succeeds1

// ANCHOR: test_use_forall_succeeds2
proof fn test_use_forall_succeeds2(s: Seq<int>)
    requires
        5 <= s.len(),
        forall|i: int| 0 <= i < s.len() ==> is_even(#[trigger] s[i]),
{
    assert(s[3] % 2 == 0);  // succeeds by triggering s[3]
}
// ANCHOR_END: test_use_forall_succeeds2
```

A trigger over two variables must mention both. Quoted from
[quants.rs L177-185][q-multi]:

```rust
// ANCHOR: test_distinct3
proof fn test_distinct3(s: Seq<int>)
    requires
        5 <= s.len(),
        forall|i: int, j: int| #![trigger s[i], s[j]] 0 <= i < j < s.len() ==> s[i] != s[j],
{
    assert(s[4] != s[2]);
}
// ANCHOR_END: test_distinct3
```

`choose|x: T| P(x)` picks a witness of an `exists`. Quoted from
[syntax.rs L275-287][syn-choose]; the two `assume` lines are upstream
scaffolding that creates the `exists` hypothesis, which in real code
comes from a `requires` or an earlier proof:

```rust
/// To extract ghost witness values from exists, use choose:
fn test_choose() {
    assume(exists|x: int| f1(x) == 10);
    proof {
        let x_witness = choose|x: int| f1(x) == 10;
        assert(f1(x_witness) == 10);
    }
    assume(exists|x: int, y: int| f1(x) + f1(y) == 30);
    proof {
        let (x_witness, y_witness): (int, int) = choose|x: int, y: int| f1(x) + f1(y) == 30;
        assert(f1(x_witness) + f1(y_witness) == 30);
    }
}
```

If Verus cannot pick a trigger it reports "could not automatically infer
triggers for this quantifier; use `#[trigger]` annotations to manually
mark trigger terms instead". `--triggers` prints the triggers it chose.

## Spec operators

`&&&` and `|||` are low-precedence prefix conjunction and disjunction
for multi-line specs. Quoted from [syntax.rs L326-335][syn-conj]:

```rust
/// &&& and ||| are like && and ||, but have low precedence (lower than all other binary operators,
/// and lower than forall/exists/choose).
/// &&& must appear before each conjunct, rather than between the conjuncts (similarly for |||).
/// &&& must appear directly inside a block or at the end of a block.
spec fn simple_conjuncts(x: int, y: int) -> bool {
    &&& 1 < x
    &&& y > 9 ==> x + y < 50
    &&& x < 100
    &&& y < 100
}
```

`==>` is implication, `<==>` equivalence, and comparisons chain
(`0 <= i < n`). `is`, `matches` and `->` inspect enums. Quoted from
[syntax.rs L610-642][syn-is]:

```rust
enum ThisOrThat {
    This(nat),
    That { v: int },
}

proof fn uses_is(t: ThisOrThat) {
    match t {
        ThisOrThat::This(..) => {
            assert(t is This);
            assert(t !is That);
        },
        ThisOrThat::That { .. } => {
            assert(t is That);
            assert(t !is This);
        },
    }
}

proof fn uses_arrow_matches_1(t: ThisOrThat)
    requires
        t is That ==> t->v == 3,
        t is This ==> t->0 == 4,
{
    assert(t matches ThisOrThat::This(k) ==> k == 4);
    assert(t matches ThisOrThat::That { v } ==> v == 3);
}

proof fn uses_arrow_matches_2(t: ThisOrThat)
    requires
        t matches ThisOrThat::That { v: a } && a == 3,
{
    assert(t is That && t->v == 3);
}
```

## assert, assert by, and prover modes

`assert(P) by { ... }` proves `P` with a local proof whose facts do not
leak into the rest of the function.
`assert forall|x| P(x) implies Q(x) by { ... }` proves a universally
quantified implication. Quoted from [syntax.rs L259-273][syn-forall-by]:

```rust
/// "assert forall by" may be used to prove foralls:
fn test_assert_forall_by() {
    assert forall|x: int, y: int| f1(x) + f1(y) == x + y + 2 by {
        reveal(f1);
    }
    assert(f1(1) + f1(2) == 5);
    assert(f1(3) + f1(4) == 9);
    // to prove forall|...| P ==> Q, write assert forall|...| P implies Q by {...}
    assert forall|x: int| x < 10 implies f1(x) < 11 by {
        assert(x < 10);
        reveal(f1);
        assert(f1(x) < 11);
    }
    assert(f1(3) < 11);
}
```

Special solvers: `bit_vector` for bitwise operations and truncation,
`nonlinear_arith` for products and quotients of variables. Quoted from
[syntax.rs L214-250][syn-provers]:

```rust
/// "assert by" can also invoke specialized provers for bit-vector reasoning or nonlinear arithmetic.
fn assert_by_provers(x: u32) {
    assert(x ^ x == 0u32) by (bit_vector);
    assert(2 <= x && x < 10 ==> x * x > x) by (nonlinear_arith);
}

/// "assert by" provers can also appear on function signatures to select a specific prover
/// for the function body.
proof fn lemma_mul_upper_bound(x: int, x_bound: int, y: int, y_bound: int)
    by (nonlinear_arith)
    requires
        x <= x_bound,
        y <= y_bound,
        0 <= x,
        0 <= y,
    ensures
        x * y <= x_bound * y_bound,
{
}

/// "assert by" can use nonlinear_arith with proof code,
/// where "requires" clauses selectively make facts available to the proof code.
proof fn test5_bound_checking(x: u32, y: u32, z: u32)
    requires
        x <= 0xffff,
        y <= 0xffff,
        z <= 0xffff,
{
    assert(x * z == mul(x, z)) by (nonlinear_arith)
        requires
            x <= 0xffff,
            z <= 0xffff,
    {
        assert(0 <= x * z);
        assert(x * z <= 0xffff * 0xffff);
    }
}
```

`by (compute)` evaluates a closed expression with Verus's interpreter,
then hands any residue to the solver; `by (compute_only)` must reduce to
`true`. Quoted from
[assert_by_compute.rs L12-29][compute]:

```rust
// ANCHOR: pow_concrete
// Naive definition of exponentiation
spec fn pow(base: nat, exp: nat) -> nat
    decreases exp,
{
    if exp == 0 {
        1
    } else {
        base * pow(base, (exp - 1) as nat)
    }
}

proof fn concrete_pow() {
    assert(pow(2, 8) == 256) by (compute);  // Assertion 1
    assert(pow(2, 9) == 512);  // Assertion 2
    assert(pow(2, 8) == 256) by (compute_only);  // Assertion 3
}
// ANCHOR_END: pow_concrete
```

`integer_ring` is a fourth mode; it needs Singular, which the Windows
x86_64 release zip does not include (the release's toolchain manifest
lists Singular 4.3.2 as optional,
[cargo-and-ci.md](cargo-and-ci.md#installing-verus)). Check that the
project's CI provides it before writing a proof that needs it.

## opaque, reveal, fuel

`#[verifier::opaque]` hides a spec function's body everywhere;
`reveal(f)` exposes it inside one proof block. Use it to control
automation, not for modularity (that is `closed`). Quoted from
[syntax.rs L200-212][syn-opaque]:

```rust
/// assume and assert are treated as proof code even outside of proof blocks.
/// "assert by" may be used to provide proof code that proves the assertion.
#[verifier::opaque]
spec fn f1(i: int) -> int {
    i + 1
}

fn assert_by_test() {
    assert(f1(3) > 3) by {
        reveal(f1);  // reveal f1's definition just inside this block
    }
    assert(f1(3) > 3);
}
```

A recursive spec function unfolds once by default;
`reveal_with_fuel(f, n)` unfolds it `n` times. Quoted from
[recursion.rs L72-78][rec-fuel]:

```rust
// ANCHOR: fuel_by
fn test_triangle_assert_by() {
    assert(triangle(10) == 55) by {
        reveal_with_fuel(triangle, 11);
    }
}
// ANCHOR_END: fuel_by
```

`hide(f)` makes a normally visible function opaque in a scope
([reference-reveal-hide.md][reveal-ref]).

## broadcast lemmas and groups

A `broadcast proof fn` becomes an ambient quantified fact wherever it is
brought in with `broadcast use`; it needs a `#[trigger]` in its
`ensures`. Every ambient fact slows every query in scope, so prefer an
explicit lemma call unless the fact is needed in many places. Quoted
from [broadcast_proof.rs L108-116][bc-lemma]. The group that follows it
upstream also lists a second lemma whose body is `admit()`, so it is not
shown:

```rust
      pub broadcast proof fn lemma_add_aligned(p: Self, v: Self)
        requires
          p.aligned(), v.aligned(), p.modulo == v.modulo,
        ensures
          (#[trigger] p.add(v)).aligned(),
          p.add(v).modulo == lib::same_or_arbitrary(p.modulo, v.modulo),
      {
        super::lib::mod_add_zero(p.i as int, v.i as int, p.modulo as int);
      }
```

Using a broadcast lemma for a whole module, quoted from
[broadcast_proof.rs L141][bc-use]:

```rust
    broadcast use Multiple::lemma_add_aligned;
```

Using `vstd` groups inside one proof, quoted from
[syntax.rs L655-672][syn-bc]:

```rust
proof fn broadcast_use() {
    // you can use broadcase use on the module level, in proof functions,
    // in proof blocks, or in assert-by
    broadcast use vstd::seq_lib::group_seq_properties;
    // you can also use multiple broadcast lemmas at once
    broadcast use {
        vstd::multiset::group_multiset_properties,
        vstd::multiset::group_multiset_axioms,
    };
    // although we don't support a list of paths with common prefix like:
    // broadcast use vstd::multiset::{group_multiset_properties, group_multiset_axioms};

    assert forall|s: Seq<usize>, v: usize, x: usize|
        { s.contains(x) ==> s.push(v).contains(x) } by {
        broadcast use vstd::seq_lib::group_seq_properties;

    };
}
```

A group is declared with `pub broadcast group name { path, path, }`
([broadcast_proof.rs L129-132][bc-group]). Which `vstd` groups are
already ambient is in [vstd-map.md](vstd-map.md#ambient-by-default).

## Extensional equality

`=~=` proves two `Seq`, `Set`, `Map` or `spec_fn` values equal by their
contents; `=~~=` does the same through nesting. Verus promotes `==` to
`=~=` at the top of `assert`, `ensures` and `invariant`
([extensional_equality.md][ext-guide]), but not for struct fields.
Quoted from [ext_equal.rs L13-25][ext-fields]:

```rust
    struct Foo {
        a: Seq<int>,
        b: Set<int>,
    }

    proof fn ext_equal_struct() {
        let f1 = Foo { a: seq![1, 2, 3], b: set!{4, 5, 6} };
        let f2 = Foo { a: seq![1, 2].push(3), b: set!{5, 6}.insert(4) };
        // assert(f1 == f2);    // FAILS -- need to use =~= first
        assert(f1.a =~= f2.a);  // succeeds
        assert(f1.b =~= f2.b);  // succeeds
        assert(f1 == f2);  // succeeds, now that we've used =~= on .a and .b
    }
```

With `#[verifier::ext_equal]` on the type, one `=~=` covers every field.
Quoted from
[ext_equal.rs L31-41][ext-attr]:

```rust
#[verifier::ext_equal]  // necessary for invoking =~= on the struct
struct Foo {
    a: Seq<int>,
    b: Set<int>,
}

proof fn ext_equal_struct() {
    let f1 = Foo { a: seq![1, 2, 3], b: set!{4, 5, 6} };
    let f2 = Foo { a: seq![1, 2].push(3), b: set!{5, 6}.insert(4) };
    assert(f1 =~= f2);  // succeeds
}
```

## Overflow-free exec arithmetic

Exec `+`, `-`, `*` on fixed-width integers must be proved not to
overflow. A private function may bound its inputs; a public function
that unverified code calls checks at run time instead, which also keeps
it precondition-free. Quoted from [overflow.rs L21-42][ovf]:

```rust
// ANCHOR: compute_sum_limited
fn compute_sum_limited(x: u64, y: u64) -> (result: u64)
    requires
        x < 1000000,
        y < 1000000,
    ensures
        result == x + y,
{
    x + y
}
// ANCHOR_END: compute_sum_limited

// ANCHOR: compute_sum_runtime_check
fn compute_sum_runtime_check(x: u64, y: u64) -> (result: Option<u64>)
    ensures
        match result {
            Some(z) => z == x + y,
            None => x + y > u64::MAX,
        },
{
    x.checked_add(y)
}
```

In specs, arithmetic is on mathematical `int` and `nat`; cast with
`as int` or `as nat`. `vstd` also has `CheckedU64` and friends for
chains of operations
([overflow.md][ovf-guide]).

## Type invariants

`#[verifier::type_invariant]` on a spec function of `self` makes Verus
check the predicate after every constructor, field assignment and `&mut`
call. The type must have no fields public outside the crate. The
invariant is not assumed automatically; call `use_type_invariant` in a
proof block. Quoted from
[bst_map_type_invariant.rs L67-77][bst-inv]:

```rust
// ANCHOR: well_formed_with_attr
impl<V> TreeMap<V> {
    #[verifier::type_invariant]
    spec fn well_formed(self) -> bool {
        match self.root {
            Some(node) => node.well_formed(),
            None => true, // empty tree always well-formed
        }
    }
}
// ANCHOR_END: well_formed_with_attr
```

`TreeMap::insert` under
[Mutable references in contracts](#mutable-references-in-contracts)
shows `proof { use_type_invariant(&*self); }`. The invariant cannot be
broken temporarily; multi-step edits work on a field without its own
invariant
([reference-type-invariants.md][inv-ref]).

<a id="trusted-code"></a>

## Trusted code: external_body, assume_specification, external_type_specification

Each of these is an unproved assumption. Keep them only in the crate's
`#[verus::trusted]` module, which in a pure core is expected to stay
empty; `--no-cheating` rejects them anywhere else
([crate-design.md](crate-design.md#the-trusted-module)). They are listed
so that you can recognise them in review and in `vstd`.

**`#[verifier::external_body]`** trusts a function's signature and
ignores its body. Quoted from [requires_ensures.rs L5-11][ext-body]:

```rust
#[verifier::external_body]
fn print_two_digit_number(i: i8)
    requires
        -99 <= i < 100,
{
    println!("The answer is {}", i);
}
```

**`assume_specification`** attaches a spec to an existing function by
path. Methods use `Type::<T>::method`; trait methods use
`<Type as Trait>::method`. `vstd` already specifies most of `std`, and a
duplicate spec is rejected. Quoted from
[vstd/std_specs/vec.rs L241-244][vec-clear]:

```rust
pub assume_specification<T, A: Allocator>[ Vec::<T, A>::clear ](vec: &mut Vec<T, A>)
    ensures
        final(vec).view() == Seq::<T>::empty(),
;
```

**`#[verifier::external_type_specification]`** makes Verus aware of a
foreign type; adding `#[verifier::external_body]` hides its fields.
Quoted from
[vstd/std_specs/hash.rs L543-549][ex-hashmap]:

```rust
#[verifier::external_type_specification]
#[verifier::external_body]
#[verifier::accept_recursive_types(Key)]
#[verifier::accept_recursive_types(Value)]
#[verifier::reject_recursive_types(S)]
#[verifier::reject_recursive_types(A)]
pub struct ExHashMap<Key, Value, S, A: Allocator>(HashMap<Key, Value, S, A>);
```

**`#[verus::trusted]`** marks the module where these are allowed under
`--no-cheating`. Quoted, guide prose, from [tcb.md L132-135][tcb]:

```rust
// lib.rs (crate root)
// Trusted models of the environment and external dependencies live here:
#[verus::trusted]
mod trusted;
```

`#[verifier::external]` tells Verus to ignore an item entirely; verified
code cannot call it. Code outside `verus!{}` is external already
([reference-attributes.md][attrs]). `--no-cheating` does not reject
either, because neither adds an assumption. Never use either to take
deciding logic out of a proof; only review catches it.

## Attributes worth knowing

Effects from [reference-attributes.md][attrs] at the pinned commit. The
last column is this skill's recommendation; a project's own rules
override it.

| Attribute | Effect | Recommended use |
|---|---|---|
| `#[verifier::rlimit(n)]` | Per-function solver budget; default 10, about 2 s | Under the project's ceiling (30 if it sets none), with a comment |
| `#[verifier::spinoff_prover]` | Verify the function in its own Z3 instance | Flaky or slow functions |
| `#[verifier::opaque]` | Hide a spec body until `reveal` | Heavy definitions |
| `#[verifier::loop_isolation(false)]` | Let a loop see outer facts | Avoid; restate in invariants |
| `#[verifier::type_invariant]` | Declare a type invariant | All structured state |
| `#[verifier::ext_equal]` | Allow `=~=` on a struct with collection fields | As needed |
| `#[verifier::truncate]` | Silence the recommends check on an `as` cast that truncates | Only where truncation is intended |
| `#[verifier::when_used_as_spec(f)]` | Let an exec fn's name stand for spec `f` in specs | Accessors such as `len` |
| `#![verifier::proof_note("text")]` | Attach text to a `requires`/`ensures` failure | Property IDs on clauses |
| `#[verifier::exec_allows_no_decreases_clause]` | Drop the termination lint | Avoid; only for a loop meant to run forever |
| `#[verifier::external_body]`, `external`, `assume_termination` | Trust or ignore code | The trusted module only; never to escape a proof |

[cargo-guide]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/cargo_verus.md
[syn-modes]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/syntax.rs#L17-L66
[syn-open]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/syntax.rs#L68-L73
[syn-closed]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/syntax.rs#L87-L90
[syn-uninterp]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/syntax.rs#L549
[syn-rec]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/syntax.rs#L97-L122
[syn-ghost]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/syntax.rs#L416-L432
[syn-ghost-param]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/syntax.rs#L475-L482
[syn-tracked]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/syntax.rs#L517-L530
[syn-choose]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/syntax.rs#L275-L287
[syn-conj]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/syntax.rs#L326-L335
[syn-is]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/syntax.rs#L610-L642
[syn-forall-by]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/syntax.rs#L259-L273
[syn-provers]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/syntax.rs#L214-L250
[syn-opaque]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/syntax.rs#L200-L212
[syn-bc]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/syntax.rs#L655-L672
[bst-get]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/guide/bst_map_type_invariant.rs#L288-L300
[bst-insert]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/guide/bst_map_type_invariant.rs#L146-L158
[bst-view]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/guide/bst_map_type_invariant.rs#L36-L48
[bst-inv]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/guide/bst_map_type_invariant.rs#L67-L77
[mutref-err]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/rust_verify/src/rust_to_vir_expr.rs#L5148
[mutref-mig]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/migration-mut-ref.md?plain=1#L80-L85
[core-swap]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vstd/std_specs/core.rs#L177-L183
[rec-loop]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/guide/recursion.rs#L217-L241
[rec-break]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/guide/recursion.rs#L271-L296
[rec-fuel]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/guide/recursion.rs#L72-L78
[test-for-decreases]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/rust_verify_test/tests/exec_termination.rs#L234-L247
[it-inf]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/guide/iterators.rs#L325-L332
[modes-err]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vir/src/modes.rs#L2065
[it-range]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/guide/iterators.rs#L205-L221
[it-rev]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/guide/iterators.rs#L237-L250
[it-mig]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/migration-iterators.md
[while-guide]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/while.md
[attrs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/reference-attributes.md
[vstd-string]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vstd/string.rs
[vstd-view]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vstd/view.rs#L10-L14
[q-trig]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/guide/quants.rs#L80-L99
[q-multi]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/guide/quants.rs#L177-L185
[compute]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/guide/assert_by_compute.rs#L12-L29
[reveal-ref]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/reference-reveal-hide.md
[bc-lemma]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/broadcast_proof.rs#L108-L116
[bc-group]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/broadcast_proof.rs#L129-L132
[bc-use]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/broadcast_proof.rs#L141
[ext-guide]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/extensional_equality.md
[ext-fields]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/guide/ext_equal.rs#L13-L25
[ext-attr]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/guide/ext_equal.rs#L31-L41
[ovf]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/guide/overflow.rs#L21-L42
[ovf-guide]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/overflow.md
[inv-ref]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/reference-type-invariants.md
[ext-body]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/examples/guide/requires_ensures.rs#L5-L11
[vec-clear]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vstd/std_specs/vec.rs#L241-L244
[ex-hashmap]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vstd/std_specs/hash.rs#L543-L549
[tcb]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/tcb.md?plain=1#L132-L135
