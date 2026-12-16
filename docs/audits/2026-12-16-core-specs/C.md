# Batch C: the composer's draft (32) and the timeline list (36)

Commit 62a688f1. Read, not run: every verdict rests on evaluating the
spec functions on values and on reading the callers and the pinned
libraries.

## Covered

- `composer.rs`: `split_draft`, `edit_mentions`, `escape_step`,
  `enter_step` (every public function).
- `timeline_list.rs`: `list_call`, `selection_place`, `move_selection`,
  `page_selection`, `selection_after`,
  `PageWatch::{idle, step, answered, replaced}` (every public function).
- `timeline_list/event_panel.rs`:
  `NewerWatch::{idle, step, answered, replaced}`, `open_event` (every
  public function).
- Callers: `workspace.rs`, `slash.rs`, `workspace/timeline_list.rs`,
  `focused.rs`, `threads.rs`, `accounts.rs`. `edit_mentions`,
  `page_selection`, `NewerWatch` and `open_event` have no shell caller.

Not covered: none of the public functions. The lemma statements that are
claimed as second statements were read; lemma proofs were not.

Every function's answer is fixed by its spec function, so no finding
needs a wrong body: each is about what the spec says or what it is fed.

## Findings

### C-1. WRONG. `g g` and `k` never load older rows when ten undrawn rows stand before the oldest selectable one

- **Where:** `spec_near_start` and `spec_page_due`
  (`crates/kyubi-core/src/timeline_list.rs:533` and `:541`), through
  `PageWatch::step`. The same rule read from the end: `spec_among_last`
  (`crates/kyubi-core/src/timeline_list/event_panel.rs:37`).
- **Design:** "`g g`, `home` | select the oldest loaded event and
  paginate backwards" (ui-and-keyboard.md, Timeline).
- **Input:** the loaded rows begin with 12 membership changes
  (`RowKind::Other`, not drawn, not selectable), then messages. The user
  is at the tail and has sent no scroll event. `g g` selects the oldest
  row the selection may rest on, place 12. The shell steps with
  `PageSeen { first_visible: None, selected: Some(12) }`.
- **Spec gives:** `12 < 10` is false, so nothing is asked. `k` stays at
  place 12 (TL-5), and every further `k` or `g g` steps with the same
  value, so the keyboard can never load older history in this room.
  Revealing the row does not help: `scroll_to_reveal_item` sends no
  scroll event (gpui-pre 0.3.14), so `first_visible` is not renewed.
- **It also ends a running load:** the selection is at place 0 and a
  page brings 20 membership changes in front. The selection is now at
  place 20, and neither the batch's step nor TL-19's asks.
- **And a list with no selectable row:** a first load of 30 joins leaves
  nothing to select, so `g g` steps with `None, None` and asks nothing.
  The panel is blank and the keyboard cannot fill it.
- **Design wants:** a request each time, until the start is reached.
- Reading 8 says the selected row's clause gives `g g` its paging, and
  reading 1 says the ten rows are mirror rows. The two together break
  the key. `PageSeen` carries nothing about row kinds, so the core
  cannot tell that the selection already rests on the oldest selectable
  row.
- **Wrong body:** none; reasoning on values settles it.
- **Confidence:** high.
- **Known:** no

### C-2. WRONG. D82's step after a loaded page asks nothing when no row is selected

- **Where:** the contract of `PageSeen::first_visible`
  (`crates/kyubi-core/src/timeline_list.rs:742`, "`None` ... again once
  the list's rows have changed since it") with `spec_near_start` and
  TL-19.
- **Design:** "The panel steps the paging watch again after a page's
  answer that loaded rows, so loading does not stop when the rows arrive
  before the answer" (architecture.md, D82); "When `visible_range.start`
  is within 10 items of the oldest loaded item, the panel sends one
  paginate command" (ui-and-keyboard.md, Back-pagination).
- **Input:** no selection, which is the default (D81), and the panel
  scrolled to the top by wheel. The step asks. The page's 20 events give
  6 rows, the others being reactions and edits. The rows arrive first,
  so `first_visible` becomes `None`. The answer arrives, `again` is
  true, and the step sees `None, None`.
- **Spec gives:** no request, although the first row on screen is at
  place 6. Had the answer come first, the step would have seen `Some(0)`
  and asked, so the result still depends on the order D82 was to make
  irrelevant.
- `lemma_tl19_a_loaded_page_steps_again` covers a panel that "shows the
  same afterwards", which the contract of `first_visible` rules out
  where no row is selected.
- Q170 described the case with a selected row, so the owner may have
  meant only that one. D82's sentence has no such limit.
- **Wrong body:** none; reasoning on values settles it.
- **Confidence:** medium.
- **Known:** no. Q170 and TODO.md's item "The owner's answers to Q158
  and Q170 in the core and the timeline" cover the step after an answer,
  not that it sees nothing without a selection.

### C-3. WRONG (shell). The timeline panel does not carry out D82

- **Where:** `crates/kyubi-ui/src/workspace/timeline_list.rs:460` passes
  `None` for the rows on screen; line 561 there and `focused.rs:536`
  drop `answered`'s `again`. `focused.rs:769` passes `None` as well.
- **Design:** "From no selection, `j` selects the oldest row on screen
  and `k` the newest row on screen" and "The panel steps the paging
  watch again after a page's answer that loaded rows" (D82, accepted).
- **Input:** the user has scrolled up and presses `j` with no selection.
- **Given:** the newest row of the list, and the view jumps to the tail.
- The contract is right for the rows on screen; the shell withholds the
  fact. `None` is meant for a list that is not laid out.
- **Wrong body:** none.
- **Confidence:** high.
- **Known:** TODO.md, "The owner's answers to Q158 and Q170 in the core
  and the timeline" (open, plan task 7B). It names the timeline panel;
  the event panel's two places are not in it.

### C-4. WRONG (shell). An event panel does not re-resolve its selection after a batch

- **Where:** `crates/kyubi-ui/src/workspace/focused.rs`:
  `FocusedUi::apply` (from line 255), `chosen` (line 193),
  `move_event_row` (line 769).
- **Design:** "Selection is stored as the row's stable ID, not its
  index, and is re-resolved after every batch" (ui-and-keyboard.md,
  Applying VectorDiffs); TL-8 to TL-10.
