// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The attachment action: what kyubi does with an item before it may be
//! uploaded.
//!
//! Component 17 of [verification.md](../../../../docs/verification.md),
//! properties AT-9 and AT-10. Every upload goes through one processing step
//! ([privacy-and-security.md](../../../../docs/privacy-and-security.md#metadata-in-content)):
//! an image is re-encoded, or stripped by allow-list where re-encoding would
//! lose what the user asked to keep; audio has its tags removed; and what
//! kyubi cannot clean is sent only after the user confirmed what it holds,
//! or not at all. `kyubi-media` sniffs the item and parses it into the
//! inventory of [`super::Inventory`], then asks [`attachment_action`] which
//! of these it is to do, and does that and nothing else.
//!
//! The action is the plan. Whether the item may then be uploaded is
//! [`super::attachment_permit`]'s answer over the independent re-parse of
//! what the plan produced (AT-6). For an item the plan leaves as it is the
//! two agree (AT-10).
use super::{Inventory, MimeKey, Unstrippable};
#[cfg(verus_only)]
use super::{InventoryModel, spec_all_confirmed, spec_clean_or_confirmed};
use crate::egress::NetworkPolicy;
use vstd::prelude::*;

verus! {

/// AT-9. How kyubi can process a sniffed type: an image it can re-encode or
/// strip by allow-list; an image it reads only through the user's ffmpeg; a
/// video ffmpeg can copy without its metadata; audio whose tags it removes;
/// and everything it cannot rewrite.
pub closed spec fn spec_class(mime: Option<MimeKey>) -> Class {
    match mime {
        Some(MimeKey::Jpeg)
        | Some(MimeKey::Png)
        | Some(MimeKey::Webp)
        | Some(MimeKey::Gif) => Class::Raster,
        Some(MimeKey::Heic) | Some(MimeKey::Avif) => Class::Converted,
        Some(MimeKey::Mp4) | Some(MimeKey::QuickTime) => Class::Remuxed,
        Some(MimeKey::Ogg)
        | Some(MimeKey::Mp3)
        | Some(MimeKey::M4a)
        | Some(MimeKey::Flac)
        | Some(MimeKey::Wav) => Class::Tagged,
        Some(MimeKey::Webm)
        | Some(MimeKey::Pdf)
        | Some(MimeKey::Zip)
        | Some(MimeKey::Text)
        | None => Class::Opaque,
    }
}

/// AT-9. Whether kyubi may run the user's ffmpeg for an item: one is
/// configured or approved, and the account does not use Tor. ffmpeg is a
/// network client of its own, so it never runs for a `tor` or `tor-external`
/// account while Q107 is open.
pub closed spec fn spec_ffmpeg_usable(facts: ActionFacts) -> bool {
    facts.ffmpeg && !(facts.policy is Tor || facts.policy is TorExternal)
}

/// AT-9. What the processing step does to an item, if anything: `ReEncode`,
/// `Strip`, or nothing. With `privacy.attachments.strip` off nothing is
/// processed. A still image is re-encoded, or stripped by allow-list when
/// original quality is asked for and its parts could be read. An animated
/// image is stripped, since re-encoding would lose the animation. HEIC and
/// AVIF are re-encoded through ffmpeg, and MP4 and QuickTime video is
/// stripped through it, where ffmpeg may run. Audio is stripped of its tags.
/// Stripping needs the item's parts, so an item whose parse failed is never
/// stripped.
pub closed spec fn spec_processing(facts: ActionFacts, parse_ok: bool) -> Option<Action> {
    if !facts.strip {
        None
    } else {
        match spec_class(facts.mime) {
            Class::Raster => if facts.animated {
                if parse_ok {
                    Some(Action::Strip)
                } else {
                    None
                }
            } else if facts.original_quality && parse_ok {
                Some(Action::Strip)
            } else {
                Some(Action::ReEncode)
            },
            Class::Converted => if spec_ffmpeg_usable(facts) {
                Some(Action::ReEncode)
            } else {
                None
            },
            Class::Remuxed => if spec_ffmpeg_usable(facts) {
                Some(Action::Strip)
            } else {
                None
            },
            Class::Tagged => if parse_ok {
                Some(Action::Strip)
            } else {
                None
            },
            Class::Opaque => None,
        }
    }
}

/// AT-9, AT-10. What becomes of an item the processing step leaves as it
/// is, from what its parse found: refused when the parse failed; sent as it
/// is when the parse found nothing; and otherwise asked about, or refused
/// under `privacy.attachments.unstrippable = refuse`.
pub closed spec fn spec_unprocessed(
    inventory: InventoryModel,
    unstrippable: Unstrippable,
) -> Action {
    if !inventory.parse_ok {
        Action::Refuse
    } else if inventory.findings.len() == 0 {
        Action::AsIs
    } else if unstrippable is Ask {
        Action::Ask
    } else {
        Action::Refuse
    }
}

/// AT-9. The action: what the processing step does to the item, or, when it
/// does nothing, what becomes of the item as it is.
pub closed spec fn spec_action(facts: ActionFacts, inventory: InventoryModel) -> Action {
    match spec_processing(facts, inventory.parse_ok) {
        Some(action) => action,
        None => spec_unprocessed(inventory, facts.unstrippable),
    }
}

/// How kyubi can process a sniffed type.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// A JPEG, PNG, WebP or GIF image: kyubi decodes and re-encodes it, or
    /// strips it by allow-list.
    Raster,
    /// A HEIC or AVIF image: kyubi bundles no decoder, and the user's ffmpeg
    /// converts it before the image pipeline (D51, D637).
    Converted,
    /// An MP4 or `QuickTime` video: the user's ffmpeg copies its streams
    /// without the metadata.
    Remuxed,
    /// An audio file whose tags can be removed.
    Tagged,
    /// Everything kyubi does not rewrite: `WebM` video, documents, archives,
    /// plain text and every type without an entry on the allow-list.
    Opaque,
}

