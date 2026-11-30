// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! `normalize_weights` (LT-37): scales a split's weights, which a layout
//! file may write as any integers, to sum to `WEIGHT_TOTAL`, by the
//! largest-remainder method. Each child gets its exact share rounded down,
//! and the units that are left go, one each, to the children with the
//! largest remainders.
#[cfg(verus_only)]
use super::MIN_WEIGHT;
use super::WEIGHT_TOTAL;
#[cfg(verus_only)]
use super::links::lemma_distinct_within;
#[cfg(verus_only)]
use super::util::*;
use super::util::{get, vec_set};
use vstd::prelude::*;

verus! {

/// The exact share of weight `w` among weights that sum to `s`, in units of
/// `WEIGHT_TOTAL`, rounded down.
pub open spec fn share_floor(w: u32, s: int) -> int {
    (w as int * WEIGHT_TOTAL as int) / s
}

/// What rounding the share of `w` down left over.
pub open spec fn share_rem(w: u32, s: int) -> int {
    (w as int * WEIGHT_TOTAL as int) % s
}

/// LT-37: `r` is `ws` normalized. The weights sum to `WEIGHT_TOTAL`; each
/// is its exact share rounded down, or one unit more; and the extra units
/// went to the largest remainders: a weight that got one has a remainder
/// at least as large as any that did not.
pub open spec fn normalized(ws: Seq<u32>, r: Seq<u32>) -> bool {
    let s = wsum(ws);
    &&& r.len() == ws.len()
    &&& wsum(r) == WEIGHT_TOTAL
    &&& forall|i: int|
        0 <= i < ws.len() ==> #[trigger] r[i] == share_floor(ws[i], s) || r[i] == share_floor(
            ws[i],
            s,
        ) + 1
    &&& forall|i: int, j: int|
        0 <= i < ws.len() && 0 <= j < ws.len() && #[trigger] r[i] == share_floor(ws[i], s) + 1
            && #[trigger] r[j] == share_floor(ws[j], s) ==> share_rem(ws[i], s) >= share_rem(
            ws[j],
            s,
        )
}

/// The floors of the shares leave fewer units over than there are weights.
proof fn lemma_deficit(total: int, s: int, sum_e: int, n: int, t: int)
    requires
        s > 0,
        total * s + sum_e == s * t,
        0 <= sum_e,
        sum_e <= n * (s - 1),
        n >= 0,
    ensures
        0 <= t - total,
        t - total <= n,
        n >= 1 ==> t - total < n,
        sum_e == 0 ==> total == t,
{
    assert((t - total) * s == sum_e) by (nonlinear_arith)
        requires
            total * s + sum_e == s * t,
    ;
    assert(t - total >= 0) by (nonlinear_arith)
        requires
            (t - total) * s == sum_e,
            sum_e >= 0,
            s > 0,
    ;
    assert(n >= 1 ==> t - total < n) by (nonlinear_arith)
        requires
            (t - total) * s == sum_e,
            sum_e <= n * (s - 1),
            s > 0,
            n >= 0,
    ;
    assert(t - total <= n) by (nonlinear_arith)
        requires
            (t - total) * s == sum_e,
            sum_e <= n * (s - 1),
            s > 0,
            n >= 0,
    ;
    assert(sum_e == 0 ==> total == t) by (nonlinear_arith)
        requires
            (t - total) * s == sum_e,
            s > 0,
    ;
}

