# Plan: media in the timeline

Status: **proposed** (researched 2026-12-18), except the image previews
of §1, which are built in a first form since 2026-12-22
([D190](../architecture.md#decision-records),
[ui-and-keyboard.md](../ui-and-keyboard.md#image-previews)): no
animation, and the server's thumbnail always at 800×600; and, since the
same day, saving (§3, [D300](../architecture.md#decision-records)) and
the viewer for images (§6, [D301](../architecture.md#decision-records)),
which [ui-and-keyboard.md](../ui-and-keyboard.md#files-in-messages)
describes as built. Where this plan differs, they decide: a save is
shown on its message and not as a transfer, and the viewer steps through
what its panel has loaded. No other code depends on this plan. It is the
first step of the TODO item "Write the media design" under
[Planned features and exploratory plans](../../TODO.md#planned-features-and-exploratory-plans):
once the owner answers its questions, the design moves into a design
document linked from
[architecture.md's requirements table](../architecture.md#requirements).
Its open questions are Q349 to Q355 in
[open-questions.md](../open-questions.md#for-the-user).

Terminology follows the [glossary](../architecture.md#glossary):
**panel**, **tab group**, **dock**, **row**, **context**, **action**.

## Problem

Kyubi draws no media but avatars (TODO.md, "Images in the timeline, at
least as previews", 2026-12-18). The owner listed on 2026-12-18 what the
media design must cover:

1. image previews in the timeline;
2. video previews;
3. downloads;
4. blurring and spoilers as a scoped setting: always show, always blur,
   or honour what the sender set;
5. galleries, and runs of consecutive uploads laid out as one gallery
   using both the panel's width and its height;
6. a per-room media browser, as its own panel or in the panel's sidebar
   in place of the member list.

What already binds it:

- **Every fetch asks the core.** `kyubi_core::egress::media_loads`
  (EG-24, EG-27;
  [verification.md](../verification.md#previews-and-media)) decides from
  `privacy.media.autoload`, the homeserver's `m.media_preview_config`,
  the account's membership, whether the item's server is the account's
  own (`privacy.media.autoload_other_servers`, Q160 and D78) and the
  user's click. Every avatar asks it since 2026-12-16. Media must too.
- **One route.** Media is fetched only through the account's own
  `matrix_sdk::Client`, on authenticated media endpoints, and reaches
  GPUI as bytes (`ImageSource::Image` or `Render`), never as a URL
  ([privacy-and-security.md](../privacy-and-security.md#matrix-leak-controls);
  [gpui.md](../implementation/gpui.md#images)). Inventory row 3 covers
  it, CDN redirects included.
- **Decoding off the UI thread** and reserved boxes when `info.w` and
  `info.h` are known
  ([Late media and remeasuring](../ui-and-keyboard.md#late-media-and-remeasuring)).
  Whether GPUI frees a decoded image when its panel closes is
  [Q59](../open-questions.md#settled-by-a-test-or-prototype).
- **Actions for everything** (D25), and **logic in the core** (D15).
- `enter` / `o` on a selected row already means "open: the media viewer"
  ([Timeline keys](../ui-and-keyboard.md#timeline)), and the media
  viewer is already listed as an overlay
  ([gpui.md](../implementation/gpui.md)); neither is built.

## The protocol as of 2026-12-18

Read on 2026-12-18 in the spec's sources, the MSC pull requests and the
locked crates.

| Feature | Where it stands | Fields | In the locked crates |
|---|---|---|---|
| Thumbnails sent with an event | In the spec since before v1.0 | `info.thumbnail_url` (unencrypted) or `info.thumbnail_file` (encrypted), `info.thumbnail_info`, on `m.image` and `m.video` | ruma 0.18 / ruma-events 0.36: yes |
| Server thumbnails | Authenticated `GET /_matrix/client/v1/media/thumbnail/{serverName}/{mediaId}` since v1.11 (MSC3916), `method` `crop` or `scale`, `animated` since v1.11 (MSC2705); download and thumbnail may answer a 307 or 308 to a CDN ([authed-content-repo.yaml](https://raw.githubusercontent.com/matrix-org/matrix-spec/main/data/api/client-server/authed-content-repo.yaml)) | the endpoint's query | `Media::get_thumbnail` with `MediaThumbnailSettings { method, width, height, animated }` (matrix-sdk 0.20.0, `media.rs`) |
| What servers thumbnail | The spec says a server "SHOULD be able to supply thumbnails for uploaded images and videos" and leaves the types unspecified ([content_repo.md](https://raw.githubusercontent.com/matrix-org/matrix-spec/main/content/client-server-api/modules/content_repo.md)). Synapse thumbnails jpeg, png, webp and gif only (`THUMBNAIL_SUPPORTED_MEDIA_FORMAT_MAP`, search snippet). No server can thumbnail encrypted media | | |
| Captions | v1.10 (MSC2530): `filename` beside `body`; when they differ, `body` is the caption | `filename`, `format`, `formatted_body` | yes |
| `is_animated` | v1.18 (MSC4230), on `m.image` and `m.sticker`; receivers "SHOULD NOT trust" it | `info.is_animated` | not checked |
| Media preview configuration | **Released in v1.20 on 2026-12-17** (MSC4278; [release notes](https://github.com/matrix-org/matrix-spec/releases/tag/v1.20)). Clients "SHOULD" offer a per-item reveal and hide and "MUST" remember it | `m.media_preview_config` in account data | kyubi reads it already (configuration.md) |
| BlurHash | MSC2448, open, `needs-implementation`, in no spec ([PR 2448](https://github.com/matrix-org/matrix-spec-proposals/pull/2448)) | unstable `xyz.amorgan.blurhash` in `info` (Cinny, Nheko, Fractal send or read it) | behind ruma's `unstable-msc2448`, which kyubi does not enable |
| Media spoilers | **MSC4193 "Spoilers on Media"**, open, no FCP proposed, labelled `implementation-needs-checking` ([PR 4193](https://github.com/matrix-org/matrix-spec-proposals/pull/4193), read 2026-12-18) | proposed stable `m.spoiler: { reason? }`; deployed as two flat keys, `page.codeberg.everypizza.msc4193.spoiler: true` and `page.codeberg.everypizza.msc4193.spoiler.reason` ([Cinny PR 2212's diff](https://github.com/cinnyapp/cinny/pull/2212)); a reviewer asked on 2026-12-16 whether the reason should be nested | no field; matrix-sdk's `extra_content` on an attachment can carry one |
| Content warnings | **MSC3725**, open, `needs-implementation`, built on extensible events (MSC1767) ([PR 3725](https://github.com/matrix-org/matrix-spec-proposals/pull/3725)) | `m.content_warning: { type?, description? }`, types `m.spoiler`, `m.nsfw`, `m.graphic`, `m.medical`; unstable `town.robin.msc3725.content_warning` | none |
| Galleries | **MSC4274** "Inline media galleries via msgtypes", open, `needs-implementation` ([PR 4274](https://github.com/matrix-org/matrix-spec-proposals/pull/4274)); it leaves grouping consecutive single uploads to clients. A rival, MSC4475 (inline MXC links), opened 2026-05-19 | `msgtype: m.gallery` (unstable `dm.filament.gallery`), a joint caption and an ordered `itemtypes` list of image, video, audio and file items | `GalleryMessageEventContent` behind ruma's `unstable-msc4274` and matrix-sdk's feature of the same name; kyubi enables neither |
| A room's media | No MSC lists a room's media. `/messages` with `contains_url` sees nothing in an encrypted room. matrix-sdk-ui filters a timeline client-side (`TimelineBuilder::event_filter`, read in 0.20.0's `timeline/builder.rs`), which is how Element X's media browser works ([matrix-rust-sdk PR 4365](https://github.com/matrix-org/matrix-rust-sdk/pull/4365), merged 2024-12-04) | | yes |

MSC3286 ("Media spoilers") was closed in 2022 in favour of MSC3725.
MSC4454 deprecates the text-spoiler fallback and does not touch media.
The deployed MSC4193 shape and its proposed stable shape differ, so a
client that honours spoilers today reads the flat unstable keys.

## What other clients do

| Client | Previews and hiding | Spoilers | Galleries and runs | Media browser |
|---|---|---|---|---|
| Element Web and Desktop | "Show media in timeline": Always, In private rooms, Never, stored through MSC4278 (1.11.100, 2025-05-06); hide an image again after showing it; own media not hidden (1.11.111) ([CHANGELOG](https://github.com/element-hq/element-web/blob/v1.12.3/CHANGELOG.md)) | MSC4193 not implemented until FCP, except behind labs ([issue 30466](https://github.com/element-hq/element-web/issues/30466)) | none; MSC4274 galleries draw blank; "Gallery Message Support" open since 2026-11-09 ([issue 35747](https://github.com/element-hq/element-web/issues/35747)) | the right panel's "Files" list; in encrypted rooms only on Desktop through the Seshat index |
| Element X | the same MSC4278 setting | no evidence found | MSC4274 drawn as a grid (iOS 26.08.0, 2026-07-28); sending behind a flag, 60 items; Android in labs. Designer's spec: 4 px gaps, 6 px corner radius, layouts for 1, 2, 3, 4, 5 and more with a "+N" overflow ([PR 6519](https://github.com/element-hq/element-x-android/pull/6519)) | "Media and files" in room details: a grid with month separators and a files list (iOS 1.9.10, Android 0.7.6, December 2024), over the SDK's filtered timeline |
| Cinny | | sends and honours MSC4193 for images (PR 2212, 2025-02-22) and videos (PR 2255, 2025-09-25): a "Spoiler" chip with the reason as tooltip over a CSS blur; the image is fetched on reveal unless autoload is on (read from the diff; inference) | none upstream | none upstream |
| Fractal | Fractal 11 (2025-05-02): a media-preview toggle, BlurHash while loading or when previews are off, "Click to show preview" with an eye to hide again; previews by default in private rooms only ([release](https://discourse.gnome.org/t/fractal-11-released/28663)) | none found | none found | media history in room details: a media grid, files and audio (5.beta1, 2023-05-19) |
| Nheko | BlurHash until loaded, animate on hover, an image overlay or an external viewer; a per-image "Show" on master ([ImageMessage.qml](https://www.nheko.im/nheko-reborn/nheko/-/blob/master/resources/qml/delegates/ImageMessage.qml)) | text spoilers only | none found | none found |
| Discord | Sensitive-content filters, Show, Blur or Block, separately for DMs from friends, other DMs and servers; blur per image of a multi-image message with an eye to toggle ([help, updated 2026-11-02](https://support.discord.com/hc/en-us/articles/18210995019671-Discord-Sensitive-Content-Filters)) | the sender marks an attachment ("Mark as Spoiler"); the reader chooses "Show spoiler content": On click, On servers I moderate, Always ([help](https://support.discord.com/hc/en-us/articles/360022320632-Spoiler-Tags)) | up to 10 attachments in one message, in a crop-to-fill mosaic chosen by count (measurements reverse-engineered by third parties, not official) | Media, Pins, Links and Files tabs on mobile channel pages |
| Telegram | "Show 18+ content" account setting (`account.setContentSettings`) | "Hide with Spoiler" on photos and videos, revealed with a tap, since 2022-12-30 ([blog](https://www.telegram.org/blog/hidden-media-zero-storage-profile-pics)); a `spoiler` flag in the API | albums of up to 10 (`messages.sendMultiMedia`), laid out by aspect ratio (below) | Shared Media with photo and video filters, a calendar and fast scrolling (November 2021) |

### Laying out a run with both width and height

- **Telegram Desktop's album layout**
  (`Telegram/SourceFiles/ui/grouped_layout.cpp`,
  [source](https://raw.githubusercontent.com/telegramdesktop/tdesktop/dev/Telegram/SourceFiles/ui/grouped_layout.cpp),
  read 2026-12-18) classifies each item as wide (ratio above 1.2),
  narrow (below 0.8) or square, uses hand-made templates for two to four
  items inside a box whose height equals its width, and for five or more
  (or any ratio above 2) enumerates every split into two to four rows of
  at most three, gives each row the height
  `(width - gaps) / sum of ratios`, and keeps the split whose total
  height is nearest a target of `4/3` of the width, penalising rows that
  are too short or fuller than the row below. It targets a height, which
  is the owner's "using the height too". Its licence is GPL-3.0 with an
  OpenSSL exception; D21 admits GPL-3.0-or-later code, so kyubi writes
  its own from this description rather than copying the file.
- **Flickr's `justified-layout`** (MIT,
  [docs](https://flickr.github.io/justified-layout/)) fills rows to a
  target row height within a tolerance, and
  **Google Photos' FlexLayout**
  ([write-up](https://medium.com/google-design/google-photos-45b714dfbed1),
  2018) breaks rows as Knuth–Plass breaks lines, minimising a badness
  cost. Neither bounds the total height, which a chat row needs.

## Options and recommendations

### 1. Image previews

**Recommendation.** A row with an image reserves its box from `info.w`
and `info.h` (scaled to fit the panel's width and a maximum height),
draws a neutral tile with the file's type and size, and asks
`media_loads`. When it may load, the account actor fetches:

1. for an unencrypted image, the server thumbnail with `method = scale`
   at the reserved box's size rounded up to the spec's recommended sizes
   (320×240, 640×480, 800×600), so the server's cache is shared and the
   request says little about the window;
2. for an encrypted image, the sender's `thumbnail_file` when there is
   one, else the file itself, each without a click up to 8 MiB and on
   one up to 64 MiB (proposed, Q355). The thumbnail comes first, on a
   click too, except that an image known to be within 8 MiB is fetched
   in place of a thumbnail that is not
   ([verification.md §82](../verification.md#82-image-previews));
3. the full file only for the media viewer;
4. for a drawing, that is an image that says it is `image/svg+xml`, the
   drawing itself, encrypted or not and whatever thumbnail there is, up
   to 1 MiB, and nothing above that, clicked or not
   ([D931](../architecture.md#decision-records)).

The actor decodes in `kyubi-media` on tokio's blocking pool (as
`avatar_png` does for avatars), under `image::Limits` (maximum width,
height and allocation, so a small file cannot claim gigabytes), scales
to the box at the display's scale factor, and hands GPUI the scaled
pixels. The window keeps a decoded-thumbnail cache per window with a
byte budget, least recently drawn first out, and drops a panel's images
when it closes (settling Q59 on the way). Animated GIF and WebP draw
their first frame and play while the row is selected or hovered, as
Nheko's "animate on hover"; a setting may make them always play. *Built
2026-12-26, with APNG beside them
([D750 to D752](../architecture.md#decision-records)).*

**Remote servers.** `own_server` comes from the item's `mxc://` server
name (`own_media_server`), so `privacy.media.autoload_other_servers`
already holds another server's media back where it is off.

### 2. Video previews

Nothing on a server makes a poster of an encrypted video, and Synapse
does not thumbnail video at all, so the poster is the sender's
`thumbnail_*` or nothing.

| Option | For | Against |
|---|---|---|
| **A. Poster only**: the sender's thumbnail, duration and size; `enter` downloads and opens the video outside kyubi after a confirmation | no decoder in kyubi; works now | an external player is another program with its own network habits (an OS-class row in the inventory) |
| **B. Play in kyubi** through the user's own ffmpeg (as D51 and D52 do for HEIC and AVIF), frames as `RenderImage` | stays inside kyubi's memory and route | audio output, sync, seeking and hardware decoding are a player's worth of work; GPUI has no video element |
| **C. Play in kyubi** through a media library (GStreamer, libmpv) | a real player | a large native dependency, a licence check (D27) and a supply-chain review |

**Recommendation.** A first; B as a later spike behind Q354. When kyubi
*sends* a video it makes the poster itself, from the processed file (the
attachment pipeline's rule that thumbnails come from processed pixels),
and attaches it as `thumbnail_file`.

### 3. Downloads

**Recommendation.** `media::Save` (`s` on a media row and in the viewer)
asks for a place with the OS save dialog (GPUI's `prompt_for_new_path`),
proposes a name made from the event's `filename` (or `body`) after the
core cleans it: no path separators, control characters, bidirectional
overrides (the `U+202E` extension trick) or trailing dots, no Windows
device names, and an extension that agrees with the checked content
type. A save is a transfer in the
[background tasks view](background-tasks-view.md). The saved file is
plaintext outside kyubi's encrypted stores (D32), which the dialog's
first use says once. Whether kyubi marks saved files as downloaded from
the internet (Windows' `Zone.Identifier`, macOS' quarantine attribute),
and whether a default folder replaces the dialog, is Q353.

### 4. Blur and spoilers as a scoped setting

Two things are asked for: honouring what a sender marked, and blurring
regardless.

**A setting**, `media.spoilers`, room scope, values ordered from safe to
open:

| Value | Unmarked media | Marked media (MSC4193 or MSC3725) |
|---|---|---|
| `blur` | blurred until revealed | hidden until revealed |
| **`sender`** (default) | shown as `privacy.media.autoload` allows | hidden until revealed |
| `show` | shown | shown, with the reason as a caption |

It merges like the other privacy settings: an untrusted layer (a space
the user has not pinned, `[public]`, `[dm]`) may only move it toward
`blur`. A reveal is per item and per panel, remembered for the session
(MSC4278 asks clients to remember it; whether across restarts is part of
Q349).

**How each state draws.**

- *Hidden* (a marked spoiler): a neutral tile with "Spoiler" and the
  sender's reason, and **no fetch** until revealed, as Cinny does. A
  BlurHash is not drawn over a spoiler: the sender controls it and it
  shows the image's gist (MSC4278 rejects it for hiding for the same
  reason).
- *Blurred* (`blur` on unmarked media): kyubi fetches the thumbnail when
  `media_loads` allows, blurs the scaled pixels itself before they reach
  GPUI (`image::imageops::fast_blur`, already named by the
  [image redaction plan](image-redaction-editor.md)), and keeps the
  sharp pixels only after a reveal.
- `timeline::ToggleSpoilers` (`g h`, today the text spoilers' key)
  reveals and re-hides the selected row's media as well as its text, and
  a click does the same. A caption's text spoiler and the media's
  spoiler reveal separately, as MSC4193 says.

**Reading a mark** is a core decision over the event's content: the flat
MSC4193 keys, its proposed stable `m.spoiler`, and MSC3725's unstable
and stable `content_warning` (type `spoiler`, `nsfw`, `graphic` or
`medical`, any of which hides). Which of these to read is Q350.

**Sending a mark** (in the attachment review, a "Mark as spoiler" check
with a reason) writes an unstable MSC key. That is an unstable
identifier on the wire, which D23 keeps off by default; here the user
asks for it per message and the key is the one other clients use, not
kyubi's own. Whether to offer it, and which key, is also Q350.

### 5. Galleries and runs

**Recommendation.** One layout for two sources:

- **MSC4274 galleries**, read with ruma's `unstable-msc4274` (a
  dependency feature change: one commit with the manifest, lockfile and
  [dependencies.md](../dependencies.md)); sending them is later and
  behind a setting, since D23 applies.
- **Runs**: consecutive `m.image` and `m.video` events of one sender,
  with no other row between, each sent within a short gap of the one
  before, none with a caption (a caption ends the run, since it is text
  the reader expects in order), drawn as one gallery row. Which runs
  group is Q351.

**The layout is a core function**, `kyubi_core::media::gallery`, from
the items' aspect ratios (from `info.w`/`h`, or 1 when unknown), the
panel's content width, a maximum height and the gap, to one rectangle
per item. It follows Telegram's search over row splits, with the target
height taken from the panel: the smaller of a fraction of the panel's
height (two thirds, say) and the width × 4/3, so a tall panel shows a
run whole and a short one does not make a row taller than the screen.
Properties to state: every rectangle lies inside the box, none overlap,
items keep their order left to right and top to bottom, each row fills
the width exactly, the total height is at most the maximum, and an
item's crop never removes more than a set fraction of it. Integer
arithmetic in fixed-point pixels, so Verus can reason about it. A run
longer than the layout's limit (ten, as Telegram and Discord) shows its
first nine and a "+N" tile that opens the viewer.

**Keys.** A gallery is one selectable row (KS-35's rules). `h` and `l`
move an item cursor inside it, `enter` opens the viewer at that item,
`g h` reveals it, `s` saves it. Each item has an `accessibility_id`
under its row and a snapshot entry with its kind and position, never its
file name (sender content) or its `mxc://` URI.

### 6. The media viewer

An overlay over the window (as listed in
[gpui.md](../implementation/gpui.md)): the full image, decoded under the
same limits, fitted, with the sender, time and caption. Keys: `h` and
`l` for the previous and next media of the room (through the media
browser's list), `+`, `-` and `0` for zoom and fit, `s` save, `escape`
close. Each is an action (`media::Next`, `media::Previous`,
`media::Zoom { step }`, `media::Fit`, `media::Save`, `media::Close`)
with a palette entry. Opening it is a click in `media_loads`' sense, so
it fetches the full file where autoload holds the preview back.

### 7. A per-room media browser

| Option | For | Against |
|---|---|---|
| **A. Its own view**, `MediaBrowser`, a navigation panel of (account, room) | placeable anywhere (D17); can be large; can link to a timeline | one more panel to arrange |
| **B. The timeline's sidebar**, which shows members today (`timeline::ToggleMembers`), shows media instead | one key away; stays with its room; no layout change | narrow; one sidebar can show only one of the two |
| **C. Both**: one view, which the sidebar can hold | each use gets its place | two entry points to explain |

**Recommendation: C.** The view is a grid of images and videos with
month headings, and a list of files, over a timeline the actor builds
with `TimelineBuilder::event_filter` keeping media messages, paged back
on demand (`j`/`k`/`h`/`l` in the grid, `enter` opens the viewer, `t`
shows the event in the room's timeline, `s` saves). The sidebar gains a
second content: `m` keeps showing members, a new key (`shift-m` is taken
by `timeline::FocusMembers`; `g m` is free) shows media in the same
place. Thumbnails in the browser ask `media_loads` like any other.
Paging back reads history from the account's own homeserver (inventory
row 1): it tells the server that the user browsed old history, which it
already learns from scrolling. How far back the browser pages by itself
is part of Q352.

### 8. Memory and threads

- Decoding, scaling and blurring happen in the actor's blocking pool;
  GPUI's main thread receives pixels sized for the screen.
- `image::Limits` on every decode, and a cap on the bytes fetched for a
  preview (Q355).
- One decoded-image budget per window (a setting, default to be
  measured), evicting the least recently drawn; full-size viewer images
  are dropped when the viewer closes.
- The media store matrix-sdk keeps is encrypted with the account's store
  (D14); kyubi's own caches under `<data>/accounts/<acct-id>/media/` are
  sealed (D32). Nothing decoded goes to disk.

## Egress review (D16)

No new destination: every request in this plan goes to the account's
homeserver through its own client (inventory rows 1 and 3, the CDN
redirect included), under the account's network policy, and the
homeserver fetches remote media. What changes is **how often and when**:

- a preview fetch tells the hosting server, through the homeserver's
  first fetch, roughly when someone on that homeserver first rendered
  the item. That is row 3's known leak, already bounded by
  `privacy.media.autoload` and `autoload_other_servers`, and a marked
  spoiler adds none until revealed;
- server thumbnail sizes are rounded to the spec's recommended set so
  the request reveals less about the window;
- paging the media browser reads history (row 1).

Two paths leave kyubi other than by network: a **saved file** (the
user's own act; plaintext on disk) and **an external player** (another
program; an operating-system row in the inventory, like a link opened in
the browser, row 9). Both get their rows when built. Nothing in this
plan contacts a third party.

## Open questions

- **Q349.** `media.spoilers`: the three values and the default
  (`sender`), whether `blur` blurs locally fetched pixels or does not
  fetch, and whether reveals are remembered across restarts.
- **Q350.** Which spoiler marks kyubi reads (MSC4193 flat keys, its
  proposed `m.spoiler`, MSC3725), and whether it sends one, with which
  key, while neither MSC is in a released spec.
- **Q351.** Which runs of uploads group into one gallery (same sender,
  nothing between, a gap of at most how long, captions ending a run),
  whether kyubi renders MSC4274 galleries now through ruma's unstable
  feature, and whether it sends them.
- **Q352.** The media browser as its own view, in the timeline's
  sidebar, or both; its key; and how far it pages back by itself in an
  encrypted room.
- **Q353.** Saving: a dialog every time or a default folder; marking
  saved files as from the internet; how much of the sender's file name
  to keep.
- **Q354.** Video: poster and external player first, or in-app playback
  through the user's ffmpeg or a media library.
- **Q355.** Preview sizes and limits: the largest encrypted file kyubi
  downloads whole to make a preview without a click, the decode limits,
  the per-window image budget, and whether animations play on hover or
  always (answered 2026-12-23, D750).

## Work

TODO.md items, each waiting on the question it names:

1. Image previews in the timeline (exists: "Images in the timeline, at
   least as previews"): thumbnails through `media_loads`, decoding in
   `kyubi-media` under limits, scaled pixels to GPUI, the cache and
   budget, Q59 settled (Q355).
2. The spoiler mark and `media.spoilers`: a core function reading a mark
   from content, the setting with its safety order, hidden and blurred
   states, `g h` for media (Q349, Q350).
3. `kyubi_core::media::gallery`: the layout specified, audited and
   proved, then drawn for runs and MSC4274 galleries (Q351).
4. The media viewer overlay and its actions.
5. Saving through the OS dialog with the core's file-name cleaning
   (Q353).
6. Video posters, and a spike for playback (Q354).
7. The media browser view and the sidebar's media content (Q352).
8. The design document that replaces this plan, linked from
   architecture.md's requirements table, and the inventory rows for
   saving and an external player.

## Sources

All read 2026-12-18 unless marked.

- Spec:
  [v1.20 release notes](https://github.com/matrix-org/matrix-spec/releases/tag/v1.20)
  (2026-12-17);
  [authed-content-repo.yaml](https://raw.githubusercontent.com/matrix-org/matrix-spec/main/data/api/client-server/authed-content-repo.yaml);
  [content_repo.md](https://raw.githubusercontent.com/matrix-org/matrix-spec/main/content/client-server-api/modules/content_repo.md);
  [media_preview_config.md](https://raw.githubusercontent.com/matrix-org/matrix-spec/main/content/client-server-api/modules/media_preview_config.md);
  [m.image schema](https://raw.githubusercontent.com/matrix-org/matrix-spec/main/data/event-schemas/schema/m.room.message$m.image.yaml);
  [image_info.yaml](https://raw.githubusercontent.com/matrix-org/matrix-spec/main/data/event-schemas/schema/core-event-schema/msgtype_infos/image_info.yaml).
- MSCs:
  [4193](https://github.com/matrix-org/matrix-spec-proposals/pull/4193),
  [3725](https://github.com/matrix-org/matrix-spec-proposals/pull/3725),
  [3286](https://github.com/matrix-org/matrix-spec-proposals/pull/3286),
  [2448](https://github.com/matrix-org/matrix-spec-proposals/pull/2448),
  [4274](https://github.com/matrix-org/matrix-spec-proposals/pull/4274),
  [4475](https://github.com/matrix-org/matrix-spec-proposals/pull/4475);
  rendered texts at <https://msc.sable.moe/msc/3725>,
  <https://msc.sable.moe/msc/2448>, <https://msc.sable.moe/msc/4274>.
- Locked sources (cargo registry): matrix-sdk 0.20.0 `src/media.rs`,
  `src/attachment.rs` (`extra_content`); matrix-sdk-base 0.20.0
  `MediaThumbnailSettings`; matrix-sdk-ui 0.20.0 `timeline/builder.rs`
  (`event_filter`); ruma-events 0.36.0 `room/message/gallery.rs`,
  `video.rs` (`unstable-msc2448`); image 0.25.10 (`Limits`); gpui-pre
  0.3.14 `elements/img.rs`.
- Clients:
  [Element Web CHANGELOG](https://github.com/element-hq/element-web/blob/v1.12.3/CHANGELOG.md),
  [Element Web issue 30466](https://github.com/element-hq/element-web/issues/30466),
  [issue 35747](https://github.com/element-hq/element-web/issues/35747);
  [Element X iOS 1.9.10](https://github.com/element-hq/element-x-ios/releases/tag/1.9.10),
  [Element X iOS CHANGES](https://github.com/vector-im/element-x-ios/blob/develop/CHANGES.md),
  [Element X Android PR 4010](https://github.com/element-hq/element-x-android/pull/4010),
  [PR 6519](https://github.com/element-hq/element-x-android/pull/6519);
  [matrix-rust-sdk PR 4365](https://github.com/matrix-org/matrix-rust-sdk/pull/4365);
  [Cinny PR 2212](https://github.com/cinnyapp/cinny/pull/2212),
  [Cinny releases](https://github.com/cinnyapp/cinny/releases/);
  [Fractal 11](https://discourse.gnome.org/t/fractal-11-released/28663),
  [Fractal MR 1112](https://gitlab.gnome.org/World/fractal/-/merge_requests/1112);
  [Nheko ImageMessage.qml](https://www.nheko.im/nheko-reborn/nheko/-/blob/master/resources/qml/delegates/ImageMessage.qml);
  [Discord spoiler tags](https://support.discord.com/hc/en-us/articles/360022320632-Spoiler-Tags),
  [Discord sensitive content filters](https://support.discord.com/hc/en-us/articles/18210995019671-Discord-Sensitive-Content-Filters);
  Discord's mosaic sizes from third-party measurements only
  ([RustCord PR 337](https://github.com/VRonGitHub/RustCord/pull/337));
  [Telegram hidden media](https://www.telegram.org/blog/hidden-media-zero-storage-profile-pics),
  [Telegram files API](https://core.telegram.org/api/files),
  [account.setContentSettings](https://core.telegram.org/method/account.setContentSettings),
  [tdesktop grouped_layout.cpp](https://raw.githubusercontent.com/telegramdesktop/tdesktop/dev/Telegram/SourceFiles/ui/grouped_layout.cpp).
- Layout:
  [Flickr justified-layout](https://flickr.github.io/justified-layout/),
  [Google Photos write-up](https://medium.com/google-design/google-photos-45b714dfbed1).
- Synapse's thumbnail types rest on a search snippet of
  `synapse/config/repository.py`; Nheko's master-only preview setting on
  a translation-string snippet; neither was read in source.