/// What kyubi does with an item before it may be uploaded.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Decode the image, apply its orientation, convert it to sRGB and
    /// encode it again, so that the output holds pixels and nothing else.
    ReEncode,
    /// Keep the encoded item and remove its metadata: by the keep lists for
    /// an image, by tag removal for audio, through ffmpeg for a video.
    Strip,
    /// Leave the item as it is and upload it: its parse found nothing.
    AsIs,
    /// Leave the item as it is and ask the user to confirm each thing its
    /// parse found before it is uploaded.
    Ask,
    /// Do not upload the item.
    Refuse,
}

/// What decides an item's action, beside what its parse found.
#[derive(Clone, Copy)]
pub struct ActionFacts {
    /// The item's sniffed type on the allow-list, or `None` when it has no
    /// entry.
    pub mime: Option<MimeKey>,
    /// Whether the item is an image with more than one frame.
    pub animated: bool,
    /// The resolved `privacy.attachments.strip`.
    pub strip: bool,
    /// Whether original quality is asked for: the resolved
    /// `privacy.attachments.original_quality`, or the review panel's toggle
    /// for this send.
    pub original_quality: bool,
    /// The resolved `privacy.attachments.unstrippable`.
    pub unstrippable: Unstrippable,
    /// Whether there is an ffmpeg kyubi may run: the one
    /// `privacy.attachments.ffmpeg_path` names, or one on `PATH` the user
    /// approved.
    pub ffmpeg: bool,
    /// The network policy of the account that uploads.
    pub policy: NetworkPolicy,
}

/// How kyubi can process a sniffed type.
fn class_of(mime: Option<MimeKey>) -> (class: Class)
    ensures
        class == spec_class(mime),
{
    match mime {
        Some(key) => match key {
            MimeKey::Jpeg | MimeKey::Png | MimeKey::Webp | MimeKey::Gif => Class::Raster,
            MimeKey::Heic | MimeKey::Avif => Class::Converted,
            MimeKey::Mp4 | MimeKey::QuickTime => Class::Remuxed,
            MimeKey::Ogg
            | MimeKey::Mp3
            | MimeKey::M4a
            | MimeKey::Flac
            | MimeKey::Wav => Class::Tagged,
            MimeKey::Webm | MimeKey::Pdf | MimeKey::Zip | MimeKey::Text => Class::Opaque,
        },
        None => Class::Opaque,
    }
}

