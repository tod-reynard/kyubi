# Batch RL: room list, markers and moves, space paging, members, pins

Checkout 62a688f1, 2026-12-16. Everything here comes from reading
source; nothing was built or run. "RL-n" below numbers this report's
findings; the design's properties are written "property RL-n".

## Coverage

All in `crates/kyubi-core/src/`.

- `room_list.rs` (component 14): `room_facts`, `required_level`,
  `nav_tabs`, `kept_tab`, `kept_tab_after`, `strip_after`, `tab_lists`,
  `tab_entries`, `space_editors`, `space_edit_permit`, `parent_offered`,
  `space_add_permit`, `first_editor`, `next_editor`,
  `SpaceEditPermit::{account, space}`,
  `SpaceAddPermit::{account, space, child, parent}`.
- `markers.rs` (22): `marker_colour`, `marker_position`,
  `auto_marker_colour`.
- `navigator.rs` (22): `move_selection`.
- `space.rs` (28): `hierarchy_permit`, `browse_as`, `descendant_permit`,
  `joined_by`, `preview_source`, `may_ask_page`, `list_holding`,
  `collapse_target`, `dropped_with`, `may_remove`, `expand_answer`,
  `select_asks_page`, `open_answer`, `join_answer`,
  `HierarchyPermit::{account, space}`.
- `members.rs` (38): `member_order`, `selection_after`.
- `pins.rs` (40): `pin_edit`.

Not covered: none of the public functions. The proof bodies of lemmas
were not read. The shell callers were read for each function that has
one.

**Every contract fixes its answer.** No body that always refuses,
returns a constant or returns a wrong value meets any of them, so there
is no WEAK finding and no wrong body to try. What follows is either a
rule the design may not want (DOUBT) or a right contract fed or used
wrongly by the shell ("shell"). **`members.rs` has no finding.**

| # | Class | Where | Confidence | Known |
|---|---|---|---|---|
| RL-1 | WRONG, shell | tabs stop at 200 rooms | high | TODO.md, as a performance matter only |
| RL-2 | WRONG, shell | add and remove still write `m.space.parent` | high | TODO.md, Q146, Q285 |
| RL-3 | DOUBT, shell | selection is a place, not a row | high | Q322 for the navigator; no for the browser |
| RL-4 | DOUBT | an invited space is on no tab | high | no |
| RL-5 | WRONG, shell | a removed account stays "joined" on browser rows | medium | no |
| RL-6 | WRONG, shell | tabs list wrongly while the space lists are replaced | medium | no |
| RL-7 | DOUBT | rooms below a subspace are on no tab | high | no |
| RL-8 | DOUBT, shell | "no level" never reaches the core | medium | no |
| RL-9 | DOUBT | an unpin leaves an event pinned twice pinned | high | Q316 |
| RL-10 | DOUBT | a space may be added to itself | medium | no |
| RL-11 | DOUBT | the page asked for is never the expansion's | high | TODO.md |
| RL-12 | DOUBT | `auto` colours count other profiles' accounts | high | Q191 |

## Findings

### RL-1. WRONG (shell): the navigator's tabs list at most 200 rooms

- **Function:** `tab_lists`, `room_list.rs:812`, through `browse_tabs`,
  `crates/kyubi-matrix/src/account/actor.rs:1447`. The account's whole
  room list at `actor.rs:1118` has the same limit.
- **Design** (ui-and-keyboard.md, Navigator): the pinned tab is for the
  "browsed account's rooms that are not spaces and that no space's list
  holds". verification.md §14 states properties RL-11 and RL-12 as
  exactly those rooms.
- **Input:** an account with 201 rooms outside every space.
- **Spec gives:** `tab_lists` answers `true` for all 201.
- **What happens:** `entries_with_dynamic_adapters(200)` limits the
  stream to its first 200 entries until `add_one_page` is called
  (matrix-sdk-ui 0.20.0, `room_list_service/room_list.rs:440`). Nothing
  in `crates/` calls it. The least recent room is on no tab and cannot
  be reached from the navigator. Anything summed over
  `AccountEvent::Rooms` also misses it. §14's list of what is not proved
  does not mention the limit.
- **Confidence:** high.
- **Wrong body:** none; the contract is right.
- **Known:** TODO.md:7780, "Performance at scale, DWIM input composition
  and CI benchmarks", names "a fixed 200-room dynamic adapter window" as
  a hot path, and its plan (performance-and-responsiveness.md, item 6)
  mentions hiding rooms beyond 200. Neither records it as a defect of
  property RL-11 or RL-12. No Q-number.

