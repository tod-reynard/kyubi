// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The name behind white space (CL-15) and names one slip apart (CL-16).
use vstd::prelude::*;

#[cfg(verus_only)]
use super::pattern::lemma_short_server;
#[cfg(verus_only)]
use super::*;
#[cfg(verus_only)]
use crate::composer::{
    lemma_sl3_a_commands_name_ends_in_one_place, lemma_sl3_where_a_name_ends,
    lemma_sl4_every_draft_is_one_of_three, spec_is_command, spec_is_message,
    spec_name_end as spec_command_ends, spec_separator,
};
#[cfg(verus_only)]
use crate::ids::{delimited_ok, localpart_ends};

verus! {

/// CL-15. Where white space of any kind ends.
pub(super) proof fn lemma_blank_end(text: Seq<u8>, at: int)
    requires
        0 <= at <= text.len(),
    ensures
        at <= spec_blank_end(text, at) <= text.len(),
        forall|i: int|
            at <= i < spec_blank_end(text, at) ==> !(0x21u8 <= #[trigger] text[i] <= 0x7eu8),
        spec_blank_end(text, at) < text.len() ==> spec_blank(text, spec_blank_end(text, at)) == 0,
    decreases text.len() - at,
{
    if at < text.len() && spec_blank(text, at) > 0 {
        lemma_blank_end(text, at + spec_blank(text, at));
    }
}

/// CL-15. Where white space of any kind starts.
pub(super) proof fn lemma_next_blank(text: Seq<u8>, at: int)
    requires
        0 <= at <= text.len(),
    ensures
        at <= spec_next_blank(text, at) <= text.len(),
        forall|i: int| at <= i < spec_next_blank(text, at) ==> !spec_space(#[trigger] text[i]),
        spec_next_blank(text, at) < text.len() ==> spec_blank(text, spec_next_blank(text, at)) > 0,
    decreases text.len() - at,
{
    if at < text.len() && spec_blank(text, at) == 0 {
        lemma_next_blank(text, at + 1);
    }
}

/// CL-16. One byte put in, told by the bytes the two names start with.
proof fn lemma_added_by(a: Seq<u8>, b: Seq<u8>, i: int)
    requires
        0 <= i <= a.len(),
        i <= b.len(),
        forall|k: int| 0 <= k < i ==> a[k] == b[k],
        i < a.len() && i < b.len() ==> a[i] != b[i],
    ensures
        spec_one_added(a, b) <==> i < b.len() && a.skip(i) =~= b.skip(i + 1),
{
    if spec_one_added(a, b) {
        let j = choose|j: int| 0 <= j < b.len() && a == #[trigger] b.remove(j);
    }
    if i < b.len() && a.skip(i) =~= b.skip(i + 1) {
        assert(a =~= b.remove(i));
    }
}

/// CL-16. Two names of one length one slip apart, told by the bytes they start
/// with.
proof fn lemma_changed_by(a: Seq<u8>, b: Seq<u8>, i: int)
    requires
        0 <= i <= a.len() == b.len(),
        forall|k: int| 0 <= k < i ==> a[k] == b[k],
        i < a.len() ==> a[i] != b[i],
    ensures
        spec_one_changed(a, b) <==> i < a.len() && a.skip(i + 1) =~= b.skip(i + 1),
        (exists|j: int|
            0 <= j && j + 1 < a.len() && a[j] != a[j + 1] && b == #[trigger] spec_swapped(a, j))
            <==> i + 1 < a.len() && a[i] == b[i + 1] && a[i + 1] == b[i] && a.skip(i + 2)
            =~= b.skip(i + 2),
{
    if spec_one_changed(a, b) {
        let j = choose|j: int|
            0 <= j < a.len() && a[j] != b[j] && b == a.update(j, #[trigger] b[j]);
    }
    if i < a.len() && a.skip(i + 1) =~= b.skip(i + 1) {
        assert forall|k: int| i < k < a.len() implies a[k] == b[k] by {
            assert(a.skip(i + 1)[k - i - 1] == b.skip(i + 1)[k - i - 1]);
        }
        assert(b =~= a.update(i, b[i]));
    }
    if exists|j: int|
        0 <= j && j + 1 < a.len() && a[j] != a[j + 1] && b == #[trigger] spec_swapped(a, j) {
        let j = choose|j: int|
            0 <= j && j + 1 < a.len() && a[j] != a[j + 1] && b == #[trigger] spec_swapped(a, j);
    }
    if i + 1 < a.len() && a[i] == b[i + 1] && a[i + 1] == b[i] && a.skip(i + 2) =~= b.skip(i + 2) {
        assert forall|k: int| i + 2 <= k < a.len() implies a[k] == b[k] by {
            assert(a.skip(i + 2)[k - i - 2] == b.skip(i + 2)[k - i - 2]);
        }
        assert(b =~= spec_swapped(a, i));
    }
}

/// CL-16. Two names one slip apart, told by the bytes they start with.
pub(super) proof fn lemma_near_by(a: Seq<u8>, b: Seq<u8>, i: int)
    requires
        0 <= i <= a.len(),
        i <= b.len(),
        forall|k: int| 0 <= k < i ==> a[k] == b[k],
        i < a.len() && i < b.len() ==> a[i] != b[i],
    ensures
        spec_near(a, b) <==> if a.len() == b.len() {
            i < a.len() && (a.skip(i + 1) =~= b.skip(i + 1) || i + 1 < a.len() && a[i] == b[i + 1]
                && a[i + 1] == b[i] && a.skip(i + 2) =~= b.skip(i + 2))
        } else {
            i < b.len() && a.skip(i) =~= b.skip(i + 1) || i < a.len() && a.skip(i + 1) =~= b.skip(i)
        },
{
    lemma_added_by(a, b, i);
    lemma_added_by(b, a, i);
    if a.len() == b.len() {
        lemma_changed_by(a, b, i);
    }
}

/// CL-16. Near is mutual, one way.
pub(super) proof fn lemma_near_back(a: Seq<u8>, b: Seq<u8>)
    requires
        spec_near(a, b),
    ensures
        spec_near(b, a),
        -1 <= a.len() - b.len() <= 1,
{
    if spec_one_changed(a, b) {
        let i = choose|i: int|
            0 <= i < a.len() && a[i] != b[i] && b == a.update(i, #[trigger] b[i]);
        assert(a =~= b.update(i, a[i]));
    } else if !spec_one_added(a, b) && !spec_one_added(b, a) {
        let i = choose|i: int|
            0 <= i && i + 1 < a.len() && a[i] != a[i + 1] && b == #[trigger] spec_swapped(a, i);
        assert(a =~= spec_swapped(b, i));
    }
}

/// CL-15. White space of ASCII before a slash is white space of any kind, and
/// ends where the slash stands.
proof fn lemma_blank_ends_at(text: Seq<u8>, at: int, lead: int)
    requires
        0 <= at <= lead < text.len(),
        forall|i: int| at <= i < lead ==> spec_space(#[trigger] text[i]),
        text[lead] == b'/',
    ensures
        spec_blank_end(text, at) == lead,
    decreases lead - at,
{
    if at < lead {
        lemma_blank_ends_at(text, at + 1, lead);
    }
}

/// CL-15, whole.
pub(super) proof fn lemma_name_behind_space(text: Seq<u8>)
    requires
        text.len() <= usize::MAX,
    ensures
        spec_behind_space(text) matches Some(name) ==> {
            let draft = text.skip(name.start - 1);
            let end = name.end - (name.start - 1);
            &&& name.start >= 2
            &&& spec_is_message(text)
            &&& spec_is_command(draft)
            &&& spec_command_ends(draft, end) || spec_wide(text, name.end as int) > 0 && (forall|
                i: int,
            |
                1 <= i < end ==> !spec_space(#[trigger] draft[i]))
        },
        !spec_is_message(text) ==> spec_behind_space(text) is None,
        forall|lead: int| #[trigger]
            spec_is_command(text.skip(lead)) && 0 < lead < text.len() && (forall|i: int|
                0 <= i < lead ==> spec_space(#[trigger] text[i])) ==> (spec_behind_space(
                text,
            ) matches Some(name) && name.start == lead + 1),
{
    let slash = spec_blank_end(text, 0);
    lemma_sl4_every_draft_is_one_of_three(text);
    if let Some(name) = spec_behind_space(text) {
        let draft = text.skip(slash);
        let end = name.end - slash;
        lemma_next_blank(text, slash + 1);
        lemma_sl4_every_draft_is_one_of_three(draft);
        if spec_wide(text, name.end as int) == 0 {
            assert forall|i: int| 1 <= i < end implies !spec_separator(#[trigger] draft[i]) by {
                lemma_sl3_a_commands_name_ends_in_one_place(draft, end, end, draft[i]);
            }
            if end < draft.len() {
                lemma_sl3_a_commands_name_ends_in_one_place(draft, end, end, draft[end]);
            }
            lemma_sl3_where_a_name_ends(draft, end);
        }
    }
    assert forall|lead: int| #[trigger]
        spec_is_command(text.skip(lead)) && 0 < lead < text.len() && (forall|i: int|
            0 <= i < lead ==> spec_space(#[trigger] text[i])) implies (spec_behind_space(
        text,
    ) matches Some(name) && name.start == lead + 1) by {
        let draft = text.skip(lead);
        lemma_sl4_every_draft_is_one_of_three(draft);
        lemma_blank_ends_at(text, 0, lead);
    }
}

/// CL-22. A sigil, a letter, `:` and a letter.
pub(super) proof fn lemma_short_name(word: Seq<u8>, sigil: u8)
    requires
        word.len() == 4,
        word[0] == sigil,
        word[2] == b':',
        b'a' <= word[1] <= b'z',
        b'a' <= word[3] <= b'z',
    ensures
        delimited_ok(word, sigil),
{
    assert(localpart_ends(word, 2));
    lemma_short_server(word.subrange(3, 4));
}

} // verus!
