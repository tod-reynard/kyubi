// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The attachment action: what kyubi does with an item before it may be
//! uploaded.
//!
//! Component 17 of [verification.md](../../../../docs/verification.md),
//! properties AT-9, AT-10 and AT-31. Every upload goes through one processing step
//! ([privacy-and-security.md](../../../../docs/privacy-and-security.md#metadata-in-content)):
//! an image is re-encoded, or stripped by allow-list where re-encoding would
//! lose what the user asked to keep; audio and video are cleaned; and what
//! kyubi cannot clean is sent only after the user confirmed what it holds,
//! or not at all. `kyubi-media` sniffs the item and parses it into the
//! inventory of [`super::Inventory`], then asks [`attachment_action`] which
//! of these it is to do, and does that and nothing else.
//!
//! The action is the plan. Whether the item may then be uploaded is
//! [`super::attachment_permit`]'s answer over the independent re-parse of
//! what the plan produced (AT-6). For an item the plan leaves as it is the
//! two agree (AT-10). A video is never left as it is without a question: one
//! in which nothing was found is refused, since none of kyubi's parsers sees
//! everything a video can hold (AT-31, AT-30).
use super::{Inventory, MimeKey, Unstrippable};
#[cfg(verus_only)]
use super::{InventoryModel, Sniffed, spec_all_confirmed, spec_permitted, spec_video_type};
use vstd::prelude::*;