### RL-2. WRONG (shell): adding and removing a space's child still writes `m.space.parent`

- **Function:** `space_add_permit`, `room_list.rs:1081`, and
  `parent_offered`, `room_list.rs:1045`: neither is called. The edit is
  `crates/kyubi-matrix/src/account/space_edits.rs:155-156`.
- **Design** (architecture.md, D81): "Adding a room to a space sends
  only `m.space.child` unless the user ticks an option in the add
  dialog"; of a removal, "until then it sends only `m.space.child`".
- **Input:** an account with power in both the space and the child room
  adds the child, and later removes it.
- **Spec gives:** `space_add_permit` without the option names one event;
  `SpaceEditPermit` names one event.
- **What happens:** the SDK's `add_child_to_space` also sends the
  child's `m.space.parent`, and `remove_child_from_space` clears it. A
  second state event goes out in a room the user was not asked about.
- **Confidence:** high.
- **Wrong body:** none.
- **Known:** TODO.md:3597, "The owner's answer to Q146 in the core and
  the shell", and TODO.md "Spaces: the rest of the module"; Q146
  (answered) and Q285 (open, holds the shell work). The removal and the
  add without the option rest on none of Q285's readings.

### RL-3. DOUBT (shell): the selection is a place, so it moves to another room when the list changes

- **Function:** `move_selection`, `navigator.rs:101`, which takes and
  gives a place. Shell: `nav.selection`; `AccountEvent::TabRooms`
  (`crates/kyubi-ui/src/accounts.rs:350`) does not adjust it; it is used
  by `open_selected_room` (`workspace.rs:954`) and the navigator's
  report action (`workspace/reporting.rs`). The space browser's
  `BrowserUi.selection` is the same (`workspace/space_browser.rs:1205`).
- **Design:** silent for both. ui-and-keyboard.md gives only "open the
  selected room through the browsed account". The members view keeps its
  selection on the member (property MB-8).
- **Input, navigator:** rooms `[A, B]`, A selected (place 0). A message
  arrives in B and the list becomes `[B, A]`. The user presses `enter`,
  or `space r r`.
- **Spec gives:** nothing about a changed list; place 0 is now B, so B
  is opened or reported.
- **Input, space browser:** the row below an expanded subspace is
  selected when the subspace's page arrives. The place now holds one of
  the new rows, and `enter` or `shift-enter` acts on that row. An open
  join or edit question keeps its room and is not affected.
- **Design would want:** for the owner; most likely the same room.
- **Confidence:** high on the behaviour.
- **Wrong body:** none.
- **Known:** the navigator: TODO.md:4434, "The navigator's selection
  when its list reorders", and Q322. The space browser: no; Q322 and the
  item speak of the navigator only.

### RL-4. DOUBT: an invited or knocked space is on no tab

- **Function:** `spec_tab_lists`, `room_list.rs:175`; `tab_lists`,
  `:812`.
- **Design:** open-questions.md, Q137, answered 2026-12-12: "a tab lists
  every room the account has not left, invites and knocks included".
  ui-and-keyboard.md: the pinned tab is for "rooms that are not spaces".
  For an invited space the two do not agree.
- **Input:** `RoomFacts { left: false, is_space: true }` for a space the
  account is invited to, held by no space's list.
- **Spec gives:** `false` for `Outside` (it is a space) and for every
  `Space` tab (no list holds it). It has no tab of its own either, since
  tabs are the joined spaces. The navigator never shows the invitation.
- **Design would want:** by Q137's words, one tab that lists it. The
  question's text speaks of rooms, so the owner may not have meant
  spaces.
- **Confidence:** high on the behaviour; medium that it is unwanted.
- **Wrong body:** none.
- **Known:** no. Q137 is related and does not mention spaces.

### RL-5. WRONG (shell): a removed account stays marked as joined on space-browser rows

- **Function:** `joined_by`, `space.rs:595`, fed by
  `JoinedSets::joined`,
  `crates/kyubi-ui/src/workspace/space_edit.rs:139`.
- **Design** (features-and-mscs.md, Spaces): a row shows "whether each
  local account has" joined.
- **Input:** accounts 1 and 2 have joined room R, and a browser of
  account 1 lists R. Account 2 is removed in this session.
- **Spec gives:** exactly the accounts whose given set holds R, which is
  right for what it is given.
- **What happens:** `by_account` is only ever inserted into
  (`space_edit.rs:181`). `account_removed` (`workspace/removal.rs:498`)
  does not prune it, and `refresh_joined` skips a removed account
  because its command fails. The account's slot stays in `accounts`, and
  neither the drawn row (`space_browser.rs:1982`) nor the snapshot
  (`:1901`) filters on `removed`. So the row goes on saying "joined by"
  account 2 until the window closes.
