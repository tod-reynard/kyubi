# Audit: Fable's second look at the high-stakes specifications

Dated 2026-12-19. Read at `3541d61e7`, whose tree landed on `master` as
`0c26abd4c`. A dated record like the research records: it is not
maintained, and later work cites it rather than editing it. What became
of a finding is in [TODO.md](../../TODO.md),
[open-questions.md](../open-questions.md) and
[bug-ledger.md](../bug-ledger.md).

[D89](../architecture.md#decision-records) has a high-stakes component
that Opus audited get Fable's audit later. The
[one-time audit of 2026-12-16](2026-12-16-core-specs.md) read every
component on Opus 5.5; this is Fable's look at the fourteen on the
[high-stakes list](../implementation/verus.md#specifications-that-catch-a-wrong-rule):
2, 3, 5, 6, 7, 9, 10, 13, 17, 19, 20, 23, 24 and 25 of
[verification.md](../verification.md#summary). The question is the same:
does each specification say what the design says, and does it refuse a
wrong body?

## Contents

- [Answers](#answers)
- [Method and limits](#method-and-limits)
- [The reports](#the-reports)
- [Where each finding went](#where-each-finding-went)

## Answers

**Do the specifications say what the design says?** Yes, in what they
state. No proved statement of the fourteen departs from a sentence of
the design. The four findings classed WRONG are in the shell: a send-as
question asked before the key pool's (HS9-5), the status line's text in
a `do` reply with no reveal decision (HS19-1), a notice that hides a
failed read (HS23-1), and a media setting decided by `as_str()` where
the design gives the decision to the core (HS2-1).

**Are they strong enough to refuse wrong code?** Mostly. 14 findings are
WEAK: a rule stated once (HS5-5, HS7-1, HS10-3, HS17-1), an input the
contract lacks (HS2-1's core side, HS5-2, HS9-2, HS10-1, HS19-3, HS20-1,
HS25-2, HS25-3), a rule the shell holds that the design gives the core
(HS10-2, HS13-1), and a constructor that lets a label defeat a stated
order (HS2-2). Three of them are live: two events with one ID in
different rooms merge into one notification (HS10-1), a harness
homeserver typed with a trailing slash locks its root (HS19-3), and a
harness file in a root that holds real accounts sets their registry
aside (HS20-1).

**What is left for the owner?** 26 doubts. 19 are new questions, the
other 7 widen questions already open. Three rest on outside facts that
change the premise of a recorded question: matrix-sdk-crypto 0.20.0
cancels an unfinished verification request after ten minutes and
finishes a SAS the other side completes, without a command (HS25-1); on
Windows a directory's DACL does not keep others out of the files in it
(HS20-4); and matrix-sdk 0.20.0's `is_last_device` counts every device
of the user (HS20-5).

## Method and limits

Eleven `verus-auditor` agents on Fable 5.2 (`claude-fable-5-2`), each
with one report, followed
[verus-auditor.md](../../.claude/agents/verus-auditor.md): the design
first, then the specification, then the calls in the shell. Each finding
is classed WRONG (it departs from a sentence of the design), WEAK (a
wrong body would be accepted, or an input is missing), DOUBT (the design
does not settle it) or NOTE (smaller: a stale sentence, a placement, a
shell path), and says whether it was known.

- For components 2, 3 and 6 the auditor read only what no Fable audit of
  2026-12-19 had covered, since each had a delta audit of the properties
  specified again that day; the report says which. The other eleven
  components were read whole.
- Four reports were read at `602e9dd87` (HS-5, HS-7, HS-9, HS-10) and
  two at `cb5691a58` (HS-17, HS-19); HS-13 names no commit. Under
  `crates/` and `tor/` these differ from `3541d61e7` only in the
  layout's `props.rs`, which no report reads. Line numbers are those of
  the commit each report names.
- Nothing was compiled or run. A finding about the shell rests on
  reading it. The session that filed this record read the source again
  for HS19-1, HS19-4 and the stale sentences it corrected, and took the
  rest as reported.
- No wrong body was put through Verus. Where a report says a wrong
  specification with a matching body meets every public contract (HS7-1,
  HS10-3, HS17-1), that rests on reading the statements.
- The reports are printed as their agents wrote them, formatted alone,
  with absolute paths made relative to the repository. Each report
  numbers its own findings; the IDs below name the component and the
  report's number.
- A finding says nothing of what was missed.

## The reports

| Report | Components | WRONG | WEAK | DOUBT | NOTE |
|---|---|---|---|---|---|
| [HS-2-3-6](2026-12-19-fable-second-look/HS-2-3-6.md) | 2 settings resolver, 3 key-pool policy, 6 log redactor | 1 | 1 | 1 | 3 |
| [HS-5](2026-12-19-fable-second-look/HS-5.md) | 5 device names | 0 | 2 | 3 | 2 |
| [HS-7](2026-12-19-fable-second-look/HS-7.md) | 7 `kyubi-socks` | 0 | 1 | 0 | 4 |
| [HS-9](2026-12-19-fable-second-look/HS-9.md) | 9 sending-account checks | 1 | 1 | 3 | 2 |
| [HS-10](2026-12-19-fable-second-look/HS-10.md) | 10 notification decision | 0 | 3 | 4 | 3 |
| [HS-13](2026-12-19-fable-second-look/HS-13.md) | 13 network decisions | 0 | 1 | 2 | 1 |
| [HS-17](2026-12-19-fable-second-look/HS-17.md) | 17 attachment decisions | 0 | 1 | 2 | 2 |
| [HS-19](2026-12-19-fable-second-look/HS-19.md) | 19 data root and automation gate | 1 | 1 | 1 | 3 |
| [HS-20](2026-12-19-fable-second-look/HS-20.md) | 20 storage decisions | 0 | 1 | 4 | 2 |
| [HS-23-24](2026-12-19-fable-second-look/HS-23-24.md) | 23 screen-capture exclusion, 24 pending invites | 1 | 0 | 4 | 1 |
| [HS-25](2026-12-19-fable-second-look/HS-25.md) | 25 verification actions | 0 | 2 | 2 | 1 |
| **Total** | | **4** | **14** | **26** | **24** |

## Where each finding went

`TODO.md` items are named by a short form:

- *Spec*: "Specifications that Fable's second look found weak", for the
  verus-specifier.
- *Smaller*: "Smaller findings of Fable's second look".
- *Automation*: "The automation endpoint: what Fable's second look
  found".
- *Capture*: "The screen-capture notices".
- *Media*: "A media preview setting the homeserver sets to a value that
  is not text counts as unset".
- *Harness*: "A harness file in a root with real accounts sets their
  registry aside".
- *Key pool*: "Encrypted text and keys: where the key pool's shell
  departs from the design".
- *Rename*: "The device rename: what is left".

"Fixed" means corrected in the commit that filed this record. A question
marked "widened" was open before and got an addition dated 2026-12-19.

| ID | Report, finding | Class | Finding | Went to |
|---|---|---|---|---|
| HS2-1 | HS-2-3-6, 1 | WRONG | A media setting the homeserver event sets to a value that is no text, or that cannot be read, counts as unset and resolves to `on`; the core's input cannot say otherwise | B61; *Media*; *Spec* |
| HS2-2 | HS-2-3-6, 2 | WEAK | `LayerStack::new` takes a policy layer with a depth, and a depth outranks the source | *Spec* |
| HS2-3 | HS-2-3-6, 4 | NOTE | A parent event's sender need not be a member of the parent space | Q332 (h) |
| HS2-4 | HS-2-3-6, 5 | DOUBT | A session layer or `--set` may set a setting stored on the homeserver | Q332 (e), widened |
| HS3-1 | HS-2-3-6, key-pool section | NOTE | `TODO.md` says `settle` checks only that both accounts run; it asks `keeps_result` | Fixed (*Key pool*) |
| HS6-1 | HS-2-3-6, 3 | NOTE | verification.md §6 says every value is redacted; numbers and booleans pass unchanged | Fixed (verification.md §6) |
| HS5-1 | HS-5, 1 | DOUBT | The warning names the first entry only, and the confirmation covers every entry | Q261 (6), widened |
| HS5-2 | HS-5, 2 | WEAK | The permit attests neither warning; "Not proved" leaves out the first | *Spec* |
| HS5-3 | HS-5, 3 | DOUBT | The ask rule covers the rename only; the login sends a typed name too | Q382 (a) |
| HS5-4 | HS-5, 4 | DOUBT | The avoid list holds one account's strings | Q382 (b) |
| HS5-5 | HS-5, 5 | WEAK | What flags a name is stated once | *Spec* |
| HS5-6 | HS-5, 6 | NOTE | A server name with a port has the hole Q340 (f) records for the host name | Q340 (f), widened |
| HS5-7 | HS-5, 7 | NOTE | A late rename answer lands on whatever dialog the panel holds then | B62; *Rename* |
| HS7-1 | HS-7, HS7-1 | WEAK | The accepted side of the SOCKS5 subset is stated once | *Spec* |
| HS7-2 | HS-7, HS7-2 | NOTE | The opener refuses a name the core granted and pinned, with no class named | *Smaller* |
| HS7-3 | HS-7, HS7-3 | NOTE | §7's "Not proved" is shorter than what the proof leaves open | *Spec* |
| HS7-4 | HS-7, HS7-4 | NOTE | Status words that no longer hold | Fixed (privacy-and-security.md, the SOCKS5 subset); *Smaller* |
| HS7-5 | HS-7, HS7-5 | NOTE | `Debug` writes a slot's ID and a token's port | *Smaller* |
| HS9-1 | HS-9, HS9-1 | DOUBT | One step makes two accounts send in the same instant | Q383 (a) |
| HS9-2 | HS-9, HS9-2 | WEAK | Nothing checks that the actor that spends a receipt permit is the account it names | *Spec* |
| HS9-3 | HS-9, HS9-3 | DOUBT | A read receipt goes out while the user cannot see the timeline | Q383 (b) |
| HS9-4 | HS-9, HS9-4 | DOUBT | A read permit does not say what was read | Q383 (c) |
| HS9-5 | HS-9, HS9-5 | WRONG | The send-as check is asked before the key pool's confirmation | B57; *Key pool* |
| HS9-6 | HS-9, HS9-6 | NOTE | SA-5's relation and SA-6's account cannot refuse as they are called | *Smaller* |
| HS9-7 | HS-9, HS9-7 | NOTE | Stale sentences in §9, accounts-and-crypto.md and `TODO.md` | Fixed (verification.md §9, accounts-and-crypto.md, `TODO.md`) |
| HS10-1 | HS-10, 1 | WEAK | Two events are merged on the event ID alone | B63; *Spec* |
| HS10-2 | HS-10, 2 | WEAK | Whether a title holds user IDs or labels (D96) is decided in the shell | *Spec*; its doubt Q384 (a) |
| HS10-3 | HS-10, 3 | WEAK | Which labels a title shows is stated once | *Spec* |
| HS10-4 | HS-10, 4 | DOUBT | Decrypted text is shown against `show_encrypted_text` when the room reads as not encrypted | Q385 (a) |
| HS10-5 | HS-10, 5 | DOUBT | A direct room's computed name is the sender, shown at `generic` | Q265 (7), widened |
| HS10-6 | HS-10, 6 | DOUBT | After a sleep or a lost network the whole backlog notifies | Q384 (b) |
| HS10-7 | HS-10, 7 | DOUBT | A timed "do not disturb" counts on a clock that may stop while the machine sleeps | Q384 (c) |
| HS10-8 | HS-10, 8 | NOTE | M-5 is worse in a merge | Q338 (a), widened |
| HS10-9 | HS-10, 9 | NOTE | §10's "Not proved" leaves out three things | *Spec* |
| HS10-10 | HS-10, 10 | NOTE | Stale text | Fixed (verification.md §10, Q265); the rest known (M-8) |
| HS13-1 | HS-13, 1 | WEAK | Nothing says a scheduled gate opening is void once the gates close | *Spec* |
| HS13-2 | HS-13, 2 | DOUBT | IPv4-only does not reach what the operating system fetches | Q386 |
| HS13-3 | HS-13, 3 | DOUBT | EG-23 asks about the room, not the event | Q385 (b) |
| HS13-4 | HS-13, 4 | NOTE | Stale sentences in §13 | Fixed (verification.md §13) |
| HS17-1 | HS-17, 1 | WEAK | The PNG, WebP and GIF keep lists are allow-lists in the spec function only | *Spec* |
| HS17-2 | HS-17, 2 | DOUBT | `saved_name` keeps whole names that act without being opened | Q335 (a), widened |
| HS17-3 | HS-17, 3 | DOUBT | A processed image whose re-parse found something can be confirmed and sent | Q387 |
| HS17-4 | HS-17, 4 | NOTE | §17 lists an overruled reading as open; two shell comments call answered questions open | Fixed (verification.md §17); *Smaller* |
| HS17-5 | HS-17, 5 | NOTE | What an item is sent as is decided in the shell | *Smaller* |
| HS19-1 | HS-19, HS19-1 | WRONG | The status line's text leaves in a `do` reply with no reveal decision | B58; *Automation*; *Spec* |
| HS19-2 | HS-19, HS19-2 | DOUBT | A fixture session is judged from the accounts held now | Q388 |
| HS19-3 | HS-19, HS19-3 | WEAK | Homeservers are compared as strings, where the allowlist is scheme, host and port | B64; *Spec* |
| HS19-4 | HS-19, HS19-4 | NOTE | The screenshot path check admits `..` | B59; *Automation* |
| HS19-5 | HS-19, HS19-5 | NOTE | `do` without `--panel` makes no availability check | *Automation* |
| HS19-6 | HS-19, HS19-6 | NOTE | D26's record lacks part of a sentence | *Smaller* |
| HS20-1 | HS-20, 1 | WEAK | A harness file in a root with real accounts sets their registry aside, and the gate sees no stored account | B65; *Harness*; *Spec*; Q336 (g), widened |
| HS20-2 | HS-20, 2 | DOUBT | The design gives two rules for a registry that does not open under a key that is there | Q389 (a) |
| HS20-3 | HS-20, 3 | DOUBT | What a removal deletes is no longer the plan alone | Q389 (b) |
| HS20-4 | HS-20, 4 | DOUBT | On Windows a directory's DACL does not keep others out of its files, and the owner is not read | Q159, widened |
| HS20-5 | HS-20, 5 | DOUBT | "Not the last device" holds for any second device | Q336 (h), widened |
| HS20-6 | HS-20, 6 | NOTE | ST-1 to ST-10 list no readings, "Not proved" omits two facts, two sentences are stale | *Spec*; fixed (privacy-and-security.md); *Smaller* |
| HS20-7 | HS-20, 7 | NOTE | The removal's whole-run sentences are proved a step at a time | *Spec* |
| HS23-1 | HS-23-24, HS23-1 | WRONG | At the first call a failed read does not say so | B60; *Capture* |
| HS23-2 | HS-23-24, HS23-2 | DOUBT | A broken settings file is not a failed read | Q390 (a) |
| HS23-3 | HS-23-24, HS23-3 | DOUBT | A failed `SetWindowDisplayAffinity` leaves the window open to capture | Q390 (b) |
| HS23-4 | HS-23-24, the note on the profile | NOTE | The read is fixed to the profile `default` | *Smaller* |
| HS24-1 | HS-23-24, HS24-1 | DOUBT | A failed invite cannot be dropped, "failed" may not mean "not sent", and each retry shares again | Q391 (a) to (c) |
| HS24-2 | HS-23-24, HS24-2 | DOUBT | The failure's cause has no place in the core's types | Q391 (d) |
| HS25-1 | HS-25, 1 | DOUBT | The SDK sends into a flow with an own account without any command | Q259, widened |
| HS25-2 | HS-25, 2 | WEAK | The request permit names neither the account that asked nor the step | *Spec* |
| HS25-3 | HS-25, 3 | WEAK | Which accounts count, and when the list counts as not read, are decided in the shell | *Spec* |
| HS25-4 | HS-25, 4 | DOUBT | The key query of a cross-verification may leave when the comparison cannot succeed | Q392 |
| HS25-5 | HS-25, 5 | NOTE | Three sentences of §25 are out of date or say more than the shell gives | Fixed (verification.md §25 and its summary row) |

Each report also lists what its auditor considered and dropped, with the
reason; those points were not filed.