- **Input:** the selected message in an event panel is removed, or is
  redacted and its row becomes `Other`.
- **Given:** `selection_after` is never asked. The panel keeps the old
  key, `move_selection` reads it as no selection, and with `None` for
  the screen the next `j` or `k` jumps to the newest loaded row. TL-9
  gives the nearest row that is left.
- **Wrong body:** none.
- **Confidence:** medium to high.
- **Known:** no

### C-5. DOUBT (shell, library). The scroll event's range is the one before the scroll

- **Where:** `PageWatch::step` and `NewerWatch::step`; the shell reads
  the range at `workspace/timeline_list.rs:247` and `focused.rs:386`.
- **Design:** "The handler reads only the `ListScrollEvent`'s
  `visible_range`. When `visible_range.start` is within 10 items of the
  oldest loaded item, the panel sends one paginate command"
  (ui-and-keyboard.md, Back-pagination).
- **Fact:** gpui-pre 0.3.14 (`src/elements/list.rs`) documents the range
  as "after applying the scroll event", but `StateInner::scroll`
  computes it from its `scroll_top` parameter, the top of the last
  painted frame. The new top is a local of the `else` block above.
- **Input:** the top row is place 40, and one wheel event moves the list
  to place 3. The event says 40.
- **Spec gives:** no request until another scroll event. A user who
  stops there sees no loading; a further turn of the wheel mends it.
- The contract takes the place it is given. What fails is the assumption
  that the latest event names the first row now on screen. TL-20's
  `visible_end` would inherit it.
- **Wrong body:** none.
- **Confidence:** medium (source read, not run).
- **Known:** no. TODO.md says only that no view test scrolls a laid-out
  list.

### C-6. DOUBT. An undo cannot give a mention back

- **Where:** `DraftEdit` and `spec_mentions_after`
  (`crates/kyubi-core/src/composer.rs:447` and `:322`).
- **Design:** "A chosen mention is an atomic range in the draft model";
  "How an edit moves or removes the ranges is a `kyubi-core` function
  over the edit and the range list"; "On send it becomes ... an entry in
  `m.mentions`" (ui-and-keyboard.md, The composer).
- **Input:** draft `Hi Alice`, mention (3, 8). Select all and delete: no
  mentions. Undo: the edit is `{ start: 0, end: 0, inserted: 8 }`.
  `mention: false` gives no mention, and `mention: true` makes all of
  `Hi Alice` one.
- **Spec gives:** the text back without its mention, so the message
  mentions nobody. gpui-base 0.11.0 restores its own token on undo
  (`replay_tokens`), so the field would show a pill the draft model does
  not have. The section's claim that the two agree fails here.
- **Design wants:** silent on undo. Reinserted or pasted text that holds
  a mention has the same gap.
- **Wrong body:** none.
- **Confidence:** medium.
- **Known:** no. Q108 covers the text's undo history, not mentions.

### C-7. DOUBT. A draft in edit mode is read as a command

- **Where:** `split_draft` (`crates/kyubi-core/src/composer.rs:116`).
- **Design:** "`e` on an own event ... loads the event's text into the
  draft in edit mode ... Sending calls `Timeline::edit`"
  (ui-and-keyboard.md) against "It never sends the text as a message.
  Text starting with `//` is sent literally, with one slash removed"
  (features-and-mscs.md).
- **Input:** the user sent `//shrug`, so the event's body is `/shrug`.
  `e` loads `/shrug`, and they correct it and press `enter`.