- **Design would want:** account 1 alone.
- **Confidence:** medium; read through the code, not run.
- **Wrong body:** none.
- **Known:** no.

### RL-6. WRONG (shell): the tabs list wrongly while the SDK replaces the space lists

- **Function:** `tab_lists`, `room_list.rs:812`, through `browse_tabs`,
  `actor.rs:1447`, the arm of `filter_stream`.
- **Design** (ui-and-keyboard.md, Navigator): the pinned tab is for
  rooms "that no space's list holds".
- **Input:** one space holding R; the space graph changes. matrix-sdk-ui
  0.20.0 (`spaces/mod.rs`, `update_space_state_if_needed`) replaces the
  filters with a `clear` and an `append`, as it does the joined spaces,
  and a batch can hold the `clear` alone.
- **Spec gives:** with `lists = []`, `true` for R on the pinned tab and
  `false` for every room on the space's tab.
- **What happens:** the actor sets that filter at once. The browsed tab
  lists every room of every space, or goes empty, until the second
  batch. The contents of the browsed tab change under the selection
  (RL-3), so a key pressed then can act on another room.
- **Design would want:** what properties RL-16 and RL-20 give the tab
  and the strip for the same split: keep what was shown. `tab_lists` has
  no way to be told the lists are being replaced, and §14 does not list
  this among what is not proved.
- **Confidence:** high that nothing waits; low on how often it shows.
- **Wrong body:** none.
- **Known:** no. TODO.md, "The navigator's lists from the core", records
  the split for the joined spaces only.

### RL-7. DOUBT: rooms below a subspace are on no tab

- **Function:** `spec_tab_lists`, `room_list.rs:175`.
- **Design** (architecture.md, D38): "The room tree below lists the
  chosen space's rooms and subspaces as a tree, like a code editor's
  file tree." ui-and-keyboard.md records that the tree is flat for now
  and that a space tab lists the space's direct children.
- **Input:** top-level space S with joined subspace T, and T with joined
  room R.
- **Spec gives:** tab S lists T and not R; the pinned tab leaves R out
  because T's list holds it. `enter` on T opens T's own timeline. R is
  reached only through the space browser or another way to open a room.
- **Design would want:** R on S's tab, under T. Until the tree is built,
  the owner should say whether R may be on no tab.
- **Confidence:** high on the behaviour. ui-and-keyboard.md records the
  flat list, but not that R is then nowhere.
- **Wrong body:** none.
- **Known:** no. TODO.md:7514, "Reconcile the multi-account navigator
  with free split panels", reworks the navigator without naming this.

### RL-8. DOUBT (shell): "no level" never reaches `required_level`

- **Function:** `required_level`, `room_list.rs:611`, called in
  `crates/kyubi-ui/src/workspace/space_edit.rs` with a level from
  `crates/kyubi-matrix/src/account/facts.rs:224`.
- **Design** (verification.md §14, property RL-18): a level is given,
  "or none when the account's actor read no level", and then the highest
  level is asked for.
- **Input:** a space of a room version before 12 whose power levels
  cannot be read, and an account that created it and was later demoted.
- **Spec gives:** for `None`, the highest level, so no offer.
- **What happens:** `power_levels_or_default()` answers with Matrix's
  defaults when the read fails, so the core is given `Some(50)` and the
  creator's default 100. The account is offered the edit, and the
  homeserver refuses it.
- **Design would want:** no offer, as property RL-18 says; or the design
  says that defaults stand in. The report planned for `parent_offered`
  (property RL-21) would have the same gap.
- **Confidence:** high on the code, low on how often it matters.
- **Wrong body:** none.
- **Known:** no. TODO.md:1315 lists property RL-18's reading for the
  owner and does not say that the shell never gives `None`.

### RL-9. DOUBT: an unpin of an event pinned twice leaves it pinned

- **Function:** `spec_pin_edit`, `pins.rs:40`; `pin_edit`, `:76`.
- **Design** (features-and-mscs.md, Pinned events): adds or removes "the
  event as `Room::pin_event` would".
- **Input:** `pin_edit([2, 1, 2], 2, Unpin)`.
- **Spec gives:** `[1, 2]`. The event is still pinned after the user
  unpinned it.
- **Design would want:** following the SDK, this; following the user's
  action, `[1]`.
- **Confidence:** high on the behaviour.
- **Wrong body:** none.
- **Known:** Q316.

### RL-10. DOUBT: a space may be added to itself

