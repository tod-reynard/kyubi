# Plan: bots' commands, buttons and marks

Status: **steps 1 to 3 are built** (written 2026-12-25): the commands as
D920, the buttons as D921, the "Bot" tag and the typing line as D922,
2026-12-26. The mark for AI-generated text and the profile field are
proposed. Mockup: the "Bots" scene of
[workspace.html](../design/mockups/workspace.html) (`?scene=bots`, with
`&bots=menu`, `buttons` or `form`), rendered in
[design/README.md](../design/README.md#rendered-frameless-pngs-1440--900).

The proposals were read on 2026-12-25 as the diffs of their pull
requests, through a tool that summarises pages. Whether GitHub shows
MSC4391, MSC4015 and MSC4471 as open could not be read.

## Contents

- [What exists](#what-exists)
- [Commands](#commands)
- [Buttons](#buttons)
- [Marks](#marks)
- [Typing](#typing)
- [What it tells others](#what-it-tells-others)
- [Order of work](#order-of-work)

## What exists

Commands and buttons need no new proposal. What is missing is a mark of
a bot account that fits today's profiles, and a mark of AI-generated
text.

| Need | Proposal | State | Kyubi |
|---|---|---|---|
| Commands of bots | [MSC4391](https://github.com/matrix-org/matrix-spec-proposals/pull/4391), which replaces [MSC4332](https://github.com/matrix-org/matrix-spec-proposals/pull/4332) | in review; used by gomuks, meowlnir and mautrix-go | build under `org.matrix.msc4391.*` |
| Buttons, suggested follow-ups | [MSC4604](https://github.com/matrix-org/matrix-spec-proposals/pull/4604), on top of MSC4391 | in review since 2026-12-17; used by gomuks and mautrix-telegram | build under `com.beeper.msc4604.*`, and expect the format to change |
| Older button designs | [MSC4139](https://github.com/matrix-org/matrix-spec-proposals/pull/4139), MSC1485 | draft; closed in December 2026 | none |
| The account is a bot | [MSC4015](https://github.com/matrix-org/matrix-spec-proposals/pull/4015) | a flag in member events and an endpoint of its own, from before profiles could hold custom fields (MSC4133) | a draft of a profile field |
| The message is automated | `m.notice`; [MSC3955](https://github.com/matrix-org/matrix-spec-proposals/pull/3955) | in the specification for text; open | read both |
| The message is AI-generated | none found; a comment on [MSC4564](https://github.com/matrix-org/matrix-spec-proposals/pull/4564) asks for one, citing Article 50 of the EU AI Act | | a draft of a field in the event's content |
| Progress and approvals of agents | [MSC4564](https://github.com/matrix-org/matrix-spec-proposals/pull/4564) | in review, changes requested; overlaps with MSC4604 | wait |
| "Thinking" and "generating" | [MSC3038](https://github.com/matrix-org/matrix-spec-proposals/pull/3038) (typed typing notices), [MSC4471](https://github.com/matrix-org/matrix-spec-proposals/pull/4471) (streamed messages) | open; both need support in homeservers | see [Typing](#typing) |

Whether and when a draft becomes a proposal is the owner's decision.

## Commands

A bot publishes each command as a state event in the room. Kyubi lists
them in the composer's `/` menu below its own, grouped by bot.

- **A bot never takes over a command.** `/ban` stays Kyubi's, also where
  Kyubi's is switched off or not usable in the room. A bot's `/ban` is
  written `/ban@gatekeeper`, by the bot's localpart. Its server follows
  only where two bots share both the localpart and the command's name. A
  name that only one bot has needs no `@`, and one that several have is
  refused without it.
- **Names** with spaces are typed with hyphens (`/rooms-add`). The event
  carries the name as the bot wrote it.
- **Arguments.** Required ones go in their order and optional ones are
  flags in front of them, as in Kyubi's own commands
  ([D460](../architecture.md#decision-records)). Where there are more
  words than arguments, the first list takes them, or else a last free
  text. Quotation marks hold words together, and in an argument of
  several kinds they say that a word is text. What looks like a flag
  behind the first value is refused, unless it is quoted or `--` stands
  before the values: `/poll -- --quiet or not`.
- **Completion** offers people, rooms and fixed choices, and the line
  above the composer shows the argument at the caret.
- **Which are listed.** Those of bots that are in the room now, as
  MSC4391 asks, and that the user does not ignore. A command with two
  arguments of one name, a required argument of an unknown kind or a
  default of the wrong kind is left out; an optional argument of an
  unknown kind is left out alone.

What a word means and which bot a command goes to are decided by the
verified core, as component 160 of
[verification.md](../verification.md).

## Buttons

Buttons stand under the bot's message. The bot picks one of five styles,
and Kyubi's theme says how each looks.

- **A command button** sends a command as the user. If values are
  missing, a form asks for them first; its label then ends in "…". A
  suggested follow-up is such a button with a visible command, so
  everybody sees what was asked.
- **A hidden command** leaves no message in the room. The tooltip says
  that an event is sent all the same.
- **A link** shows its whole address and opens the way any other link
  does. Addresses other than `https`, `http` and `matrix:` are refused;
  MSC4604 sets no limit.
- **Copying** shows the text first.
- **A button for other people** is drawn as disabled, and its tooltip
  says why.
- **Guards.** A read-only room refuses command buttons as it refuses a
  message ([D350](../architecture.md#decision-records)), and the check
  of the sending account applies. A button's picture follows the room's
  setting for previews. (Until that is built a sign stands for it.)
- **By keyboard,** the message's actions list the buttons.

## Marks

- **Bot:** a small tag beside the name. Profile fields are not copied
  into rooms, so knowing all of them would mean one request for each
  member. Kyubi shows the tag from what it has: commands published in
  the room, messages with buttons, and, with step 4, a profile that was
  opened.
- **AI-generated:** a short label behind the message's last word, where
  "edited" stands. No label means that nothing was stated, never that a
  person wrote it.

## Typing

"Helper is preparing a reply" for a known bot, and "is typing" for
everybody else. This needs no protocol. A typing notice that carries its
own reason needs every homeserver on the way to pass it on. For watching
a reply grow, MSC4471 fits better.

## What it tells others

- A list of commands is room state, so homeservers can read it. The
  command a user sends is encrypted in an encrypted room.
- Kyubi asks its own homeserver for the lists of one room with a small
  request when `/` is first typed there, and at most every ten minutes,
  or half a minute after a request that failed. The homeserver learns
  that the client reads this type of event. No other host is contacted.
- What a bot writes in names and descriptions is a stranger's text:
  shortened to one line and never logged.

## Order of work

1. Commands in the `/` menu, with completion and sending.
2. Buttons: links and copying, then commands with and without values.
3. The "Bot" tag and the typing line, from what Kyubi knows already.
4. The AI label and the profile field, under unstable names, once the
   owner has read the drafts.

One switch, `features.bots`, covers all of it. It is off by default
while the proposals are in review, as for every module of that maturity
([RG-10](../verification.md#29-registry-duplicates)). When off, messages
stay readable as text.
