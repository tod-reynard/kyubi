# Plan: SVG avatars that take the theme's colours

Status: **proposed** (researched 2026-12-25). No code depends on this
plan yet. Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans); what
the owner has to choose is [Q1200](../open-questions.md#for-the-user).
The mockup is
[workspace.html?scene=avatars](../design/mockups/workspace.html?scene=avatars).

## Problem and goals

A room's avatar is a picture with fixed colours. It cannot follow the
theme, and at 16 px a photo or a detailed logo is a smudge. An SVG stays
sharp at every size, and one drawn as a single shape can be filled with
any colour.

[Sable](https://git.sable.moe/SableClient/Sable-next) (read at commit
01df5ca4, 2026-12-25) already draws SVG room avatars and can fill them
with the colour of its sidebar's text, by a setting that is off at
first. It takes the SVG from the room's normal avatar, the `url` of
`m.room.avatar`, where a client without an SVG renderer shows nothing.
So few rooms have a reason to set one.

The way out is a second, optional picture: the normal avatar stays what
it is, and the same state event also names an SVG for clients that can
draw it, with a yes or no for whether they may change its colours. That
needs a Matrix spec change proposal (MSC). A search of
`matrix-spec-proposals` on 2026-12-25 found none that covers it: of the
13 proposals with "avatar" in the title, none is about formats or
colours. A draft is written and waits for the owner, who alone decides
whether it is published.

Goals:

- rooms can have an avatar that fits every theme, and no client that
  does not know of it sees a difference;
- a received SVG can do no more harm than a received PNG;
- the avatars Sable's users have already set are drawn too.

## The event

```json
{
  "type": "m.room.avatar",
  "state_key": "",
  "content": {
    "url": "mxc://example.org/normalpicture",
    "org.matrix.mscXXXX.svg": {
      "url": "mxc://example.org/drawing",
      "size": 1432,
      "recolorable": true
    }
  }
}
```

- `url` is still required and still a PNG, JPEG or the like.
- `recolorable` is false when it is missing. When it is true, only how
  opaque each point is counts: the client fills the shape with one
  colour and ignores the SVG's own.
- The SVG keeps to a small profile: at most 32 KiB, basic shapes, paths
  and gradients, and no scripts, styles, text, fonts, filters, links or
  embedded pictures.
- The event is state, so everyone in the room can read it and the
  homeserver sees it, as with every avatar today.

## What the user sees

- A recolourable avatar is filled with the room's identity colour of the
  current theme, on the theme's raised surface. In high contrast it is
  the text colour on the background.
- Any other SVG avatar keeps its own colours and is sharp at every size.
- **Draw SVG avatars** and **Fill them with the room's colour** are two
  settings, both on. With the first off, the normal avatar is shown.
- **Also fill avatars that don't say whether they may be** is off. It is
  for rooms set up for Sable, whose event has no such field. A drawing
  with a filled background becomes a plain square under it.
- An SVG that is broken or outside the profile falls back to the normal
  avatar. The log says why, with the name of the rule and nothing from
  the file.

## Setting an SVG avatar

In the room's settings, where the user may change the avatar:

1. They choose an SVG. Kyubi rewrites it to the profile and lists what
   it took out.
2. Kyubi draws the normal PNG from the same file, for all other clients.
3. A preview shows both in light, dark and high contrast, at the sizes
   of the room list and the header.
4. They choose whether apps may recolour it. If filling it would give a
   plain square, a warning says so beside the switch.
5. Both files are uploaded, then one event sets both.

The files are read and rewritten under the rules for
[attachments](../privacy-and-security.md), since an SVG from a drawing
program often names its author, their folders and the program.

## Handling a received SVG

[D841](../architecture.md#decision-records) applies: the file is
hostile, whoever set it. D930 draws SVG pictures in messages without a
list of allowed elements and leaves avatars to a record of their own,
with a strict profile, because an avatar is drawn unasked and in many
places. This is that profile.

- It is parsed and drawn only in the decoding process of D850, a new one
  for each file, which hands back pixels. It never reaches GPUI's own
  SVG renderer, which runs in the main process.
- That process checks the size and the profile before `usvg` sees the
  file, and passes on only the elements and attributes of the profile.
  It also counts the path segments after parsing.
- Kyubi chooses the size of the picture, never the file.
- The image resolver of `resvg` is replaced by one that refuses
  everything: the default one opens local paths. The profile has no
  text, so no fonts are needed.
- The main process keeps the shape without colour and fills it when it
  draws, so a change of theme needs no new decoding. A filled copy is
  only ever cached under a key that holds its colours.
- The file comes from the account's own homeserver, over the account's
  own route, like every avatar. `privacy.media.autoload` holds it back
  in the same way.

**What was tested.** On Linux on 2026-12-25, with resvg 0.51.0 and a
check of the profile in front of it, 131,000 randomly damaged files
caused no crash and no hang. Without the check, about 19,000 files
caused more than 30. That check refused every file with a `class` or
`style` attribute. This plan drops such attributes instead, which has to
go through the same test, and so does Windows.

## In the verified core

One rule decides which picture is shown, over plain data: whether there
is an SVG, its flag, the settings, whether high contrast is on, whether
it was refused, and what is loaded. Its answer is the normal picture,
the SVG in its own colours, the SVG filled with a named colour, or the
initials. Properties to prove:

- a refused SVG is never shown, and the normal picture is;
- an SVG is filled only if its event allows it, or if it does not say
  and the user has turned that on;
- with SVG avatars off, none is asked for;
- in high contrast, a filled avatar has the text colour.

The limits of the profile (sizes, counts, nesting) are a second rule,
over the numbers that the picture process counts. The component number
kept for this is 159.

## Order of work

1. **The rule** for which picture is shown, and the limits, in the core.
2. **Drawing.** Received SVG avatars in their own colours, Sable's among
   them. This needs the decoding process of D850, which landed on
   2026-12-26, to draw SVG (D930). Kyubi asks the homeserver for a
   thumbnail of every avatar today, so an SVG needs a request for the
   file itself.
3. **Filling** with the room's colour, and the three settings.
4. **Setting one.** Kyubi cannot change a room's avatar at all yet (see
   [TODO.md](../../TODO.md)), so this begins with setting a normal
   picture. The SVG part writes a field into real rooms and waits until
   the proposal has a number.

Steps 1 to 3 need no accepted proposal: they only read. The
[proposal process](https://spec.matrix.org/proposals/) in turn asks for
a working implementation before it accepts one.

## Decisions it touches

- **D23** (nothing on the wire names Kyubi). Reading adds nothing. A
  request for a whole avatar file where others ask for a thumbnail is a
  habit a homeserver could notice, and the event of step 4 would stand
  out while few clients write it. Both join the inventory in
  [privacy-and-security.md](../privacy-and-security.md).
- **D16** (review of what leaves). Step 4 sends two new files.
- **D841** (received media). SVG is read only in the decoding process of
  D850.
- **D930** (SVG pictures in messages). It leaves avatars out; this plan
  is stricter.
- **D910** is the number kept for the record, once Q1200 is answered.

## Choices that shape it

- **One colour for the whole shape.** Letting parts of an SVG name theme
  colours would allow more, but every client would have to agree on the
  names, and a dark part on a dark theme disappears. One shape and one
  colour always has contrast.
- **The room's colour**, where Sable fills all avatars with one. It
  keeps rooms apart at a glance.
- **Rooms and spaces only.** People's avatars are set for all rooms at
  once and are mostly photos.
- **SVG at all.** A PNG with a flag "fill my shape" would do the
  recolouring too, with far less risk. SVG adds sharp edges at every
  size, small files, and what Sable's rooms already have. If the
  proposal meets doubts about safety, this is what to fall back to.