/// Decides what kyubi does with an item before it may be uploaded.
/// `inventory` is what `kyubi-media`'s parse of the item as the user gave
/// it found.
///
/// - AT-9: with `privacy.attachments.strip` on, a still JPEG, PNG, WebP or
///   GIF is re-encoded, or stripped when original quality is asked for and
///   its parts could be read; an animated one is stripped; a HEIC or AVIF
///   image is re-encoded and an MP4 or `QuickTime` video stripped where there
///   is an ffmpeg and the account does not use Tor; audio is stripped.
///   Nothing is stripped whose parse failed. Everything else, and every
///   item while the setting is off, is left as it is.
/// - AT-10: an item left as it is gets `Refuse` when its parse failed,
///   `AsIs` when the parse found nothing, and otherwise `Ask`, or `Refuse`
///   under `privacy.attachments.unstrippable = refuse`: the answers
///   [`super::attachment_permit`] gives for the same inventory.
/// - AT-8: no precondition, no panic.
pub fn attachment_action(facts: ActionFacts, inventory: &Inventory) -> (action: Action)
    ensures
        action == spec_action(facts, inventory@),
        // AT-9. An item is processed exactly when the processing step has
        // something to do.
        action is ReEncode || action is Strip <==> spec_processing(
            facts,
            inventory@.parse_ok,
        ) is Some,
        !facts.strip ==> !(action is ReEncode || action is Strip),
        // AT-10. An item left as it is, by what its parse found.
        action is AsIs ==> inventory@.parse_ok && inventory@.findings.len() == 0,
        action is Ask ==> inventory@.parse_ok && inventory@.findings.len() > 0
            && facts.unstrippable is Ask,
        action is Refuse ==> !inventory@.parse_ok || (inventory@.findings.len() > 0
            && facts.unstrippable is Refuse),
{
    let ffmpeg_usable = facts.ffmpeg
        && !matches!(
        facts.policy,
        NetworkPolicy::Tor | NetworkPolicy::TorExternal
    );
    let parse_ok = inventory.parse_ok;
    let processing = if facts.strip {
        match class_of(facts.mime) {
            Class::Raster => if facts.animated {
                if parse_ok {
                    Some(Action::Strip)
                } else {
                    None
                }
            } else if facts.original_quality && parse_ok {
                Some(Action::Strip)
            } else {
                Some(Action::ReEncode)
            },
            Class::Converted => if ffmpeg_usable {
                Some(Action::ReEncode)
            } else {
                None
            },
            Class::Remuxed => if ffmpeg_usable {
                Some(Action::Strip)
            } else {
                None
            },
            Class::Tagged => if parse_ok {
                Some(Action::Strip)
            } else {
                None
            },
            Class::Opaque => None,
        }
    } else {
        None
    };
    match processing {
        Some(action) => action,
        None => if !parse_ok {
            Action::Refuse
        } else if inventory.findings.is_empty() {
            Action::AsIs
        } else {
            match facts.unstrippable {
                Unstrippable::Ask => Action::Ask,
                Unstrippable::Refuse => Action::Refuse,
            }
        },
    }
}

/// AT-9. What is processed, type by type. With `privacy.attachments.strip`
/// off nothing is. With it on: a still raster image is always processed,
/// re-encoded unless original quality is asked for and its parts were read;
/// an animated one is stripped or left; ffmpeg's two uses need an ffmpeg
/// and an account that does not use Tor; audio is stripped; and nothing
/// else is touched. Only an item whose parse succeeded is ever stripped by
/// kyubi's own code.
pub proof fn lemma_at9_what_is_processed(facts: ActionFacts, parse_ok: bool)
    ensures
        !facts.strip ==> spec_processing(facts, parse_ok) is None,
        facts.strip && spec_class(facts.mime) is Raster && !facts.animated ==> spec_processing(
            facts,
            parse_ok,
        ) == Some(
            if facts.original_quality && parse_ok {
                Action::Strip
            } else {
                Action::ReEncode
            },
        ),
        facts.strip && spec_class(facts.mime) is Raster && facts.animated ==> spec_processing(
            facts,
            parse_ok,
        ) == if parse_ok {
            Some(Action::Strip)
        } else {
            None::<Action>
        },
        spec_class(facts.mime) is Converted || spec_class(facts.mime) is Remuxed ==> (
        spec_processing(facts, parse_ok) is Some <==> facts.strip && facts.ffmpeg && !(
        facts.policy is Tor || facts.policy is TorExternal)),
        spec_class(facts.mime) is Converted && spec_processing(facts, parse_ok) is Some
            ==> spec_processing(facts, parse_ok) == Some(Action::ReEncode),
        spec_class(facts.mime) is Remuxed && spec_processing(facts, parse_ok) is Some
            ==> spec_processing(facts, parse_ok) == Some(Action::Strip),
        spec_class(facts.mime) is Tagged ==> spec_processing(facts, parse_ok) == if facts.strip
            && parse_ok {
            Some(Action::Strip)
        } else {
            None::<Action>
        },
        spec_class(facts.mime) is Opaque ==> spec_processing(facts, parse_ok) is None,
        spec_processing(facts, parse_ok) matches Some(action) ==> action is ReEncode
            || action is Strip,
        spec_processing(facts, parse_ok) == Some(Action::Strip) && (spec_class(facts.mime) is Raster
            || spec_class(facts.mime) is Tagged) ==> parse_ok,
        spec_class(facts.mime) is Raster <==> facts.mime == Some(MimeKey::Jpeg) || facts.mime
            == Some(MimeKey::Png) || facts.mime == Some(MimeKey::Webp) || facts.mime == Some(
            MimeKey::Gif,
        ),
        spec_class(None) is Opaque,
{
}