/// One more weight in the running totals: its share, rounded down, and its
/// remainder.
proof fn lemma_share_step(
    total: int,
    s: int,
    sum_e: int,
    acc_w: int,
    w: int,
    f: int,
    e: int,
    t: int,
)
    requires
        s > 0,
        total * s + sum_e == acc_w * t,
        f == (w * t) / s,
        e == (w * t) % s,
        0 <= w,
        0 <= t,
    ensures
        (total + f) * s + (sum_e + e) == (acc_w + w) * t,
        0 <= e <= s - 1,
        0 <= f,
        w <= s ==> f <= t,
{
    vstd::arithmetic::div_mod::lemma_fundamental_div_mod(w * t, s);
    vstd::arithmetic::div_mod::lemma_mod_bound(w * t, s);
    assert(w * t >= 0) by (nonlinear_arith)
        requires
            w >= 0,
            t >= 0,
    ;
    vstd::arithmetic::div_mod::lemma_div_pos_is_pos(w * t, s);
    assert((total + f) * s + (sum_e + e) == (acc_w + w) * t) by (nonlinear_arith)
        requires
            total * s + sum_e == acc_w * t,
            w * t == s * f + e,
    ;
    if w <= s {
        assert(f <= t) by (nonlinear_arith)
            requires
                w * t == s * f + e,
                e >= 0,
                w <= s,
                s > 0,
                t >= 0,
                f >= 0,
        ;
    }
}

/// A weight's share of a sum that already is `WEIGHT_TOTAL` is the weight.
proof fn lemma_share_exact(w: int, t: int)
    requires
        t > 0,
        0 <= w,
    ensures
        (w * t) / t == w,
        (w * t) % t == 0,
{
    vstd::arithmetic::div_mod::lemma_fundamental_div_mod_converse(w * t, t, w, 0);
}