verus! {

/// AT-9. How kyubi can process a sniffed type: an image it can re-encode or
/// strip by allow-list; an image that a confined process has to decode; an SVG,
/// which such a process draws and whose parts it cleans too; audio and video,
/// whose parts it cleans; and everything it cannot rewrite.
pub closed spec fn spec_class(mime: Option<MimeKey>) -> Class {
    match mime {
        Some(MimeKey::Jpeg)
        | Some(MimeKey::Png)
        | Some(MimeKey::Webp)
        | Some(MimeKey::Gif) => Class::Raster,
        Some(MimeKey::Heic) | Some(MimeKey::Avif) => Class::Converted,
        Some(MimeKey::Svg) => Class::Drawn,
        Some(MimeKey::Mp4)
        | Some(MimeKey::QuickTime)
        | Some(MimeKey::Ogg)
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

/// AT-9. What the processing step does to an item, if anything: `ReEncode`,
/// `Strip`, or nothing. With `privacy.attachments.strip` off nothing is
/// processed. A still image is re-encoded, or stripped by allow-list when
/// original quality is asked for and its parts could be read. An animated
/// image is stripped, since re-encoding would lose the animation. HEIC and
/// AVIF are re-encoded where there is something that decodes them, and left as
/// they are where they move. An SVG becomes a picture where there are pixels of
/// it and original quality is not asked for, and is stripped by its keep list
/// (SG-1 to SG-5) otherwise, moving or not. Audio, and MP4 and QuickTime video, are stripped by the keep lists. Stripping needs the
/// item's parts, so an item whose parse failed is never stripped.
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
            Class::Converted => if facts.decoder && !facts.animated {
                Some(Action::ReEncode)
            } else {
                None
            },
            Class::Drawn => if !facts.original_quality && facts.decoder {
                Some(Action::ReEncode)
            } else if parse_ok {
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

/// AT-9, AT-10, AT-31. What becomes of an item the processing step leaves
/// as it is, from its sniffed type and what its parse found: refused when
/// the parse failed; when the parse found nothing, sent as it is, but
/// refused when it is a video (AT-31); and otherwise asked about, or
/// refused under `privacy.attachments.unstrippable = refuse`.
pub closed spec fn spec_unprocessed(
    mime: Option<MimeKey>,
    inventory: InventoryModel,
    unstrippable: Unstrippable,
) -> Action {
    if !inventory.parse_ok {
        Action::Refuse
    } else if inventory.findings.len() == 0 {
        if spec_video_type(mime) {
            Action::Refuse
        } else {
            Action::AsIs
        }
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
        None => spec_unprocessed(facts.mime, inventory, facts.unstrippable),
    }
}

/// How kyubi can process a sniffed type.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// A JPEG, PNG, WebP or GIF image: kyubi decodes and re-encodes it, or
    /// strips it by allow-list.
    Raster,
    /// A HEIC or AVIF image: a confined process decodes it before the image
    /// pipeline (D856).
    Converted,
    /// An SVG: a confined process draws it, and the picture of it is sent; or
    /// it is stripped by the keep list of its elements, attributes and style
    /// properties (D1375).
    Drawn,
    /// An audio file, or an MP4 or `QuickTime` video, cleaned by the keep lists
    /// of its parts.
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
    /// Keep the encoded item and remove its metadata by the keep lists.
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
    /// Whether the item is an image with more than one frame. It counts for
    /// nothing of an SVG, whose animation is not drawn and not kept.
    pub animated: bool,
    /// The resolved `privacy.attachments.strip`.
    pub strip: bool,
    /// Whether original quality is asked for: the resolved
    /// `privacy.attachments.original_quality`, or the review panel's toggle
    /// for this send.
    pub original_quality: bool,
    /// The resolved `privacy.attachments.unstrippable`.
    pub unstrippable: Unstrippable,
    /// Whether there is something that decodes HEIC and AVIF: the confined
    /// process of D856, which can reach no network. Of an SVG: whether there
    /// are pixels of this one, so whether that process drew it. One that was
    /// too large, too slow or refused has none (D1375).
    pub decoder: bool,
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
            MimeKey::Svg => Class::Drawn,
            MimeKey::Mp4
            | MimeKey::QuickTime
            | MimeKey::Ogg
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
///   image is re-encoded where there is something that decodes it; an SVG is
///   re-encoded where there are pixels of it and original quality is not asked
///   for, and else stripped when its parts could be read; audio and
///   an MP4 or `QuickTime` video are stripped, for every account. Nothing is
///   stripped whose parse failed. Everything else, and every item while the
///   setting is off, is left as it is.
/// - AT-10: an item left as it is gets `Refuse` when its parse failed,
///   `AsIs` when the parse found nothing, and otherwise `Ask`, or `Refuse`
///   under `privacy.attachments.unstrippable = refuse`: the answers
///   [`super::attachment_permit`] gives for the same inventory.
/// - AT-31 (since the owner's answer to Q161): a video (MP4, `WebM`,
///   `QuickTime`) is never `AsIs` and never re-encoded: it is stripped
///   by the keep lists, asked about, or refused. One left as it is whose
///   parse found nothing is `Refuse`, as the permit refuses it (AT-30).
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
        action is AsIs ==> inventory@.parse_ok && inventory@.findings.len() == 0 && !(facts.mime
            == Some(MimeKey::Mp4) || facts.mime == Some(MimeKey::Webm) || facts.mime == Some(
            MimeKey::QuickTime,
        )),
        action is Ask ==> inventory@.parse_ok && inventory@.findings.len() > 0
            && facts.unstrippable is Ask,
        action is Refuse ==> !inventory@.parse_ok || (inventory@.findings.len() > 0
            && facts.unstrippable is Refuse) || (inventory@.findings.len() == 0 && (facts.mime
            == Some(MimeKey::Mp4) || facts.mime == Some(MimeKey::Webm) || facts.mime == Some(
            MimeKey::QuickTime,
        ))),
        // AT-31. A video is stripped, asked about or refused: never sent
        // as it is without a question, and never re-encoded.
        facts.mime == Some(MimeKey::Mp4) || facts.mime == Some(MimeKey::Webm) || facts.mime == Some(
            MimeKey::QuickTime,
        ) ==> action is Strip || action is Ask || action is Refuse,
{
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
            Class::Converted => if facts.decoder && !facts.animated {
                Some(Action::ReEncode)
            } else {
                None
            },
            Class::Drawn => if !facts.original_quality && facts.decoder {
                Some(Action::ReEncode)
            } else if parse_ok {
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
            match facts.mime {
                Some(MimeKey::Mp4 | MimeKey::Webm | MimeKey::QuickTime) => Action::Refuse,
                _ => Action::AsIs,
            }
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
/// an animated one is stripped or left; HEIC and AVIF need something that
/// decodes them, and to be still; an SVG becomes a picture where it was drawn
/// and original quality is not asked for, and is stripped where it was read
/// otherwise; audio and video are stripped; and nothing else is touched.
/// Only an item whose parse succeeded is ever stripped.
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
        spec_class(facts.mime) is Converted ==> (spec_processing(facts, parse_ok) is Some
            <==> facts.strip && facts.decoder && !facts.animated),
        spec_class(facts.mime) is Converted && spec_processing(facts, parse_ok) is Some
            ==> spec_processing(facts, parse_ok) == Some(Action::ReEncode),
        spec_class(facts.mime) is Drawn ==> spec_processing(facts, parse_ok) == if !facts.strip {
            None::<Action>
        } else if facts.decoder && !facts.original_quality {
            Some(Action::ReEncode)
        } else if parse_ok {
            Some(Action::Strip)
        } else {
            None::<Action>
        },
        spec_class(facts.mime) is Tagged ==> spec_processing(facts, parse_ok) == if facts.strip
            && parse_ok {
            Some(Action::Strip)
        } else {
            None::<Action>
        },
        spec_class(facts.mime) is Opaque ==> spec_processing(facts, parse_ok) is None,
        spec_processing(facts, parse_ok) matches Some(action) ==> action is ReEncode
            || action is Strip,
        spec_processing(facts, parse_ok) == Some(Action::Strip) ==> parse_ok,
        spec_class(facts.mime) is Raster <==> facts.mime == Some(MimeKey::Jpeg) || facts.mime
            == Some(MimeKey::Png) || facts.mime == Some(MimeKey::Webp) || facts.mime == Some(
            MimeKey::Gif,
        ),
        spec_class(facts.mime) is Drawn <==> facts.mime == Some(MimeKey::Svg),
        spec_class(None) is Opaque,
{
}

/// AT-9. The action of each sniffed type, named one by one, without the
/// class it falls in. With `privacy.attachments.strip` on:
///
/// - a still JPEG, PNG, WebP or GIF is re-encoded when original quality is
///   not asked for, and stripped when it is and its parts were read; an
///   animated one is stripped when its parts were read;
/// - HEIC and AVIF are re-encoded exactly where there is something that
///   decodes them and they are still, and never stripped;
/// - an SVG is re-encoded exactly where it was drawn and original quality is
///   not asked for; otherwise it is stripped when its parts were read and
///   refused when not; whether it is said to move counts for nothing;
/// - Ogg, MP3, M4A, FLAC, WAV, MP4 and `QuickTime` are stripped when their
///   parts were read;
/// - `WebM`, PDF, ZIP, plain text and a type without an entry are never
///   touched.
pub proof fn lemma_at9_the_action_of_each_type(facts: ActionFacts, inventory: InventoryModel)
    requires
        facts.strip,
    ensures
        ({
            let action = spec_action(facts, inventory);
            let read = inventory.parse_ok;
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
                    &&& action is ReEncode <==> facts.decoder && !facts.animated
                    &&& !(action is Strip)
                },
                Some(MimeKey::Svg) => {
                    &&& action is ReEncode <==> facts.decoder && !facts.original_quality
                    &&& action is Strip <==> read && (facts.original_quality || !facts.decoder)
                    &&& action is Refuse <==> !read && (facts.original_quality || !facts.decoder)
                },
                Some(MimeKey::Mp4)
                | Some(MimeKey::QuickTime)
                | Some(MimeKey::Ogg)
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

/// AT-10, as it stands since AT-30 and AT-31. The action of an item left
/// as it is agrees with the permit. The item is uploaded with the
/// inventory its parse gave, so what [`super::attachment_permit`] will
/// answer is known when the action is decided: `Refuse` means no permit
/// whatever the user confirms; `AsIs` means a permit without any
/// confirmation; and `Ask` means a permit exactly when every finding is
/// confirmed. `sniffed` is the type the permit is asked with: the same
/// sniffed type as the action's, and a stem of `Video` only for a video
/// type, as `kyubi-media`'s sniff gives it.
pub proof fn lemma_at10_an_unprocessed_item_gets_the_permits_answer(
    facts: ActionFacts,
    sniffed: Sniffed,
    inventory: InventoryModel,
    confirmed: Seq<u64>,
)
    requires
        spec_processing(facts, inventory.parse_ok) is None,
        sniffed.mime == facts.mime,
        sniffed.stem is Video ==> spec_video_type(facts.mime),
    ensures
        spec_action(facts, inventory) is Refuse ==> !spec_permitted(
            sniffed,
            inventory,
            confirmed,
            facts.unstrippable,
        ),
        spec_action(facts, inventory) is AsIs ==> spec_permitted(
            sniffed,
            inventory,
            confirmed,
            facts.unstrippable,
        ) && spec_permitted(sniffed, inventory, Seq::<u64>::empty(), facts.unstrippable),
        spec_action(facts, inventory) is Ask ==> (spec_permitted(
            sniffed,
            inventory,
            confirmed,
            facts.unstrippable,
        ) <==> spec_all_confirmed(inventory.findings, confirmed)),
        spec_action(facts, inventory) is Ask ==> inventory.findings.len() > 0 && !spec_permitted(
            sniffed,
            inventory,
            Seq::<u64>::empty(),
            facts.unstrippable,
        ),
        spec_action(facts, inventory) is AsIs || spec_action(facts, inventory) is Ask
            || spec_action(facts, inventory) is Refuse,
{
    if inventory.findings.len() > 0 {
        // The first finding is confirmed by no empty list.
        assert(!super::spec_confirmed(Seq::<u64>::empty(), inventory.findings[0].id));
    }
}

/// AT-31. A video is never sent as it is without a question, and never
/// re-encoded. Whatever the settings, the action of an MP4, a `WebM` or a
/// `QuickTime` item is `Strip`, `Ask` or `Refuse`; it is `Ask` only when
/// its parse found something; and one the step leaves as it is whose
/// parse found nothing is refused. Every other type is decided as before:
/// such an item is `AsIs` exactly when the step leaves it and its parse
/// found nothing. In values: a clean `WebM` clip is refused, and so are a
/// clean MP4 and a clean `QuickTime` video while
/// `privacy.attachments.strip` is off; with it on an MP4 whose parts were
/// read is stripped; a clean PDF is sent as it is.
pub proof fn lemma_at31_a_video_is_never_sent_as_it_is(
    facts: ActionFacts,
    inventory: InventoryModel,
)
    ensures
        spec_video_type(facts.mime) <==> facts.mime == Some(MimeKey::Mp4) || facts.mime == Some(
            MimeKey::Webm,
        ) || facts.mime == Some(MimeKey::QuickTime),
        spec_video_type(facts.mime) ==> spec_action(facts, inventory) is Strip || spec_action(
            facts,
            inventory,
        ) is Ask || spec_action(facts, inventory) is Refuse,
        spec_video_type(facts.mime) && spec_action(facts, inventory) is Ask ==> inventory.parse_ok
            && inventory.findings.len() > 0 && facts.unstrippable is Ask,
        spec_video_type(facts.mime) && spec_processing(facts, inventory.parse_ok) is None
            && inventory.findings.len() == 0 ==> spec_action(facts, inventory) is Refuse,
        !spec_video_type(facts.mime) ==> (spec_action(facts, inventory) is AsIs
            <==> spec_processing(facts, inventory.parse_ok) is None && inventory.parse_ok
            && inventory.findings.len() == 0),
        facts.mime == Some(MimeKey::Webm) && inventory.parse_ok && inventory.findings.len() == 0
            ==> spec_action(facts, inventory) is Refuse,
        facts.mime == Some(MimeKey::Mp4) && !facts.strip && inventory.parse_ok
            && inventory.findings.len() == 0 ==> spec_action(facts, inventory) is Refuse,
        facts.mime == Some(MimeKey::QuickTime) && !facts.strip && inventory.parse_ok
            && inventory.findings.len() == 0 ==> spec_action(facts, inventory) is Refuse,
        facts.mime == Some(MimeKey::Mp4) && facts.strip && inventory.parse_ok ==> spec_action(
            facts,
            inventory,
        ) is Strip,
        facts.mime == Some(MimeKey::Pdf) && inventory.parse_ok && inventory.findings.len() == 0
            ==> spec_action(facts, inventory) is AsIs,
{
}

} // verus!
