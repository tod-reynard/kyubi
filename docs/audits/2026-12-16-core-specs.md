# Audit: do the verified core's older specifications say what the design says?

Dated 2026-12-16. Audited commit: `b8a11795`. A dated record like the
research records: it is not maintained, and later work cites it rather
than editing it. What became of a finding is in [TODO.md](../../TODO.md)
and [open-questions.md](../open-questions.md).

[D89](../architecture.md#decision-records) has every new specification
audited before it is proved. This is the one-time audit of those that
were proved before that rule, all 40 components of
[verification.md](../verification.md#summary). The question is whether
each says the right thing. Verus already shows that the code does what
its specification says.

## Contents

- [Answers](#answers)
- [Method and limits](#method-and-limits)
- [The batches](#the-batches)
- [The wrong bodies](#the-wrong-bodies)
- [Where each finding went](#where-each-finding-went)

## Answers

**Do the specifications say what the design says?** Mostly. Of 186
findings, 28 are a proved statement, or a rule the core leaves out, that
departs from the design. Several are in use: a redactor rule that
requires half of an encoded alias to stay in a log line (R-1), a spoiler
shown at the nesting limit (RT-1), older history that `k` and `g g`
never load (C-1). Others are in functions the app does not call yet.

**Are they strong enough to refuse wrong code?** Outside the layout,
nearly always. 33 findings are weak contracts or missing inputs, and 17
of them are contracts of the layout tree: many of its edits may refuse
any call, or say nothing about where a group lands and what its
neighbours keep.

**Where are the mistakes a user meets?** In the shell. 44 of the 72
findings classed WRONG are in unverified code that calls the core
wrongly, calls it late or does not call it. The gravest were
`network.require_tor`, which did nothing (N-2), a refreshed access token
that could go unsaved (V-2), a pooled message shown after the pool was
turned off (K-1), a public read receipt in a room set to private ones
(S-1), and `kyubi-ctl fixture reset`, which deletes whatever directory
an environment variable names (KT-1).

The other 81 findings are doubts: places where the design is silent or
says two things.

## Method and limits

Sixteen agents on Opus 5.5 (`claude-opus-5-5`) at `high` effort, each
with a few components, followed
[verus-auditor.md](../../.claude/agents/verus-auditor.md): the design
first, then the specification, then the calls in the shell. None called
the harness's advisor tool. Each finding is classed WRONG (it departs
from a sentence of the design), WEAK (a wrong body would be accepted, or
an input is missing) or DOUBT (the design does not settle it), and says
whether it was known.

The session that ran the audit read the source again for the findings
that a `TODO.md` item below rests on, the pinned matrix-sdk and GPUI
sources included, and dropped none. It took most doubts and the small
findings as reported.

- Nothing was run in the app. A finding about the shell rests on reading
  it, except N-2 and V-2, which were fixed with tests.
- The reports are printed as their agents wrote them, formatted alone.
  Line numbers are those of `b8a11795`.
- A finding says nothing of what was missed. In the
  [probe of the same day](2026-12-16-spec-audits.md) Opus found 15 of 18
  known flaws. Fable's second look at the high-stakes components, which
  D89 provides for, has not been done.

## The batches

Components are numbered as in verification.md's summary.

| Batch | Components | WRONG | WEAK | DOUBT |
|---|---|---|---|---|
| [AT](2026-12-16-core-specs/AT.md) | 17 attachments | 6 | 0 | 6 |
| [C](2026-12-16-core-specs/C.md) | 32 composer, 36 timeline list | 4 | 0 | 6 |
| [D](2026-12-16-core-specs/D.md) | 7 SOCKS5, 19 data root and automation, 20 storage | 2 | 4 | 6 |
| [G](2026-12-16-core-specs/G.md) | 8 gates, 29 registry, 30 timeline filter, 31 renderer | 3 | 2 | 6 |
| [K](2026-12-16-core-specs/K.md) | 3 key pool, 5 device name | 5 | 2 | 3 |
| [KT](2026-12-16-core-specs/KT.md) | 15 keyboard, 33 idle settle, 35 `kyubi-ctl` | 4 | 2 | 4 |
| [L1](2026-12-16-core-specs/L1.md) | 1 layout: the edits | 4 | 12 | 7 |
| [L2](2026-12-16-core-specs/L2.md) | 1 layout: loading, saving, repair, geometry | 3 | 6 | 4 |
| [M](2026-12-16-core-specs/M.md) | 9 sending, 10 notifications, 11 timing | 5 | 0 | 3 |
| [N](2026-12-16-core-specs/N.md) | 13 network | 6 | 0 | 4 |
| [P](2026-12-16-core-specs/P.md) | 26 polls, 27 threads, 34 announcements | 6 | 2 | 5 |
| [R](2026-12-16-core-specs/R.md) | 4 identifiers, 6 redactor | 4 | 0 | 5 |
| [RL](2026-12-16-core-specs/RL.md) | 14 room list, 22 markers and navigator, 28 spaces, 38 members, 40 pins | 4 | 0 | 8 |
| [RT](2026-12-16-core-specs/RT.md) | 16 rich text, 37 theme, 39 custom events | 3 | 2 | 4 |
| [S](2026-12-16-core-specs/S.md) | 2 settings, 12 appearance, 21 log filter, 23 capture | 6 | 1 | 5 |
| [V](2026-12-16-core-specs/V.md) | 18 account state, 24 invites, 25 verification | 7 | 0 | 5 |
| **Total** | | **72** | **33** | **81** |

## The wrong bodies

The two layout auditors wrote bodies that break the design and should
meet the contract. The session that ran the audit put 26 of them, in
place of the real ones, into two scratch copies of `b8a11795` (two
findings can need the same function) and ran the gate on `kyubi-core`
with `--no-cheating`. Verus accepted all 26.

| Copy | Findings | Functions replaced | Result |
|---|---|---|---|
| a | L1-1, L1-2, L1-4 to L1-7, L1-9 to L1-12, L2-2, L2-3 | 23 | 4168 verified, 0 errors |
| b | L1-3, L1-8, L2-1 | 3 | 4171 verified, 0 errors |

In copy a the first run refused four of the 23: `split`, `focus_group`,
`replace_context` and `open`. The first three lacked assertions about
maps that are equal. The fourth, `open`, also needed the checks of its
arguments written into its body, since the private function it calls
does not say that it made them. With those added, and the wrong
behaviour unchanged, it passed. No body was written for L2-7 and L2-10
in a form that could be run, so those two rest on reading.

A wrong body that Verus accepts shows that the contract is loose. It
says nothing against the real body, and none of these was found wrong.

## Where each finding went

"Known" means that an open item or question already covered it.

| Batch | `TODO.md` | Open question | Known |
|---|---|---|---|
| AT | 2, 3, 4, 6 | Q335: 5, 7 to 11 | 1 (Q295), 12 (Q186) |
| C | 1, 2, 4, 5 | Q339: 6, 7, 9, 10 | 3, 8 (Q271) |
| D | 1 to 5, 11, 12 | Q336: 6, 8, 10 | 7 (Q193), 9 (Q331) |
| G | 1, 3, 4, 10 | Q339: 5; Q340: 6, 7, 9 | 2 (Q326), 8 (Q323), 11 (Q327) |
| K | 1 to 4, 7, 8 | Q340: 5 | 6, 9 (Q308), 10 (Q261) |
| KT | 1, 2, 4, 5, 6, 10 | Q340: 7, 8 | 3 (Q263), 9 (Q273) |
| L1 | 1 to 12, 15, 16, 23 | Q333: 18 to 22 | 13, 14, 17 |
| L2 | 1 to 7, 10 | Q333: 9, 11, 12 | 8 (Q267), 13 |
| M | 1 to 4, 6 | Q338: 5; Q336: 7 | 8 |
| N | 3, 5 | Q337: 7 to 10 | 1 (Q310), 4 (Q264), 6 |
| P | 1, 2, 4, 5, 7, 8 | Q332: 9; Q338: 3, 10, 11; Q339: 13 | 6, 12 (Q320) |
| R | 1 to 4 | Q334: 5 to 9 | |
| RL | 1, 5, 6, 8 | Q333: 4, 7, 10 | 2, 3 (Q322), 9 (Q316), 11, 12 (Q191) |
| RT | 1, 2, 6, 8 | Q339: 3, 7 | 4, 5 (Q177), 9 (Q224) |
| S | 1 to 5, 8, 11 | Q332: 6, 7, 9, 10, 12 | |
| V | 1, 3, 4 | Q336: 5, 8, 10 to 12 | 6 (Q192), 7 (Q258), 9 |

N-2 and V-2 were fixed on 2026-12-16, before this record was filed.