/// Scales weights to sum to `WEIGHT_TOTAL` by the largest-remainder method
/// (LT-37). Each result is the weight's exact share rounded down, or one
/// more; the extra units go to the largest remainders, the earlier child
/// first when two are equal. Weights that already sum to `WEIGHT_TOTAL`
/// are returned unchanged. Returns nothing when the weights sum to zero:
/// there is nothing to scale.
///
/// A result may still be below `MIN_WEIGHT`; `from_nested` checks that.
#[expect(
    clippy::many_single_char_names,
    reason = "the names are those of the largest-remainder method's statement"
)]
pub fn normalize_weights(ws: &Vec<u32>) -> (r: Option<Vec<u32>>)
    ensures
        r is None <==> wsum(ws@) == 0,
        r matches Some(v) ==> normalized(ws@, v@) && (wsum(ws@) == WEIGHT_TOTAL ==> v@ == ws@),
{
    let n = ws.len();
    let mut s: u128 = 0;
    let mut i: usize = 0;
    while i < n
        invariant
            i <= n,
            n == ws@.len(),
            s == wsum(ws@.take(i as int)),
            s <= i * 0xffff_ffff,
        decreases n - i,
    {
        proof {
            lemma_wsum_take_step(ws@, i as int);
        }
        s += u128::from(get(ws, i));
        i += 1;
    }
    proof {
        assert(ws@.take(n as int) =~= ws@);
    }
    if s == 0 {
        return None;
    }
    let ghost total_w = wsum(ws@);
    let t: u128 = u128::from(WEIGHT_TOTAL);
    // The shares, rounded down, and what the rounding left over.
    let mut out: Vec<u32> = Vec::new();
    let mut rems: Vec<u128> = Vec::new();
    let mut total: u128 = 0;
    let ghost mut sum_e: int = 0;
    let mut k: usize = 0;
    while k < n
        invariant
            k <= n,
            n == ws@.len(),
            s == total_w,
            total_w == wsum(ws@),
            s > 0,
            t == WEIGHT_TOTAL,
            out@.len() == k,
            rems@.len() == k,
            forall|j: int| 0 <= j < k ==> #[trigger] out@[j] == share_floor(ws@[j], s as int),
            forall|j: int| 0 <= j < k ==> #[trigger] rems@[j] == share_rem(ws@[j], s as int),
            forall|j: int| 0 <= j < k ==> #[trigger] out@[j] <= WEIGHT_TOTAL,
            wsum(out@) == total,
            total * s + sum_e == wsum(ws@.take(k as int)) * t,
            0 <= sum_e <= k * (s - 1),
            total <= k * t,
            total_w == WEIGHT_TOTAL ==> sum_e == 0,
        decreases n - k,
    {
        let w = get(ws, k);
        proof {
            if total_w == WEIGHT_TOTAL {
                lemma_share_exact(w as int, t as int);
            }
            lemma_wsum_bound(ws@, k as int);
            lemma_wsum_take_step(ws@, k as int);
            lemma_share_step(
                total as int,
                s as int,
                sum_e,
                wsum(ws@.take(k as int)),
                w as int,
                (w as int * t as int) / (s as int),
                (w as int * t as int) % (s as int),
                t as int,
            );
        }
        let x: u128 = u128::from(w) * t;
        let f = x / s;
        let e = x % s;
        let ghost prev = out@;
        let share = u32::try_from(f).unwrap_or(0);
        proof {
            assert(share == f as u32);
        }
        out.push(share);
        rems.push(e);
        proof {
            sum_e = sum_e + e as int;
            assert(out@ =~= prev + seq![f as u32]);
            lemma_wsum_add(prev, seq![f as u32]);
            lemma_wsum_one(f as u32);
            assert((k + 1) * (s - 1) == k * (s - 1) + (s - 1)) by (nonlinear_arith);
            assert((k + 1) * t == k * t + t) by (nonlinear_arith);
        }
        total += f;
        k += 1;
    }
    proof {
        assert(ws@.take(n as int) =~= ws@);
        lemma_deficit(total as int, s as int, sum_e, n as int, t as int);
        if n == 0 {
            assert(ws@ =~= Seq::<u32>::empty());
        }
        assert forall|j: int| 0 <= j < n implies share_floor(#[trigger] ws@[j], s as int)
            <= WEIGHT_TOTAL by {
            assert(out@[j] <= WEIGHT_TOTAL);
        }
    }
    let d = t - total;
    // The units left over go to the largest remainders.
    let mut bumped: Vec<bool> = Vec::new();
    let mut b0: usize = 0;
    while b0 < n
        invariant
            b0 <= n,
            bumped@.len() == b0,
            forall|j: int| 0 <= j < b0 ==> !(#[trigger] bumped@[j]),
        decreases n - b0,
    {
        bumped.push(false);
        b0 += 1;
    }
    let ghost mut picked: Seq<usize> = Seq::empty();
    let mut done: u128 = 0;
    while done < d
        invariant
            done <= d,
            d < n,
            n == ws@.len(),
            s == total_w,
            total_w == wsum(ws@),
            out@.len() == n,
            rems@.len() == n,
            bumped@.len() == n,
            forall|j: int| 0 <= j < n ==> #[trigger] rems@[j] == share_rem(ws@[j], s as int),
            forall|j: int|
                0 <= j < n ==> #[trigger] out@[j] == share_floor(ws@[j], s as int) + (
                if bumped@[j] {
                    1int
                } else {
                    0int
                }),
            forall|j: int| 0 <= j < n ==> share_floor(#[trigger] ws@[j], s as int) <= WEIGHT_TOTAL,
            wsum(out@) == total + done,
            picked.len() == done,
            picked.no_duplicates(),
            forall|j: int| 0 <= j < n ==> (#[trigger] bumped@[j] <==> picked.contains(j as usize)),
            forall|x: int| 0 <= x < picked.len() ==> (#[trigger] picked[x]) < n,
            forall|i: int, j: int|
                0 <= i < n && 0 <= j < n && #[trigger] bumped@[i] && !(#[trigger] bumped@[j])
                    ==> rems@[i] >= rems@[j],
        decreases d - done,
    {
        // The unbumped weight with the largest remainder, the earliest of
        // them.
        let mut best: Option<usize> = None;
        let mut j: usize = 0;
        while j < n
            invariant
                j <= n,
                rems@.len() == n,
                bumped@.len() == n,
                match best {
                    Some(b) => b < j && !bumped@[b as int] && forall|x: int|
                        0 <= x < j && !(#[trigger] bumped@[x]) ==> rems@[b as int] >= rems@[x],
                    None => forall|x: int| 0 <= x < j ==> #[trigger] bumped@[x],
                },
            decreases n - j,
        {
            if !get(&bumped, j) {
                let better = match best {
                    Some(b) => get(&rems, j) > get(&rems, b),
                    None => true,
                };
                if better {
                    best = Some(j);
                }
            }
            j += 1;
        }
        let Some(b) = best else {
            proof {
                // Every index is picked, yet fewer were picked than there
                // are indices.
                let all = Seq::new(n as nat, |x: int| x as usize);
                assert(all.no_duplicates());
                assert forall|y: usize| all.contains(y) implies picked.contains(y) by {
                    let x = choose|x: int| 0 <= x < all.len() && all[x] == y;
                    assert(bumped@[x]);
                }
                lemma_distinct_within(all, picked);
                assert(false);
            }
            return None;
        };
        let ghost prev = out@;
        let bumped_weight = get(&out, b) + 1;
        vec_set(&mut out, b, bumped_weight);
        vec_set(&mut bumped, b, true);
        proof {
            lemma_wsum_update(prev, b as int, bumped_weight);
            let before = picked;
            picked = picked.push(b);
            lemma_push_contains(before, b);
            assert forall|x: int, y: int|
                0 <= x < picked.len() && 0 <= y < picked.len() && x != y implies picked[x]
                != picked[y] by {
                if x < before.len() && y < before.len() {
                } else if x < before.len() {
                    assert(before.contains(before[x]));
                } else {
                    assert(before.contains(before[y]));
                }
            }
        }
        done += 1;
    }
    proof {
        let sf = s as int;
        assert forall|i: int, j: int|
            0 <= i < n && 0 <= j < n && #[trigger] out@[i] == share_floor(ws@[i], sf) + 1
                && #[trigger] out@[j] == share_floor(ws@[j], sf) implies share_rem(ws@[i], sf)
            >= share_rem(ws@[j], sf) by {
            assert(bumped@[i] && !bumped@[j]);
        }
        if total_w == WEIGHT_TOTAL {
            assert forall|j: int| 0 <= j < n implies out@[j] == #[trigger] ws@[j] by {
                lemma_share_exact(ws@[j] as int, t as int);
                assert(!bumped@[j]);
            }
            assert(out@ =~= ws@);
        }
    }
    Some(out)
}

/// A weight's share of a sum that is at most `t` is at least the weight.
proof fn lemma_share_grows(w: int, s: int, t: int)
    requires
        0 <= w,
        0 < s <= t,
    ensures
        (w * t) / s >= w,
{
    vstd::arithmetic::mul::lemma_mul_inequality(s, t, w);
    assert(w * t == t * w) by (nonlinear_arith);
    vstd::arithmetic::div_mod::lemma_div_multiples_vanish(w, s);
    vstd::arithmetic::div_mod::lemma_div_is_ordered(s * w, t * w, s);
}

/// LT-37: re-normalizing the weights that are left when a split loses a
/// child shrinks none of them. They sum to less than `WEIGHT_TOTAL`, so
/// each share is at least the weight it comes from, and every child keeps
/// at least `MIN_WEIGHT`.
pub proof fn lemma_lt37_renormalized_weights_keep_the_minimum(ws: Seq<u32>, r: Seq<u32>)
    requires
        normalized(ws, r),
        0 < wsum(ws) <= WEIGHT_TOTAL,
    ensures
        forall|i: int| 0 <= i < ws.len() ==> #[trigger] r[i] >= ws[i],
        (forall|i: int| 0 <= i < ws.len() ==> #[trigger] ws[i] >= MIN_WEIGHT) ==> forall|i: int|
            0 <= i < r.len() ==> #[trigger] r[i] >= MIN_WEIGHT,
{
    let s = wsum(ws);
    assert forall|i: int| 0 <= i < ws.len() implies #[trigger] r[i] >= ws[i] by {
        lemma_share_grows(ws[i] as int, s, WEIGHT_TOTAL as int);
        assert(r[i] == share_floor(ws[i], s) || r[i] == share_floor(ws[i], s) + 1);
    }
}

} // verus!
