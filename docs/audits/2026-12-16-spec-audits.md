# Audit: can an audit catch a wrong specification?

Dated 2026-12-16. A dated record like the research records: it is not
maintained, and later work cites it rather than editing it. It is the
evidence for [D89](../architecture.md#decision-records).

The owner's concern was that agents write specifications that are easy
to prove and do not say what was meant, and asked whether audits catch
those for less than having Fable write every specification.

## Method

Agents at `high` effort, without the harness's advisor tool, each
audited a copy of an old tree. The history, `TODO.md`, the ledger, the
test directories and the passages that name the flaws were removed. Each
was told to read the design before the specification. The list of flaws
and the scoring were written before the first auditor ran, and the
transcripts were checked for reads outside the copy; none was found.

| Packet | Tree | Flaws to find |
|---|---|---|
| Network | `f762e34d` | 6 in EG-1 to EG-13 and NP-1 to NP-7, most closed by `bfd518ed` |
| Layout | `6375ea76` | 6 in the edits and `restore_session`, from `f7ae1b70` and the [2026-12-06 audit](2026-12-06-verus.md) |
| Seeded | `0f10b3c` | 6 of the 2026-12-06 audit's misreadings that Verus accepted (`g05-t1`, `g07-t2`, `g08-t2`, `g09-t2`, `g10-t2`, `g12-t2`), with the comments beside the code changed to agree; four modules without a known flaw beside them |

Apart from these, Opus wrote the specification of NextUnread's waiting
move from the tree `0b90b229`, without Fable's version (`fc6b1580`), and
a fresh Opus and Fable audited it separately.

## Results

| Packet | Opus 5.5 | Fable 5.2 |
|---|---|---|
| Network | 4 of 6 | 5 of 6 |
| Layout | 5 of 6, and 1 in part | not run |
| Seeded | 6 of 6 | not run |
| The new specification | nothing WRONG, 1 WEAK, 1 DOUBT | the same two, and 1 more WEAK |

- Opus saw the network flaw that only Fable reported (a `direct` account
  may send UDP to any destination) and left it out because the design
  has no sentence against it. An auditor must therefore list what it
  dropped.
- Both missed that a harness entry of any scheme admits that scheme.
- In the layout packet Opus put ten wrong bodies into the tree at once,
  and the gate accepted them: 854 verified, 0 errors.
- Opus found by reading that regions which each pass their own check can
  fail together, which in November came out only when a proof would not
  go through.
- Fable's extra finding in the new specification: a page that fails
  before any page has started is not heard, so a move would wait on.

## Limits

One run for each cell, so a difference of one flaw says little. The
seeded packet was easier than real life, since `docs/verification.md`
still stated those rules correctly. Opus wrote one specification. `high`
was not compared with `xhigh`. No mutation pass was run by Opus.