- **Function:** `space_add_permit`, `room_list.rs:1081`, and
  `space_edit_permit`, `:995`, the one the shell asks today.
- **Design:** silent. The room picker lists all the account's joined
  rooms, the browser's own space and its present children included.
- **Input:** `space = 5`, `child = 5`, an account at the level.
- **Spec gives:** a permit for an `m.space.child` event in space 5 that
  names space 5. The SDK drops the cycle from its own graph, so the user
  sees nothing happen, while the event stands for every other client.
- **Design would want:** probably a refusal, or a picker without the
  space.
- **Confidence:** high on the contract, medium on the user's path.
- **Wrong body:** none.
- **Known:** no. Q285's five readings do not include it.

### RL-11. DOUBT: with the selection at the end of an expansion, its next page is not asked for

- **Function:** `select_asks_page`, `space.rs:838`; `may_ask_page`,
  `:664`.
- **Design** (features-and-mscs.md, Spaces): children "load on expand,
  and the next page loads when the cursor reaches the end".
- **Input:** the browser's own list is at its end; its last child is an
  expanded subspace with more pages; the selection moves to the last
  row.
- **Spec gives:** `true`, which the shell takes as the browser's own
  list. `may_ask_page` is then `false` for it and nothing loads. The
  subspace's next page comes only from the explicit action.
- **Design would want:** by its words, the subspace's next page.
- **Confidence:** high on the behaviour.
- **Wrong body:** none.
- **Known:** TODO.md:1592, property SH-14's item, and the reading in
  verification.md §28. No Q-number.

### RL-12. DOUBT: `auto` marker colours count the accounts of other profiles

- **Function:** `marker_position`, `markers.rs:107`;
  `auto_marker_colour`, `:148`, fed the registry's orders
  (`crates/kyubi-matrix/src/account/manager.rs:431`).
- **Design** (accounts-and-crypto.md, Account markers): accounts next to
  each other in the order always differ.
- **Input:** orders 0 and 8 in profile "work", 1 to 7 in "personal".
- **Spec gives:** positions 0 and 8, so one colour for both. They are
  the only two markers on the work window's rail, next to each other.
- **Design would want:** two colours, if the order meant is the
  window's; one colour is right if it is the registry's.
- **Confidence:** high on the behaviour.
- **Wrong body:** none.
- **Known:** Q191, whose last question is whose orders are counted.

## Considered and dropped

- A removal's permit uses the reports from when its question opened, not
  from the confirmation: the homeserver refuses a stale one, and no
  design sentence asks for a fresh read of a removal.
- `descendant_permit` and the own-space check compare keys the shell
  made itself: only the account check can refuse in practice. No wrong
  permit follows.
- The actor's `edit` does not compare the permit's account and space:
  documented at the function; one caller makes both.
- `list_holding` sends a join over the first row's list that names the
  room, while a preview uses the selected row's: a written reading
  (§28), and the difference shows only when a room is in two lists.
- `preview_source` for joined and banned: matches the SDK's
  `get_room_preview` at the locked version.
- Property RL-17 (banned counts as left): matches the SDK's `non_left`
  filter.
- A joined space on a cycle with no root would have no tab: the SDK
  removes cycles from its graph.
- A removed child staying listed because its event is emptied, not
  deleted: the empty content does not deserialize and the child leaves
  the graph.
- `move_selection` with `To(i)` out of range keeps the selection: the
  shell refuses `1` to `9` out of range itself.
- `may_ask_page` after a failed page: both states the shell can report
  then allow asking again.
- `marker_orders` falling back to the window's accounts when the
  registry cannot be read: documented.
- `member_order`'s readings (filter by name alone, order by code point,
  members without a name last): written, and Q178 covers the filter.
- `selection_after` has no caller: the members view follows the same
  rule itself (Q250).
- `strip_after` before the first batch: the pinned tab alone, which is
  right for an account whose spaces are not known.
- Rows of the old tab arriving after a tab change: the SDK switches the
  stream and sends a reset.
- An account listed twice among the candidates is refused unless every
  entry may edit: the safe side, and the shell lists each once.
- A child room that already has a canonical parent: Q285, reading 5.
- `lemma_mb1` and `lemma_mb2` assume no more members than a `usize`
  counts: true of every slice.

## Where the design is silent

- What the navigator's and the space browser's selections follow (RL-3).
- Where a space the account is invited to is shown (RL-4).
- Whether a room below a subspace may be on no tab until the tree is
  built (RL-7).
- Whether Matrix's default power levels stand in for a failed read
  (RL-8).
- Whether a space may be added to itself, or a present child again
  (RL-10).
- Whose accounts `auto` colours count (RL-12, Q191).