- **Spec gives:** `Command { name_end: 6, rest: 6 }`. The edit is
  refused as an unknown command or, where the text names a real one, the
  command runs. `split_draft` has no input for edit mode, and the core
  has no rule that puts the slash back when a text is loaded.
- **Design wants:** silent. Edit mode is not built, so nothing fails
  today.
- **Wrong body:** none.
- **Confidence:** medium.
- **Known:** no

### C-8. DOUBT. `enter` sends when the menu's selection is missing or stale

- **Where:** `spec_enter_step`
  (`crates/kyubi-core/src/composer.rs:418`).
- **Design:** "`enter` | send; with `completing`, accept the completion"
  (ui-and-keyboard.md, Composer).
- **Input:** a menu of 3 entries with none selected, or one whose
  selection is place 3 because the list just shrank.
- **Spec gives:** `Send`. The user meant to complete `@al`, and the
  unfinished message goes out.
- **Design wants:** accept; it does not say what a press with nothing to
  accept does.
- **Wrong body:** none.
- **Confidence:** medium.
- **Known:** Q271, for both the missing and the stale selection.

### C-9. DOUBT. Nothing relates an escaped draft to its mentions

- **Where:** `split_draft` and `edit_mentions`
  (`crates/kyubi-core/src/composer.rs:116` and `:744`).
- **Design:** "Text starting with `//` is sent literally, with one slash
  removed" (features-and-mscs.md) and "On send it becomes a
  `https://matrix.to/#/@user:server` link in `formatted_body`"
  (ui-and-keyboard.md).
- **Input:** `//hi Alice`, mention (5, 10). The text sent is
  `/hi Alice`, where the mention is (4, 9).
- **Spec gives:** the list stays in the draft's offsets. Used on the
  sent text it names `lice` and one byte past the end. No function moves
  it, and "Not proved" does not say who does. `split_draft` also ignores
  mentions, so a draft that begins with a mention whose text starts with
  `/` (a display name may) is a command.
- **Design wants:** silent. Mentions are not built.
- **Wrong body:** none.
- **Confidence:** low to medium.
- **Known:** no

### C-10. DOUBT. The end of a timeline is treated as permanent

- **Where:** `spec_newer_due` and `spec_newer_answered`
  (`crates/kyubi-core/src/timeline_list/event_panel.rs:62` and `:80`).
- **Design:** D68 opens the event in a panel of its own and says only
  that "the original timeline keeps its live tail".
- **Input:** an event panel reaches the end, then ten messages are sent
  in the room.
- **Spec gives:** no step asks again until the list is replaced, so a
  panel left open never shows them. TL-13's rule is sound for the start,
  which does not move; the end does.
- Asking again would not help with matrix-sdk 0.20.0: once the forward
  gap is gone, `paginate_forwards` answers "end" with no request. So the
  question is what the panel should do, not only what this rule says.
- **Design wants:** silent.
- **Wrong body:** none.
- **Confidence:** low to medium.
- **Known:** no. Q321 does not ask it; verification.md §36 notes the
  SDK's answer at the end.

## Considered and dropped

- **SL-1 to SL-5:** the offsets are fixed and unique; a lone slash and
  `/ text` are commands with an empty name and are refused. The four
  separators and the single skipped one are the author's choice; the
  design is silent.
- **SL-6 to SL-9 apart from undo:** adjacent mentions, an insertion at a
  bound, a range over several mentions and a mention at the draft's end
  come out as the design wants. Taking a whole mention for an edit that
  reaches into it is with the owner (Q176).
- **SL-10, the edit before the reply:** the design says "the pending
  reply or edit"; with the owner (Q176).
- **SL-11:** typing may reopen the menu; the section says so.
- **TL-1 to TL-3:** they match eyeball-im 0.9.1 and the design's table.
  An append of nothing makes the shell forget `first_visible`; harmless.
- **After an unfit diff** the timeline's mirror takes later batches
  until the reset arrives, while the event panel stops at the first.
  Brief, and documented under reading 2.
- **TL-9's order** (the row after, then before): the design is silent. A
  redaction from elsewhere moves the selection to the next message, so a
  key pressed just then acts on another event. For the owner.
- **TL-11's bound** (`< 10` for "within 10 items"): either reading fits.
- **TL-15 to TL-17:** the design has one table row; with the owner
  (Q272).
- **TL-18 on a screen with no selectable row:** with the owner (Q274).
- **TL-19, a page whose events have no rows:** pages follow one another
  with no user action until rows or the start arrive. Q275 does not name
  this case. For the owner.
- **TL-21:** a request each way may be out together; with the owner
  (Q321).
- **TL-23:** one event reached by two routes opens two panels, where D17
  wants an open context focused; with the owner (Q321). The actor gives
  one linked event one number, so links alone do not duplicate.
- **`open_event`'s `fresh`** is checked against event panels only; the
  shell's counter is shared by all contexts and never repeats.
- **Thread panels** move by the navigator's rule, not TL-5; the design
  does not put them under this component.
- **Both composers** ask `split_draft` before they send.
