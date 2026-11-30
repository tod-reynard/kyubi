# Verification ledger

The record of Kyubi's experiment in verifying a practical application
with AI-written Verus proofs (R8, D18 in
[architecture.md](architecture.md#decision-records)). Every attempt to
verify a component or a verified island gets an entry here. That
includes attempts that failed and attempts that were abandoned. Write
the entry in the same commit as the work it describes.

[verification.md](verification.md) says *what* is to be proved. This
file says *what happened*. The aggregate of these entries is the
experiment's result. Entries are never deleted. A later attempt at the
same component is a new entry that links the earlier one.

## How to write an entry

Add a `###` section under *Entries*, newest last, titled
`YYYY-MM-DD, <component>, <outcome>`. The outcome is one of `verified`,
`partly verified`, `not verified` or `abandoned`. Then fill in these
fields, writing "none" rather than leaving one out:

- **Component and properties**: the component's section in
  verification.md, and the property IDs attempted, proved and not
  proved.
- **Kind**: core (in `kyubi-core` or `kyubi-socks`) or island (in which
  shell crate).
- **Versions**: the Verus release, `vstd` pin and Rust toolchain.
- **Model and effort**: the model ID and effort level that did the work
  (for example `claude-fable-5-2`, `xhigh`), the harness (Claude Code,
  Codex, ...), and any switch to another model during the task, such as
  a cyber-flag rerun or a fallback to another provider. If several
  models worked on the component, give one line per attempt. Without
  this field, entries cannot be compared across models, and the
  experiment cannot say which model reached how far.
- **Size**: exec lines and proof lines (spec, proof functions,
  invariants and hints together), and their ratio. Count with the same
  method every time and name it.
- **Effort**: agent sessions and wall-clock time, attempts until the
  proof first went through, and verification time of the final version.
- **Human help**: skeletons, invariants or lemmas a person wrote or
  corrected, and what each was.
- **Unsupported features met**: each Verus limitation hit, and the
  workaround (restructured code, a trusted assumption) or the stop.
- **Trusted assumptions added**: every `assume_specification`,
  `external_body`, `external_type_specification` or axiom, with what it
  assumes about which library function. Only islands may add them for
  library calls, and the user reviews them.
- **Spec review**: who reviewed the specification against
  verification.md, and what the review changed. A proof of a wrong spec
  proves nothing, so this field matters more than the proof time.
- **Upgrade breakage**: on later Verus upgrades, what broke and what it
  took to fix. Append these as dated lines to the original entry.
- **Left unverified**: what remains ordinary tested code and why, by
  exception class from verification.md.
- **Notes**: anything a later reader of the experiment should know.

## Entries

The workspace layout (TODO.md, *Verified core*) was the first component
planned; its entry is the last one dated 2026-11-29.

Milestone M0 (2026-11-29) attempted no component, so it adds no entry.
It ran the gate (`--no-cheating`, `-V check-api-safety`) on the empty
`kyubi-core` and `kyubi-socks`, and on a temporary probe module in
`kyubi-core` that tested derives and lints inside `verus!` (4 verified,
not committed). The model was `claude-opus-5-5` in Claude Code, and the
verus-prover subagent was not used, since there was no proof to write.
The toolchain facts it found are the answers to Q13, Q51, Q55 and Q56 in
[open-questions.md](open-questions.md#settled-by-a-test-or-prototype).

### 2026-11-29, Appearance resolution, verified

- **Component and properties**:
  [12. Appearance resolution](verification.md#12-appearance-resolution),
  in `kyubi-core::appearance`. Attempted and proved: AP-1 and AP-2. Not
  proved: none. AP-1 is stated in the `ensures` of `resolve` and, over
  the spec model `spec_resolve`, by `lemma_ap1_forced_mode_ignores_os`
  and `lemma_ap1_system_follows_os`. AP-2 (totality) has no clause of
  its own: `resolve` is a public exec function with no `requires`, and
  Verus checks the rest.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.
- **Model and effort**: `claude-fable-5-2`, `xhigh`, as the verus-prover
  in a T3 Code child task (Claude Code harness) in a git worktree. No
  switch of model. The harness's advisor tool, a reviewer model whose ID
  the session does not show, reviewed the plan for this task's three
  components (12, 15 and 19) once, before any code was written.
- **Size**: 30 exec lines and 35 proof lines (10 spec, 25 proof), ratio
  1.2. The release zip does not ship `line_count`, so the lines were
  counted by a script over the formatted source: non-blank, non-comment
  lines; `spec fn` items and ghost types are spec; `proof fn` items,
  `requires`, `ensures`, `invariant` and `decreases` clauses, `proof`
  blocks, asserts and ghost lets are proof; everything else is exec,
  type definitions and `use` lines included. The other entries of this
  date use the same script.
- **Effort**: one agent session of about 80 minutes for components 12,
  15 and 19 together, about 5 minutes of it here, after 13 minutes of
  reading shared by the three. The proof went through on the first run.
  Verification of the module: 86 ms, of which 1 ms in the solver
  (`--time` on a focused run). The whole crate's gate run with the three
  modules takes 3.4 s, 0.95 s of it in the solver.
- **Human help**: none.
- **Unsupported features met**: verusfmt 0.7.4 moves a comment that
  directly follows `ensures` to column 0 and adds a blank line after it.
  The first clause is written before any comment.
- **Trusted assumptions added**: none.
- **Spec review**: not reviewed by a person. The agent compared each
  `ensures` with AP-1, and ran all six pairs of mode and OS appearance
  in a scratch program outside the repository, which is not committed.
- **Upgrade breakage**: none yet.
- **Left unverified**: converting GPUI's `WindowAppearance` to
  `OsAppearance` and applying the answer to the theme, in `kyubi-ui`.
  They decide nothing, so they fall under no exception class.
- **Notes**: the types derive `Clone`, `Copy`, `PartialEq` and `Eq`.
  They have no `Debug`: D30's `fmt` module is not written yet.

### 2026-11-29, Data root and the automation gate, verified

- **Component and properties**:
  [19. Data root and the automation gate](verification.md#19-data-root-and-the-automation-gate),
  in `kyubi-core::dirs`. Attempted and proved: DR-1 to DR-4 and AG-1 to
  AG-4. Not proved: none. `choose_root` states DR-1 to DR-4 clause by
  clause; `lemma_dr2_release_ignores_environment` proves that two
  release-build calls that differ only in the environment value give the
  same answer. `automation_may_start` states AG-1 as an equivalence with
  `gate_open`, AG-2 over its arguments, and AG-3 as equality with
  `first_refusal`; `lemma_ag3_reason_is_first_failing_condition` says
  for each reason exactly when it is given. AG-4 (totality) has no
  clause of its own, as in the entry above.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.
- **Model and effort**: `claude-fable-5-2`, `xhigh`, as in the entry
  above, in the same session. No switch of model.
- **Size**: 136 exec lines and 250 proof lines (82 spec, 168 proof),
  ratio 1.8, by the script the entry above describes.
- **Effort**: about 20 minutes of the session. The proof first went
  through on the sixth focused run: one run stopped on a syntax rule,
  one on a loop invariant that did not restate facts from before the
  loop, and three on a nested quantifier (below). Five more runs were
  needed before the gate passed, two of them the Verus panic below and
  the probe that isolated it. Verification of the module: 400 ms, of
  which 122 ms in the solver.
- **Human help**: none.
- **Unsupported features met**:
  - **`-V check-api-safety` panics on `String`'s `==`.** A call to
    `<String as PartialEq>::eq` in exec code makes Verus panic at
    `vir/src/safe_api.rs:212` ("no entry found for key") in the gate
    run; a ten-line probe function reproduces it, and the same code
    verifies without the flag. The line looks each method of a trait up
    in a map of the crate's functions; that the map lacks the
    `PartialEq` methods the crate does not use is an inference from
    reading `safe_api.rs` at the pinned commit. Probes with `u64::from`
    and `String::clone`, two other trait calls, pass. Workaround:
    `same_name` compares the UTF-8 bytes through `String::as_str` and
    `str::as_bytes`, and proves that equal encodings mean equal strings
    with `vstd::utf8::encode_utf8_decode_utf8`, a lemma `vstd` proves.
  - **`matches` followed by `&&`** on the right of `==>` is a syntax
    error ("matches with && is currently not allowed on the
    right-hand-side of most binary operators"). The clauses use
    `is Some` and `->0`.
  - **A trigger inside a nested quantifier is not seen.** In
    `forall|i| ... ==> exists|j| ... stored[i] ...` the term `stored[i]`
    occurs only inside the `exists`, so the solver never instantiates a
    fact about it. AG-2 is written through the predicate `listed`, which
    puts the term in the outer clause.
  - **No `vstd` specification for `<[T]>::is_empty`.** The code binds
    `len()` and compares it with 0, which also keeps clippy's `len_zero`
    quiet.
  - **A ghost field warns in the erased build.** rustc reports a
    `Ghost<T>` field as never read (`dead_code`), and `#[allow]` is
    itself denied by the workspace lints. The field is named `_asked`.
- **Trusted assumptions added**: none. The proof leans on `vstd`'s own
  specifications of `String::as_str`, `str::as_bytes`, slice `len` and
  slice indexing.
- **Spec review**: not reviewed by a person. The agent compared each
  `ensures` with DR-1 to DR-4 and AG-1 to AG-4, planted `assert(false)`
  in the gate function, its two helpers and two of the lemmas to rule
  out a vacuous proof (Verus rejected each), and ran all eight
  `choose_root` inputs, an accepted gate and each of the six refusals in
  a scratch program outside the repository, which is not committed.
  Choices a reviewer should check: homeserver names are compared as
  exact strings, with no case folding or normalising, so the shell must
  pass them in one form; the gate reads `root` as given and does not
  recompute it from `choose_root`.
- **Upgrade breakage**: none yet.
- **Left unverified**: reading the flags, the environment and the
  harness file, joining `CONFIG_DIR`, `DATA_DIR` and `CACHE_DIR` onto
  the root, drawing the indicator, and the endpoint's start function
  taking the `AutomationPermit`, in the shell. They decide nothing; a
  shell integration test is to check that the endpoint cannot start
  without the permit.
- **Notes**: `AutomationPermit` holds one private ghost field, the
  question the gate was asked, and a type invariant saying the gate was
  open for it. It has no `Clone` and no constructor but
  `automation_may_start`. `GateQuestion` is a ghost struct, but the
  erased build keeps it as an ordinary public type that nothing needs to
  construct. `CONFIG_DIR`, `DATA_DIR` and `CACHE_DIR` are `&str`
  constants inside `verus!`, which Verus accepts.

### 2026-11-29, Keyboard tools, partly verified

- **Component and properties**:
  [15. Keyboard tools](verification.md#15-keyboard-tools), in
  `kyubi-core::keys`. Attempted and proved: KT-1, KT-2 and KT-3 for
  `which_key`, KT-9, KT-10 and KT-11 for `rank`, and KT-8 (totality) for
  both. Not attempted: hint mode, KT-4 to KT-7, and the part of KT-8
  about label lengths. What carries each property:
  - KT-1 is an equivalence in the `ensures` of `which_key`.
  - KT-2 is `entry_shows` (the count equals `count_under` and is at
    least 1), the clause that every binding extending the pending
    sequence has an entry, `lemma_kt2_one_entry_per_keystroke`,
    `lemma_kt2_entry_has_a_pending_binding` and
    `lemma_kt2_other_bindings_are_under_no_entry`.
  - KT-3 is `label_for`, `in_key_order`,
    `lemma_kt3_label_is_first_binding_else_first_group` and
    `lemma_kt3_order_depends_only_on_keystrokes`.
  - KT-9 is three clauses of `rank` (only matching entries, every
    matching entry, no index twice) and
    `lemma_kt9_empty_query_matches_every_entry`.
  - KT-10 is `in_rank_order` and
    `lemma_kt10_order_depends_only_on_inputs`, which proves that two
    lists in rank order that rank the same entries are equal.
  - KT-11 is the definition of `score` as the best total over all
    matchings, `lemma_kt11_score_is_best_total` and
    `lemma_kt11_prefix_scores_highest`.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.
- **Model and effort**: `claude-fable-5-2`, `xhigh`, as in the two
  entries above, in the same session. No switch of model. Before the
  proofs were written the advisor model confirmed the shape of the two
  table lemmas (one shared state for both, and a proof function that
  returns the matching it builds), and advised separate rows for reading
  and writing in the table code.
- **Size**: 281 exec lines and 1,064 proof lines (292 spec, 772 proof),
  ratio 3.8, by the script the first entry of this date describes.
- **Effort**: about 50 minutes of the session. Which-key verified on its
  first focused run and passed the gate at once. The ranking's
  spec-level lemmas (the table bounds every matching; the table's value
  is some matching's total) verified on their first run, and so did the
  first version of the ranking code. The gate then refused that version
  (below). The rewrite failed once, three runs located the cause, and
  the next run passed. The two lemmas on uniqueness of the order
  verified on their first run. A scripted trim then removed 42 of 69
  single-line asserts and 13 unused witness bindings, re-verifying after
  each removal. Verification of the module: 1.8 s, of which 1.1 s in the
  solver, 2.9 million rlimit units over 51 functions; no function has a
  raised rlimit.
- **Human help**: none. The skill expects inductive lemmas of this kind
  to need a human skeleton; here the agent proposed the skeleton and the
  advisor model reviewed it.
- **Unsupported features met**:
  - **`-V check-api-safety` rejects every call to a `vstd` exec function
    that has a `requires`.** `vec[i]` fails the gate with "safe API
    violation: `requires` clause is nontrivial for function
    `vstd::std_specs::vec::vec_index`". Probes show the same for
    `Vec::set`, `Vec::insert` and `Option::unwrap`; slice indexing
    passes. The check runs over the merged crate, so it meets the `vstd`
    functions the crate calls and treats them as part of kyubi's public
    API. Workaround: the code reads vectors through `as_slice()` and
    writes them only with `push`, `clear` and `core::mem::swap`. That
    ruled out an insertion sort. The table rows are rebuilt by `push`
    and swapped in, and `rank` lists the matching entries one score
    level at a time.
  - **A trigger in the second conjunct is not seen.** With the invariant
    `forall|p| ... ==> ceiling is Some && listed_from(.., order[p])`,
    the solver could not re-prove the invariant it had just assumed:
    when `ceiling is Some` is in doubt, the term `order[p]` sits in a
    part of the formula the solver treats as irrelevant, and the
    quantifier never fires. Both conjuncts are now one predicate,
    `listed_above`.
  - **`by (compute)` timed out** in a probe that evaluated `best_tail`
    on eight example entries of up to six elements. `reveal_with_fuel`
    proved four of the examples, on entries of two and three elements.
  - **Clippy reaches the erased code.** A `proof` block as the last
    statement of a branch trips `semicolon_if_nothing_returned`, so the
    block comes before the assignment it supports.
- **Trusted assumptions added**: none. The proof leans on `vstd`'s own
  specifications of `Vec::new`, `push`, `clear`, `as_slice` and `len`,
  slice `len` and indexing, `Option::is_none` and `core::mem::swap`.
- **Spec review**: not reviewed by a person. The agent compared each
  `ensures` with KT-1 to KT-3 and KT-9 to KT-11, planted `assert(false)`
  in every exec function of the module and in all of its lemmas but one
  to rule out a vacuous proof (Verus rejected each), proved four example
  scores against the table (7, 5, 4 and no match), and ran a scratch
  program outside the repository, not committed: a which-key case with
  every label kind, and 4,000 pseudo-random ranking cases against a
  brute-force scorer written from KT-11's wording. Points where
  verification.md leaves a choice, for a reviewer to settle:
  - a binding equal to the pending sequence adds no keystroke, so it is
    under no entry;
  - when several bindings complete on the same keystroke the label is
    the action of the one with the lowest index, and likewise for
    several key groups with one prefix, so a label can depend on the
    order of the input even though the order of the entries does not;
  - an entry that both completes a binding and is a prefix of longer
    ones is labelled with the action;
  - `score` is 0 for an entry the query is not a subsequence of, and 0
    for every entry when the query is empty;
  - KT-11's last sentence is proved in a stronger form: an entry with
    the query as a prefix scores at least as high as *any* entry.
- **Upgrade breakage**: none yet.
- **Left unverified**: interning keystrokes, actions and group names to
  integers, and assigning keystroke numbers in display order; mapping an
  action to the first line of its documentation; that the bindings
  passed are the ones GPUI returned; case folding the query and the
  entry names into code points (EX-3). Hint mode is not written.
- **Notes**: `rank` takes time proportional to the query length times
  the entry length for each entry, and then to the number of matching
  entries times the number of distinct scores among them; scores are at
  most three times the query length plus one. Totals are `u128`, so no
  length limit is needed: a total is at most six points a code point.
  `which_key` rescans the bindings once for each entry it makes. A gate
  run on sources unchanged since the last passing gate run is a cargo
  cache hit and prints no `verification results` line.

### 2026-11-29, Workspace and layout tree, partly verified

- **Component and properties**:
  [1. Workspace and layout tree](verification.md#1-workspace-and-layout-tree),
  in `kyubi-core::layout`: the exec arena with generational `NodeId`s,
  the spec model, the 14 reads and the 26 edits of the M1 contract.
  Attempted: WF-1 to WF-17 as the type invariant, LT-0 to LT-11, LT-13
  to LT-15, LT-18, LT-21 to LT-23, LT-26 to LT-28, LT-33 and the push
  rule of LT-36. Not attempted, because their edits are not written yet:
  LT-12, LT-16, LT-17, LT-19, LT-20, LT-24, LT-25, LT-29 to LT-32,
  LT-34, LT-35, LT-37, and `undo` and `redo` themselves (LT-36).

  Proved in full, as the section states them:
  - WF-1 to WF-17 are `WorkspaceModel::wf`, the type invariant of
    `Layout`. The invariant is stronger than the section in three
    places: every node stores its region and its exact depth, `mru`
    begins with the focused group, and a region's root group is never
    collapsed.
  - LT-0: `single` ensures `is_single`; `lemma_lt0_single_wf`.
  - LT-1: the type invariant, which Verus checks on every edit;
    `lemma_lt1_layout_is_well_formed`.
  - LT-2: every edit's error branch ensures
    `final(self)@ == old(self)@`, the whole workspace model with its
    histories. Each edit works on a copy of the arena and installs it
    only on success. LT-2 is a statement about each edit's result, so it
    has no lemma of its own.
  - LT-14: `move_post` in the `ensures` of `move_panel`, which says the
    panel is in the destination's group and that the group is in the
    region it was in; `lemma_lt14_move_loses_no_panel`.
  - LT-6 for `swap`: `swap_nodes`; `lemma_lt6_swap_keeps_panels`.
  - LT-7: `clamp_delta` in the `ensures` of `resize`;
    `lemma_lt7_resize_keeps_sum`.
  - LT-11: every edit's `ensures` gives the facts of each panel that
    survives it; `lemma_lt11_identity_kept`.
  - LT-13: `lemma_lt13_one_region_one_group`, from the invariant.
  - LT-15: `lemma_lt15_equalize_spares_other_regions`,
    `lemma_lt15_focus_changes_no_tree`, `same_outside` in the `ensures`
    of `close_others`, and `focus_move_answer`, which lets a move leave
    its region only when the region has no candidate.
  - LT-26: `merge_post` and `split_out_post`;
    `lemma_lt26_merge_keeps_panels`,
    `lemma_lt26_split_out_keeps_panels`.
  - LT-27: the `ensures` of `draw_state`;
    `lemma_lt27_focused_group_drawn_in_full`.
  - LT-28: `lemma_lt28_no_self_target`, from the invariant.
  - LT-33: `move_group_post`, `closed_set_post` and the `ensures` of
    `flip_axis`; `lemma_lt33_move_group_keeps_panels`,
    `lemma_lt33_close_removes_named_panels`.
  - The push rule of LT-36: `pushed`, `replaced` and `resized` in every
    edit's `ensures`; `lemma_lt36_edit_pushes_undo`,
    `lemma_lt36_focus_pushes_nothing`.

  Proved with a stated difference from the section:
  - LT-3. `split` adds exactly one panel
    (`lemma_lt3_split_adds_one_panel`). `insert` adds exactly one panel,
    except into the centre group that holds the start panel: there the
    new panel replaces the start panel
    (`lemma_lt3_insert_adds_one_panel`). LT-3 and WF-10 cannot both hold
    in that case; see *Spec review*.
  - LT-6 for `swap_next` and LT-21. `swap_partner`, and `focused_post`,
    `region_target` and `toggle_target` in the `ensures` of
    `focus_dock`, `toggle_dock_focus` and `focus_group`;
    `lemma_lt21_reading_order_lists_each_group_once`. Where these
    properties say "first in `reading_order`" or "the group after `g` in
    `reading_order`", the `ensures` says: of some sequence that
    satisfies `is_reading_order`. That only one sequence does is not
    proved; it needs LT-9's disjointness, since two groups with the same
    corner could stand in either order.
  - LT-5. `move_post`, `plan_meets` and `landed` state where the panel
    lands for `Into` and `Beside`, that an emptied source group is
    removed, and that the moved panel's `opened_by` is cleared
    (`lemma_lt5_move_puts_panel_at_dest`). For `Region(r)` the `ensures`
    says only that the panel lands in region `r`, in one of its groups,
    in a new group beside one, or as a new dock's single group. Which
    group it is, and the rule for a navigation panel moved into the
    centre from a dock, are in the code and not in the `ensures`.
  - LT-4. `close_post` states the panel set, the start-panel rule,
    `LastPanel`, the promotion of a split left with one child, the focus
    rule, the hidden emptied dock and the entry at the front of `closed`
    (`lemma_lt4_close_removes_exactly_p`,
    `lemma_lt4_emptied_dock_is_hidden`). For the edits that close
    several panels (`close_group`, `close_other_tabs`, `close_others`)
    the `ensures` states the panel set and that the closed list grew by
    some entries; it does not say which entries, in what order, nor
    where focus lands.
  - LT-8. `focus_move_answer` states the candidates, the edge step, the
    pick (first in `mru`, else largest overlap, else smallest cross-axis
    start) and that `None` means no candidate
    (`lemma_lt8_focus_move_stays_in_region`,
    `lemma_lt8_none_means_no_candidate`). Not proved: that the pick is
    unique when two candidates tie on overlap and start, which needs
    LT-9's disjointness. For the edge step the pick is first in `mru`,
    else smallest cross-axis start.
  - LT-18. `lemma_lt18_no_link_dangles` (no link names a dead panel or
    group, from the invariant) and `lemma_lt18_links_come_from_repair`:
    after `close`, `merge`, `split_out` and `move_group` the link set is
    exactly `repaired_links` of the old one. For `move_panel`,
    `close_group`, `close_other_tabs` and `close_others` the `ensures`
    does not state the link set, and only the invariant says that no
    link dangles. No edit of this task makes a link, so every link set
    reachable through the public API is empty: the proofs hold for any
    link set the invariant allows, but nothing has run them on one.
  - LT-22. `collapse_post` and the `ensures` of `restore`
    (`lemma_lt22_collapse_changes_one_flag`,
    `lemma_lt22_restore_undoes_collapse`). When another expanded group
    of the region is in `mru`, focus goes to the first such. When none
    is, the `ensures` allows two outcomes: focus goes to some expanded
    group of the region, not necessarily the first in `reading_order`,
    or focus stays on the collapsed group. The code never does the
    second, and in the smoke run below all 1,628 collapses of the
    focused group moved focus, but that every region with a collapsible
    group holds another expanded group is not proved.
  - LT-23, without `dock_extents`. `clamp_dock` in the `ensures` of
    `resize_dock`, and the `ensures` of `set_dock_visibility`
    (`lemma_lt23_dock_size_clamped`). `dock_extents` is not written; its
    yield rule exists only inside the spec of `draw_state`.

  Not proved:
  - LT-9, the pairwise disjointness of a region's tab-group rectangles.
    Proved: every rectangle lies within its region's square, and the
    children of a split tile it along its axis with the remainder in the
    last child (`lemma_lt9_children_tile`); collapsing changes no
    rectangle (`lemma_lt9_collapse_keeps_rects`). There is no public
    `rects(r, area)`: the geometry is the fixed square of side `EXTENT`.
  - LT-10 across edits. Proved: every edit and read answers a stale or
    unknown ID with an error or `None` and acts on no other node. Not
    proved: that an ID, once stale, never resolves again. The arena
    bumps a slot's generation when it frees it and retires a slot at
    `u32::MAX`, but the model does not carry generations, so no
    `ensures` says a new node's ID differs from every earlier one.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, `xhigh`, as the verus-prover
  in a T3 Code child task (Claude Code harness), in the checkout the
  parent agent was also working in. No switch of model. The harness's
  advisor tool, a reviewer model whose ID the session does not show, was
  consulted before the design was fixed and before the end. Its first
  advice shaped the invariant: store each node's exact depth and relabel
  on promotion, and build one edit end to end (`commit` and `close`)
  before the rest.

- **Size**: 3,855 exec lines and 10,345 proof lines (2,080 spec, 8,265
  proof), ratio 2.7, over `layout.rs` and the sixteen files under
  `layout/`. Counted by the definition the first entry of this date
  gives. That entry's script was not available to this task, so it was
  written again; the new script gives the three earlier entries' numbers
  exactly on their modules. `fmt.rs` (303 lines, outside `verus!`) is
  not counted.

- **Effort**: one agent task, 18:21 to 23:20 UTC, of which 95 minutes
  were a stop on the account's usage limit and about 3 hours 25 minutes
  were work. The context was compacted at least once. 62 Verus runs
  reached the solver before the gate first passed, 27 of them with
  errors; runs that stopped earlier, on a syntax, mode or API-safety
  error, are not counted. The lint clean-up and the reordering of nine
  files into D31's module order that followed verified on their first
  gate run. The module is 399 of the crate's 478 obligations. The gate
  run of the whole crate takes 36 s, with 90 s of solver time over 7
  threads and 107 million rlimit units. No function has a raised rlimit.

- **Human help**: none. No person wrote or corrected a skeleton, an
  invariant or a lemma. The parent agent passed on two findings from its
  own prover session: the API-safety rule on `vstd` functions with a
  `requires`, and the cargo cache hit that prints no result line.

- **Unsupported features met**:
  - **`-V check-api-safety` rejects more than the Keyboard tools entry
    lists.** The `?` operator fails with "`unwind` clause is nontrivial
    for trait method `core::ops::try_trait::Try::branch`", and `vec![x]`
    with "`requires` clause is nontrivial for function
    `alloc::boxed::box_assume_init_into_vec_unsafe`". `Vec::insert`,
    `Vec::remove`, `Vec::set`, `Option::unwrap` and `unreached()` fail
    as that entry says. Workarounds: `match` and `if let` in place of
    `?`; a helper `one(x)`; `as_slice()[i]` and `as_mut_slice()[i] = x`;
    `vec_insert` and `vec_remove` written with `push` and `pop`; and a
    branch proved impossible returns a plain value after `assert(false)`
    in a `proof` block. `u64::from`, `u32::try_from`, `Vec::is_empty`,
    `Option::unwrap_or`, `Result::unwrap_or`, `matches!`, `let ... else`
    and match guards pass the check.
  - **A type invariant forbids `&mut` calls on a field.** A method that
    takes `&mut self.arena` fails with "mutable reference to a field of
    a datatype with a user-defined type invariant". Every edit copies
    the arena, edits the copy, and installs it by `core::mem::swap`.
    That costs one copy of the arena for each edit. It also gives LT-2
    without a proof and leaves the old arena for the undo stack.
  - **`Map` and `Set` are finite at this `vstd`.** `Map::new` and
    `Set::new` over a predicate need a finiteness proof. The model uses
    `IMap` and `ISet`.
  - **Derived `==` on the public types is not usable in exec code**
    without `Structural`, and the contract limits the derives. `NodeId`,
    `PanelId`, `Axis` and `Region` have a `same` method.
  - **Two closures with the same text are different terms**, so
    `keep(s, |x| ..)` in a postcondition did not match the same call in
    a lemma. Each such predicate is a named spec function that returns a
    `spec_fn`.
  - **Let chains are not supported** ("Verus does not currently support
    `let` expressions in conditions"). clippy's `collapsible_if` asks
    for one wherever an `if` sits alone inside an `if let`; those places
    use a match guard.
  - **The erased build has its own warnings.** An import that only ghost
    code uses is unused in the plain build, so it is under
    `#[cfg(verus_only)]`. An exec binding that only a proof reads has a
    name that starts with `_`.
  - **A `proof` block that ends a unit function trips
    `semicolon_if_nothing_returned`** (as the Keyboard tools entry
    found). Here 42 functions end with a proof about the state they
    leave, so the block cannot move up. verusfmt puts the semicolon
    clippy asks for on a line of its own, so `layout.rs` carries one
    module-wide `#![expect]` with that reason.
  - **Large quantified invariants exhausted the rlimit.** The pieces of
    `wf` are `#[verifier::opaque]`, with one accessor lemma for each
    (`lemma_node`, `lemma_panel`, `lemma_roots`, `lemma_child`,
    `lemma_tab`), and the lemmas about removing, promoting and swapping
    nodes are split so that each proves one node's facts.
  - **`l->to` is ambiguous** when two variants of an enum have a field
    of that name; the specs write `l->Target_to`.

- **Trusted assumptions added**: none. `trusted.rs` is untouched and the
  module has no `assume`, `admit` or `external_body`. The proof leans on
  `vstd`'s own specifications of the `Vec`, slice, `Option`, `Result`,
  `core::mem::swap`, `From` and `TryFrom` functions named above.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared each `ensures` with its property's text;
  - planted `assert(false)` at the end of each of the 31 lemmas in
    `lemmas.rs` and before the commit of each of the 26 public edits, to
    rule out a vacuous proof; Verus rejected all 57;
  - ran a scratch program outside the repository, not committed: 40
    seeds of 2,500 pseudo-random edits each, drawn from all 26 edits,
    with stale IDs and split IDs mixed in. After every edit it walked
    the workspace through the public reads alone and checked WF-1 to
    WF-8, WF-10, WF-13 and WF-15, LT-2 (the same dump after every
    error), LT-10 (no freed ID resolved again during the run), LT-13,
    LT-21, LT-23 and LT-27, and that a successful `collapse` of the
    focused group moves focus. No check failed and nothing panicked.
    Every edit both succeeded and failed many times. Two checks the
    agent first wrote were wrong against verification.md and were
    removed: an empty dock may be shown, and the focused group may be
    collapsed.

  Places where verification.md is in conflict with itself or leaves a
  choice, for a reviewer to settle:
  - LT-3 and LT-14 against WF-10: `insert`, `move_panel` and `merge`
    into the centre group that holds the start panel replace the start
    panel, so the panel set is the old set, plus the arriving panels,
    minus the start panel.
  - LT-36 says consecutive `resize` steps of one split "replace the top
    entry". Replacing it with the arrangement between two steps would
    lose the arrangement before the first. The code pushes on the first
    step of a run and pushes nothing on the later ones, so one undo goes
    back to before the run.
  - `repair` moves a link to the heir's tab group "nearest the removed
    one". The code takes the heir's first or last tab group, by
    descending along the side that faced the removed group, whatever the
    axis of the splits it passes.
  - WF-14 on removal: when a removal leaves a split whose remaining
    children are all collapsed groups, the heir is expanded.
    verification.md does not say what should happen.
  - `swap` leaves the collapsed flags with the positions, like the
    weights.
  - `move_group` clears the `opened_by` marks of the panels it moves,
    refuses `Dest::Into` with `Incompatible` (that is `merge`), and
    stacks the group vertically when it joins a side dock that has a
    tree.
  - `draw_state` reads LT-23's yield order as: the right dock yields
    when the two side docks and `CENTRE_MIN` do not fit the width, the
    left dock when it and `CENTRE_MIN` do not fit, and the bottom dock
    when it and `CENTRE_MIN` do not fit the height.
  - `equalize` on a region with no tree returns `EmptyDock`;
    `set_dock_visibility` and `resize_dock` on the centre return
    `NoDock`.
  - Every edit that sets focus ends the preview mark of the active panel
    of the group it focuses (LT-20's rule for `focus`), although LT-20
    is not part of this entry.

- **Upgrade breakage**: none yet.

- **Left unverified**: the `Debug` and `Display` impls in `fmt.rs`,
  outside `verus!` by D30; they write fields and name variants and
  decide nothing. The shell's side (interning `ContextKey`s, reconciling
  GPUI entities from the model, turning the window's size into text
  units) is not written.

- **Notes**:
  - The exec `Layout` holds, besides the section's sketch, the
    `ContextKey` that later start panels get (`single`'s argument) and
    the split of the current resize run. The model has `jumps` and
    `jump_at`; the exec type stores neither until LT-35 has an edit that
    writes them, so the model's jump list is empty.
  - The public surface has three items the contract did not list:
    `EditError::OtherRegion` (`swap` and `merge` across regions), `Plan`
    (the resolved destination that the specs of `move_panel` and
    `move_group` name) and `ClosedPanel`. The model types and the
    constants are public because the public `ensures` name them.
  - `NodeId::index`, `NodeId::generation` and the three `raw` accessors
    take `&self`, as the contract wrote them. With
    `avoid-breaking-exported-api = false`, clippy's
    `trivially_copy_pass_by_ref` rejects that on these `Copy` types, so
    each carries an `#[expect]` that names the contract.
  - LT-10, like LT-2, is a statement about each edit's result and has no
    lemma of its own.
  - The model differs from the section's sketch in representation only:
    `IMap` and `ISet`, a `NodeModel` struct with `parent`, `region`,
    `depth` and `kind`, a `group` field in each panel record, and
    weights as `Seq<u32>`.
  - `reading_order` sorts by selection, in time quadratic in the
    region's groups, and `focus_move` computes a rectangle for each
    group by walking to the root. Neither has been measured.