/// AT-9. The action of each sniffed type, named one by one, without the
/// class it falls in. With `privacy.attachments.strip` on:
///
/// - a still JPEG, PNG, WebP or GIF is re-encoded when original quality is
///   not asked for, and stripped when it is and its parts were read; an
///   animated one is stripped when its parts were read;
/// - HEIC and AVIF are re-encoded, and MP4 and `QuickTime` stripped, exactly
///   where there is an ffmpeg and the account connects directly or through a
///   proxy;
/// - Ogg, MP3, M4A, FLAC and WAV are stripped when their parts were read;
/// - `WebM`, PDF, ZIP, plain text and a type without an entry are never
///   touched.
pub proof fn lemma_at9_the_action_of_each_type(facts: ActionFacts, inventory: InventoryModel)
    requires
        facts.strip,
    ensures
        ({
            let action = spec_action(facts, inventory);
            let read = inventory.parse_ok;
            let ffmpeg = facts.ffmpeg && (facts.policy is Direct || facts.policy is Proxy);
            match facts.mime {
                Some(MimeKey::Jpeg)
                | Some(MimeKey::Png)
                | Some(MimeKey::Webp)
                | Some(MimeKey::Gif) => {
                    &&& !facts.animated && !facts.original_quality ==> action is ReEncode
                    &&& !facts.animated && facts.original_quality && read ==> action is Strip
                    &&& !facts.animated && facts.original_quality && !read ==> action is ReEncode
                    &&& facts.animated && read ==> action is Strip
                    &&& facts.animated && !read ==> action is Refuse
                },
                Some(MimeKey::Heic) | Some(MimeKey::Avif) => {
                    &&& action is ReEncode <==> ffmpeg
                    &&& !(action is Strip)
                },
                Some(MimeKey::Mp4) | Some(MimeKey::QuickTime) => {
                    &&& action is Strip <==> ffmpeg
                    &&& !(action is ReEncode)
                },
                Some(MimeKey::Ogg)
                | Some(MimeKey::Mp3)
                | Some(MimeKey::M4a)
                | Some(MimeKey::Flac)
                | Some(MimeKey::Wav) => if read {
                    action is Strip
                } else {
                    action is Refuse
                },
                Some(MimeKey::Webm)
                | Some(MimeKey::Pdf)
                | Some(MimeKey::Zip)
                | Some(MimeKey::Text)
                | None => !(action is ReEncode) && !(action is Strip),
            }
        }),
{
}

/// AT-10. The action of an item left as it is agrees with the permit. The
/// item is uploaded with the inventory its parse gave, so what
/// [`super::attachment_permit`] will answer is known when the action is
/// decided: `Refuse` means no permit whatever the user confirms; `AsIs`
/// means a permit without any confirmation; and `Ask` means a permit
/// exactly when every finding is confirmed.
pub proof fn lemma_at10_an_unprocessed_item_gets_the_permits_answer(
    facts: ActionFacts,
    inventory: InventoryModel,
    confirmed: Seq<u64>,
)
    requires
        spec_processing(facts, inventory.parse_ok) is None,
    ensures
        spec_action(facts, inventory) is Refuse ==> !spec_clean_or_confirmed(
            inventory,
            confirmed,
            facts.unstrippable,
        ),
        spec_action(facts, inventory) is AsIs ==> spec_clean_or_confirmed(
            inventory,
            confirmed,
            facts.unstrippable,
        ) && spec_clean_or_confirmed(inventory, Seq::<u64>::empty(), facts.unstrippable),
        spec_action(facts, inventory) is Ask ==> (spec_clean_or_confirmed(
            inventory,
            confirmed,
            facts.unstrippable,
        ) <==> spec_all_confirmed(inventory.findings, confirmed)),
        spec_action(facts, inventory) is Ask ==> inventory.findings.len() > 0
            && !spec_clean_or_confirmed(inventory, Seq::<u64>::empty(), facts.unstrippable),
        spec_action(facts, inventory) is AsIs || spec_action(facts, inventory) is Ask
            || spec_action(facts, inventory) is Refuse,
{
    if inventory.findings.len() > 0 {
        // The first finding is confirmed by no empty list.
        assert(!super::spec_confirmed(Seq::<u64>::empty(), inventory.findings[0].id));
    }
}

} // verus!
