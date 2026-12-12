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
  experiment cannot say which model reached how far. Since 2026-12-06
  the specification and the proof are separate roles (`verus-specifier`,
  `verus-prover`): give one line for each, and one for every escalation
  of a spec back to the specifier.
- **Size**: exec lines and proof lines (spec, proof functions,
  invariants and hints together), and their ratio. Count with the same
  method every time and name it.
- **Effort**: agent sessions and wall-clock time, attempts until the
  proof first went through, each failed run with its cause (a missing
  invariant, a trigger, a resource limit, a wrong answer), and
  verification time of the final version.
- **Exec bugs a failed proof exposed**: each time a failed run showed
  that the exec code computed a wrong answer, what was wrong and on
  which input. A run that only needed a hint is effort, not a bug. This
  is the datum that says what the proofs caught; since 2026-12-12.
- **Second statements**: for each property, the `ensures` clause or
  lemma that states its rule apart from the spec function its contract
  names, or "none" where the rule is written once.
- **Mutants**: the slips (a change to an exec body) and misreadings (one
  wrong idea applied to the exec body and its spec function together)
  that the specifier planned, and which of them Verus rejected. A
  misreading Verus accepts is a gap in the spec and goes back to the
  specifier.
- **Second check**: the test that checks the spec apart from its author
  (its row in verification.md's *Property tests in the shell*), and
  whether it exists, is partial, or is a `TODO.md` item.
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
  proves nothing, so this field matters more than the proof time. For a
  component on the high-stakes list in
  [docs/implementation/verus.md](implementation/verus.md#specifications-that-catch-a-wrong-rule),
  whether the owner has read its top-level statements.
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

### 2026-11-30, Workspace and layout tree (keyboard edits), partly verified

- **Component and properties**:
  [1. Workspace and layout tree](verification.md#1-workspace-and-layout-tree),
  *Keyboard edits*, in `kyubi-core::layout::keyboard`: eight public
  methods added to the `Layout` of the
  [earlier entry](#2026-11-29-workspace-and-layout-tree-partly-verified),
  which this entry continues. They are `previous_group`,
  `merge_previous`, `focus_previous`, `focus_cycle`,
  `activate_relative`, `resize_toward`, `toggle_dock` and
  `toggle_dock_auto_hide`. Attempted: LT-38 to LT-42, and for each new
  edit LT-1, LT-2, LT-10 and the push rule of LT-36. No existing
  signature, `ensures` or spec function changed.

  Proved in full, as the section states them:
  - LT-1 for the eight: the type invariant, WF-1 to WF-17, which Verus
    checks on each.
  - LT-2 and LT-10 for the eight: every error branch ensures
    `final(self)@ == old(self)@`, and a stale ID or a split's ID is
    answered with `Stale` or `NotTabGroup` (`group_err`).
    `previous_group` takes `&self`.
  - The push rule of LT-36: `merge_previous` and the two toggles ensure
    `pushed`; `focus_previous`, `focus_cycle` and `activate_relative`
    ensure `replaced`, so they push nothing; `resize_toward` ensures
    `resized` when it resizes a split, so consecutive steps on one split
    share an undo entry, and `replaced` when it resizes a dock.
  - LT-42: `visibility_set` with `toggled` or `auto_hide_toggled` in the
    `ensures` of the two toggles, the same clause `set_dock_visibility`
    has; `lemma_lt42_toggle_states`,
    `lemma_lt42_toggle_sets_one_visibility`.

  Proved with a stated difference from the section:
  - LT-38. `previous_answer` in the `ensures` of `previous_group`:
    another tab group of `g`'s region, the first such in `mru`, and when
    none is there the group before `g`, else after it,
    *of some sequence that satisfies `is_reading_order`*, as the earlier
    entry does for LT-6 and LT-21. `previous_err` says `Alone` is
    returned exactly when `g` is its region's only group.
    `merge_previous` ensures `merge_post` for a group that satisfies
    `previous_answer`, so LT-26 holds for it, and `focus_previous`
    ensures `focused_post` for one.
    `lemma_lt38_previous_group_is_another_group`,
    `lemma_lt38_previous_group_is_most_recent`,
    `lemma_lt38_merge_previous_keeps_panels`,
    `lemma_lt38_focus_previous_moves_focus_only`.
  - LT-39. `cycle_answer` in the `ensures` of `focus_cycle`: another
    group of the focused group's own region (LT-15), the one after or
    before it, wrapping, again of some sequence that satisfies
    `is_reading_order`. With one group in the region the whole workspace
    model is unchanged, and the edit returns `Ok(())`: it is never
    refused. `lemma_lt39_cycle_stays_in_region`, and
    `lemma_lt39_cycle_wraps`, which proves that cycling one way and back
    returns to the same group and that the partner is the group itself
    exactly when it is alone.
  - LT-40. `activated` with `relative_tab` in the `ensures` of
    `activate_relative`: what `activate` ensures for the next or
    previous tab index, wrapping. So "changes nothing else" holds except
    for the two rules `activate` already has: when `g` is focused a
    preview on the newly active panel ends (LT-20), and a zoom on
    another group is cleared.
    `lemma_lt40_activate_relative_changes_one_tab` says what stays the
    same in every case, and that nothing else at all changes when `g` is
    not focused and no other group is zoomed.
  - LT-41. `toward_post` and `toward_err` in the `ensures` of
    `resize_toward`. The split is the nearest ancestor split along the
    direction's axis: `lemma_lt41_resize_toward_takes_nearest_split`
    proves it is the first of `g`'s ancestors, going up, that lies along
    the axis. The section's "toward `dir`" is read as the default keymap
    words it: a step right or down makes the split's child that holds
    `g` larger, and a step left or up makes it smaller. The weight moves
    across the boundary after that child, as `resize` moves it (LT-7),
    and across the boundary before it when it is the split's last child,
    so for a last child the boundary moves away from `dir`.
    `lemma_lt41_resize_toward_grows_or_shrinks` proves the direction of
    the change, that it is at most `step`, and that the sum and the
    minimum are kept. In a dock with no such split the size changes by 2
    em or one line, as `resize_dock` changes it (LT-23), larger for
    right or down and smaller for left or up, whichever side the dock is
    on: `lemma_lt41_resize_toward_dock_step`.

  Not proved:
  - That only one sequence satisfies `is_reading_order`, so that LT-38's
    fallback and LT-39's cycle name one group. It needs LT-9's
    disjointness, which the earlier entry lists as not proved.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, `xhigh`, as the verus-prover
  in a T3 Code child task (Claude Code harness) in a git worktree. No
  switch of model. The harness's advisor tool, a reviewer model whose ID
  the session does not show, was consulted before any code was written
  and before the end. Its first advice confirmed the shape (each edit
  decides its target and then runs one existing edit of the arena) and
  said to settle the direction of `resize_toward` from the shell's
  action comments before choosing.

- **Size**: 315 exec lines and 813 proof lines (240 spec, 573 proof),
  ratio 2.6: `keyboard.rs` (310 exec, 240 spec, 313 proof), the twelve
  lemmas added to `lemmas.rs` (4 exec, 260 proof) and one line of
  `layout.rs`. The layout as a whole is now 4,170 exec lines and 11,158
  proof lines (2,320 spec, 8,838 proof). Counted by the definition the
  first entry of 2026-11-29 gives. The script was written again, as that
  entry's and the earlier layout entry's were not kept; before it was
  used it reproduced the figures of all four earlier entries exactly on
  their modules at the parent commit.

- **Effort**: one agent task, 00:01 to about 01:05 UTC, of which about
  10 minutes were reading. The eight edits verified on the first run
  that reached the solver, after one run that stopped on a syntax limit
  (below), and passed the gate at once. The twelve lemmas and a helper
  verified on their first run, after one that stopped on a missing
  import. A scripted trim then tried each of 43 single-line asserts and
  lemma calls and removed 16, and with them the helper lemma,
  re-verifying the module after each. No run failed in the solver except
  the 27 trim runs that showed a hint was needed and the two with
  planted assertions. The module is now 431 of the crate's 510
  obligations. The gate run of the whole crate takes 38 s, with 93 s of
  solver time over 7 threads and 109 million rlimit units; before this
  entry it took 36 s, 90 s and 107 million. No function has a raised
  rlimit.

- **Human help**: none. No person wrote or corrected a skeleton, an
  invariant or a lemma. No new invariant was needed: every edit runs on
  the invariant and the private edits of the earlier entry.

- **Unsupported features met**:
  - **A match arm with both an or-pattern and a guard** is refused
    ("Verus does not currently support a match arm containing both an
    or-pattern (|) and a match guard"). The dock branch of
    `resize_toward` is an `if` chain over `matches!`.
  - **Clippy's `unnecessary_wraps` reaches public functions here**,
    because `avoid-breaking-exported-api` is off. `focus_cycle` is never
    refused but its signature is fixed as a `Result`, so it carries an
    `#[expect]` that names the contract.
  - **A focused run of another module can be a cache hit.** The earlier
    entries found that a run on unchanged sources prints no
    `verification results` line. The same holds when only the Verus
    arguments change, such as `--verify-only-module`: the trim script's
    first check of `lemmas` printed nothing until it touched a source
    file first.

- **Trusted assumptions added**: none. `trusted.rs` is untouched and the
  new code has no `assume`, `admit` or `external_body`. It calls no
  `vstd` exec function that the earlier entry did not.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared each `ensures` with its property's text and with the
    `TabGroup` table of the default keymap;
  - planted `assert(false)` at the end of each of the 14 new proof
    functions, in 9 places before a result in the 8 new functions on the
    arena (`resize_toward` has two), after each of the 8 commits of the
    public edits, and before the return of `previous_group`: 32 places,
    on the final code. Verus rejected every one;
  - ran a scratch program outside the repository, not committed. Its
    scenarios, built by hand, check the order of `mru` behind
    `previous_group`, that `focus_previous` twice comes back, the wrap
    of `focus_cycle` and `activate_relative` both ways, wider and
    narrower for the first, a middle and the last child of a split, the
    dock steps and their clamp, the six toggle transitions, and the tab
    order after `merge_previous`. Then 40 seeds of 2,500 pseudo-random
    edits each, half of them the earlier edits and half the new ones
    (50,051 in all), with stale IDs and split IDs mixed in. After every
    new edit it compared a dump of the workspace through the public
    reads with what a model written from the section's wording expects;
    for `resize_toward` the model says "the child that holds the group
    gains or loses the step", not which boundary moves. No check failed
    and nothing panicked. Every edit succeeded and failed in each way it
    can, the dock branch of `resize_toward` ran 494 times, and a toggle
    hid the focused dock 982 times.

  Places where verification.md leaves a choice, for a reviewer to
  settle:
  - `resize_toward`: the reading of "toward `dir`" above. The shell
    would bind narrower, wider, shorter and taller to `Left`, `Right`,
    `Up` and `Down`. Under the other reading, in which the boundary
    always moves toward `dir`, the same keys would widen a split's last
    child on "narrower" and shrink the right and bottom docks on "wider"
    and "taller".
  - `resize_toward` ignores `step` in a dock: the dock step is the
    section's 2 em or one line. A step of 0, or one that the clamp
    reduces to nothing, still succeeds, and on a split it starts or
    continues an undo run as `resize` does.
  - `focus_cycle` on a region with one group returns `Ok(())` and
    changes nothing, where `focus_previous` on the same group returns
    `Alone`. The section says "leaves the layout unchanged" for the
    first and "fails with `Alone`" for the second.
  - `activate_relative` on the focused group ends a preview on the newly
    active panel and, on a group that is not the zoomed one, clears the
    zoom, as `activate` does.
  - `previous_group` and `focus_cycle` do not skip collapsed groups.
  - `merge_previous` inherits `merge`'s start-panel rule: a start panel
    in either group is closed, not moved.
  - `toggle_dock` hides an auto-hide dock, and `toggle_dock_auto_hide`
    sets a hidden dock to auto-hide, which stays undrawn until one of
    its groups has focus.

- **Upgrade breakage**: none yet.

- **Left unverified**: which keys call these edits, and the step the
  shell passes to `resize_toward` (`RESIZE_STEP`, 500 in
  ui-and-keyboard.md, is not a constant of the core). The shell decides
  nothing there beyond naming a direction.

- **Notes**:
  - The fallback of `previous_group` to reading order is verified but,
    as far as the agent can tell, cannot be reached through today's
    public edits: every edit that makes a tab group focuses it, so the
    focus history lists every live group. That is an inference from
    reading the edits, not a proved fact, and the scratch run cannot
    show which branch was taken, because the focus history is not
    readable through the public API. The fallback becomes reachable when
    a loader or `undo` installs an arrangement with a shorter history.
  - `axis_child`, the recursive spec function behind "nearest ancestor
    split", is `closed` (D31, rule 16); other modules read it through
    `lemma_axis_child` and `lemma_axis_child_nearest`. The other new
    spec functions are `open` because `lemmas.rs` unfolds them or
    because a public `ensures` is stated in them, as in the rest of the
    module.
  - The public surface grows by the eight methods only. No type, error
    variant or constant was added: the edits return `Alone`, `NoSplit`,
    `NoDock`, `Stale` and `NotTabGroup`.
  - `previous_group` and `focus_cycle` compute the region's reading
    order, which is quadratic in its groups, and every edit copies the
    arena, as the earlier edits do.

### 2026-11-30, Workspace and layout tree, partly verified

- **Component and properties**:
  [1. Workspace and layout tree](verification.md#1-workspace-and-layout-tree),
  in `kyubi-core::layout`. This entry continues the two earlier layout
  entries,
  [2026-11-29](#2026-11-29-workspace-and-layout-tree-partly-verified)
  and
  [2026-11-30, keyboard edits](#2026-11-30-workspace-and-layout-tree-keyboard-edits-partly-verified).
  Its task was to finish the component: build the operations of the
  section that were not built, and close the gaps those entries list.
  Every operation the section names now exists, and each one's `ensures`
  is proved. No existing public signature changed. Attempted: LT-12,
  LT-16, LT-17, LT-19, LT-20, LT-24, LT-25, LT-29 to LT-32, LT-34 to
  LT-37 for the new operations, and the open parts of LT-3, LT-4, LT-5,
  LT-6, LT-8, LT-9, LT-10, LT-18, LT-21, LT-22, LT-23, LT-38 and LT-39.

  Proved in full, as the section states them:
  - LT-1 for every new operation: the type invariant, WF-1 to WF-17,
    which Verus checks on each edit and on each workspace a loader
    returns.
  - LT-2 for the thirteen new edits (`open`, `link`, `unlink`,
    `clear_links`, `clear_incoming`, `pin_preview`, `replace_context`,
    `close_account`, `transfer`, `reopen_closed`, `jump`, `undo`,
    `redo`): every error branch ensures `final(self)@ == old(self)@`,
    and `transfer` ensures it for both workspaces. The loaders take
    `&self` or no workspace and change none.
  - The push rule of LT-36 for the new edits: each one's `ensures` gives
    the whole workspace model afterwards through `pushed`, `replaced`,
    `undone`, `redone`, `reopened`, `jumped`, `transferred` or
    `account_closed`.
  - The uniqueness of the reading order, which the earlier entries'
    LT-6, LT-21, LT-38 and LT-39 lacked: two groups of a region never
    tie, so a region has exactly one reading order and one first group
    (`lemma_lt21_reading_order_has_no_tie`,
    `lemma_lt21_reading_order_is_unique`,
    `lemma_lt21_first_in_reading_is_unique`,
    `lemma_lt38_reading_neighbour_is_determined`,
    `lemma_lt39_cycle_partner_is_determined`). The earlier `ensures`
    still say "of some sequence that satisfies `is_reading_order`";
    these lemmas say there is one.
  - LT-8's pick is unique (`lemma_lt8_pick_is_unique`): two candidates
    that tie on overlap and start would share a corner.
  - LT-10 across edits. The arena has a set of dead IDs that only grows,
    every arena-level edit ensures `aged`, and the workspace model has a
    `retired` set that every edit extends by the nodes it removed. The
    invariant says no retired ID is live
    (`lemma_lt10_retired_id_never_resolves`,
    `lemma_lt10_removed_node_is_retired`).
  - LT-22's focus move. `collapse_post` now says that a collapse of the
    focused group always moves focus: to the first other expanded group
    of the region in `mru`, else to the first one in reading order. That
    such a group exists follows from WF-14 (`lemma_expanded_below`,
    `lemma_lt22_collapse_moves_focus`).
  - LT-23's `dock_extents`
    (`lemma_lt23_dock_extents_agree_with_draw_state`,
    `lemma_lt23_overlay_dock_is_drawn_with_focus`,
    `lemma_lt23_docks_yield_only_when_needed`).
  - LT-12: `Layout::from_nested` returns `Ok` exactly when the
    description's indices are in range and the arrangement it means is
    well formed (`desc_wf`). It rests on a verified checker,
    `Arena::check_wf`, whose `ensures` is `r == self@.wf()`. The result
    has no zoom, no preview, empty histories and the counter past every
    panel (`lemma_lt12_restored_workspace_starts_clean`,
    `lemma_lt12_thread_marks_are_kept`,
    `lemma_lt12_loaded_arrangement_is_determined`).
  - LT-16, LT-19, LT-20, LT-29, LT-30: `open`, `find` and
    `default_target`. The decision is the spec function `open_plan`, and
    `open_post` says what each plan does
    (`lemma_lt19_open_existing_makes_nothing`,
    `lemma_lt19_open_never_duplicates`, `lemma_lt3_open_adds_one_panel`,
    `lemma_lt16_open_stays_out_of_docks`, the three `lemma_lt20_*`,
    `lemma_lt29_reveal_changes_tab_dock_and_zoom_only`, the two
    `lemma_lt30_*`).
  - LT-17, LT-24: `link`, `unlink`, `clear_links`, `clear_incoming`,
    `filters_for` and `pin_preview`. `link` returns `Cycle` exactly when
    the new filter edge would close a cycle
    (`lemma_lt17_cycle_is_refused`, `lemma_lt17_link_closes_no_cycle`,
    the five `lemma_lt24_*`).
  - LT-31: `replace_context` (`lemma_lt31_replace_swaps_one_panel`,
    `lemma_lt31_links_and_marks_name_the_successor`).
  - LT-32: `close_account`
    (`lemma_lt32_no_panel_of_the_account_remains`,
    `lemma_lt32_histories_forget_the_account`).
  - LT-34 and LT-35: `reopen_closed`, `jump` and the record rule
    (`lemma_lt34_reopen_lands_in_recorded_place`,
    `lemma_lt35_jump_moves_one_step`, `lemma_lt35_focus_is_recorded`).
  - LT-36: `undo` and `redo`. The restored arrangement is the entry
    under a renaming of its nodes: each keeps its slot and takes a
    generation greater than any the slot had
    (`lemma_lt36_undo_restores_top_entry`,
    `lemma_lt36_redo_restores_top_entry`, `lemma_rename_wf`).

  Proved with a stated difference from the section:
  - LT-9. The section speaks of `rects(r, area)` for any area of at
    least the minimum size. There is still no public `rects`: the
    geometry is the fixed square of side `EXTENT`, and LT-9 is proved
    for it. Every node's rectangle lies in its region's square and
    inside its parent's, is at least `min_extent` of its depth wide and
    high (42 units at the depth limit), and the rectangles of two
    different tab groups of a region do not overlap:
    `lemma_lt9_rect_bounds`, `lemma_lt9_min_extent_is_positive`,
    `lemma_lt9_group_rects_are_not_empty`,
    `lemma_lt9_groups_are_disjoint`.
  - LT-3. Unchanged: `insert`, and now `open`, replace the start panel
    of the group they land in, where LT-3 and WF-10 conflict.
  - LT-18 for the edits that close several panels. `closed_set_post` now
    carries `links_survive`: a filter link between two panels that stay
    is kept, a target link from a panel that stays to a group that stays
    is kept, and no link joins
    (`lemma_lt18_multi_close_keeps_other_filter_links`,
    `lemma_lt18_multi_close_keeps_other_target_links`). It does not name
    the group a retargeted link points to after several steps.
  - LT-25: `transfer`. The source loses exactly the item and the
    destination gains one fresh panel for each, with the carried links
    between them (the three `lemma_lt25_*`). For the destination the
    `ensures` says its links are among its old ones and the carried
    ones, and that every carried one is there; that no other old link is
    dropped is not stated. The error cases are stated loosely: any
    refusal leaves both workspaces unchanged.
  - LT-37. `normalize_weights` is proved as stated, except that it
    returns `None` for weights that sum to zero
    (`lemma_lt37_normalized_weights_are_near_exact_shares`).
    `apply_layout` is proved as stated; the carried panel is also
    focused (`lemma_lt37_apply_layout_carries_the_focused_panel`).
    `shape_only` returns a workspace, not a description, and its
    `ensures` states the panels, the centre groups, the dock groups and
    the links (`lemma_lt37_shape_only_removes_exactly_the_rooms`,
    `lemma_lt37_shape_only_blanks_an_emptied_centre_group`,
    `lemma_lt37_shape_only_removes_an_emptied_dock_group`). `prune`
    loads the description and closes the named panels by `close`'s
    rules, so a removed group's weight goes to its sibling: the weights
    are not re-normalized by largest remainder
    (`lemma_lt37_prune_removes_exactly_the_named_panels`).
    `restore_session` always returns a well-formed workspace; a session
    that is well formed is loaded as written; otherwise the workspace is
    the first well-formed one of a stated cascade, and the rejection
    list names exactly the regions that failed their own check
    (`lemma_lt37_restore_session_keeps_a_sound_session`,
    `lemma_lt37_restore_session_rejects_exactly_the_failing_regions`).
    "Passes its own check" is defined as: the fallback with that one
    region swapped in, without links, is well formed.

  Not proved:
  - LT-37, `restore_session`: that the merge of the regions that pass is
    itself well formed when the fallback is. The check of each region is
    made against the fallback's other regions, and joining several
    passing regions shifts the table bases, so it needs a renaming
    argument that was not attempted. The cascade's later cases (drop the
    links, then the fallback alone, then a start panel) are therefore
    not shown unreachable for a sound fallback.
  - LT-4 for the edits that close several panels: which entries the
    closed list gains, in what order, and where focus lands. Unchanged
    from the first entry.
  - LT-5 for `Region(r)` and the rule for a navigation panel moved into
    the centre from a dock, and LT-18's exact link set for `move_panel`.
    Unchanged from the first entry; not attempted.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, `xhigh`, as the verus-prover
  in a T3 Code child task (Claude Code harness) in a git worktree. No
  switch of model. The harness's advisor tool, a reviewer model whose ID
  the session does not show, was consulted four times. Its advice set
  the order (jump list, `open`, links, generations, undo), chose the
  dead-set formulation of LT-10 and the generation rule of `undo`, moved
  the loaders' description to one table per region, and proposed "load,
  then close" for `prune` and the cascade for `restore_session`. The
  session's context was summarized once, after `transfer`.

- **Size**: this task added 3,524 exec lines and 9,865 proof lines
  (2,016 spec, 7,849 proof), ratio 2.8. The layout as a whole is now
  7,694 exec lines and 21,023 proof lines (4,336 spec, 16,687 proof),
  ratio 2.7, over `layout.rs` and the 32 files under `layout/`; it was
  4,170 and 11,158. Fifteen files are new: `account.rs`, `check.rs`,
  `desc.rs`, `extents.rs`, `history.rs`, `links.rs`, `load.rs`,
  `open.rs`, `props.rs`, `rename.rs`, `restore.rs`, `shape.rs`,
  `tiling.rs`, `transfer.rs` and `weights.rs`. Counted by the definition
  the first entry of 2026-11-29 gives, with a script that first
  reproduced the figures of the earlier entries exactly. `fmt.rs` (611
  lines, 202 of them new, outside `verus!`) is not counted.

- **Effort**: one agent task, about 01:55 to 06:10 UTC, some 4 hours 15
  minutes of wall clock, a small part of it reading the design and the
  existing code. The crate went from 512 to 854 verified obligations.
  Most new modules verified within three runs. The parts that took more
  were `open` (one function split in six after it exceeded the resource
  limit, and one flaky postcondition moved into a lemma), the
  filter-cycle proofs (four resource-limit failures from a
  self-triggering path predicate, cured by a walk predicate with its own
  trigger), and the rollout of `aged` over 80 arena functions (10
  failures, all loops or allocation-failure exits). The geometry of LT-9
  verified on its first run except for a trigger in the uniqueness
  lemma. The number of verifier runs was not counted exactly; it is of
  the order of 150 module or whole-crate runs, about 25 of them vacuity
  runs with planted assertions. The gate run of the whole crate takes 58
  s, with 185 s of solver time over 7 threads and 226 million rlimit
  units; before this task it took 38 s, 93 s and 109 million. No
  function has a raised rlimit. The costliest function is
  `Layout::transfer`, at 18 million units.

- **Human help**: none. No person wrote or corrected a skeleton, an
  invariant or a lemma. The section expected the invariant, LT-18's
  repair and LT-36's renaming to need human-written skeletons; none was
  given.

- **Unsupported features met**:
  - **A copied `Vec` is not equal to its original.** Spec equality on
    `Vec` is not extensional, so a function that copies a description
    cannot ensure `out == *d`. The descriptions got ghost view types
    (`LayoutSpec`, `RegionSpec`, `NodeSpec`) and every spec reads the
    view.
  - **`hide` must open the function body.** Inside a `proof` block it is
    refused ("this Verus builtin header should go at the beginning of
    the function body").
  - **A type invariant is checked after every field assignment** and at
    the end of each `core::mem::swap` on a field, so the histories are
    swapped out, changed and swapped back with hints between.
  - **Facts and reveals from before a loop are not in its body.** The
    equality `aged_from == *old(self)` was lost in one loop; the
    invariant now names `old(self)`.
  - **Two closures with the same text are different terms.** Every
    predicate passed to `keep` or `first_such` is a named spec function
    that returns the closure.
  - **A proof can be flaky across an unrelated change.** Adding one
    conjunct to `closed_set_post` made `arrive_first` in `transfer.rs`
    fail with every sub-assertion passing; it needed its main conjunct
    asserted in each arm.
  - **The API-safety check rejects `?`, `vec![]` and `Vec` indexing**,
    as the earlier entries found. `Option::filter` with a closure and
    `RangeInclusive::contains` were not tried under Verus; the code
    keeps a `match` and plain comparisons instead; the new code carries
    22 `#[expect]`s for the clippy lints that ask for them.

- **Trusted assumptions added**: none. `trusted.rs` is untouched and the
  new code has no `assume`, `admit` or `external_body`. New `vstd` exec
  specifications relied on: `Option::is_none`, `Result::is_ok`,
  `Result::err`, `Option::unwrap_or`, `u32::try_from` and `u128::from`
  on integers.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared each new `ensures` with its property's text, and recorded
    each reading the section leaves open (below);
  - planted `assert(false)` in every new lemma and at the reachable
    exits of every new function, more than 250 plants in all: each
    failed, so no proof is vacuous;
  - checked that no existing `ensures` was weakened. Four existing spec
    functions were strengthened: `panel_core` (a start panel names no
    account), `collapse_post` (LT-22), `closed_set_post` (LT-18), and
    `pushed`, `replaced`, `resized` and `pushed_many`, which now also
    give the jump list and the retired set. `WorkspaceModel` gained the
    field `retired`. Two crate-private items gained a `requires`
    (`replace_panel` and `lemma_lt0_single_wf`, for the start panel's
    account), and `reach_op`'s was relaxed.

  Readings the section leaves open, for the parent to record:
  - `open`: the checks run in the order stale opener, open-existing,
    thread, preview, target link, default target. Among several panels
    of one context, the one in the most recent group wins, else the
    least `PanelId`. A preview is replaced in place only if its region
    is allowed; a preview that lands in the focused group gets no mark;
    a thread without a place lands by LT-16 and is marked. `open` pushes
    an undo entry only when it makes a panel, and a replaced preview or
    thread panel is recorded in `closed`.
  - `link` takes a `FilterPair` argument, since the core cannot see view
    kinds; `Cycle` is checked before `Incompatible`; `unlink` of an
    absent link is `Stale`; `clear_links` and `clear_incoming` with
    nothing to remove succeed and push nothing; `pin_preview` pushes
    nothing.
  - LT-35's record rule is a function of the arrangement after the edit;
    `jump(back)` needs two entries before the position; `jump` and
    `reopen_closed` open into the centre's most recent group.
  - LT-36: `undo` can fail with `Full` only if a slot's generation is
    exhausted.
  - LT-32: `close_account` returns `Result<(), EditError>`; the panels
    it closes are not recorded in `closed`.
  - LT-31: `replace_context` records the old panel in `closed` and drops
    the marks and links the new role cannot carry.
  - LT-25: a group cannot be transferred `Into` a group; the destination
    focuses the arrived group; the source records nothing in `closed`.
  - The loaders take a `LayoutDesc`: one table of nodes and one of
    panels per region, with indices local to the region. Nodes and
    panels are numbered in table order, centre first. A new error type,
    `LoadError`, has `BadIndex`, `NotWellFormed` and `Exhausted`.
    `apply_layout` never carries a start panel and leaves the jump list
    empty. `restore_session` clears a thread mark that would cross
    between the session's tables and the fallback's, keeps only the
    session's links, and falls back to the first tab group of the
    centre's table, not of its reading order.
  - `restore_session` can repair without a diagnostic, which
    ui-and-keyboard.md rules out. When every region passes its own check
    but the whole does not load (a link with a wrong end, focus in a
    hidden dock), the second case of the cascade drops every link and
    the focus history while the rejection list is empty. The caller
    cannot tell the cases of the cascade apart, and in the last two a
    region that had passed is listed with the placeholder reason
    `NotWellFormed`. A third result that names the case would fix this;
    it was not added.
  - `from_nested` refuses, as `BadIndex`, a description with more than
    `u32::MAX` nodes or `u64::MAX - 1` panels. A description must give
    each node's parent and depth and each panel's group; the core checks
    them and trusts none. Because WF-10 is now stronger, a description
    whose start panel names an account is refused.
  - `apply_layout` puts the carried panel in as the group's last tab
    unless it replaces a start panel. `prune` never removes a start
    panel and skips an entry that names no panel. `shape_only` never
    drops a start panel, whatever its `per_room` says.

- **Upgrade breakage**: none; no version changed.

- **Left unverified**: the three items under *Not proved*. The shell is
  not verified, so that it builds a `LayoutDesc` that says what the file
  says, and that it drops every `NodeId` and `PanelId` of a workspace a
  loader replaced, are the shell's.

- **Notes**: a loader's result is a new workspace whose IDs start again
  from the tables, so nothing held from the old one names anything in
  it. `Layout::transfer` and `commit_at` are the functions nearest the
  resource limit, at 18 and 12 million units; a further conjunct in the
  workspace invariant may need them split. The uniqueness lemmas make
  the reading-order existentials in the earlier `ensures` determinate
  without rewriting them; rewriting them over a reading-order function
  would be a strengthening for a later task.

### 2026-11-30, Workspace and layout tree (remaining gaps), partly verified

- **Component and properties**:
  [1. Workspace and layout tree](verification.md#1-workspace-and-layout-tree),
  in `kyubi-core::layout`. This entry continues the
  [previous one](#2026-11-30-workspace-and-layout-tree-partly-verified).
  Its task was to close that entry's *Not proved* list and to fix two
  readings that departed from the design. Attempted: LT-4 for
  `close_group`, `close_other_tabs` and `close_others`; LT-5 for
  `Dest::Region` and the navigation-panel rule; LT-18 for `move_panel`;
  LT-37 for `restore_session` and for `prune`. No public signature
  changed except that of `restore_session`, and no `ensures` was
  weakened.

  Proved in full, as the section states them:
  - LT-4 for the three edits that close several panels. Each `ensures`
    now gives the closed-list entries as a value and the place focus
    lands. `close_group(g)` records the panels of `g` in tab order
    (`entries_at`) and moves focus as `close` does when it removes a
    group; the only group of the centre stays, with one start panel, and
    focus stays (`group_closed`). `close_other_tabs(g)` records the tabs
    before the active one and then those after it
    (`other_tabs_entries`), leaves `g` with its active panel alone, and
    does not move focus (`other_tabs_closed`). `close_others(g)` records
    the other groups of the region one after another (`groups_entries`),
    makes no start panel, and leaves focus on `g` when it was in the
    region (`focus_after_others`). Lemmas:
    `lemma_lt4_close_group_steps`, `lemma_lt4_close_other_tabs_steps`,
    `lemma_lt4_entries_follow_tab_order`,
    `lemma_lt4_last_closed_is_at_the_front`,
    `lemma_lt4_close_group_moves_focus_as_close`,
    `lemma_lt4_close_other_tabs_keeps_the_active_tab`,
    `lemma_lt4_close_others_leaves_focus_on_the_group`.
  - LT-4 for `close` itself gained the tree: `close_frame` gives the
    exact nodes after a removal (`nodes_after_removal`), so "a split
    left with one child is replaced in its parent by that child" is now
    in the `ensures` and not only in the proof.
  - LT-5 for `Dest::Region`. The destination is the function
    `region_plan` of the arrangement, and `plan_meets` says the plan is
    the value of that function. `landed` now gives the tab index for a
    tab and the side for a new group (`placed_beside`).
    `lemma_lt5_region_lands_in_most_recent_group`,
    `lemma_lt5_navigation_panel_lands_beside`,
    `lemma_lt5_region_move_is_refused_only_for_capacity`.
  - LT-14 for the two dock cases of a move:
    `lemma_lt14_region_into_empty_dock` and
    `lemma_lt14_emptied_dock_is_hidden` (also LT-23).
  - LT-18 for `move_panel`: `move_post` states the link set as
    `repaired_links` of the old one, with the group that took over read
    in the arrangement before the removal (`heir_target`).
    `lemma_lt18_move_links_are_repaired`, and
    `lemma_lt18_repair_target_is_the_heirs_nearest_group`, which shows
    that the reading `close` makes after the removal names the same
    group.
  - LT-18 for the edits that close several panels, which the previous
    entry stated only as `links_survive`. `close_group` and
    `close_other_tabs` ensure a `CloseTrace` whose every step is a
    `close` (`closes_in_order`), and `close_others` ensures that each
    group closes as `close_group` closes it (`groups_closed_in_order`).
    So the links after each step are the repaired links of the step
    before: `lemma_lt18_multi_close_repairs_links_at_each_step`.

  Proved with a stated difference from the section:
  - LT-37, `restore_session`. The claim the previous entry left open,
    that the merge of the regions that pass is well formed, was false as
    that entry defined "passes". A thread mark between two passing
    regions was checked by neither check, and two regions could each fit
    beside the fallback and not fit together, since the limit on the
    number of nodes is a limit on the whole description. The code was
    restructured. The regions are checked in the order centre, left,
    right, bottom, and a region passes when the plain merge of the
    regions accepted before it, the region itself and the other regions
    of the fallback is well formed (`passing`). The plain merge clears
    every thread mark that leaves its region. The last check that passed
    is then the check of all the passing regions, so their plain merge
    is well formed by construction:
    `lemma_lt37_passing_regions_are_sound_together`. This holds for any
    fallback. `lemma_lt37_restore_session_cases` says which cases can be
    reached. With a region that passed, the result is a merge and never
    the fallback alone or a start panel. With none and a well-formed
    fallback, it is the fallback as written. A single start panel is
    returned only when no region passed and the fallback is not well
    formed. The branch in which the plain merge fails to load is proved
    dead in the code.
  - LT-37, the report of `restore_session`. The result is now
    `(Layout, SessionReport)`. The report names the case taken, the
    rejected regions with the reason each check gave, the indices of the
    links and of the focus-history entries that were dropped, whether
    focus was dropped, and the panels whose thread mark was cleared
    (`reported`, `lemma_lt37_dropped_lists_what_failed`,
    `lemma_lt37_restore_session_reports_what_it_dropped`). No region
    that passed is listed, so the placeholder reason is gone.
  - LT-37, `prune`. Each named panel is closed by the rules of `close`,
    and a split that loses a child and keeps two or more then has its
    weights set to the largest-remainder normalization of the weights
    its other children had (`reweighed`, `prunes_in_order`).
    `lemma_lt37_prune_renormalizes_a_split_that_loses_a_child`,
    `lemma_lt37_prune_otherwise_closes_as_close`,
    `lemma_lt37_renormalized_weights_keep_the_minimum`. The difference:
    a split that loses several children is re-normalized at each loss,
    not once from its first weights, so the rounding can differ by a few
    units of the 10,000.

  Not proved:
  - LT-37: that the check of a region does not depend on the regions
    accepted before it. That is the renaming argument the previous entry
    named. It was not attempted; checking the regions in order replaced
    it. So "passes its own check" now means "passes together with the
    regions already accepted".
  - LT-9 for an area other than the fixed square, and the frame LT-25
    needs for the old links of the destination, with its error cases.
    Both are unchanged from the previous entry and were not part of this
    task. Neither is among the readings verification.md records, which
    is why this entry is not headed "verified".

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, `xhigh`, as the verus-prover
  in a T3 Code child task (Claude Code harness) in a git worktree. No
  switch of model. The advisor tool of the harness, a reviewer model
  whose ID the session does not show, was called three times: twice
  before the larger proofs, of which the first call timed out, and once
  at the end. Its advice accepted the ordered region check on the
  condition that the independence of the checks be listed as not proved.
  It also said to load the fallback as written when no region passes, to
  prove the failing plain load dead, to make `close_others` a loop over
  `close_group`, and to keep the re-normalization off the path of
  `shape_only`. The last call found that five files broke the module
  order of D31 (lemmas ahead of exec functions, exec types ahead of the
  spec model) and that one lemma's name promised the minimum weight
  while its `ensures` did not state it; both were fixed.

- **Size**: this task added 241 exec lines and 2,776 proof lines (615
  spec, 2,161 proof), ratio 11.5. The layout as a whole is now 7,935
  exec lines and 23,799 proof lines (4,951 spec, 18,848 proof), ratio
  3.0, over `layout.rs` and the 33 files under `layout/`; it was 7,694
  and 21,023. One file is new, `trace.rs`. Counted by the definition the
  first entry of 2026-11-29 gives. The script was written again and
  first reproduced the figures of the four earlier entries exactly (30,
  10, 25; 136, 82, 168; 281, 292, 772; 7,694, 4,336, 16,687). Two rules
  had to be found for that: a `#[verifier::..]` attribute counts with
  the item it precedes, and a `reveal` statement outside a `proof` block
  is proof. `fmt.rs` (636 lines, 25 of them new, outside `verus!`) is
  not counted.

- **Effort**: one agent task, about 06:15 to 08:15 UTC, of which about
  25 minutes were reading. The crate went from 854 to 924 verified
  obligations. 14 whole-crate or module runs reached the solver before
  every proof passed, 7 of them with errors: a missing hint in one
  lemma, a missing error clause, the known flaky `arrive_first` in
  `transfer.rs`, a lemma about a sequence longer than `usize::MAX`,
  `add_group_beside` over its resource limit, and three runs on a
  recursive existential (below). The multi-close proofs (`trace.rs` and
  the three operations) verified on their first run. Two more runs
  stopped on a syntax error and a type error. The gate run of the whole
  crate takes 56 s, with 173 s of solver time over 7 threads and 240
  million rlimit units; before this task it took 58 s, 185 s and 226
  million. No function has a raised rlimit. The costliest are
  `Arena::remove_group` at 20.0 million units, which grew by the
  `ensures` that gives the nodes, `Layout::transfer` at 17.7 and
  `commit_at` at 12.3, both unchanged; none needed splitting.
  `add_group_beside` did, and is now two functions for its two cases.

- **Human help**: none. No person wrote or corrected a skeleton, an
  invariant or a lemma.

- **Unsupported features met**:
  - **A recursive spec function with an existential over its own
    recursive call could not be re-established.** A chain defined as
    "there is an arrangement `c` with the chain up to `c` and one more
    step" failed at the step lemma although both conjuncts were asserted
    for the witness, with and without `reveal_with_fuel`. The likely
    cause is that the trigger sits on the recursive call, which the
    encoding names differently inside the body; this was not confirmed.
    The chain is now one existential over a sequence of arrangements
    (`group_chain`), which verified at once.
  - **`matches` followed by `&&`** on the left of `==>` in an `ensures`
    is a syntax error, as the Data root entry found for the right. The
    clauses use `is` and `->`.
  - **A false postcondition hides the callers.** Planting `false` in the
    `ensures` of many functions at once makes every caller of a planted
    function pass, so the vacuity check ran in three rounds.
  - **A ghost struct survives erasure.** `CloseTrace` needs its field
    types imported outside `cfg(verus_only)`, and an exec parameter that
    only a proof reads is passed as `Ghost`.
  - **Clippy in the erased build** asked for `?` in two `let .. else`
    returns, which the API-safety check rejects, and for
    `Option<&Vec<_>>` in a parameter, which was avoided by passing the
    description.

- **Trusted assumptions added**: none. `trusted.rs` is untouched and the
  new code has no `assume`, `admit` or `external_body`. New `vstd`
  lemmas relied on, all proved in `vstd`: `lemma_mul_inequality` of
  `vstd::arithmetic::mul`, and `lemma_div_multiples_vanish` and
  `lemma_div_is_ordered` of `vstd::arithmetic::div_mod`.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared each new `ensures` with the text of its property;
  - planted `false` as an extra postcondition in each of the 103
    functions that are new or that the diff touches, in three rounds so
    that no function was checked while one of its callees was planted:
    Verus rejected all 103. Then planted `assert(false)` before 39 exits
    of 19 functions that have several: 38 were rejected, and the 39th
    was confirmed to be the branch of `restore_session` that the proof
    shows dead. Both ran on the final sources, which were then restored
    from a copy and compared byte for byte before the gate ran again;
  - checked with `rg` that no other crate calls `restore_session` or
    `prune`, and that `kyubi-ui` reads only `is_ok()` from `close_group`
    and `close_others`;
  - checked that no existing `ensures` was weakened. Strengthened:
    `plan_meets`, `landed`, `move_post`, the `ensures` of `close`,
    `move_panel` (its error clause, `move_err`), `close_group`,
    `close_other_tabs`, `close_others` and `prune`, and those of
    `add_group_beside` and `remove_group`. Changed in meaning, on
    purpose: `passing`, `merged` and `session_restored`.

  No scratch program was run this time: the crate may hold no tests, and
  only `kyubi-core` was built.

  Readings the section leaves open, for the parent to record:
  - The edits that close several panels record each panel with the tab
    index it has when its turn comes: 0, or 1 for a tab after the active
    one in `close_other_tabs`. Reopening them last first puts the tabs
    back in order.
  - `close_others` closes the other groups of the region in reading
    order and the panels of each group in tab order. Before, it closed
    them in the order of the panel table of the arena, which the model
    cannot see. This is a change of behaviour.
  - `Dest::Region` into a region with a tree: the panel becomes the tab
    after the active tab of the most recent group of the region, or of
    the first tab group of its tree when the focus history has none. The
    navigation rule puts the new group beside that group, on the edge of
    that group: left of it from the left dock, right of it from the
    right dock, below it from the bottom dock. "That split fails" means
    the rules of `split` refuse it (`split_fits`: half the weight below
    the minimum, or the depth limit). A full arena or a spent panel
    counter refuses the move.
  - `restore_session`: the ordered check and the cases above. When the
    fallback itself is unsound, a region checked while an unsound
    fallback region is still in the merge is rejected with it.
  - `prune`: re-normalization at each loss; a split left with one child
    is replaced by that child and nothing is re-normalized; the panels
    are pruned in the order they are first named.

- **Upgrade breakage**: none; no version changed.

- **Left unverified**: the items under *Not proved*. The shell does not
  call `restore_session` or `prune` yet; that it shows every field of
  the report in the log viewer is for the shell.

- **Notes**: `restore_session` makes four checks, each a merge and a
  load, as it did before, and one or two loads after them.
  `close_others` computes the reading order of the region once, which is
  quadratic in its groups. `split` and `split_out` do not yet say on
  which side the new group stands; `add_group_beside` now ensures it
  (`placed_beside`), so adding it to their `ensures` is a strengthening
  for a later task. LT-3 does not ask for it.

### 2026-11-30, Workspace and layout tree (rects and transfer), verified

- **Component and properties**:
  [1. Workspace and layout tree](verification.md#1-workspace-and-layout-tree),
  in `kyubi-core::layout`. This entry continues the
  [previous one](#2026-11-30-workspace-and-layout-tree-remaining-gaps-partly-verified),
  whose *Not proved* list had two items that no reading in
  verification.md covers: LT-9 for an area other than the fixed square,
  and the frame and the error cases of LT-25. Attempted: LT-9 and LT-25,
  and with them the parts of LT-3, LT-4 and LT-18 that they rest on. No
  existing public signature changed, and no `ensures` was weakened.

  Proved in full, as the section states them:
  - LT-9. `Layout::rects(r, area)` is new. The geometry is the spec
    function `rect_in(m, n, area)`: `rect_of` with the root given `area`
    in place of the `EXTENT` square, and `LayoutModel::rects(r, area)`
    is the map from each tab group of `r` to its rectangle. The
    `ensures` of the query (`rects_listed`) says that each tab group of
    the region is listed once with that rectangle, that every rectangle
    lies within `area`, and that no two overlap. These hold for every
    area that is not inside out. Lemmas: `lemma_lt9_rect_in_bounds`,
    `lemma_lt9_rects_are_disjoint`,
    `lemma_lt9_child_is_cut_from_its_split`.
  - LT-9, the sum. `child_extents(m, s, area, k)` is the sum of the
    extents of the first `k` children of split `s` along its axis.
    `lemma_lt9_child_extents_sum_to_the_split` proves that the sum over
    all children is the split's extent, that each child begins where the
    one before it ends, the first where the split begins and the last
    ends where it ends, and that across the axis each child has the
    split's extent.
  - LT-9, integers and the remainder. The exec code divides on `u64`
    only. `lemma_lt9_remainder_goes_to_the_last_child` proves that each
    child begins at its exact position rounded down, that each child's
    extent is within one unit of its exact share
    `len * w / WEIGHT_TOTAL`, and that the last child, which ends where
    the split ends, never gets less than its exact share.
  - LT-9, collapse. `lemma_lt9_collapse_changes_no_rectangle`: an
    arrangement whose trees differ only in one tab group's collapsed
    flag, as `collapse` and `restore` leave them, has the same `rects`
    for every region and area.
  - LT-9, agreement with the fixed geometry.
    `lemma_lt9_square_is_the_fixed_geometry`:
    `rect_in(m, n, root_rect()) == rect_of(m, n)`, so directional focus
    and reading order (LT-8, LT-21) read the same rectangles.
    `lemma_lt9_square_fits` and `lemma_lt9_large_area_fits`: the square,
    and any area `20^8` wide and high, is at least the minimum size for
    every tree.
  - LT-25, the destination's links. `transfer` now ensures
    `transfer_frame`, in which the destination's links are exactly
    `own_links_kept(d, plan)` and the carried ones. `own_links_kept` is
    every link the destination had, less those that name the start panel
    the arriving panel replaced.
    `lemma_lt25_destination_keeps_its_links`: a link the destination had
    is still there unless it is a filter link to that start panel; when
    no start panel is replaced the links are the old ones and the
    carried ones, and no other.
  - LT-25, the frame. `arrival_frame` says what an arrival leaves of the
    destination, by the plan `arrival_plan` resolves. A tab arrival
    changes one node, the group it joins, in its panels and its active
    tab. A new group stands beside the named group (`placed_beside`);
    every tab group that was there keeps its panels, active tab,
    collapsed flag and region; every split but that group's parent is as
    it was (`beside_frame`); nothing outside the region changes. A new
    dock root adds one node and one root. In every case: no dock changes
    size; the only visibility that changes is that of a hidden dock the
    group arrives in; the arrived group is focused and goes to the front
    of the focus history, whose other entries keep their order; a zoom
    on another group is cleared; no panel leaves but a replaced start
    panel; every panel that stays keeps its facts, group and mark, with
    the exception recorded as a reading below.
    `lemma_lt25_transfer_changes_nothing_else`.
  - LT-25, the errors. `transfer_err` says which error is returned for
    which input, and every refusal ensures both workspaces unchanged.
    `transfer_refusal` is a function from the two arrangements and the
    destination's counter to the error: `Stale`, `NotTabGroup` or
    `StartPanel` for the item; `Exhausted` when the destination's
    counter cannot number the arriving panels; `Incompatible` for a
    group sent into a tab group; `Stale`, `NotTabGroup` or `OutOfRange`
    for the destination group; `TooSmall` when the new group would join
    the group's parent and half its weight is below the minimum,
    `DepthLimit` when it would wrap the group below the depth limit.
    When that function refuses, that error is returned. When it does
    not, the only errors are `Full`, and then only if the arrival needs
    a new group, and `Exhausted`, and then only if the item holds every
    panel of the source's centre while the source's counter is spent
    (`source_spent`). `Ok` ensures that neither held.
    `lemma_lt25_errors_name_their_cause`.
  - LT-18 for the source of `transfer`. `transfer_frame` gives a
    `CloseTrace`: the item's panels closed one after another by the
    rules of `close`, so the earlier lemma
    `lemma_lt18_multi_close_repairs_links_at_each_step` applies to the
    source.
  - LT-4, the refusals of `close`. `close_err` now says that `Exhausted`
    is returned only for a panel that is the centre's last and not a
    start panel. `close_all_err`: closing several panels is never
    refused as `Stale`, is refused as `LastPanel` only when one of them
    is a start panel, and as `Exhausted` only when they are every panel
    of the centre and the counter is spent.
  - LT-3, the frame of `split` and `insert`, on the arena-level edits:
    `split_frame` (where the new group stands, `beside_frame`, the panel
    records, the focus history) and `insert_frame` (only the group
    changes, the roots, the panel records). `beside_err` says which of
    `TooSmall`, `DepthLimit` and `Full` a refused new group gets. The
    `ensures` of the public `split` and `insert` are unchanged: only
    `split_op` and `insert_op` carry the new frames, so the note of the
    previous entry, that `split` does not yet say on which side the new
    group stands, still holds for the public edit.

  Proved with a stated difference from the section: none beyond the
  readings below. With them, and with those verification.md already
  records, every property of the section, LT-0 to LT-42, is proved.

  Not proved: none of the section. Three things are readings, not
  proofs. The model cannot say when the arena is `Full`. The minimum
  size below is the least that works for any weights at the tree's
  depth, not the least area for a tree's actual weights. And for a new
  group beside another, the frame fixes every split but that group's
  parent and says where the new group stands (`placed_beside`), but it
  does not give the parent's new children and weights, nor the group's
  own parent and depth when it is wrapped in a new split. Those are the
  rules of `split` (LT-3), which states them no further either.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, `xhigh`, as the verus-prover
  in a T3 Code child task (Claude Code harness) in a git worktree. No
  switch of model. The advisor tool of the harness, a reviewer model
  whose ID the session does not show, was called twice: once before any
  code was written and once at the end. The first call set the order
  (LT-9 first, in a new file). It said to leave the existing `tiling.rs`
  lemmas alone and write twins for the four tree inductions, to make the
  extents lemma a real sum, to state the dropped links by their cause
  and not as the repaired set, to add separate predicates to the private
  edits where shared ones would have grown, to make the predicate on
  `finish` opaque, to split `arrive_first` in three before adding to it,
  to write the refusal as a function of the input, and to forward the
  close trace for LT-18. The last call asked for no change to the
  sources. It had this entry say what the frame of a new group beside
  another leaves to the rules of `split`, and that the public `split`
  and `insert` are unchanged, and it corrected the wording on `u128`.

- **Size**: this task added 172 exec lines and 1,972 proof lines (456
  spec, 1,516 proof), ratio 11.5. The layout as a whole is now 8,107
  exec lines and 25,771 proof lines (5,407 spec, 20,364 proof), ratio
  3.2, over `layout.rs` and the 34 files under `layout/`; it was 7,935
  and 23,799. One file is new, `rects.rs` (111 exec, 90 spec, 573
  proof); `transfer.rs` went from 347, 89 and 851 to 406, 376 and 1,539.
  Counted by the definition the first entry of 2026-11-29 gives. The
  script was written again and first reproduced the figures of six
  earlier counts exactly (30, 10, 25; 136, 82, 168; 281, 292, 772;
  4,170, 2,320, 8,838; 7,694, 4,336, 16,687; 7,935, 4,951, 18,848). One
  more rule had to be found for that: a `hide` statement in exec code
  counts as exec, unlike `reveal`. `fmt.rs` (656 lines, 20 of them new,
  outside `verus!`) is not counted.

- **Effort**: one agent task, about 08:21 to 09:40 UTC, of which about
  20 minutes were reading. The crate went from 924 to 985 verified
  obligations. Nine module or whole-crate runs reached the solver before
  every proof passed, three of them with errors: one lemma lacked a hint
  (below), which a second run with `--expand-errors` located, and the
  first run of the new `transfer.rs` had four failures, an overflow and
  three of that same hint. Two more runs stopped on a syntax error and a
  type error. `rects.rs` (40 obligations) verified on its first run. The
  erasure build failed once on two missing imports and clippy once on a
  `?` it wanted. The gate run of the whole crate takes 51 s, with 157 s
  of solver time over 7 threads and 250 million rlimit units; a run at
  the start of this task took 66 s, 207 s and 241 million (the previous
  entry measured 56 s and 173 s). No function has a raised rlimit. The
  costliest are `Arena::remove_group` at 20.0 million units and
  `commit_at` at 12.3, both unchanged, and `merge_op` at 16.5 (see
  Notes). `Layout::transfer` fell from 17.7 to 5.8 million: its arena
  work moved into `item_victims`, `receive_op` and the three arrival
  functions.

- **Human help**: none. No person wrote or corrected a skeleton, an
  invariant or a lemma.

- **Unsupported features met**:
  - **A quantified fact about one arrangement is not found for another
    with the same trees.** `forall|x| m1.is_group(x) ==> ..` does not
    prove the same for `m2` when `m2.nodes == m1.nodes`: the trigger is
    the term `m1.is_group(x)`, which the goal never mentions. All four
    hint failures were this; each needed
    `assert forall .. by { assert(m1.is_group(x)); }`.
  - **A planted `assert(false)` can make Verus report an obligation
    before it.** With plants in `transfer`, Verus reported the
    type-invariant checks at its four `core::mem::swap` calls as failed,
    and with one error per function (`--multiple-errors 0`) it reported
    one of those and not the plant. The unplanted function verifies. The
    likely cause is that Verus names whatever the candidate model of the
    solver breaks; this was not confirmed in its source. With
    `--multiple-errors 20` every plant was also reported.
  - **The cost of a proof depends on the other items of its module.**
    Adding the spec function `beside_frame` to `tree.rs` and one
    conjunct to `split_frame` in `moves.rs` raised `merge_op`, which
    uses neither, from 6.0 to 16.5 million rlimit units, and
    `lemma_wrap` from 6.4 to 10.0. That the context is pruned per module
    and not per function is an inference from this.
  - **`matches` followed by `&&`** is refused on the right of `==>` and
    of `||` in an `ensures`, as earlier entries found; the clauses use a
    `match` expression.
  - **Erasure**: `impl LayoutModel` and `type V = Rect` outside a
    `spec fn` need the two ghost types imported without
    `cfg(verus_only)`.
  - **`u64` overflow for an arbitrary area.** `len * w` does not fit for
    a large `len`. The code computes `floor(len * w / 10000)` as
    `(len / 10000) * w + ((len % 10000) * w) / 10000`, which is exact
    and needs no wider type. A `u128` product converted back with
    `u64::try_from` was not tried under the API-safety check.

- **Trusted assumptions added**: none. `trusted.rs` is untouched and the
  new code has no `assume`, `admit` or `external_body`. One new `vstd`
  lemma is relied on, proved in `vstd`: `lemma_hoist_over_denominator`
  of `vstd::arithmetic::div_mod`.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared each new `ensures` with the text of LT-9 and LT-25;
  - planted `assert(false)` at the end of each of the 34 new lemmas and
    before each reachable exit of the 20 functions that are new or whose
    `ensures` changed, 101 plants in all, on the final sources: Verus
    rejected all 101. The sources were then restored from a copy and
    compared byte for byte before the gate ran again. Six more exits
    carry an `assert(false)` that verifies, which proves them dead:
    `focus` failing after the insert in `arrive_tab`; a plan other than
    tab, beside or dock, the two conversions of a count to `u64`, and
    `insert` and `activate` failing on the arrived group, in `arrive_op`
    and `transfer`. The `NoDock` return for a centre without a tree was
    dead and is gone;
  - checked with `rg` that no other crate calls `transfer` or `rects`;
  - checked that no existing `ensures` was weakened. Strengthened:
    `close_err` (and so `Layout::close`), the error clause of
    `close_all`, and the `ensures` of `finish`, `focus_group_op`,
    `insert_op`, `split_op`, `add_group_beside`, `add_sibling`,
    `add_wrapped`, `arrive_op` and `Layout::transfer`. `arrive_first` is
    replaced by `arrive_tab`, `arrive_beside` and `arrive_dock`. No exec
    behaviour changed.

  Readings the section leaves open, for the parent to record:
  - LT-9, the types. The area and each rectangle are an `Area`: four
    `u64` corners, half open. `rects` returns `Option<Vec<GroupRect>>`,
    `None` exactly when the region has no tree or the area is inside
    out, and lists the groups in the region's reading order, which is
    that of the fixed square.
  - LT-9, the minimum size. An area is at least the minimum size for a
    region when it is `20^d` wide and high, `d` being the depth of the
    region's deepest tab group (`area_fits`). Then no rectangle is empty
    (`lemma_lt9_rects_are_not_empty`). `20^8`, 25.6 thousand million, is
    enough for any tree, and the `EXTENT` square has it. This is the
    least size that works whatever the weights are; a tree with larger
    weights fits a smaller area, which the property does not say. Below
    the minimum the rectangles still lie within the area, do not overlap
    and tile each split, but some may be empty, and then their corners
    need not follow the reading order.
  - LT-9, the remainder. Each cut is the exact position rounded down, so
    a child other than the last may also gain or lose less than one
    unit. "Remainders to the last child" is proved as: the last child
    ends at the split's end and never gets less than its exact share.
  - LT-25, `Dest::Region`. Into a dock with no tree the item becomes
    that dock's single group. Into a region with a tree, a lone panel
    becomes the tab after the active tab of the region's most recent
    group, else of the first tab group of its tree; a group becomes a
    new group after that group, stacked in a side dock and side by side
    in the centre and the bottom dock.
  - LT-25, the destination's links. The only links of its own that go
    are filter links to the start panel that a tab arrival replaced
    (LT-18).
  - LT-25, the marks. A tab arrival in another group than the focused
    one ends the `Preview` mark of the panel that had focus, because
    `insert` sets focus where it was and an edit that sets focus ends
    that preview. No other mark of the destination changes, and the
    arrived panels carry none.
  - LT-25, the order of the errors, as above: the item, the
    destination's counter, `Incompatible`, the destination group, the
    tab index, the rules of `split`, `Full`, and last the source's
    counter. `Full` is the arena's capacity, which the model does not
    show.
  - LT-4: `close` returns `Exhausted` only for a panel that is the
    centre's last and not a start panel.
  - LT-25 and LT-3, a new group beside another. What the destination's
    trees keep is stated to the precision LT-3 has for `split`: every
    tab group, every split but the named group's parent, and everything
    outside the region are as they were, and the new group stands beside
    the named one on the given side. The weights and the order of the
    other children of that parent, and the new split that wraps the
    group when it cannot join its parent, are those of `split` and are
    not restated.

- **Upgrade breakage**: none; no version changed.

- **Left unverified**: nothing of the section. The shell does not call
  `rects` yet; which area it passes, and that it treats an empty
  rectangle of an area below the minimum sensibly, is the shell's.

- **Notes**: `Arena::rect`, the fixed-square geometry that focus and
  reading order use, was left as it is and not rewritten over `rect_in`;
  the two agree by lemma, not by construction. `merge_op` now costs 16.5
  million rlimit units through no change of its own (above); it and
  `remove_group` are the functions to split first if a later change adds
  to their module. `rects` computes each group's rectangle from the
  root, so its work grows with the depth times the number of groups.

### 2026-11-30, Network decisions (egress route and account policy), verified

- **Component and properties**:
  [13. Network decisions](verification.md#13-network-decisions), two of
  its four subsections: *The egress route*, in the new module
  `kyubi-core::egress`, and *Account policy and accepted URLs*, in the
  new module `kyubi-core::network`. Attempted and proved: EG-1 to EG-13
  and NP-1 to NP-7. Not attempted: LA-1 to LA-7 (link actions) and RS-1
  to RS-6 (the Tor helper's restart rule), the section's other two
  subsections; `link_action` and `restart_step` are not written. The
  headline says "verified" for the two subsections it names, not for
  component 13.

  The brief asked for EG-1 to EG-11. EG-12 and EG-13 were added: `route`
  takes the stage, EG-5's throwaway slot rests on EG-12's rules, and the
  type invariant the brief asks for is EG-13.

  What carries each property of the egress route. `route` states each
  one over its arguments in its `ensures`, and the lemmas state it over
  the spec model:
  - EG-1: `lemma_eg1_tor_never_direct`.
  - EG-2: `lemma_eg2_no_udp_over_tor`, `lemma_eg2_tor_permit_is_tcp`.
  - EG-3: `lemma_eg3_third_party_needs_its_setting`.
  - EG-4: `lemma_eg4_third_party_isolated_over_tor`.
  - EG-5: `lemma_eg5_homeserver_slot_over_tor`.
  - EG-6: `lemma_eg6_proxy_never_direct`,
    `lemma_eg6_proxy_udp_only_for_enabled_third_party`.
  - EG-7: `lemma_eg7_require_tor_denies_direct_and_proxy`.
  - EG-8: no proof, as the section says. The policy is a required
    argument of `route`.
  - EG-9: `lemma_eg9_tor_never_asks_the_operating_system`.
  - EG-10: `route` is a public function with no `requires`; its
    `ensures` fixes `Ok` or `Err` and the whole content of either as a
    function of the arguments.
    `lemma_eg10_denial_lists_every_failed_rule` says each of the eight
    flags is set exactly when its own rule fails and that a request is
    allowed exactly when none is; `lemma_eg10_homeserver_tcp_is_allowed`
    says the decision denies nothing else on the homeserver's path.
  - EG-11: `lemma_eg11_third_party_needs_a_user_action`.
  - EG-12: `lemma_eg12_onboarding_reaches_only_the_homeserver`,
    `lemma_eg12_throwaway_slot_only_for_onboarding`.
  - EG-13: the type invariant of `EgressPermit` is `permit_safe`;
    `EgressPermit::facts` ensures it for every permit;
    `lemma_eg13_issued_permit_is_safe` and
    `lemma_eg13_safe_permit_is_issuable` say the invariant holds of
    every permit `route` issues and admits nothing `route` could not
    issue.

  What carries each property of the account policy. `policy_check` and
  `classify_environment` state each one in their `ensures`:
  - NP-1: `lemma_np1_empty_harness_accepts_https_or_onion_http`,
    `lemma_np1_harness_accepts_exactly_its_entries`,
    `lemma_np1_same_server_compares_scheme_host_and_port`,
    `lemma_np1_plain_http_needs_the_harness`, and four lemmas that pin
    down the comparison itself:
    `lemma_np1_comparison_is_ascii_case_insensitive`,
    `lemma_np1_comparison_is_an_equivalence`,
    `lemma_np1_words_are_their_ascii_bytes` and
    `lemma_np1_onion_host_ends_in_dot_onion`.
  - NP-2: `lemma_np2_onion_homeserver_only_over_tor`.
  - NP-3: `lemma_np3_proxy_url_schemes`,
    `lemma_np3_socks5_and_socks4_never_accepted`.
  - NP-4: `lemma_np4_require_tor_refuses_direct_and_proxy`, and
    `lemma_np4_matches_eg7`, which proves the agreement with EG-7 that
    EG-7 claims.
  - NP-5: `lemma_np5_tails_and_whonix_refuse_tor`.
  - NP-6: `lemma_np6_classification`,
    `lemma_np6_tor_socks_vars_never_change_classification`.
  - NP-7: both functions are public with no `requires`.
    `lemma_np7_refusal_lists_every_failed_rule` says each of the seven
    flags is set exactly when its own rule fails and that the account
    may start exactly when none is; `lemma_np7_direct_account_starts`
    says the decision refuses nothing else on a `direct` account's path.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, `xhigh`, as the verus-prover
  in a T3 Code child task (Claude Code harness) in a git worktree. No
  switch of model. The advisor tool of the harness, a reviewer model
  whose ID the session does not show, was called twice: once after the
  reading and before any code, and once at the end. The first call
  proposed an order: a baseline gate run, a small probe module through
  the gate's flags before the bulk, and `egress` through every check
  before `network` was started. Only the baseline was done as advised.
  No probe module was written, and `network` was written and verified in
  a focused run before `egress` had seen the gate, the erasure build,
  clippy or rustdoc. It cost nothing here: the first gate run passed
  with both modules, and clippy's findings, all in `network`, came up
  once. The call also said to treat refusals as sets and not as AG-3's
  first failure, to pin `Ok` as "no listed rule fires" and report that
  as a reading, to keep the signature of `policy_check` and report the
  missing default policy and the onboarding order as gaps, to specify
  the comparison over UTF-8 bytes, to keep the host out of `Debug`, to
  prove EG-12 and EG-13, and to check the result with a scratch program
  written from the property text; those were followed. The last call
  asked for no change to the sources. It had this entry corrected on how
  the first call's order was followed, and on the end time.

- **Size**: 365 exec lines and 1,066 proof lines (267 spec, 799 proof),
  ratio 2.9. `egress.rs` has 141 exec, 92 spec and 422 proof;
  `network.rs` has 224, 175 and 377. Counted by the definition the first
  entry of 2026-11-29 gives. The script was written again and first
  reproduced the figures of four earlier counts exactly (30, 10, 25 for
  `appearance.rs`; 136, 82, 168 for `dirs.rs`; 281, 292, 772 for
  `keys.rs`; 8,107, 5,407, 20,364 for the layout). For that it needed
  one more rule: an attribute line directly above a spec or proof item
  counts with that item. `fmt.rs` (148 new lines, outside `verus!`) is
  not counted.

- **Effort**: one agent task, 13:44 to 15:10 UTC, of which 11 minutes
  were reading. The crate went from 985 to 1,056 verified obligations.
  - `egress` verified on its first focused run (30 obligations).
  - `network` failed once: an index sum in a loop could overflow,
    because the invariant did not restate that a slice is no longer than
    `usize::MAX`. The second run passed (37 obligations).
  - The first gate run with both modules passed. Clippy then refused
    three things in the erased code (below), and the gate passed again
    after the changes.
  - A scripted trim removed 20 of 22 single-line hints, re-verifying
    after each, and what it left of three proof bodies was then removed
    by hand. Of the 36 lemmas, 34 have an empty body: one calls the
    egress lemma it needs, and one names the witness of an `exists`.
  - The contract of `route` was then rewritten for reading, with the
    same clauses, and three lemmas on the comparison were added; both
    modules verified on the first run after that (71 obligations).

  Verification of `egress`: 1.3 s, of which 0.3 s in the solver, 0.25
  million rlimit units. Of `network`: 2.4 s, 1.5 s and 1.45 million
  (`--time` on focused runs). No function has a raised rlimit. The gate
  run of the whole crate used 252 million rlimit units, against 250
  million in the previous entry. Its wall-clock here, 138 s with 553 s
  of solver time over 7 threads, cannot be compared with that entry's 51
  s: another prover was verifying the same crate on the machine during
  this task, which is the likely cause and was not measured.

- **Human help**: none. No person wrote or corrected a skeleton, an
  invariant or a lemma.

- **Unsupported features met**: nothing stopped the work. What a later
  prover may want to know:
  - **Clippy reaches the erased code.** It refused an `if` whose two
    arms return the same value (`if_same_then_else`), a two-arm `match`
    on an `Option` (`single_match_else`) and
    `String::as_str().as_bytes()` (`redundant_as_str`). `vstd` specifies
    `str::as_bytes` and not `String::as_bytes`, so the conversion goes
    through a private helper that takes `&str`.
  - **No string comparison.** Schemes and hosts are compared as bytes,
    since `String == String` panics Verus under the API-safety check.
    `UrlParts` derives nothing for the same reason: a derived
    `PartialEq` would compare its strings. That it would fail was not
    tried.
  - **Things that work and were not recorded before**: an array literal
    passed as `array.as_slice()` passes the API-safety check, and Verus
    knows the literal's elements without a hint; a `u8` range pattern in
    a `match` verifies.
  - **A fact about a slice's length is lost in a loop.**
    `a@.len() <= usize::MAX` had to be an invariant, though it holds of
    every slice.
  - **A focused run that differs from the last one only in its Verus
    arguments is a cache hit** and prints nothing, as verus.md says of
    the gate.

- **Trusted assumptions added**: none. `trusted.rs` is untouched and the
  new code has no `assume`, `admit` or `external_body`. The proofs lean
  on `vstd`'s own specifications of `String::as_str`, `str::as_bytes`,
  slice `len` and indexing, and array `as_slice`.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared each `ensures` and each spec function with the text of EG-1
    to EG-13 and NP-1 to NP-7, and with the inventory rows the section
    cites;
  - planted `assert(false)` at the end of each of the 36 lemmas and
    before each of the 35 exits of the 17 exec functions, 71 plants in
    all, on the final sources: Verus rejected all 71, at the 71 planted
    lines. The sources were then restored from a copy, compared byte for
    byte and by SHA-256, and the gate ran again;
  - ran a scratch program outside the repository, not committed, against
    the built crate. It runs all 512 inputs of `route` against a second
    statement of the rules, written from the EG text as who may leave
    where the spec says who is denied (108 allowed, 404 denied), and
    checks each property on every answer. It checks 28 routes against
    inventory rows 1, 2, 5, 9, 11, 15 and 29, 37 fixed URL cases, 20,000
    pseudo-random pairs of schemes, hosts and ports against
    `str::eq_ignore_ascii_case` and a byte suffix test, 432 combinations
    of policy, environment, `require_tor`, host and proxy scheme, all 16
    marker findings, and the path milestone M2 takes: a `direct` account
    on an `http://127.0.0.1` harness homeserver may start and is routed
    `Direct` at both stages, a real server is refused while the harness
    list is in force, and the loopback server is refused without it.
    Every check passed.

  Readings the section leaves open or states two ways, for the parent to
  record. On the egress route:
  - **The positive rule.** The section states only denials. `route`
    allows exactly the requests that fail none of eight rules: UDP under
    a Tor policy (EG-2); a third party with its setting off (EG-3); a
    third party without a user action (EG-11); UDP under `proxy` to
    anything but a third party (EG-6); `require_tor` with `direct` or
    `proxy` (EG-7); the operating system under a Tor policy (EG-9);
    another homeserver or a third party during onboarding, and UDP
    during onboarding (EG-12). So UDP under `direct` is allowed to every
    destination from a running account, and the operating system over
    TCP is allowed under `proxy` and `direct` at both stages.
  - **A denial is eight flags**, one for each rule, in a struct
    `Denial`. Each is set exactly when its own rule fails, and at least
    one is set.
  - **EG-6, the route.** Every permit of a `proxy` account has route
    `UserProxy`, the UDP one too, where EG-6 says so only of TCP. No
    `proxy` permit says `Direct`. `bypasses_proxy` is set exactly for a
    `proxy` account's UDP request and for one the operating system
    carries out; EG-6 names only UDP, and inventory rows 5 and 9 and
    LA-5 say the browser bypasses the proxy.
  - **EG-6, the cause.** The proxy-UDP flag is set when the destination
    is not a third party. "Whose setting is on" is EG-3's flag.
  - **EG-9 against inventory row 8.** Row 8 says revocation fetches are
    prevented under `proxy` too. `route` cannot tell row 8 from row 9,
    which have the same inputs, and LA-6 needs the operating system over
    TCP allowed under `proxy`; `route` follows EG-9 and denies it only
    under a Tor policy.
  - **Slots.** A third party gets `PerDestination`; anything else gets
    `Throwaway` during onboarding and `Account` afterwards. Another
    homeserver therefore shares the account's slot, as inventory row 29
    says and no property does.
  - **EG-12.** The operating system over TCP during onboarding is
    allowed under `proxy` and `direct`, as EG-9 decides it; over UDP it
    is denied.
  - **Types.** `Destination::ThirdParty` carries no `FeatureId`, since
    the core has no such type yet. `EgressSettings` has public fields
    and is passed by value. `EgressPermit` holds one private field, a
    `PermitFacts` with the sketch's six fields, which `permit@` and
    `EgressPermit::facts` return; the settings and the user action are
    not recorded in it.

  On the account policy:
  - **Bytes.** Schemes and hosts are compared as their UTF-8 bytes with
    `A` to `Z` folded to `a` to `z`, which is what
    `str::eq_ignore_ascii_case` computes. The same comparison is used
    for the `.onion` suffix and for proxy schemes, where NP-1's sentence
    names only scheme and host.
  - **One URL type.** `UrlParts` serves for the homeserver, the proxy
    and each harness entry; there is no `HarnessServer`.
  - **The port.** `UrlParts::port` is the port the URL names, or `None`.
    The core supplies the default: 443 for `https`, 80 for `http`, none
    for another scheme. Two URLs without a port are equal in port.
  - **A harness entry of any scheme** admits a homeserver of that
    scheme, since NP-1 says "exactly the listed scheme".
  - **`.onion`.** A host ends in `.onion` when its last six bytes are
    `.onion`, case-insensitively. The host `.onion` itself counts.
    `name.onion.`, with a trailing dot, does not, so NP-2 does not bind
    it and NP-1 refuses it over `http`. Whether a URL library can hand
    over such a host, and whether NP-2 should cover it, is for the
    parent.
  - **NP-3.** `tor-external` and `proxy` need a proxy URL, and its
    absence is a refusal of its own. `tor` and `direct` read none, so a
    stale one is ignored. Only the scheme is read.
  - **The policies an account may have** are `tor` exactly off Tails and
    Whonix, `tor-external` always, and `proxy` and `direct` exactly when
    the host is not an onion address and `require_tor` is off. The set
    does not depend on the account's own policy, its proxy URL or
    whether its homeserver is accepted.
  - **May start.** Exactly when none of seven rules refuses: the
    homeserver URL without a harness list (NP-1); a homeserver off a
    harness list (NP-1); an onion host with `proxy` or `direct` (NP-2);
    a missing proxy URL, or one whose scheme the policy does not accept
    (NP-3); `require_tor` with `direct` or `proxy` (NP-4); `tor` on
    Tails or Whonix (NP-5).
  - **The preselection** is `TorExternal` on Tails and Whonix and
    otherwise `DefaultPolicy`, which stands for the resolved
    `network.default_policy`. `policy_check` has no such input, so it
    cannot say what happens when that default is not among the allowed
    policies, as with `direct` under `require_tor`.
  - **Onboarding order.** privacy-and-security.md has onboarding ask for
    the policy before the server name, but `policy_check` requires both
    a homeserver and a policy. The lemmas say which parts of the answer
    depend on which inputs; a call before the homeserver is known has no
    honest argument to pass.
  - **The environment.** `EnvFindings` has one flag for each marker
    file, two of them for Whonix, and `classify_environment` counts
    either. It also has `tor_socks_vars`, which the function ignores, so
    that NP-6's last sentence is a proved statement.
    `network.tor.detect_environment` is not an input, and Tails or
    Whonix does not turn `require_tor` on inside `policy_check`; the
    settings resolver derives that.

- **Upgrade breakage**: none; no version changed.

- **Left unverified**: splitting a URL into scheme, host and port
  (EX-5); reading the marker files and the environment, and reading the
  harness file and passing an empty list outside a development build
  under a data-root override; that `kyubi-net` builds the client a
  permit names and that every egress path asks for one; the `Debug`
  impls in `fmt.rs`. Nothing in a shell crate calls the two modules yet.

- **Notes**: `fmt.rs` says in its header that no core type holds a
  Matrix identifier. `UrlParts` now holds a homeserver's or a proxy's
  host, so its `Debug` writes the type's name and nothing else, and so
  does `UrlModel`'s; the header was left for the parent to reword.
  `UrlParts` has no `Clone`, `PartialEq` or `Eq`. `Denial`,
  `PolicyRefusals` and `PolicySet` are structs of flags and not lists,
  which keeps the decisions free of allocation. `EgressPermit` has no
  ghost state: unlike `AutomationPermit`, the facts it was issued on are
  ordinary fields the shell reads.

### 2026-11-30, Matrix identifier parsers, partly verified

- **Component and properties**:
  [4. Matrix identifier and URI parsers](verification.md#4-matrix-identifier-and-uri-parsers),
  in `kyubi-core::ids`. Attempted and proved: ID-1 to ID-8 and ID-10,
  for server names, user IDs (compliant and historical), room IDs, room
  aliases, event IDs and `mxc://` URIs. Not attempted: ID-9 and ID-11,
  the `matrix:` URI parser, which is not written.

  What carries each property:
  - ID-1 and ID-2 are one equivalence in the `ensures` of each `parse`:
    `r is Ok <==> <grammar>(encode_utf8(s@))`. The grammars are the open
    spec functions `server_name_ok`, `user_id_acceptable`, `room_id_ok`,
    `room_alias_ok`, `event_id_ok` and `mxc_uri_ok` over `Seq<u8>`,
    written with an `exists` for each split point, as the grammar of the
    specification's appendix writes them.
  - ID-3 (totality) has no clause of its own: no public function has a
    `requires`, and Verus checks the rest.
  - ID-4 is the `<= 255` conjunct of `delimited_ok` and `opaque_ok`, and
    `lemma_id4_length_limits`.
  - ID-5 is `localpart_ends`, the `ensures` of the `colon` accessors,
    and `lemma_id5_exact_decomposition` (the text is the sigil, the
    localpart, `:` and the server name; the split is at the first `:`;
    there is no other split).
  - ID-6 is the `ensures` of `UserId::compliant` and
    `lemma_id6_compliant_localpart`.
  - ID-7 is `port_ok` (at most 65535), the `ensures` of
    `ServerName::port`, and `lemma_id7_ipv4_octets_and_port`.
  - ID-8 is `mxc_split`, the `ensures` of `MxcUri::slash`, and
    `lemma_id8_mxc_shape`.
  - ID-10 is the clause `id.text() == s@` of each `parse`, the `ensures`
    of each `as_str`, and six lemmas `lemma_id10_*_round_trip`: the text
    of every value satisfies its grammar, so `parse` accepts it again,
    and the split and the flags are functions of the text.
  - The reasons, which are no numbered property: each `parse` also
    ensures that the `IdError` it returns names a defect the text has
    (`delimited_refusal`, `opaque_refusal`, `mxc_refusal`; a refused
    server name always gets `IdError::ServerName`).

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, `xhigh`, as the verus-prover
  in a T3 Code child task (Claude Code harness) in a git worktree. No
  switch of model. The harness's advisor tool, a reviewer model whose ID
  the session does not show, was called twice. The first call, before
  any code was written, timed out without an answer; the plan it was to
  review is the one carried out. The second, at the end, found that
  `MxcUri::parse` returned `IdError::ServerName` for an empty media ID
  and for a missing `/`, against the enum's own documentation, and that
  the documentation claimed an order of reasons nothing proved. The
  mapping was corrected and the reasons were given an `ensures` (above).
  It also asked for the scratch program and the `--rlimit 4` runs to be
  repeated on the final sources, which they were, for a `Debug` impl for
  `SpanModel`, and for corrections to these two entries.

- **Size**: 400 exec lines and 1,042 proof lines (267 spec, 775 proof),
  ratio 2.6, in `ids.rs` (1,829 lines with comments). Counted by a
  script written again to the definition the first entry of 2026-11-29
  gives; it was not checked against that entry's figures. The 116 new
  lines of `fmt.rs`, outside `verus!`, are not counted.

- **Effort**: about 55 minutes of one agent task that ran from 13:44 to
  about 17:20 UTC for components 4 and 6 together, after about 25
  minutes of reading shared by the two. The module's first run stopped
  on a visibility rule (below). The second reached the solver with 61 of
  62 obligations proved; one hint fixed the last. Later the whole-crate
  gate found `mxc_longest` over its rlimit, though it had passed three
  focused runs: its proof was moved into three lemmas
  (`lemma_mxc_prefix`, `lemma_mxc_slash`, `lemma_mxc_ends`), after which
  one more hint was needed in `ServerName::port`. After the advisor's
  review the reasons were specified and `MxcUri::parse` corrected; that
  verified on its first run. The module is 67 obligations. Its
  verification takes 30.7 million rlimit units, 5 to 7 s of solver time
  on one thread depending on what else the machine was doing; every
  function also verifies with `--rlimit 4`, checked on the final
  sources. The costliest is `server_name_split` at 7.2 million units. No
  function has a raised rlimit.

- **Human help**: none.

- **Unsupported features met**:
  - **A public lemma may not name a private field.**
    `ensures h == name.host_len` in a `pub proof fn` is refused ("field
    expression for an opaque datatype"). Each type has a closed spec
    accessor (`spec_host_len`, `spec_colon`, `spec_compliant`,
    `spec_slash`) for the lemmas to name.
  - **`vstd` gives `str` range indexing no postcondition, and
    `str::split_at` has a `requires`**, which the API-safety check
    rejects. The accessors return byte offsets (`colon`, `host_len`,
    `slash`), and the shell slices. The offsets are ASCII positions;
    that they are character boundaries is not proved.
  - **A proof near its limit fails when unrelated code changes.**
    `mxc_longest` passed alone and failed in the gate after edits
    elsewhere in the module. Splitting it into lemmas fixed it; the
    rlimit was not raised.
  - **Clippy reaches the erased code**, as earlier entries found. The
    module expects `manual_range_contains` (the comparisons are the
    grammar's ranges) and `semicolon_if_nothing_returned`,
    `ServerName::port` expects `cast_possible_truncation`, and
    `MxcUri::parse` expects `collapsible_if`, since Verus has no
    `if let` chains. `u32::from(u8)` and `Result::ok` verify and pass
    the API-safety check.

- **Trusted assumptions added**: none. `trusted.rs` is untouched. The
  proofs lean on `vstd`'s own specifications of `str::as_bytes`,
  `str::to_owned`, `String::as_str`, slice `len` and indexing,
  `Option::is_some`, `Result::ok` and `u32::from`.

- **Spec review**: not reviewed by a person. The agent read the grammar
  in the specification's appendix at v1.19 on 2026-11-30
  (*Identifier Grammar*: server names, user IDs, historical user IDs,
  room IDs, room aliases, event IDs) and compared each spec function
  with it; the media ID's alphabet is taken from verification.md's
  table, and the room-versions pages were not read. It planted
  `assert(false)` at every exit of every exec function and at the end of
  every lemma of the module, on the final sources: Verus rejected all of
  them (see the next entry for the count over both modules). It ran a
  scratch program outside the repository, not committed, on 14 server
  names, 9 user IDs, 7 room IDs and aliases, 4 event IDs and 9 `mxc`
  URIs, with the reason each refusal gets, and on user IDs of 255 and
  256 bytes. It ran again on the final sources.

  Readings the section leaves open, for the parent to record:
  - An IPv4 literal (four numbers from 0 to 255) is also a `dns-name`,
    so it adds no accepted text, and `999.999.999.999` is accepted as a
    `dns-name`. No accessor says whether a hostname is an IPv4 literal;
    ID-7's sentence on octets is `lemma_id7_ipv4_octets_and_port` over
    the grammar.
  - A port is one to five digits that write at most 65535; leading zeros
    are accepted. A server name has no length limit of its own beyond
    the hostname's 255 bytes, so it is at most 261 bytes.
  - The localpart of a historical user ID and of a room alias may be
    empty (`@:example.org`, `#:x`), and the split is at the first `:`,
    so `@a:b:c` is refused and `@a:b:1` has port 1.
  - A room ID is `!` and one to 254 bytes that are not NUL; the form
    with a domain is within that. A room ID has a domain exactly when
    its first `:` has no NUL before it and a server name after it, and
    `RoomId::colon` then gives the split.
  - `mxc` URIs have no length limit beyond the server name's.
  - An `IdError` names a defect the text has, not the first defect in an
    order: a text without its sigil that is also too long gets `Sigil`,
    and nothing says so. `MediaId` is left for an `mxc` text whose
    scheme, server name and `/` are right.
  - ID-10's `parse(x.as_str()) == Ok(x)` is proved as: the text is
    accepted again, and the value's split and flags are functions of the
    text. Equality of the two `String`s is not a statement Verus can
    make.
  - Rejecting NUL in event IDs and room IDs without a domain is kept as
    the design proposes.

- **Upgrade breakage**: none yet.

- **Left unverified**: the `matrix:` URI parser (ID-9, ID-11), not
  written. Slicing the text at the offsets the accessors give, in the
  shell. Agreement with ruma's parsers, which a differential property
  test in the shell is to check.

- **Notes**: the types are `ServerName`, `UserId`, `RoomAlias`,
  `RoomId`, `EventId` and `MxcUri`, each with private fields and a type
  invariant that says its text satisfies its grammar. Their `Debug`
  writes a length, never the text. `server_name_split`,
  `delimited_split`, `opaque_check` and `mxc_longest` work on a range of
  a byte slice and are shared with the redactor.

### 2026-11-30, Log redactor, verified

- **Component and properties**:
  [6. Log redactor](verification.md#6-log-redactor), in
  `kyubi-core::redact`. Attempted and proved: LR-1 to LR-8. LR-4 (no
  residue, required by D33) is false for the design as written, so it is
  proved for a design with four small changes, listed below; LR-8 is
  proved with the two changes to the boundary rule among them. Not
  proved: none.

  LR-4 as written fails on these inputs:
  - `@a !b` gives `@a <room:TAG>`, and `@a <room:TAG` is a historical
    user ID: localpart `a <room`, server name `TAG`. **Change 1**: the
    placeholder is `<kind::tag>`. The byte after a placeholder's first
    `:` is then `:`, which no server name starts with. Mutation test:
    with one `:` the proof fails.
  - With the known name `matrix.org`, `@a:b:65535matrix.org` gives
    `<user:TAG>matrix.org`: the name follows a hostname byte in the
    input and `>` in the output. **Change 2**: the end of a span counts
    as a boundary before a known name.
  - `matrix.orgaccess_token=x` gives `matrix.org<secret:TAG>`, and
    `[::1]a.b` gives `[::1]<server:TAG>`. **Change 3**: the start of a
    match of another kind, or of a kept name, counts as a boundary after
    a known name.
  - A value cut after `$` gives `$<truncated>`, which holds the event ID
    `$<`; a value cut after `matrix.org` inside `matrix.organics` leaves
    the name at a boundary. **Change 4**: the cut moves back past every
    trailing hostname byte, `]`, `$` and `!`.

  What carries each property:
  - LR-1 is `find`'s clause
    `found.spans() == spec_find(input@, known.kept())`, where
    `spec_find` is a recursion on the scan position over `next_match`
    (the longest match over every kind, ties to the first kind), and
    `lemma_lr1_spans_are_leftmost_longest`.
  - LR-2 is `apply`'s two clauses (the substituted text for one tag per
    span, `<mismatch>` otherwise) and, with LR-3,
    `lemma_lr2_lr3_exactly_the_bytes_outside_spans_are_copied`: each
    byte of the substituted text is a placeholder's or the faithful copy
    of an input byte outside every span, the copies keep the input's
    order, and every byte outside the spans is copied.
    `lemma_lr2_placeholder_in_place_of_each_span` and
    `lemma_lr3_bytes_outside_spans_are_copied` unfold the definition.
  - LR-4 is `apply`'s clause `residue_free(out@, found.known())`,
    `lemma_lr4_no_residue` and `lemma_lr4_marker_no_residue`.
  - LR-5 is the equivalence in `Tag::new` and
    `lemma_lr5_no_part_of_a_tag_is_an_identifier`.
  - LR-6 is `apply`'s clause `out@.len() <= MAX_VALUE_BYTES` and
    `lemma_lr6_bounded`.
  - LR-7 (totality) has no clause of its own.
  - LR-8 is the clause of `KnownServers::new`,
    `lemma_lr8_kept_names_are_the_admissible_ones`,
    `lemma_lr8_server_spans`, `lemma_lr8_no_names_no_server_match` and
    `lemma_lr8_other_kinds_ignore_names`.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, `xhigh`, as in the entry
  above, in the same task. No switch of model.

- **Size**: 783 exec lines and 3,049 proof lines (558 spec, 2,491
  proof), ratio 3.9, over `redact.rs` and the four files under
  `redact/`: `pattern.rs` (369 exec, 178 spec, 608 proof), `scan.rs`
  (190, 165, 473), `render.rs` (206, 117, 191) and `residue.rs`, the
  proof of LR-4 (11, 98, 1,219). By the script the entry above
  describes.

- **Effort**: about 1 hour 50 minutes of the task. `pattern.rs` reached
  the solver on its fourth run (a syntax rule, a visibility rule and
  four small failures before it) and `scan.rs` on its fifth: two runs
  ended over the rlimit in the lemma about the scan, which the opaque
  predicates below cured. `render.rs` and `residue.rs` each verified on
  their second run, with one failure each. The proof of LR-4 was planned
  on paper before any of it was written, as a layout of the output with
  an origin for each byte; it then needed two corrections. The lemma for
  LR-2 and LR-3 was added afterwards: its first form ended over the
  rlimit and was split into three (`lemma_exact_apply_origin`,
  `lemma_exact_copies` and the public lemma), which verified. The
  component is 129 obligations. Verification of the four modules takes
  33.3 million rlimit units, 8 to 14 s of solver time on one thread
  depending on what else the machine was doing; every function also
  verifies with `--rlimit 4`, checked on the final sources. With both
  components the crate's gate run is 1,181 obligations; a run before the
  last change to `ids` measured 309 million rlimit units, up from 250
  million. The two components add 64 million units, 13 s or more of
  solver time on one thread, which is over the 10 seconds rule 8 asks to
  explain: they are two components and 196 obligations, and no one
  function costs more than 7.2 million units. The wall time of that gate
  run, 170 s, was measured while another prover used the machine and
  says little.

- **Human help**: none. The layout invariant of the LR-4 proof is the
  agent's own; no person wrote or corrected a skeleton, an invariant or
  a lemma.

- **Unsupported features met**:
  - **A predicate with an `exists` chains through its own witnesses.**
    `ends_at(spans, p)` unfolds to "some span ends at `p`"; the scan's
    invariant then asks about the span the witness names, and so on. Two
    runs ended over the rlimit. `covered`, `starts_at`, `ends_at` and
    `next_match` are `#[verifier::opaque]` and revealed where a witness
    is needed.
  - **A trigger with arithmetic is not available**, so the layout's
    facts about neighbouring bytes are written over two variables with
    `y == x + 1` and the triggers `gap_at(g, x), gap_at(g, y)`. Each use
    names both terms.
  - **`impl View` for a crate-private type is refused** ("field
    expression for a non-visible datatype"): the trait's `view` is
    public. `Span` has an inherent `model` instead.
  - **`matches` followed by `&&`** on the right of `==>`, as earlier
    entries found.
  - **A ghost-only argument warns in the erased build.** The sigil of
    two private matchers is a `Ghost<u8>` argument.
  - **Clippy reaches the erased code**: `manual_map`,
    `vec_init_then_push`, `needless_pass_by_value` (for `apply`, which
    takes the `Found` by value as the design has it) and
    `redundant_as_str` (`vstd` specifies `str::as_bytes`, not
    `String::as_bytes`; the two calls are two statements).

- **Trusted assumptions added**: none. `trusted.rs` is untouched and the
  new code has no `assume`, `admit` or `external_body`. The proofs lean
  on `vstd`'s own specifications of `Vec::new`, `push`, `len`,
  `truncate` and `as_slice`, slice `len`, indexing and
  `split_at_checked`, `str::as_bytes`, `String::as_str` and
  `Option::is_some`.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared each `ensures` with LR-1 to LR-8 and with D33;
  - planted `assert(false)` before every `return` and at the end of
    every exec function, and at the end of every lemma, of both new
    modules, on the final sources: 195 plants, 194 by a script and one
    by hand in a lemma the script skipped. Verus rejected 191 as failed
    assertions at the default rlimit. The other four are in
    `RoomAlias::parse`, `RoomAlias::colon` and `MxcUri::parse`, where it
    ran out of rlimit without proving them; with `--rlimit 80`, used for
    this diagnosis only, it rejected those too as failed assertions. The
    sources were restored from a copy and compared before the gate ran
    again. Six lemmas of `residue.rs` conclude `false` from a supposed
    residue and take no plant;
  - ran four mutation tests on the specs: the placeholder with one `:`,
    the cut without its move back, the left boundary without the span
    end, and the right boundary without the match start. Each makes a
    proof fail;
  - ran the scratch program of the entry above on 17 values, among them
    the counterexamples, a value with 5,000 words, 24,000 bytes of hex
    and a value of exactly 16,384 bytes, and again on the final sources.

  Readings and choices, for the parent to record:
  - The kinds and their words are `user`, `room`, `alias`, `event`,
    `mxc`, `secret` and `server`. A tie between kinds of the same length
    goes to the first in that order.
  - "Component 4's parsers" in LR-4 are those of user IDs (historical
    form), room IDs, room aliases, event IDs and `mxc` URIs.
    `ServerName::parse` is not among them: every letter is a server
    name. `matrix:` URIs are not among D33's categories, so
    `matrix:u/alice:example.org` is not redacted.
  - The percent-encoded form of a kind is `%40`, `%21`, `%23` or `%24`
    and one or more bytes of a path segment or query value (visible
    ASCII but `/ ? & # < > " '`). It needs no `:` and no server name,
    and has no length limit. `mxc` URIs have no encoded form. LR-4 does
    not speak of encoded forms, and none is proved for them.
  - The secret patterns are `access_token=` (exact case) with one or
    more visible ASCII bytes but `& # < > " '`, and `authorization` in
    any ASCII case, `:`, any spaces, and printable ASCII but `<` and `>`
    to the end of the line. The span holds the name with the value.
    Other spellings, such as a JSON member `"access_token": "..."`, are
    not matched.
  - `KnownServers::new` takes `&[String]`. A name with a port is no
    hostname and is dropped, so the logging layer must pass hosts. Kept
    names keep their order; a name given twice is kept twice.
  - LR-8's boundary rule with changes 2 and 3: before a name, the start
    of the input, a byte that is no hostname byte, or the end of a span;
    after it, the end of the input, a byte that is no hostname byte, the
    start of a match of another kind, or a kept name. The last is wider
    than needed: a kept name that occurs there counts even where it is
    not itself a match.
  - `MAX_VALUE_BYTES` is 16,384. A longer substituted text is cut at
    16,373, moved back by change 4, and ends with `<truncated>`. The
    wrong number of tags gives `<mismatch>`.

- **Upgrade breakage**: none yet.

- **Left unverified**: computing each tag as a keyed hash, in the
  logging layer (EX-3, work delegated to a library). That every value of
  every record passes through `find` and `apply`, and that names are
  constants, as the section's *Not proved* paragraph says. Running time,
  below.

- **Notes**:
  - **The patterns are the grammars, and the grammars are broad.** An
    event ID or a room ID is its sigil and any bytes but NUL, so the
    longest match at a `!` or a `$` runs to the next NUL, the end of the
    value or 255 bytes: `failed! retrying in 5s` becomes
    `failed<room::TAG>`, and
    `sync for @alice:example.org in !room:example.org done` loses
    `done`. A historical user ID admits spaces, so `x@y <z:w>` holds
    one. This is LR-1 and §6 as written, and LR-4 needs every `!x` and
    `$x` to start a span. It does not need the span to be that long:
    ending the span of an opaque ID at the first space or control byte
    would keep LR-4 and the readability LR-3 asks for. That is a change
    to §6 for the owner.
  - Change 4 can cut much: a value whose first 16,373 bytes end in a
    long run of hostname bytes, such as hex, loses the run. 24,000 bytes
    of hex become `<truncated>` alone.
  - The simpler alternatives to the changes, not taken: for change 1,
    making every `@` and `#` a span; for changes 2 and 3, matching a
    kept name anywhere, without boundaries.
  - `apply` builds the whole substituted text before it cuts, so its
    memory grows with the value. The longest server name after `@...:`
    or `#...:` is found by trying each end from the longest, at most 255
    tries of at most 255 bytes. Neither is measured; the section leaves
    running time to a benchmark.
  - `Found` keeps the kept names as ghost state, and its type invariant
    says its spans are `spec_find` of its value for them, so `apply`
    needs no names. The `Debug` of `Found` and `KnownServers` writes a
    count, never text, and that of `SpanModel`, a ghost type, its kind.

### 2026-11-30, Storage decisions, verified

- **Component and properties**: the storage decisions that milestone
  M2's shell work in `kyubi-matrix` and `kyubi-platform` left to the
  core (D14, D26, D32), in the new module `kyubi-core::storage`.
  verification.md has no section for them yet. The prover may not edit
  that document, so the property text ST-1 to ST-10 is in the task's
  report for the parent to add; the Windows ACL predicate is the
  counterpart of "the Unix mode-bit predicate" under
  [Decisions without a section yet](verification.md#decisions-without-a-section-yet).
  Attempted and proved: ST-1 to ST-10. Not proved: none.

  What carries each property. Each public function states its properties
  over its arguments in its `ensures`, and the lemmas state them over
  the spec model:
  - ST-1 (ACL acceptance): `acl_acceptable`;
    `lemma_st1_acl_acceptable_exactly_owner_only`.
  - ST-2 (ACL refusals): `lemma_st2_acl_refusals`,
    `lemma_st2_each_entry_is_judged_alone`.
  - ST-3 (the fixture store only under the harness):
    `choose_secret_store`;
    `lemma_st3_fixture_store_only_under_the_harness`.
  - ST-4 (the keyring, then the passphrase):
    `lemma_st4_keyring_then_passphrase`.
  - ST-5 (an open automation gate means the fixture store):
    `lemma_st5_open_automation_gate_means_fixture_store`, proved from
    `dirs`' own lemmas for AG-1 and AG-3, since `gate_open` is closed.
  - ST-6 (the account label): `next_account_label`;
    `lemma_st6_label_is_least_free`, `lemma_st6_label_is_determined`,
    `lemma_st6_label_is_at_most_one_past_the_count`.
  - ST-7 (the account order): `next_order`;
    `lemma_st7_order_follows_the_greatest`,
    `lemma_st7_order_is_determined`.
  - ST-8 (the state key): `state_key_action`;
    `lemma_st8_no_fresh_key_drops_a_registry`.
  - ST-9 (the session's place): `session_place`;
    `lemma_st9_sealed_file_only_when_too_large`.
  - ST-10 (determinism and totality): no clause of its own. The six
    functions are public with no `requires`, and each `ensures` fixes
    the answer as a function of the arguments.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, `xhigh`, as the verus-prover
  in a T3 Code child task (Claude Code harness) in a git worktree. No
  switch of model. The advisor tool of the harness, a reviewer model
  whose ID the session does not show, was called twice in the task that
  produced this entry and the next: after the reading and before any
  code, and at the end. The first call said to keep the brief's type
  names though the shell has types of the same names, to wrap the store
  in a choice struct for the notice, to take this module through every
  gate command before touching `egress` and `network`, to quantify the
  label over `u32` so the trigger needs no cast, and to add the bound on
  the label only once everything required had passed the gate. All of
  that was followed. The last call asked for no change to the sources.
  It said to leave the fifteen untested hints alone, to compare every
  changed file with its copy from before the final gate, and what the
  report must not drop.

- **Size**: 160 exec lines and 370 proof lines (87 spec, 283 proof),
  ratio 2.3, by the definition the first entry of 2026-11-29 gives. The
  counting script was written again and first reproduced five published
  counts exactly (`appearance.rs`, `dirs.rs`, `keys.rs`, and `egress.rs`
  and `network.rs` as the entry above counted them). The 44 lines added
  to `fmt.rs` are not counted.

- **Effort**: one agent task for this entry and the next, 16:25 to about
  18:05 UTC. Verus was unavailable for twelve minutes of it (below). Six
  minutes of reading, then a baseline gate run on the untouched sources
  (1,056 verified, 0 errors).
  - The module was written in one pass. Its first focused run gave 32
    verified and 1 error: `lemma_st6_label_is_least_free` needed its
    `assert forall` to carry two triggers. The second run passed, 33
    verified.
  - The gate (`--no-cheating -V check-api-safety`, unfocused) then
    passed with 1,089 verified and 0 errors, and the erasure build,
    clippy, rustdoc and the format check passed on their first run, all
    before `egress` and `network` were touched.
  - A scripted trim tried removing each of six single-line hints. One
    was unnecessary, a lemma call in `lemma_st6_label_is_least_free`,
    and is gone.
  - `lemma_st6_label_is_at_most_one_past_the_count`, the pigeonhole
    bound, was added last and verified on its first run (34 verified).
  - The final gate, on the sources of both entries: 1,105 verified, 0
    errors; cargo's wall-clock for `kyubi-core` was 2 min 59 s, on a
    machine another prover was also using.

  Verification of the module: 1.2 s, of which 0.3 s in the solver, 0.28
  million rlimit units (`--time` on a focused run). No function has a
  raised rlimit.

- **Human help**: none with the proofs. No person wrote or corrected a
  skeleton, an invariant or a lemma. Someone other than the agent,
  presumably the owner, restored `verus.exe` from quarantine (below).

- **Unsupported features met**:
  - **Windows Defender quarantined `verus.exe`.** At 17:15 UTC it
    reported `Trojan:Win32/Bearfoos.A!ml`, a machine-learning detection,
    in the launcher of the pinned release, while `cargo-verus.exe` was
    starting it for the trim's runs, roughly one a minute. From then on
    `cargo verus verify` and `cargo verus focus` stopped with "running
    `verus.exe --version`: The system cannot find the file specified";
    `cargo verus fmt` and everything that is plain cargo still worked.
    The agent told the owner and did not restore the file, add an
    exclusion or reinstall. The file was back at 17:27 UTC, and the
    remaining runs passed. The trim script had taken a failed start for
    a failed proof, so it kept fifteen hints it never tested (next
    entry).
  - **A `forall` used from both sides needs both triggers.** To show
    that adding 0 to the list changes no label, the helper fact relates
    `used.contains(m)` and `used.push(0).contains(m)`, and each
    direction of the proof has only one of the two terms. The
    `assert forall` names both with two `#![trigger]` lines.
  - **Searching to `u32::MAX` keeps the function's totality apart from
    the pigeonhole argument.** The loop runs the candidate up to
    `u32::MAX` and decreases on the distance to it. The bound itself is
    a separate lemma over `vstd`'s `set_int_range`, `lemma_len_subset`
    and `Seq::lemma_cardinality_of_set`.
  - **A second focused run that differs only in its Verus arguments is a
    cache hit** and prints no result, as verus.md says; it happened once
    here.
  - **The word "admit".** A spec function of the next entry was first
    named `admits`. The planned `trust-audit` grep looks for `admit` in
    the verified crates, so it was renamed.

- **Trusted assumptions added**: none. `trusted.rs` is untouched. The
  new code has no `assume`, `admit` or `external_body`, and leans on
  `vstd`'s specifications of slice `len` and indexing and on its set
  lemmas.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared each `ensures` and each spec function with the brief's
    statement of the rule and with the "At rest", "Kyubi's state files"
    and "File permissions" sections of privacy-and-security.md;
  - planted `assert(false)` at the end of each of the module's 14 lemmas
    and before each of the 22 exits of its 8 exec functions, on the
    final sources. Verus rejected all 36, at the 36 planted lines. The
    file was then restored from a copy and compared by SHA-256, and the
    gate ran again;
  - ran a scratch program outside the repository, not committed, against
    the built crate: every list of up to three entries over the twelve
    kinds of entry with every pair of flags for `acl_acceptable` (7,540
    calls), all 48 inputs of `choose_secret_store`, 3,009 lists for
    `next_account_label` against a naive search, 3,000 for `next_order`
    against `max` and `checked_add`, and all inputs of the last two
    functions. Every check passed.

  Readings for the parent to record:
  - **A third kind of entry.** `AceKind` has `Other` beside `Allow` and
    `Deny`, because `kyubi-platform` reports other entry types and the
    conversion should hold no choice. Any entry that is not an allow
    entry refuses.
  - **Only kind and trustee are read.** An allow entry for one of the
    three trustees is acceptable whatever its mask and flags.
    `Trustee::Other` covers every other SID, `OWNER RIGHTS` included, so
    an entry for it refuses.
  - **A present, protected DACL with no entry is acceptable.** It grants
    access to no one.
  - **`harness_file` means that the file exists.** The fixture store is
    chosen for a development build under an override with a harness
    file, whatever the file lists. AG-1 also wants a non-empty
    allowlist, and NP-1 applies its ordinary rule to an empty list. So a
    development build whose harness file lists nothing keeps secrets in
    the fixture file while NP-1 accepts real homeservers. The function
    follows D26's stated conditions; a stricter rule is the parent's to
    decide.
  - **The label 0.** `next_account_label` returns 0 exactly when every
    number from 1 to `u32::MAX` is in use, which the bound shows needs a
    list of at least `u32::MAX` entries. Zeros and repeats in the list
    change nothing.
  - **`next_order` can say `None`.** The shell needs an answer for a
    registry whose greatest order is `u32::MAX`, such as renumbering.
  - **`state_key_action` reads two facts.** A registry that exists but
    does not open under a key that is present is not its case:
    `Registry::load` reports that, and D32 says what the shell does.
  - **`choose_secret_store` returns a struct**, the store and
    `keyring_unavailable`, so that when to tell the user is the core's
    answer. It takes `dirs`' `BuildKind` and `RootSource`.

- **Upgrade breakage**: none; no version changed.

- **Left unverified**: reading the DACL and mapping SIDs to trustees, in
  `kyubi-platform`; reading the setting, probing the keyring and looking
  for the harness file; parsing "Account N" labels into numbers (EX-5);
  setting the registry aside untouched, creating the key and telling the
  user; trying the keyring and removing the session's other copy; the
  `Debug` impls in `fmt.rs`. Nothing in a shell crate calls the module
  yet.

- **Notes**: `Ace`, `AceKind`, `Trustee`, `SecretStore` and
  `SessionPlace` share their names with types of `kyubi-platform` and
  `kyubi-matrix`, as `NetworkPolicy` already does; `SecretStore` is a
  trait there.

### 2026-11-30, Network decisions (fail-open readings closed), verified

- **Component and properties**:
  [13. Network decisions](verification.md#13-network-decisions), the
  subsections *The egress route* (`kyubi-core::egress`) and
  *Account policy and accepted URLs* (`kyubi-core::network`). This entry
  follows
  [the entry of the same day](#2026-11-30-network-decisions-egress-route-and-account-policy-verified)
  and takes up the readings it recorded as failing open (TODO.md,
  "Network decisions: readings that fail open"). As there, "verified"
  speaks of these two subsections, not of component 13: the link actions
  and the helper's restart rule are still unwritten.

  Attempted and proved:
  - **Trailing dots (NP-1, NP-2).** A host is read without its trailing
    dots for every rule. `lemma_np1_trailing_dots_are_ignored` pins the
    form down, `lemma_np1_trailing_dot_changes_no_answer` says a dot on
    the homeserver's host changes no part of `policy_check`'s answer,
    and `lemma_np1_onion_host_ends_in_dot_onion` and
    `lemma_np1_same_server_compares_scheme_host_and_port` say the same
    of the onion test and of a harness match.
  - **Harness schemes (NP-1).** A harness entry counts only when its
    scheme is `http` or `https`:
    `lemma_np1_harness_accepts_exactly_its_entries`,
    `lemma_np1_harness_accepts_only_http_and_https`.
  - **Revocation fetches (EG-9).** `Destination::OperatingSystem`
    carries an `OsFetch`, `Browser` or `Revocation`, and a revocation
    fetch is denied under `proxy` as well as under the Tor policies:
    `lemma_eg9_revocation_fetch_only_under_direct`,
    `lemma_eg9_browser_is_allowed_off_tor`, and
    `lemma_eg9_tor_never_asks_the_operating_system` for either kind of
    fetch.
  - **UDP under `direct` (proposed as EG-14).** UDP is allowed only for
    a third party, so with EG-3 and EG-11 only for one whose setting is
    on, after a user action:
    `lemma_eg14_direct_udp_only_for_enabled_third_party`,
    `lemma_eg14_udp_only_for_a_third_party`.
  - **The preselection (NP-5).** `policy_check` takes `default_policy`,
    and the preselection is a policy that is always among the allowed
    ones: `lemma_np5_preselection_is_an_allowed_policy`,
    `lemma_np5_preselection_depends_on_four_facts`.
  - **The earlier properties.** Both new denial rules are flags of
    `Denial` and clauses of `permit_safe`. EG-1 to EG-13 and NP-1 to
    NP-7 keep their lemmas, restated where a signature changed; EG-10's
    and EG-13's lemmas now cover ten rules.

  Not proved: none of what was attempted. Not attempted, and still open
  in the TODO item: `network.tor.detect_environment` as an input, and
  onboarding asking for the policy before the server name.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, `xhigh`, in the same task as
  the entry above, with the same two advisor calls. No switch of model.
  For this part the first call said to report every clause that is not a
  pure strengthening with its old and new form, to raise the widening
  the trailing dots bring as an open item, to put both new rules into
  `permit_safe` and keep `lemma_eg13_safe_permit_is_issuable`, and to
  add a lemma for UDP under `direct` that states the whole condition.
  All followed.

- **Size**: `egress.rs` now has 154 exec lines and 655 proof lines (99
  spec, 556 proof); `network.rs` has 261 and 883 (198 spec, 685 proof).
  Against the entry above that is 13, 7 and 134 more in `egress.rs` and
  37, 23 and 308 more in `network.rs`: 50 exec lines and 472 proof lines
  for this entry, ratio 9.4. Counted as in the entry above. `fmt.rs`
  gains 16 lines and loses 10 for these two modules.

- **Effort**: about 45 minutes of the task, on both sides of the
  quarantine. With this entry and the one above, the crate went from
  1,056 to 1,105 verified obligations: 34 in `storage` and 15 in these
  two modules.
  - `egress` verified on its first focused run after the edits (35
    verified; 30 in the entry above).
  - `network` gave 49 verified and 2 errors on its first run: a loop
    invariant `a@.len() <= usize::MAX` that no longer held on entry once
    the function took a length in place of calling `len`, and a
    quantified postcondition of the trailing-dot lemma that needed an
    `assert forall` over the shorter host. The second run passed (51
    verified).
  - The trim tried 7 of this entry's 22 single-line hints before the
    quarantine. Two were needed. Five were unnecessary, three calls to
    `lemma_np1_comparison_is_an_equivalence` and two asserts in
    `lemma_np1_trailing_dot_changes_no_answer`; they are gone with the
    `choose` lines they followed, which leaves the body of
    `lemma_np1_harness_accepts_only_http_and_https` empty. The other
    fifteen were not tried again, to keep the number of Verus runs down
    after the quarantine, so some of them may be unnecessary.
  - The final gate passed with 1,105 verified and 0 errors, and the
    erasure build, clippy, rustdoc and the format check passed.

  Verification of `egress`: 1.1 s, of which 0.4 s in the solver, 0.35
  million rlimit units; 0.25 million before. Of `network`: 6.6 s, 4.5 s
  and 2.70 million; 1.45 million before (`--time` on focused runs). No
  function has a raised rlimit.

- **Human help**: none.

- **Unsupported features met**:
  - **No subslice without a precondition.** Reading a host without its
    trailing dots wants `&host[..end]`. `vstd`'s `slice_subrange` has a
    `requires`, which the API-safety check refuses in code a public
    function reaches (verus.md, gotcha 9); it was not tried. The helpers
    take the slice and a length, and their contracts speak of
    `a@.subrange(0, len)`.
  - **A slice's length bound comes from `len()`.**
    `a@.len() <= usize::MAX` is known only after a call to `len`.
  - **`drop_last` of a `push` or of a `subrange` needs `=~=`.** Each use
    of the recursive `dotless` on such a term has an explicit
    extensional assert.
  - **An enum variant gained a payload without trouble.**
    `dest is OperatingSystem` still reads as before,
    `matches!(dest, Destination::OperatingSystem(_))` verifies, and an
    or-pattern spread over three lines with no guard is accepted.
  - **Windows Defender**, as in the entry above.

- **Trusted assumptions added**: none. `trusted.rs` is untouched.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared each changed `ensures` and spec function with EG-1 to
    EG-13, NP-1 to NP-7, the five readings and inventory rows 5, 8, 9,
    15, 17 and 29;
  - planted `assert(false)` in every lemma and before every exit of
    every exec function of both files, the unchanged ones included, on
    the final sources: 28 plants in `egress.rs` and 57 in `network.rs`.
    Verus rejected all 85, at the 85 planted lines. The files were
    restored from copies and compared by SHA-256, and the gate ran
    again;
  - ran the scratch program of the entry above. It runs all 640 inputs
    of `route` against a second statement of the rules, written by
    destination as who may leave (104 allowed, 536 denied), checks each
    permit's route, slot and proxy flag, and checks 26 routes against
    the inventory rows. For `policy_check` it runs 11,424 combinations
    of host, scheme, policy, environment, `require_tor` and default
    policy without a harness list, each against
    `str::eq_ignore_ascii_case` and `trim_end_matches('.')` and each a
    second time with one more trailing dot, 20,000 pseudo-random harness
    lists and homeservers, and the path milestone M2 takes on a loopback
    harness server. Every check passed.

  Clauses that are not pure strengthenings, old to new:
  - `onion_host(h) ==> !onion_host(h.push('.'))` is now
    `onion_host(h.push('.')) == onion_host(h)`. The old clause stated
    the reading this entry closes.
  - `http://name.onion.` with an empty harness list was refused and is
    now accepted, as `http://name.onion` is. This is the one widening.
    It is safe only if the name that reaches Tor is treated as an onion
    address there, which the core cannot see: an open item for the
    parent.
  - A harness entry now matches a homeserver whose host differs from it
    only in trailing dots.
  - `r.preselection is TorExternal <==> env is Tails || env is Whonix`
    is now an implication from right to left: off Tails and Whonix the
    default policy may itself be `tor-external`.
  - NP-5's "otherwise it preselects the default policy" is now "the
    default policy when it is allowed, and `tor` when it is not".

  Readings for the parent to record:
  - **All trailing dots.** `dotless` drops every trailing `.`, so
    `name.onion..` is read as `name.onion` too. The brief names one dot.
  - **`OsFetch`.** `route` could not tell inventory row 8 from rows 5
    and 9. The smallest change that makes row 8 a provable rule is a
    payload on the operating-system class: D16's four classes stand.
    Telling them apart by `user_action` needed no change, but would have
    identified a revocation fetch only by convention.
  - **`bypasses_proxy`** is still set for every `proxy` permit the
    operating system carries out, which is now the browser alone.
  - **LA-6** must now speak of `OperatingSystem(Browser)`.
  - **UDP.** Under every policy an allowed UDP request goes to a third
    party whose setting is on, after a user action, from a running
    account that is not over Tor. `direct_udp` is a flag beside
    `proxy_udp`.
  - **The fallback preselection is `tor`**, the embedded helper, which
    is always allowed off Tails and Whonix. `Preselection` is gone;
    `PolicyAnswer::preselection` is a `NetworkPolicy`.
  - **What the preselection reads**: the environment, the default
    policy, `require_tor` and whether the host ends in `.onion`. A
    caller that has no server name yet can pass any host that is not an
    onion address.

- **Upgrade breakage**: none; no version changed.

- **Left unverified**: as in the entry this one follows. In addition,
  that the shell asks `route` about revocation fetches when it
  configures TLS, and passes `Revocation` for them and never `Browser`.

- **Notes**: signatures that changed are listed in the task's report.
  Nothing outside `kyubi-core` calls the two modules yet, checked with
  `rg`. `fmt.rs` loses the `Debug` impl of `Preselection`, gains one for
  `OsFetch`, writes `Destination` by hand now that a variant has a
  payload, and prints `Denial`'s two new flags.

### 2026-11-30, Log filter source, verified

- **Component and properties**: *Log filter source*, the choice
  [D34](architecture.md#decision-records) makes, in the new module
  `kyubi-core::logs`. verification.md had no section for it when this
  was written. The parent task adds the subsection, with LF-1 to LF-4 as
  this task reported them, in the same commit, so this entry links none.
  Attempted and proved: LF-1 to LF-4. Not proved: none.

  `choose_filter(build, flag, env)` states LF-1 to LF-3 clause by clause
  in its `ensures`, beside `r == spec_choose_filter(build, flag, env)`.
  The clauses fix the answer for each of the eight inputs. Over the spec
  model:
  - LF-1: `lemma_lf1_flag_first`.
  - LF-2: `lemma_lf2_environment_only_in_development`, and
    `lemma_lf2_release_ignores_environment`, which proves that a release
    build never answers `Environment` and that two release-build calls
    that differ only in the environment value give the same answer.
  - LF-3: `lemma_lf3_setting_otherwise`.
  - LF-4 (totality) has no clause of its own: `choose_filter` is a
    public exec function with no `requires`, and Verus checks the rest.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, `xhigh`, as the verus-prover
  in a T3 Code child task (Claude Code harness) in a git worktree. No
  switch of model. The harness's advisor tool, a reviewer model whose ID
  the session does not show, was called after the reading and before any
  code, and again at the end. The first call accepted the plan, which
  was the shape of `choose_root`, and added to it: a baseline gate run
  before the module was declared, formatting before the plants and the
  gate, `--multiple-errors` for the planted run, no invented section
  number or anchor, a property text that says what the lemmas say, and
  three gaps to report (under *Spec review*). All of it was followed.
  The last call asked for no change to the sources. It had this entry's
  times corrected, and it listed what the report to the parent must
  carry: the result line of each run, and the places in verification.md
  and verus.md that the parent has to add `logs` and LF to.

- **Size**: 23 exec lines and 42 proof lines (9 spec, 33 proof), ratio
  1.8, all in `logs.rs`. Counted by the definition the first entry of
  2026-11-29 gives. The script was written again, and before it was used
  it reproduced the figures of five earlier modules exactly
  (`appearance.rs`, `dirs.rs`, `keys.rs`, `egress.rs` and `network.rs`).
  The line of `lib.rs` that declares the module and the five lines added
  to `fmt.rs`, outside `verus!`, are not counted.

- **Effort**: one agent task, from about 17:50 to 18:45 UTC. The start
  is an estimate: the first timestamp, 17:56, was taken after the
  reading. Under 10 minutes were writing. The rest was builds, on a
  machine other provers were using at the same time: the baseline gate
  run on an empty `target` took 16.5 minutes for the two crates. The
  proof went through on the first focused run. No hint was ever added,
  so there was nothing to trim: the four lemma bodies are empty. The
  crate went from 1,056 to 1,062 verified obligations. Verification of
  the module: 683 ms, of which 6 ms in the solver, 4,319 rlimit units
  (`--time` on a focused run). No function has a raised rlimit. The gate
  run of `kyubi-core` took 4 minutes 50 seconds by cargo's clock.
  `just verify` does not pass `--time`, so there is no solver total for
  it, and with the machine shared the wall-clock cannot be compared with
  earlier entries.

- **Human help**: none. No person wrote or corrected a skeleton, an
  invariant or a lemma.

- **Unsupported features met**: none. One thing that works and that the
  earlier entries do not record: with `--multiple-errors 8` a focused
  run reports every failing assertion of one function. The planted run
  used it for the four exits of `choose_filter`. What the default
  reports was not tried.

- **Trusted assumptions added**: none. `trusted.rs` is untouched and the
  new code has no `assume`, `admit` or `external_body`. It calls no
  `vstd` exec function.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared the spec function and each `ensures` with LF-1 to LF-4 as
    the brief states them, and with D34's text;
  - planted `assert(false)` at the end of each of the four lemmas and
    before each of the four exits of `choose_filter`, on the formatted
    final source: Verus rejected all eight, at the eight planted lines.
    The source was then restored from a copy, compared byte for byte and
    by SHA-256, and the gate ran on it;
  - ran a scratch program outside the repository, not committed, against
    the erased build: all eight inputs against a table written by hand
    from D34's sentences, comparing the value and its `Debug` output.
    The eight rows agree.

  Readings and gaps, for the parent to record:
  - **LF-2 says more than the brief did.** The brief's LF-2 is the
    equivalence alone. The `ensures` and
    `lemma_lf2_release_ignores_environment` add that a release build
    never answers `Environment` and that `env` never changes its result,
    as DR-2 says of the data root. Both follow from LF-1 to LF-3, and
    the property text reported to the parent carries the sentence.
  - **"Set" is the shell's word.** `env` is one boolean. Whether an
    empty `RUST_LOG` counts as set is decided where the shell reads it.
    The core never sees the value.
  - **Directives that do not parse.** `choose_filter` names a source and
    never sees the directives. If the chosen source's directives do not
    parse, nothing here says whether kyubi reports an error or uses the
    next source. A fallback would be a second decision with an input
    this one does not have.
  - **The redactor.** D34's last rule, that no source of the filter
    turns the redactor off, is not among LF-1 to LF-4, and nothing here
    proves it. It belongs to the logging layer and the redactor
    (component 6).
  - **One build kind.** `choose_filter` takes `dirs::BuildKind`, the
    type `choose_root` and the automation gate take. `logs` defines no
    second one and does not re-export it.

- **Upgrade breakage**: none; no version changed.

- **Left unverified**: reading `--log-filter` and `RUST_LOG`, telling
  the build kind from `debug_assertions`, parsing the directives and
  building the filter from the source the core names, in the shell; the
  `Debug` impl in `fmt.rs`. They decide nothing, so they fall under no
  exception class. Nothing in a shell crate calls `choose_filter` yet,
  and no test checks that the shell obeys its answer.

- **Notes**:
  - `FilterSource` derives `Clone`, `Copy`, `PartialEq` and `Eq`, and
    its `Debug` impl is in `fmt.rs` (D30).
  - A shell that reads `RUST_LOG` in a release build and passes `env`
    truthfully still gets `Setting`, so D34's rule holds whichever side
    looks at the build kind.
  - `choose_filter` has the control flow of `choose_root`. That the two
    rank the flag and the environment alike is not stated as a lemma:
    `dirs::spec_source` is `closed`, so `logs` could say it only through
    the DR lemmas.
  - The brief asked for no tests in `kyubi-core`, and none were added
    elsewhere: verification.md's table of property tests in the shell
    has no row for LF-1 to LF-4.
  - In this worktree the pinned cargo kept each dependency's library in
    a directory of its own, `target/debug/build/<crate>/<hash>/out`, and
    made no `target/debug/deps`. The scratch program was compiled with
    `rustc` directly against `target/debug/libkyubi_core.rlib`, with one
    `-L dependency=` for each of those directories.

### 2026-12-01, Settings resolver, verified

- **Component and properties**:
  [2. Settings resolver](verification.md#2-settings-resolver), in the
  new module `kyubi-core::settings` and its fifteen submodules.
  Attempted: SR-0 to SR-22. Proved: SR-0 to SR-9 and SR-11 to SR-22,
  each under the readings listed under *Spec review*. SR-10 (totality)
  has no clause and no lemma of its own: every public function is
  without a `requires`, and Verus checks that the recursions over a
  value (`Value::same`, `Value::duplicate`, the deep merge) and every
  loop end. Not proved: none of what was attempted.

  What carries each property. The exec functions state it in their
  `ensures` against the spec model, and the lemmas state it over the
  model:
  - SR-0: `LayerStack::new`, whose `ensures` is an equivalence with
    `first_error` being `None` and names the error otherwise;
    `lemma_sr0_accepted_exactly_when_the_checks_pass`.
  - SR-1: `resolve`; `lemma_sr1_default_when_no_layer_sets_the_key`,
    `lemma_sr1_replace_takes_the_highest_layer`,
    `lemma_sr1_union_is_the_union_of_every_layer`, and for `deep-merge`
    `lemma_sr1_deep_merge_by_path`,
    `lemma_sr1_deep_merge_takes_the_highest_layer_at_each_path` and
    `lemma_sr1_deep_merge_keeps_the_default_elsewhere`.
  - SR-2: `lemma_sr2_scope_non_interference`,
    `lemma_sr2_blocks_and_facts_cannot_reach_broader_settings`,
    `lemma_sr2_space_and_room_layers_are_narrower`.
  - SR-3: `lemma_sr3_tighten_only`.
  - SR-4: `lemma_sr4_policy_dominance`,
    `lemma_sr4_locked_means_a_policy_layer_set_it`,
    `lemma_sr4_policy_sources_rank`.
  - SR-5: `edited`; `lemma_sr5_set_gives_the_value`,
    `lemma_sr5_remove_deletes_the_entry`,
    `lemma_sr5_other_keys_keep_their_result`.
  - SR-6: `space_chain`, whose result is `spec_space_chain` of the
    graph's facts; `lemma_sr6_chain_has_at_most_eight_entries`,
    `lemma_sr6_chain_has_no_duplicates_and_not_the_room`,
    `lemma_sr6_each_entry_is_the_primary_parent`,
    `lemma_sr6_primary_parent_rule`,
    `lemma_sr6_no_pin_and_no_canonical_parent_means_no_chain`,
    `lemma_sr6_chain_depends_on_the_facts_alone`,
    `lemma_sr6_listing_order_changes_no_fact`.
  - SR-7: `lemma_sr7_scope_major`, `lemma_sr7_chains_apply_in_order`,
    `lemma_sr7_sources_apply_in_order`,
    `lemma_sr7_plain_then_blocks_fewest_first`,
    `lemma_sr7_ties_break_by_the_sorted_name_lists`,
    `lemma_sr7_stack_applies_scope_major`.
  - SR-8: `inspect`; `lemma_sr8_trace_explains_the_result`,
    `lemma_sr8_every_defining_layer_is_reported`.
  - SR-9: `lemma_sr9_storage_order_independent`,
    `lemma_sr9_refusal_ignores_the_listing_order`.
  - SR-11: `lemma_sr11_untrusted_layers_never_loosen`.
  - SR-12: `lemma_sr12_profile_locality`,
    `lemma_sr12_application_settings_ignore_the_profile`.
  - SR-13: `LayerStack::new` and `SpaceChain::pinned_through`;
    `lemma_sr13_trust_is_derived`,
    `lemma_sr13_one_unpinned_hop_breaks_the_rest`.
  - SR-14: `permits`; `lemma_sr14_reasons`,
    `lemma_sr14_defaults_and_policy_are_never_refused`,
    `lemma_sr14_unpermitted_layers_never_affect_the_result`,
    `lemma_sr14_inspect_names_the_reason`.
  - SR-15: `derived_policy`;
    `lemma_sr15_derived_policy_holds_exactly_its_rules`,
    `lemma_sr15_derived_values_are_safe_ends`,
    `lemma_sr15_safe_end_policy_only_tightens`,
    `lemma_sr15_derived_values_only_tighten`.
  - SR-16: `profile_chain`, `pick_profile`; `lemma_sr16_profile_chain`,
    `lemma_sr16_pick_takes_the_first_present`.
  - SR-17: `sync_merge`, `may_upload`, `padded_size`;
    `lemma_sr17_remote_taken_only_over_an_unchanged_key`,
    `lemma_sr17_conflict_exactly_when_both_sides_changed`,
    `lemma_sr17_upload_set`, `lemma_sr17_padded_size_is_the_smallest`.
  - SR-18: `block_applies`; `lemma_sr18_conditions_follow_the_table`,
    `lemma_sr18_combined_block_needs_every_condition`,
    `lemma_sr18_public_reads_the_join_rule`.
  - SR-19: `homeserver_previews`, `homeserver_invite_avatars`,
    `effective_autoload`; `lemma_sr19_room_then_global_then_on`,
    `lemma_sr19_unrecognised_values_are_off`,
    `lemma_sr19_autoload_is_met_with_the_constraint`.
  - SR-20: `expected_after`; `lemma_sr20_edit_changes_one_key`.
  - SR-21: `lemma_sr21_nonempty_needs_a_trusted_layer_in_scope`,
    `lemma_sr21_layers_outside_the_scopes_cannot_grant`.
  - SR-22: `lemma_sr22_command_line_is_refused_only_when_restricted`,
    `lemma_sr22_command_line_outranks_files_and_not_policy`,
    `lemma_sr22_command_line_is_trusted`.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, `xhigh`, as the verus-prover
  in a T3 Code child task (Claude Code harness) in a git worktree. No
  switch of model. The advisor tool of the harness, a reviewer model
  whose ID the session does not show, was called twice: after the
  reading and before any code, and at the end.

  The first call accepted the plan (one list of steps for each key,
  folded) and added to it. These points were followed:
  - a baseline gate run before the module was declared;
  - a probe of the recursive value type under the API-safety flag;
  - the whole spec model before any proof, and the exec bodies before
    the lemmas;
  - the fold by recursion on `drop_last`;
  - the small algebra of the safety orders first;
  - no hypothesis on the merge kind in SR-11;
  - space layers bound to their hop by the space's identity, checked in
    `new`, so that the `depth` the shell picks cannot pick trust;
  - room IDs compared as bytes in the core;
  - positions sorted, not layers;
  - conditions as a closed set.

  Three points were not followed as given. The spec model, the exec
  bodies and the lemmas were written module by module, not the whole
  spec model first and every lemma last. The `assert(false)` pass ran
  over all the files at the end, not file by file as each one gated. And
  `pub open(crate)` was never tried: the spec functions are `pub open`.

  The last call was made with the sources, the gate and this entry
  finished. It asked for no change to the sources. It had this entry
  corrected where it said that all of the first call's advice had been
  followed. It had the entry name SR-10's missing lemma, what SR-8's
  lemma does and does not show, the sentences of SR-12, SR-16 and SR-22
  that no theorem carries, the readings on `depth`, on the policy
  exemption and on `Inspection`, and the reach of the plants. And it
  listed what the report to the parent must say of the public surface.

- **Size**: 2,057 exec lines and 6,629 proof lines (1,431 spec, 5,198
  proof), ratio 3.2, in `settings.rs` and the fifteen files under
  `settings/` (10,582 lines with comments and blanks). Counted by the
  definition the first entry of 2026-11-29 gives. The counting script
  was written again; before it was used it reproduced the published
  counts of `appearance.rs`, `logs.rs` and `storage.rs` exactly, and of
  `dirs.rs` to within one line (137 exec and 81 spec against 136 and
  82). The 375 lines added to `fmt.rs`, outside `verus!`, and the two
  lines changed in `lib.rs` are not counted. verification.md's estimate
  was 650 to 1,050 exec lines and 2,500 to 4,800 proof lines.

- **Effort**: one agent task of about 2 hours 40 minutes, from about
  00:20 to 03:00 UTC; the first recorded timestamp, 00:34, was taken
  after the reading. verification.md's estimate was 5 to 7 weeks.
  - A baseline gate run on the untouched sources: 1,307 verified, 0
    errors in `kyubi-core`, in 4 minutes 54 seconds on an empty
    `target`.
  - `seqs`, `value` and `order`, the probe: 58 verified and 4 errors on
    the first focused run, 63 and 0 on the second.
  - `layer` and `chain`: 79 verified and 6 errors, four of them the
    resource limit; one run stopped on the placement of a `hide`; 92 and
    0 on the third run.
  - `fold`, `stack` and `resolve`: 79 verified and 2 errors (the
    resource limit in the sort's loop, and an index that needed
    `input.len() <= usize::MAX`), then 0 errors.
  - `props`: its 37 lemmas verified on their first run. Two of them,
    `lemma_profile_layers_are_one_block` and
    `lemma_same_layers_same_positions`, failed later, after changes to
    other items of the module; the second was split into four lemmas.
  - `profile` and `edit`: 96 verified and 2 errors on the first run.
  - `derived`, `sync` and `media`: 28 verified, 0 errors on the first
    run.
  - `paths`, the `deep-merge` clause of SR-1: one type error, then one
    failing lemma, then 11 verified.
  - The last sentence of SR-7, added at the end: the lemma went over the
    resource limit with `reveal_with_fuel(.., 8)` and passed once the
    seven unfoldings were asserted one by one.
  - The erased build first failed with 32 errors, all unresolved imports
    of spec functions and lemmas, and clippy had 25 findings; both were
    fixed without a change to a specification.
  - No trimming pass was run: the hints are those the proofs were first
    written with, so some may be unnecessary.
  - The final gate on the final sources: `just verify` exits 0, with
    1,648 verified and 0 errors in `kyubi-core` (341 more than the
    baseline) and 0 verified, 0 errors in `kyubi-socks`. `just erasure`,
    clippy, rustdoc and `cargo verus fmt --check` pass.

  Verification of the component: 62.3 s of wall-clock on 7 threads, 53.0
  s of it in the solver, 39.9 million rlimit units (`--time-expanded` on
  a focused run of the fifteen modules, taken before the last five
  lemmas, at 333 of the 341 obligations). The costliest function,
  `cond_rank_of`, takes 5.1 million units. No function has a raised
  rlimit. This is over the budget of rule 8 of Proof maintenance, which
  wants all of `kyubi-core` under a minute: the gate's cargo run for the
  crate took between 1 minute 56 seconds and 3 minutes 36 seconds on a
  warm `target`.

- **Human help**: none. No person wrote or corrected a skeleton, an
  invariant or a lemma. SR-2, SR-9, SR-11 and SR-12, the relational
  properties for which verification.md expects a human-written skeleton
  (rule 6), went through without one.

- **Unsupported features met**:
  - **A recursive `View::view` did not unfold.** With the recursion
    written in the trait method, `Value::List(items)@` stayed opaque in
    proofs ("datatype is opaque here"). The view is now a free recursive
    spec function, `value_model`, that the method calls.
  - **Recursion through a `Vec` ends by an ambient axiom**,
    `axiom_vec_index_decreases`, but only where the measure is in scope.
    A recursive call inside a loop in a `match` arm failed ("could not
    prove termination"), because the loop body no longer knew that the
    vector was a field of the argument. Each vector is walked by a
    helper whose own parameter is the measure (`list_same`,
    `merge_entries`).
  - **`hide(f)` must be the first statement of a lemma**, also when a
    lemma call was meant to come before it. With `chosen` and
    `primary_parent` hidden where only their values are read, three
    lemmas of `chain` went from the resource limit to a pass.
  - **An open spec function used as an order is costly.** With
    `key_rank` open, the sort's loop went over the resource limit. It is
    `#[verifier::opaque]` now and revealed in the six places that read
    its body.
  - **Injectivity of a packed rank needs the radix steps spelled out.**
    One lemma over the whole rank went over the resource limit;
    `lemma_radix`, from `vstd`'s `lemma_fundamental_div_mod_converse`,
    is called once for each digit.
  - **A trigger in the second disjunct is not seen**, as an earlier
    entry found for a conjunct. A quantified postcondition triggered on
    `named_by_parent` failed and passed with the trigger on its
    antecedent, `candidate`.
  - **A proof can fail after an unrelated change**, as earlier entries
    found: twice in `props`.
  - **Ghost types survive erasure, and so does the associated type of a
    `View` impl.** Their types need unconditional imports, while spec
    functions and lemmas need `cfg(verus_only)` imports. An exec
    parameter that only a specification reads became a `Ghost`.
  - **`vstd` at this pin**: distinct string literals have distinct views
    by an ambient axiom, and there is no `reveal_strlit`;
    `u32::from(u8)` and `Option::as_ref` have specifications and
    `u32::from(bool)` has none.
  - **The API-safety check** allowed everything the earlier entries list
    as allowed. The sort inserts into a fresh vector, since
    `Vec::insert` is refused.
  - **verusfmt puts continuation lines of a long boolean expression at
    statement indentation.** The script that plants `assert(false)` took
    one for a statement and broke the syntax; it now also checks that
    the line before closes a statement.
  - **A planted `assert(false)` can exhaust the resource limit.** In the
    planted run one lemma reported both its plant and the limit.

- **Trusted assumptions added**: none. `trusted.rs` is untouched. The
  new code has no `assume`, `admit`, `external_body` or
  `assume_specification`, no raised rlimit, no `spinoff_prover` and no
  `loop_isolation(false)`.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared each `ensures` and spec function with SR-0 to SR-22 and
    with configuration.md's layer order, layer trust, resolution fold,
    initial set of conditions and primary-parent rule;
  - planted `assert(false)` as the last statement of each of the 147
    lemmas and before each `return` and each tail expression of the 97
    exec functions, 285 plants in all, on the formatted final sources.
    Verus rejected all 285 at the 285 planted lines, with no assertion
    failure elsewhere. A plant before a tail `match` or `if` stands for
    all its arms, and a loop body carries no plant of its own. The files
    were restored from copies and compared by SHA-256, and the gate ran
    after;
  - ran a scratch program outside the repository, not committed, against
    the erased build: the six worked examples of configuration.md's
    resolution fold with their variants, the roles `inspect` gives in
    example 3, each of the five refusals of `new`, five rotations of one
    list of layers, three edits, the space chain (the lowest of three
    canonical parents, a pin over them, the listing reversed, a loop of
    two spaces, a line of twelve cut at eight, a space's own chain), the
    profile chain (a cycle, a missing base, an undeclared profile,
    thirteen profiles cut at eight), the pick, the sync merge, the
    padded sizes and the media constraint. Every check passed on its
    first run.

  What the lemmas do not say:
  - **SR-10 has no lemma**, so the rule that every property's lemma
    carries its ID is unmet for it.
  - **SR-8's "exactly".** Which layers are met, merged or overridden is
    the definition of the fold's record (`tstep`, `active_role`).
    `lemma_sr8_trace_explains_the_result` shows that the layers it lists
    contribute and come after the winner, and that the result is the
    winner's value when nothing limited it or was merged in. It does not
    restate "exactly".
  - **Facts of the shell.** No theorem carries SR-12's sentence that an
    account's contexts resolve with the profile the account belongs to,
    SR-16's that an account's profile is the one the registry names, or
    SR-22's that a command-line value lasts for the run. Of the first
    the core says only that `resolve` has no window among its inputs.
  - **"Differ only in"** (SR-2, SR-11, SR-12, SR-14) is written with
    `keep`: two stacks are equal once the layers of a kind are dropped.
    SR-9 assumes that the two lists hold the same set of layers, and its
    lemma on refusals a two-way rearrangement.

  Readings, for the parent to record. Where §2 leaves a choice open or
  differs from configuration.md, the code takes these:
  - **Condition names are positions** in their alphabetical order (`dm`,
    `encrypted`, `favourite`, `invite`, `low_priority`, `public`,
    `thread`), and a block is the set of its conditions, so
    `"[encrypted][dm]"` and `"[dm][encrypted]"` are one value. A block
    with no condition is a block that always holds.
  - **The order within a scope** is chain position, then source, then
    plain values before blocks. So a file section is a scope, a chain
    position and a source. The sources apply in the order `BuiltIn`,
    `File`, `Sync`, `CommandLine`, `Session`, `MachinePolicy`,
    `Derived`: a UI toggle wins over the command line, and a synced
    value over the file's.
  - **A `BuiltIn` source** is added, for conditional defaults and
    built-in profiles, so that a built-in profile and the user's file of
    the same name are two layers at one chain position.
  - **A space layer's `depth` counts hops from the context**, nearest
    first, and space layers apply in decreasing depth. A profile layer's
    depth counts from the chain's root.
  - **The plain default is `meta.default`**, not a layer. A plain layer
    of scope `default`, if the shell supplies one, is an ordinary
    trusted layer and would anchor a `tighten-only` setting.
  - **The content rule binds every block**, conditional defaults
    included: SR-2's second half needs it. "The default layer and policy
    layers are never `Never`" is read of their plain layers.
  - **The reasons of `permits`** are tried in this order: block content,
    then the exemption of `default` and `policy`, then `on_homeserver`
    at every file scope whatever the source, max scope, the `session`
    flag, `restricted`. `restricted` refuses the session scope and the
    sources `Sync`, `Session` and `CommandLine`. `on_homeserver` is in
    SR-14 and absent from §2's `permitted`.
  - **The exemption of `default` and `policy` in `permits` is by scope
    alone.** A policy-scope layer whose source is `Sync` or
    `CommandLine` is not refused for a `restricted` setting. The shell
    builds no such layer.
  - **`depth` is part of every key.** `new` accepts any depth at a scope
    without a chain, and two layers of such a scope order by depth
    before source. So SR-4's ranking of the three policy sources is
    stated at equal depth. The shell uses 0.
  - **`max_scope` may hold any scope.** A scope is narrower than it when
    it is a file scope ranked after it.
  - **A value of the wrong shape for a safety order is the least safe
    value.** Meeting it changes nothing, and a result of the wrong shape
    gives way to a value of the right one. §2 says nothing of such
    values.
  - **The fold's merge kind.** A security-ordered setting whose kind is
    `deep-merge` or `union` is read as `replace`, and `tighten-only`
    without an order as `replace`. The registry forbids both. With it
    SR-11 holds for any merge kind with no hypothesis.
  - **Sets and maps.** A set is a list, compared element by element in
    order, repeats allowed; the empty set is the empty list, and no
    other value is. A map is its entries in order: a key is looked up by
    its first entry, two maps are equal only in the same order, and a
    merge keeps the base's order and appends new keys.
  - **`clamped_by`.** SR-3 lists there the layers whose value would
    loosen, SR-8 the layers whose meet changed the result. `inspect`
    reports both, as `Role::Met { tightened, clamped }`. It returns one
    report for each layer that defines the key, with a `Role`, in place
    of four lists; a block that does not hold is `Inactive`, and a layer
    that is both refused and inactive is `Ignored`. `Inspection` has
    `value`, `locked` and the reports. configuration.md's `default`,
    `homeserver` and `policy` fields are not there, and SR-19's two
    halves are functions of their own that `inspect` does not call.
  - **`settings_parent` is a field** of a layer and of a room's facts,
    not an entry. A pin is read from the plain file layer only. A pinned
    hop must be confirmed by the layers; an unpinned hop is not checked.
  - **SR-0 has two more refusals than its text.** `ChainMismatch`: a
    space layer's table is not the space of the chain entry its depth
    names, or a room layer's table is not the chain's room.
    `PinMismatch` is SR-13's. The reason does not depend on the listing
    order.
  - **An (account, space) context** has the space itself as entry 0 of
    its chain, marked `Own` and counted among the 8. SR-6's "never the
    room itself" holds for a room's chain.
  - **Each chain entry records what selected it**, and trust is the
    conjunction up to the entry, as verification.md says.
    configuration.md's Interface returns entries above an unpinned hop
    as unpinned.
  - **The space graph.** A room is named by its ID as UTF-8 bytes, and
    the lowest is the least in byte order. A fact holds when any entry
    of a room states it, so entries may repeat. `joined_space` is one
    flag. A parent event's sender may send `m.space.child` when its
    level is at least the level an entry of the parent states.
  - **The profile chain.** A profile declared twice is read from its
    first declaration. An undeclared active profile has a chain of
    itself. In the pick, "present" means the input was given;
    `pick_profile` names the input and not the profile.
  - **Sync.** The remote value is taken only if it also differs from the
    local one and sync carries the key. The conflict rule is SR-17's as
    written. The upload set is the account's file, which holds its
    account, space and room scopes, where SR-17 says "account-scope
    keys". The padded size of 0 is 0.
  - **Media.** A property resolves from the first present of the room
    event's stable type, its unstable type, the global event's stable
    type and its unstable type. Only `on` and `private` are recognised,
    by exact text.
  - **Edits.** `edited` names the layer by its key. `Set` on an absent
    key appends it and `Remove` of an absent key changes nothing. SR-5's
    "no later untrusted layer that clamps it" is the same condition as
    "no later layer contributes".
  - **Hypotheses the lemmas take.** SR-1's replace lemma and SR-5: for a
    security-ordered setting, that the top layer is trusted, where SR-1
    says every layer that defines it. SR-1's union lemma: list values
    and no policy layer. SR-3: an order. SR-4: a stack `new` accepted.
    SR-15: the two keys have the orders its rules name, which the
    registry test checks. SR-21: a `subset` order and an empty default,
    the registry rule SR-21 names.
  - **Keys are strings**, as §2 has them; configuration.md's Interface
    has interned IDs. `Facts` is passed by value.

- **Upgrade breakage**: none; no version changed.

- **Left unverified**: what §2's *Not proved* paragraph lists, in
  `kyubi-settings` and `kyubi-matrix`. In the core: the `Debug` and
  `Display` impls in `fmt.rs`, which decide nothing. Nothing in a shell
  crate calls the module yet, and the brief asked for no tests, so none
  of the property tests verification.md plans for SR exists. That the
  shell gives each layer the right key, table and source, and passes a
  chain walked for the same context, is its own; `new` checks the tables
  and pins it can see.

- **Notes**:
  - Public items and their signatures are in the task's report.
  - The spec functions and the SR lemmas are in private submodules and
    are not re-exported, though public `ensures` clauses name them. A
    later module of the core that wants `spec_resolve` or `well_formed`
    needs a `cfg(verus_only)` re-export and a gate run. Almost every
    spec function is `pub open`, under rule 16 of Proof maintenance,
    because the fifteen submodules unfold each other.
  - `tor/kyubi-socks/src/lib.rs` was touched, its modification time
    only, so that the gate printed a result line for `kyubi-socks`.
  - `Value`, `Layer`, `SettingMeta`, `RoomFacts` and the other inputs
    have public fields, since the shell builds them. `SpaceChain` and
    `LayerStack` have private fields: only `space_chain`,
    `SpaceChain::none`, `LayerStack::new` and `edited` make them.
  - `Value` has no `Clone` and no `PartialEq`: `Value::duplicate` and
    `Value::same` are verified. A derived `PartialEq` would call
    `String`'s `==`, which panics Verus under the API-safety check.
  - A value's `Debug` prints its shape and a length, never its content;
    a layer's prints counts; a room ID is never printed.
  - `resolve` and `inspect` copy values as they fold, and `edited`
    copies the stack, which a type invariant forces as it did for the
    layout.

### 2026-12-01, Account markers and selection moves, verified

- **Component and properties**: *Account markers and selection moves*,
  two small decisions. The `auto` account marker colour of
  [accounts-and-crypto.md](accounts-and-crypto.md#account-markers) is in
  the new module `kyubi-core::markers`. The selection moves of the
  navigator's lists ([D38](architecture.md#decision-records)), which are
  the account rail, the space tabs and the room tree, are in the new
  module `kyubi-core::navigator`. verification.md had no section for
  either when this was written. The parent task adds it, with MK-1 and
  NV-1 to NV-5 as this task reported them, in the same commit, so this
  entry links none. Attempted and proved: MK-1 and NV-1 to NV-5. Not
  proved: none.

  `marker_colour(order)` states MK-1 in its `ensures`, as
  `r as int == order as int % 8` and `r < 8`, beside
  `r == spec_marker_colour(order)`. `move_selection(current, len, step)`
  states NV-1 to NV-5 clause by clause, beside
  `r == spec_move_selection(current, len, step)`. The clauses fix the
  answer for every input. Over the spec models:
  - MK-1: `lemma_mk1_auto_colour_is_order_mod_eight`, and
    `lemma_mk1_positions_fewer_than_eight_apart_differ`, which proves
    what accounts-and-crypto.md draws from the rule: the first eight
    accounts get eight different colours, and neighbours in the order
    always differ.
  - NV-1: `lemma_nv1_selection_exactly_in_a_nonempty_list`.
  - NV-2: `lemma_nv2_next_and_prev_move_by_one_and_clamp`, from an item
    of the list, and `lemma_nv2_past_the_end_goes_to_the_last_item`.
  - NV-3: `lemma_nv3_first_and_last_go_to_the_ends`.
  - NV-4: `lemma_nv4_to_goes_there_or_keeps_the_selection`, and
    `lemma_nv4_clamp_keeps_an_item_and_fills_a_gap`, which says what
    "brought into range" means.
  - NV-5: `lemma_nv5_from_no_selection_next_and_prev_enter_at_the_ends`.
  - Totality has no ID in the brief and no clause of its own: both are
    public exec functions with no `requires`, and Verus checks the rest,
    here that `c + 1`, `c - 1` and `len - 1` stay in `u32`.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, `xhigh`, as the verus-prover
  in a T3 Code child task (Claude Code harness) in a git worktree. No
  switch of model. The harness's advisor tool, a reviewer model whose ID
  the session does not show, was called after the reading and before any
  code, and again at the end. The first call accepted the plan and added
  to it: declare the modules only after the baseline gate run had
  printed its result for `kyubi-core`; since the spec functions are
  closed, pin every input of `move_selection` with a clause a reader can
  use without unfolding them; state the two corners this task chose
  (under *Spec review*) as clauses and in the property text; and format
  this file alone, not with `just fmt`. All of it was followed. The last
  call asked for no change to the sources and no further gate run. It
  had the note on verusfmt tested instead of asserted (under
  *Unsupported features met*), and it listed what the report to the
  parent must carry: the result line of each run, that the two new files
  are untracked, and the documents the parent has to update.

- **Size**: 59 exec lines and 168 proof lines (51 spec, 117 proof),
  ratio 2.8. `markers.rs` has 7 exec and 21 proof lines (3 spec, 18
  proof), and `navigator.rs` 52 exec and 147 proof lines (48 spec, 99
  proof). Counted by the definition the first entry of 2026-11-29 gives.
  The script was written again, and before it was used it reproduced the
  figures of `appearance.rs` and `logs.rs` exactly. The two lines of
  `lib.rs` that declare the modules and the 13 lines added to `fmt.rs`,
  outside `verus!`, are not counted. No line is a hint. Of the 99 proof
  lines of `navigator.rs`, 26 are the `ensures` of `move_selection` and
  73 are the seven lemmas, which state the properties a second time over
  the model.

- **Effort**: one agent task on 2026-12-01, from about 05:10 to 05:55
  UTC. The start is an estimate: the first timestamp, 05:19, was taken
  after the reading. About 15 minutes were writing. The rest was reading
  and builds. The baseline gate run on an empty `target` took 8 minutes
  14 seconds for the two crates. Each module verified on its first
  focused run. No hint was ever added, so there was nothing to trim: the
  nine lemma bodies are empty. The `ensures` of `move_selection` was
  written three times: one implication for each property with nested
  `if`s, then one implication for each case, then the `&&&` blocks that
  are there now (see *Unsupported features met*). The first and the last
  verified, each on its first run. The second was replaced before it was
  run. The crate went from 1,648 to 1,660 verified obligations, 3 in
  `markers` and 9 in `navigator`. Verification of the modules, by
  `--time` on focused runs: `markers` 445 ms, of which 11 ms in the
  solver, 11,248 rlimit units; `navigator` 620 ms, of which 105 ms in
  the solver, 134,959 rlimit units. No function has a raised rlimit. The
  gate run of `kyubi-core` took 3 minutes 1 second by cargo's clock.
  `just verify` does not pass `--time`, so there is no solver total for
  it.

- **Human help**: none. No person wrote or corrected a skeleton, an
  invariant or a lemma.

- **Unsupported features met**: none in Verus. Three things about the
  tools:
  - verusfmt 0.7.4 breaks a chain of `==>` that is over 100 columns
    inside an operand, leaving `i == c` on one line and `+ 1` on the
    next, or `Some(` and `i,` and `)` on three. A second pass keeps
    those breaks. Seen on a scratch file outside the repository, with
    each clause of the second version on one line. The clauses were
    rewritten as `&&&` blocks under one `matches`, as `ids.rs` and
    `keys.rs` write theirs, and it leaves those one case to a line.
  - Gotcha 10 of the companion happened: the second focused run changed
    only `--verify-only-module`, was a cache hit and printed no result
    line until a source file was touched.
  - `--multiple-errors 30` reported all 14 planted exits of
    `move_selection` in one run.

- **Trusted assumptions added**: none. `trusted.rs` is untouched and the
  new code has no `assume`, `admit` or `external_body`. It calls no
  `vstd` exec function.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared each spec function and each `ensures` with MK-1 and NV-1 to
    NV-5 as the brief states them, with *Account markers* in
    accounts-and-crypto.md and with D38;
  - walked the inputs of `move_selection` as a table (the list empty or
    not; the selection none, an item, or past the end; each step, with
    `To` inside and outside the list) and checked that a clause fixes
    each row;
  - planted `assert(false)` at the end of each of the nine lemmas,
    before the one exit of `marker_colour` and before each of the 14
    exits of `move_selection`, on the formatted final source: Verus
    rejected all 24, at the 24 planted lines. The sources were then
    restored from a copy, compared byte for byte and by SHA-256, and the
    gate ran on them;
  - ran a scratch program outside the repository, not committed, against
    the erased build. `marker_colour` agrees with `order % 8` on the
    200,002 orders nearest 0 and `u32::MAX`. `move_selection` agrees on
    5,440 inputs with a model written by hand in wide signed arithmetic,
    and with NV-1 to NV-5 written as plain assertions: lengths and
    indices 0 to 12 and the three nearest `u32::MAX`, with and without a
    selection, under every step. The `Debug` output of `Step` is as
    expected.

  Readings and gaps, for the parent to record:
  - **The palette has eight colours** in accounts-and-crypto.md, as in
    the brief. There is no difference to report.
  - **MK-1 says more than the brief did.** The brief's MK-1 is the value
    and its bound. The second lemma adds that two different positions
    fewer than eight apart differ, which is the reason the document
    gives for the rule. The property text reported to the parent carries
    the sentence.
  - **NV-1 decides a corner of NV-4.** `To(i)` with `i >= len` "leaves
    the selection unchanged, clamped into range". From no selection in a
    list that has an item, unchanged would be `None`, and NV-1 forbids
    that. The core answers the first item. The clause, the lemma and the
    property text say so.
  - **A selection past the end.** NV-2 as briefed speaks of items of the
    list. For `Some(c)` with `c >= len > 0` the core moves and then
    clamps, so `Next` and `Prev` both give the last item. Clamping first
    would make `Prev` give `len - 2`. There are two reasons for the
    choice. `kyubi-ui` draws no row as selected for such an index, so
    the user sees no selection, and from no selection `Prev` gives the
    last item (NV-5). And it is what the shell's stand-in gives for
    `c == len`.
  - **The stand-in in `kyubi-ui`.** The three clamps in `workspace.rs`
    (`step_account`, `step_tab` and `move_room_selection`) do not wrap,
    and NV-2 follows them. The command palette's `step` wraps; it is
    another list, and NV-2 does not describe it. The scratch program
    compared the stand-in's two formulas with the core for `Some(c)`
    under `Next` and `Prev`, on the same 16 values of `c` and of `len`.
    In 375 of the 512 cases the stand-in's answer is in the list and the
    core gives the same. They differ in three ways. For an empty list
    the stand-in keeps an index and the core answers `None` (32 cases).
    The stand-in's previous-step from more than one past the end stays
    past the end, at `c - 1`, where the core gives the last item (105
    cases). And `step_tab` reads a browsed tab that is no longer listed
    as position 0, so its next-step gives position 1, where `Next` from
    `None` gives 0 (NV-5). Which of `None` and `Some(0)` the shell
    passes there is the parent's choice.
  - **No step only clamps.** A shell that wants to bring a selection
    into range after its list shrank, without moving it, has only `To`
    with an index the list does not hold. If the shell needs more, a
    sixth step or a second function is a change to the property list.
  - **Indices are `u32`.** The shell holds `usize` lengths. Converting
    them, and what to do with a list longer than `u32::MAX`, is the
    shell's.

- **Upgrade breakage**: none; no version changed.

- **Left unverified**: converting the registry order and a list's length
  to `u32`, turning a palette position into a theme token (`account_1`
  to `account_8`), storing the answer, and the `Debug` impl of `Step` in
  `fmt.rs`. They decide nothing, so they fall under no exception class.
  One thing still decides in the shell: nothing calls `marker_colour` or
  `move_selection` yet, and the three clamps of `kyubi-ui` are still
  there, since the brief had this task edit no other crate. Until the
  shell calls the core, that is a gap under D15, in no exception class,
  which TODO.md records. No test checks that the shell obeys either
  answer.

- **Notes**:
  - Public items and their signatures are in the task's report.
  - `Step` derives `Clone`, `Copy`, `PartialEq` and `Eq`, and its
    `Debug` impl is in `fmt.rs` (D30). It prints the index of `To`,
    which is a place in a list and no identifier.
  - `settings::Step`, a ghost type of the settings resolver's model, has
    the same name in another module. `fmt.rs` names both by their full
    paths.
  - The three spec functions (`spec_marker_colour`,
    `spec_move_selection` and `spec_clamp_selection`) are `closed`,
    under rule 16 of Proof maintenance.
  - Nothing under `tor/` was touched. The baseline gate run printed the
    line of `kyubi-socks`, `0 verified, 0 errors`. In the final gate run
    `kyubi-socks` was a cache hit and printed none.
  - The brief asked for no tests in `kyubi-core`, and none were added
    elsewhere: verification.md's table of property tests in the shell
    has no row for MK or NV.

### 2026-12-01, Network decisions (IPv4 family, link actions, helper restart), verified

- **Component and properties**:
  [13. Network decisions](verification.md#13-network-decisions), what
  the two entries of 2026-11-30 left of it:
  [the egress route and account policy](#2026-11-30-network-decisions-egress-route-and-account-policy-verified)
  and
  [the fail-open readings](#2026-11-30-network-decisions-fail-open-readings-closed-verified).
  EG-15 of *The egress route* is in `kyubi-core::egress`.
  *Link actions*, LA-1 to LA-7, are in the new submodule `egress::link`,
  and *Tor helper restart*, RS-1 to RS-6, in the new submodule
  `network::restart`. `egress` and `network` re-export their types and
  functions. Attempted and proved: EG-15, LA-1 to LA-7 and RS-1 to RS-6.
  Not proved: none. With this entry every property of component 13 is
  proved, under the readings recorded here and in those two entries.

  EG-15. `EgressSettings` has `ipv4_only`, `PermitFacts` has `family`,
  an `AddressFamily` that is `Ipv4` or `Any`, and `route` states the
  family over its arguments. Over the spec model:
  `lemma_eg15_ipv4_only_binds_direct_alone`,
  `lemma_eg15_only_direct_permits_are_bound` and
  `lemma_eg15_family_changes_no_answer`. EG-1 to EG-14 and NP-1 to NP-7
  keep their lemmas. What changed in them, old to new:
  - `permit_safe` gained the clause
    `facts.family is Ipv4 ==> facts.policy is Direct`. Every lemma that
    requires `permit_safe(facts)` now assumes that much more, of a fact
    every permit has.
  - `spec_permit` takes `ipv4_only` as a fifth argument.
    `lemma_eg13_issued_permit_is_safe` says of
    `spec_permit(policy, dest, transport, stage, settings.ipv4_only)`
    what it said of `spec_permit(policy, dest, transport, stage)`.
  - `lemma_eg13_safe_permit_is_issuable` said
    `facts == spec_permit(facts.policy, facts.dest, facts.transport, facts.stage)`
    and now says it with `facts.family is Ipv4` as the fifth argument.
    Its second clause allowed the request under
    `EgressSettings { third_party_on: true, require_tor: false }` and
    now names `ipv4_only: facts.family is Ipv4` too.
  - `lemma_np4_matches_eg7` has one more parameter, `ipv4_only`, and
    holds for both of its values.

  Link actions. `link_action` states the whole table in its `ensures`,
  one equivalence for each of the four actions, beside
  `r == spec_link_action(link@, policy, require_tor)`. Over the spec
  model:
  - LA-1: `lemma_la1_matrix_links_stay_in_the_app`.
  - LA-2: `lemma_la2_tor_accounts_never_reach_the_browser`.
  - LA-3: `lemma_la3_magnet_is_copied`.
  - LA-4: `lemma_la4_local_paths_are_refused`.
  - LA-5: `lemma_la5_known_schemes_are_confirmed`,
    `lemma_la5_other_schemes_are_refused`,
    `lemma_la5_schemes_compare_case_insensitively`,
    `lemma_la5_words_are_their_ascii_bytes` and the private
    `lemma_la5_scheme_words_are_distinct`.
  - LA-6: `lemma_la6_confirm_agrees_with_the_route` states the agreement
    against `egress::spec_allowed` for an `OperatingSystem(Browser)`
    destination over `Tcp`, at both stages and for every user action and
    every other setting.
    `lemma_la6_require_tor_copies_what_it_would_confirm` says what
    `network.require_tor` changes.
  - LA-7: `link_action` is public with no `requires`, and
    `lemma_la7_the_answer_is_a_function_of_the_link` names the five
    facts the answer reads.

  Helper restart. `restart_step` ensures `restart_ok`, which says that
  its answer is `spec_step` of the state and the event, and it states
  RS-1 to RS-6 clause by clause over its arguments. The six properties
  speak partly of one event and partly of a run of events, so they are
  proved at two levels. `spec_run` folds `spec_step` over a sequence of
  events.
  - RS-1, for one step: `lemma_rs1_gates_close_first`. "Before any
    spawn" is read within the one answer.
  - RS-2: `lemma_rs2_backoff_doubles_to_sixty` gives the formula
    `min(2^(n-1), 60)` and its values, and
    `lemma_rs2_spawn_waits_the_backoff` says that each spawn waits it.
    The state counts consecutive restarts only up to seven, so "the
    `n`-th" is proved as a simulation in
    `lemma_rs2_nth_consecutive_restart_waits`: whenever the state's
    count is `min(n, 7)`, the next restart waits `min(2^n, 60)` and the
    count becomes `min(n + 1, 7)`.
    `lemma_rs2_ready_ends_the_run_of_restarts` says what resets the
    count. No lemma counts the restarts along a run.
  - RS-3, for one step: `lemma_rs3_gives_up_on_the_fifth_exit`,
    `lemma_rs3_outdated_needs_code_one_and_an_early_exit`,
    `lemma_rs3_gave_up_until_user_restart` and
    `lemma_rs3_user_restart_begins_a_new_run`. Over runs:
    `lemma_rs3_no_spawn_until_user_restart`, by induction, and
    `lemma_rs3_five_exits_within_ten_minutes`, for five exits in a row
    from an empty history. No lemma relates the four exits the state
    keeps to the whole history of a longer run.
  - RS-4, for one step: `lemma_rs4_spawn_carries_the_last_port` and
    `lemma_rs4_rebuild_exactly_for_a_new_port`, which also says that the
    same `Listening` event a second time issues no `RebuildClients`.
  - RS-5, for one step: `lemma_rs5_gates_open_only_when_ready`. Over
    runs: `lemma_rs5_open_gates_follows_listening`, by induction.
  - RS-6: `restart_step` is public with no `requires`. `SupervisorState`
    has a type invariant, `supervisor_ok`, which bounds the history.
    `lemma_rs6_step_is_bounded` says it of one step and
    `lemma_rs6_history_stays_bounded` of a run.
  - Five private lemmas carry the ID of the property they serve:
    `lemma_rs2_backoff_table`, `lemma_rs3_outdated_run_with`,
    `lemma_rs3_gave_up_is_absorbing`,
    `lemma_rs5_listening_phase_follows_a_listening_event` and
    `lemma_rs6_run_is_its_steps`.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, `xhigh`, as the verus-prover
  in a T3 Code child task (Claude Code harness) in a git worktree. No
  switch of model. The harness's advisor tool, a reviewer model whose ID
  the session does not show, was called three times.
  - After the reading and before any code. It set the order: EG-15, then
    link actions, then the restart rule. It said to keep
    `lemma_eg13_safe_permit_is_issuable` at full strength; to use a
    `bool` for the Matrix link, since the core has no `MatrixUri`; to
    settle LA-4 against LA-6 so that `Refuse` is a function of the link
    alone, and to write the table in the `ensures`; to prove LA-6
    against `spec_allowed` and not as a restated condition; to prove by
    induction over a fold of the step what RS-3 and RS-5 say of runs; to
    keep RS-2's counter apart from RS-3's history, which never passes
    four; and to fill the whole table of events by phase. All of it was
    followed, except that link actions and the restart rule went through
    their first focused run together.
  - Before the final gate. It asked for `restart_ok` to be `closed`
    (rule 16), for the `maybe_outdated` clause in the `ensures` of
    `restart_step`, and for a focused run of the real crate with the
    API-safety check and no plants before the plants were redone on the
    same bytes. Done, in that order.
  - At the end. It asked for no change to the sources and no further
    gate run. It had this entry corrected in two places: what changed in
    the earlier EG lemmas is now listed old to new, and the note on the
    trivial assertion was tested instead of asserted. It also listed
    what the report to the parent must carry: the result line of each
    run, the two qualifiers on RS-2 and RS-3 above, the files, the spec
    diff of the existing items and the documents the parent has to
    update.

- **Size**: 381 exec lines and 1,259 proof lines (289 spec, 970 proof),
  ratio 3.3, for this entry. EG-15 adds 15 exec, 10 spec and 75 proof
  lines to `egress.rs`, which now has 169, 109 and 631. `egress/link.rs`
  has 70, 55 and 280. `network/restart.rs` has 290, 224 and 614.
  `network.rs` gains 6 exec lines and 1 proof line, and now has 267, 198
  and 686. Counted by the definition the first entry of 2026-11-29
  gives. The script was written again, and before it was used it
  reproduced the earlier figures of `appearance.rs`, `dirs.rs`,
  `keys.rs`, `egress.rs` and `network.rs` exactly. `fmt.rs` (118 lines
  added and 3 removed, outside `verus!`) and the two changed lines of
  `lib.rs` are not counted. Component 13 as a whole now has 796 exec
  lines and 2,797 proof lines (586 spec, 2,211 proof), ratio 3.5.
  verification.md estimated 380 to 700 and 1,050 to 2,400. Of the 12
  lemmas of `link.rs`, 6 have an empty body, and of the 22 of
  `restart.rs`, 8.

- **Effort**: one agent task on 2026-12-01, from 16:33 to about 19:25
  UTC. Other agents were verifying and building on the machine
  throughout. A focused run of the crate took one and a half to five
  minutes, and one took eleven and a half.
  - Reading took 13 minutes, beside the baseline gate run of
    `kyubi-core`: 1,660 verified, 0 errors, in 5 minutes 39 seconds.
  - EG-15 verified on its first focused run (39 verified in `egress`).
    The run was made twice, because the first one's result line was lost
    to an output filter.
  - Link actions and the restart rule were written together, in about a
    quarter of an hour. The first run stopped at a type error, a `nat`
    where `vstd::math::min` takes an `int`. The second gave 162 verified
    and 2 errors: a loop invariant did not restate that the ghost start
    of a subrange is at least 0, and the lemma that tells the six scheme
    words apart needed the differing bytes named. The third passed, with
    164 verified.
  - The erasure build then failed once: imports of spec functions and
    lemmas need `#[cfg(verus_only)]`. Clippy and rustdoc passed on their
    first runs.
  - The trim ran in a scratch crate outside the repository, which holds
    copies of the two modules with their submodules and nothing else. A
    run takes 20 to 75 seconds there. A script tried each of the 122
    single-line hints of the two new files alone, in 15 rounds that each
    removed one hint from every function, and then removed together the
    hints no function had needed: 46 went. The 15 hints of
    `lemma_la5_scheme_words_are_distinct` came back, because eight that
    could each be spared could not all be. A second pass took the
    multi-line hints and the blocks the first had emptied, in 18
    functions, and tried the boldest rewrite of each first. Every one
    verified. The loop hints of the two functions that copy a list, five
    `assert forall` blocks, two `choose` blocks, the case split of the
    backoff table and both calls to EG-9's lemmas in LA-6's proof went.
    Two helper lemmas that nothing called any more were deleted. The two
    files had 1,006 proof lines before the trim and have 894 now, with
    the clauses added afterwards. `egress.rs` and `network.rs` got no
    hint, so there was none to trim.
  - After the trim the `ensures` of `restart_step` gained its clauses
    for RS-2, RS-3 and the gate state, `restart_ok` became `closed`, and
    the private lemmas were renamed to carry their property's ID.
  - The crate went from 1,660 to 1,737 verified obligations.
    Verification of `egress` and `network` with their submodules, by
    `--time` on a focused run with the API-safety check: 163 verified,
    103.9 s in all, of which 13.3 s in the solver over 4 threads, and
    9.78 million rlimit units. The two modules took 3.05 million before
    this entry. No function has a raised rlimit. The final gate run of
    `kyubi-core` took 6 minutes by cargo's clock. `just verify` does not
    pass `--time`, so there is no solver total for it.

- **Human help**: none. No person wrote or corrected a skeleton, an
  invariant or a lemma.

- **Unsupported features met**: nothing stopped the work. What a later
  prover may want to know:
  - **Ghost imports.** A `use` of a spec function, a lemma or
    `vstd::arithmetic::power2` breaks the erased build unless it is
    under `#[cfg(verus_only)]`. The gate does not see it; the erasure
    build does.
  - **Closed specs across modules.** `network::same_folded` is closed,
    so `egress::link` cannot unfold it. NP-1's public lemmas open it,
    one call for each pair of byte strings. A child module does see its
    parent's closed bodies: `egress::link` proves LA-6 against
    `spec_allowed` with no call to EG-9's lemmas.
  - **A trivial assertion names no term.** To tell `file` from `http`
    the proof needs the comparison's `forall` at index 0. With
    `assert(scheme[0] == scheme[0])` in the branch that assumes both,
    the contradiction is not found. With
    `assert(fold(scheme[0]) == fold(file()[0]))` and the same for
    `http()` it is. Tested both ways in the scratch crate, the rest of
    the proof unchanged.
  - **Loop isolation.** `let ghost start = at as int` before a loop
    needs `0 <= start` in the invariant.
  - **Equality in an invariant is extensional.** The loops that copy a
    `Vec` need no hint for `copy@ == exits@.subrange(0, at as int)`.
  - **Things that work and were not recorded before.**
    `matches!(port, Some(last) if last == port)`, a guard without an
    or-pattern, and `matches!(code, Some(1))` verify.
    `Option::unwrap_or`, `Vec::as_slice` and slice indexing pass the
    API-safety check. `Clone` and `Copy` derive on a struct with
    `Option` fields, and `PartialEq` and `Eq` on an enum with
    struct-like variants. Whether `PartialEq` derives on a type with an
    `Option<i32>` field was not tried: `HelperEvent` and `ExitRecord`
    derive only `Clone` and `Copy`.
  - **A field that two variants share** is read as `ev->Exited_at_secs`.
    `ev->at_secs` is ambiguous.
  - **A scratch crate for iteration.** `egress` and `network` depend on
    `vstd` and on each other alone, so a crate that holds only them
    verifies the same 163 obligations, in 20 to 75 seconds where the
    real crate took a minute and a half and more. The plants and the
    gate ran on the real crate.

- **Trusted assumptions added**: none. `trusted.rs` is untouched and the
  new code has no `assume`, `admit` or `external_body`. The proofs lean
  on `vstd`'s specifications of `Vec::new`, `Vec::push`,
  `Vec::as_slice`, slice `len` and indexing, `Option::unwrap_or`,
  `String::as_str`, `str::as_bytes` and array `as_slice`, and on its
  lemmas `lemma2_to64` and `lemma_pow2_strictly_increases`.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared each spec function and each `ensures` with EG-15, LA-1 to
    LA-7 and RS-1 to RS-6, with D43, with *Links and permalinks* and the
    *Restart* steps of privacy-and-security.md, and with inventory rows
    5, 9 and 10;
  - wrote the table of events by phase, twenty cells, in the description
    of `network::restart`, and checked that `spec_step` fixes each;
  - planted `assert(false)` in all four files, the unchanged functions
    of `egress.rs` and `network.rs` included, on the formatted final
    sources: at the end of each of the 82 lemmas, before each of the 23
    `return`s, and before the tail expression of each of the 45 exec
    functions, which stands before every exit a `return` does not make.
    Verus rejected all 150, at the 150 planted lines, and nothing else.
    The files were restored from copies and compared byte for byte and
    by SHA-256, and the gate ran on them. The two `assert(false)` that
    stay in `lemma_la5_scheme_words_are_distinct` are the ends of two
    proofs by contradiction, and Verus proves them;
  - ran a scratch program outside the repository, not committed, against
    the erased build. For EG-15 it runs all 1,280 inputs of `route` in
    pairs that differ only in `ipv4_only`: the same 208 are allowed
    whatever it says, twice the 104 of the entry before, each denial is
    the same, each pair of permits differs in the family alone, and the
    family is `Ipv4` exactly for the 30 `direct` permits with the
    setting on. For the links it runs 1,568 cases, 49 scheme strings
    with both flags, every policy and both values of `require_tor`,
    among them several spellings of each word and lookalikes outside
    ASCII, against a table written from the LA text with
    `str::eq_ignore_ascii_case`, and checks each answer against `route`
    for the browser at both stages. For the restart rule it runs 40,000
    pseudo-random runs, 2,422,237 steps, against a second statement of
    the rule that keeps the whole history of exits and a true count of
    restarts, and checks RS-1 to RS-6 on every step with facts kept
    apart from both. The runs saw 44,876 give-ups, 174 of them reported
    as outdated, and every wait of the backoff. Some runs have a clock
    that jumps. It also runs fixed cases read off the *Restart* steps,
    among them the 600th second against the 601st and the 120th against
    the 121st. Every check passed. One fixed case first failed, and the
    error was the case's: an exit 300 s after its instance was first
    ready is not an early one.

  Readings and gaps, for the parent to record. On EG-15:
  - **At face value.** The family is `Ipv4` for every `direct` permit
    issued with the setting on, whatever the destination, the transport
    and the stage. That includes a UDP permit and a permit for a fetch
    the operating system makes, where `kyubi-net` has no client to bind.
  - **The permit does not record the setting.** `permit_safe` can only
    say that a bound permit is a `direct` one. `route` and `spec_permit`
    say which are.

  On the link actions:
  - **The order is the reading.** The first row that fits decides: a
    Matrix link is opened in the app; a UNC path or a `file` URL is
    refused; `magnet` is copied; `https`, `http`, `ftp` and `mailto` are
    confirmed under `proxy` and `direct` with `require_tor` off and
    copied otherwise; every other scheme is refused. The policy and
    `require_tor` are read in the fourth row alone.
  - **Two cells depart from LA-6's last sentence**, which says
    `CopyOnly` for every link LA-1 does not open while `require_tor` is
    on. A local path gets `Refuse` there, as LA-4 says under every
    policy. A scheme other than the five gets `Refuse` there too, and
    under `tor` and `tor-external`, where LA-2 leaves the choice open.
    So `Refuse` is a function of the link alone, and the policy and the
    setting only ever turn `Confirm` into `CopyOnly`. Under the other
    repair, turning `require_tor` on would change a `direct` account's
    answer from `Refuse` to `CopyOnly`.
  - **LA-1 comes first.** A link with `matrix` set is opened in the app
    even when the other facts call it a local path. The facts then
    contradict each other, and nothing is fetched either way.
  - **`matrix` is a `bool`**, and `OpenInApp` carries no URI. The core
    has no `MatrixUri`: ID-9 is not proved. The flag is the shell's
    claim that the parser accepted the link.
  - **No `host`.** The sketch's `LinkFacts` has one, and no rule reads
    it.
  - **`unc_path` means a UNC path only.** The core reads a `file` URL
    from its scheme, so LA-4 does not rest on the shell for it. The
    scheme of a link with the flag set is not read.
  - **No stage.** `link_action` takes none. EG-12 decides the browser
    alike at both stages, and LA-6's lemma covers both.
  - **Comparison** is NP-1's: UTF-8 bytes with `A` to `Z` folded. Four
    helpers of `network.rs` are `pub(crate)` for it.

  On the restart rule:
  - **The first spawn is the shell's.** `SupervisorState::started()` is
    the state when the first helper instance has been spawned with port
    hint 0. The sketch has no event for it.
  - **Phases.** `Starting`, `Listening`, `Ready` and `GaveUp`. The gates
    are open exactly in `Ready`, and an event that ends `Ready` gets
    `CloseGates` first.
  - **Cells the section does not cover**, none of which spawns or opens
    a gate. `Exited` after giving up gets `CloseGates` alone.
    `Listening` while the gates are open gets `CloseGates`, `Resend`
    and, for a new port, `RebuildClients`, and the supervisor waits for
    a `ready` event again. The first `Listening` ever counts as a new
    port. `Resend` goes with every `Listening` event the supervisor acts
    on. A `ready` event before `Listening` opens nothing, and the gates
    then wait for another one after it, as RS-5 says; if the helper
    sends none, they stay closed. An event that is not ready changes
    nothing, with the gates open too. `UserRestart` does nothing unless
    the supervisor gave up: there is no command that kills a helper.
    After giving up, `Listening` and `Bootstrap` are ignored.
  - **RS-2, consecutive.** A restart is consecutive to the one before
    unless a `Bootstrap { ready: true }` event, a give-up or the user's
    restart came between them. The count is its own field and stops at
    seven. The user's restart spawns at once, `after_secs: 0`.
  - **RS-3, five within ten minutes.** An exit is the fifth when it
    comes at most 600 s after the fourth exit before it, the 600th
    second included. The state keeps the last four exits of the run, by
    count and not by age. The run that led to `GiveUp` is those five
    exits. A give-up and the user's restart begin a new run with no
    exit.
  - **RS-3, outdated.** An exit counts when its code is 1 and it came
    before its instance's first `ready` event or at most 120 s after it,
    the 120th included. An exit without a code is not one with code 1.
  - **Clocks.** Times are `u64` seconds on one clock. A time earlier
    than a stored one counts as within either window, so a clock that
    runs backwards gives up sooner and never later.
  - **RS-4.** The hint is 0 until a helper has listened. The last port
    survives exits, a give-up and the user's restart.
  - **RS-5 over runs** needs a starting state that does not already wait
    for a `ready` event. The started state does not.
  - **Events name no instance.** A late event of a dead instance is
    taken for the next one's. The shell must feed an instance's events
    before its `Exited`, and none for a helper it stopped itself.

- **Upgrade breakage**: none; no version changed.

- **Left unverified**: splitting a URL and telling a UNC path (EX-5);
  that `matrix` is set only for a link the Matrix URI parser accepted,
  which waits for ID-9; that the shell asks `link_action` before it
  opens or copies anything; that `kyubi-net` binds a `direct` client to
  IPv4 when the permit says so; turning the helper's stdout, its exit
  and the clock into `HelperEvent`s in the right order, and carrying the
  commands out (EX-4); when the helper is first started and when it is
  stopped; the `Debug` impls in `fmt.rs`. Nothing in a shell crate calls
  `link_action` or `restart_step` yet.

- **Notes**:
  - Public items and their signatures are in the task's report.
  - `EgressSettings` has a new field, so the two literals outside the
    core no longer compile: one in `kyubi-matrix` and one in a test of
    `kyubi-net`. The brief had this task edit no other crate.
  - `LinkFacts` holds a scheme that comes from a message. Its `Debug`
    prints the scheme's length and the two flags, and it derives
    nothing. `SupervisorState` prints its phase, the number of exits it
    keeps, its count of restarts and the loopback port, none of them an
    identifier.
  - Every public spec function of the two new files is `closed`,
    `restart_ok` too, under rule 16 of Proof maintenance. The two views,
    of `LinkFacts` and `UrlParts`, are open, and `SupervisorState`'s is
    closed.
  - The brief asked for no tests in `kyubi-core`. verification.md's
    table of property tests in the shell has no row for LA or RS yet.
  - No file under `tor/` was changed. In the final gate run
    `kyubi-socks` was a cache hit and printed no result line. The same
    command, run into a scratch target directory, printed
    `0 verified, 0 errors`: the crate is still empty in this worktree.
  - Stopping a background task did not stop its script. A first gate
    script was stopped a minute in, when the helper lemmas turned out to
    lack their IDs, and it ran on to its end 15 minutes later. Its
    format step ran while the sources were being edited, its
    `just verify` ran on sources that were not final, and it set the
    modification time of `tor/kyubi-socks/src/lib.rs`, whose content is
    unchanged. It ended three minutes before the real gate began. The
    focused run, the plants and the real gate all ran on the same bytes,
    compared by SHA-256, and the formatter changed nothing in them.

### 2026-12-01, kyubi-socks, verified

- **Component and properties**:
  [7. kyubi-socks](verification.md#7-kyubi-socks), in the three new
  modules `kyubi-socks::host`, `kyubi-socks::creds` and
  `kyubi-socks::handshake` of the `tor/` workspace. Attempted and
  proved: SX-1 to SX-8, each under the readings listed under
  *Spec review*, and three properties this task proposes, SX-9 to SX-11,
  whose texts are in the task's report for the parent to add to
  verification.md. Not proved: none of what was attempted.

  The parser is a pull parser with thirteen phases. Each `feed` takes
  one field: a fixed header, or the bytes whose length the byte before
  declared. `Handshake::feed` is proved to compute `spec_feed`, a pure
  function from (the handshake's model, the slice, the registered
  credentials, the pins) to (the next model, the step, the pins). The
  model holds the phase, the fields kept, and as ghost state every byte
  consumed, in three sections, and every byte the steps said to write.
  The lemmas state each property over `spec_feed` and the invariant
  `spec_inv`, which holds of a new handshake and which every `feed`
  keeps. `feed`'s own `ensures` repeats, in plain terms, the clauses a
  caller relies on.

  What carries each property:
  - SX-1: `Handshake::need` and `feed`;
    `lemma_sx1_need_is_a_header_size_or_a_declared_length` (each read is
    2, 1, 4, 6 or 18 bytes, or the value of the byte consumed just
    before it, which is `NMETHODS`, `ULEN`, `PLEN` or the domain length
    octet), `lemma_sx1_wrong_length_closes_unread` (the outcome is the
    same for every slice of a wrong length, and nothing is consumed) and
    `lemma_sx1_feed_consumes_exactly_the_slice` (the bytes consumed grow
    by exactly the slice, the bytes written by exactly what the step
    returns).
  - SX-2: `feed`; `lemma_sx2_a_handshake_consumes_at_most_1032_bytes`,
    with the three sections bounded by 257, 513 and 262. The invariant
    is carried by `lemma_sx2_start_satisfies_the_invariant`,
    `lemma_sx2_feed_keeps_the_invariant` and
    `lemma_sx2_every_handshake_satisfies_the_invariant`.
  - SX-3: `feed`, against the map passed to the call that returns
    `Connect`; `lemma_sx3_connect_only_for_a_registered_credential`,
    `lemma_sx3_a_request_ends_in_connect_or_a_reply` (the three ways a
    request ends, and that `Connect` is returned exactly when the pair
    is registered and its slot is not pinned elsewhere),
    `lemma_sx3_auth_bytes_carry_the_credentials` (the username and
    password held are the bytes the authentication message carried),
    `lemma_sx3_status_00_only_for_a_registered_credential`, and the type
    invariant of the token `Authorized`, read out by
    `lemma_sx3_a_token_was_issued_for_a_registered_credential`.
  - SX-4: `CredentialMap::new`, whose `ensures` is an equivalence with
    `spec_well_formed` and says what the map then holds;
    `lemma_sx4_well_formed_means`, `lemma_sx4_terms_mean` and
    `lemma_sx4_one_slot_per_credential`.
  - SX-5: `feed`;
    `lemma_sx5_connect_only_after_method_02_and_status_00`,
    `lemma_sx5_method_reply_is_02_or_ff` and
    `lemma_sx5_no_path_through_no_authentication`.
  - SX-6: `lemma_sx6_request_rejections`,
    `lemma_sx6_greeting_and_authentication_rejections`,
    `lemma_sx6_reply_format` and `lemma_sx6_a_close_ends_the_handshake`.
  - SX-7: `feed`; `lemma_sx7_target_is_the_bytes_received` (the request
    consumed is the encoding of exactly the host and port granted),
    `lemma_sx7_request_bytes_carry_the_target` and
    `lemma_sx7_port_is_big_endian`.
  - SX-8: `feed` states the rank; `lemma_sx8_feed_ends_or_descends`,
    `lemma_sx8_a_handshake_ends_within_its_rank` and
    `lemma_sx8_every_handshake_ends_within_ten_feeds`, over any ten
    slices and any map at each. Totality has no clause of its own: no
    public function has a `requires`, and Verus checks the rest.
  - SX-9 (proposed, the destination pin): `feed`, `insert` and `remove`;
    `lemma_sx9_connect_respects_and_sets_the_pin`,
    `lemma_sx9_refused_exactly_when_pinned_elsewhere`,
    `lemma_sx9_a_pinned_slot_connects_only_to_its_host`,
    `lemma_sx9_feeds_keep_every_pin` (over any run of feeds of any
    handshakes), `lemma_sx9_two_connects_on_a_slot_name_one_host`,
    `lemma_sx9_only_per_destination_slots_are_pinned` and
    `lemma_sx9_pins_kept_composes`.
  - SX-10 (proposed, map edits): `CredentialMap::insert` and
    `CredentialMap::remove`.
  - SX-11 (proposed, the reply after the stream was tried):
    `connect_reply`.

  Every lemma carries a property's ID in its name, the private helpers
  included.

- **Kind**: core (`kyubi-socks`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, `xhigh`, as the verus-prover
  in a T3 Code child task (Claude Code harness) in a git worktree. No
  switch of model. The harness's advisor tool, a reviewer model whose ID
  the session does not show, was called after the reading and before any
  code, and again at the end. The first call accepted the plan (a spec
  machine that `feed` refines) and added to it: bind the ghost history
  to real I/O with frame equations for the bytes consumed and written;
  state SX-3 against the map of the call that returns `Connect`; give
  the pin its frame conditions and a lemma that two `Connect`s on one
  slot name one host; state SX-8 as a rank; check how many planted
  failures Verus reports in one run; gate the map module with clippy and
  rustdoc before writing the parser; and report that the helper's
  protocol carries only a `per_destination` flag, not a slot kind. All
  of it was followed. The last call found the gate evidence sound and
  asked for one more pass over the sources: a lemma that says how a
  request ends, because the reading "credentials removed since the
  status reply get `X'01'`" was stated in no `ensures`, and nothing said
  when `Connect` *is* returned; dropping a clause of `feed` that was
  trivially true, `spec_rank(..) <= 10`; narrowing the hypothesis of the
  two-connects lemma from "every pin was kept" to "this slot's pin is
  still there", which is what the proposed SX-9 says; and property IDs
  in two doc comments. All four were done, and the vacuity check and the
  whole gate were run again on the result.

- **Size**: 708 exec lines and 2,078 proof lines (571 spec, 1,507
  proof), ratio 2.9. `host.rs` has 65 exec and 45 proof lines (23 spec,
  22 proof), `creds.rs` 251 and 816 (117 spec, 699 proof), and
  `handshake.rs` 392 and 1,217 (431 spec, 786 proof). Counted by the
  definition the first entry of 2026-11-29 gives. The script was written
  again, and before it was used it reproduced the figures of
  `appearance.rs`, `markers.rs`, `navigator.rs` and `dirs.rs` exactly.
  The lines added to `lib.rs` (three module declarations, `mod fmt;` and
  the crate's documentation) and the 169 lines of `fmt.rs`, outside
  `verus!`, are not counted. There are 47 lemmas, 35 public and 12
  private helpers in `creds.rs`, and 103 single-statement hints (plain
  asserts and lemma calls), 79 of them in `creds.rs`. The `ensures` of
  `feed` is 66 lines.

- **Effort**: one agent task on 2026-12-01, from about 16:25 to about
  19:30 UTC. The start is an estimate: the first timestamp, 16:48, was
  taken after the reading. About 25 minutes were reading, and about 50
  writing the three modules and `fmt.rs`. The rest was builds, runs and
  the checks below.
  - The map and the host module went through on their fourth run: one
    stopped on the `tracked` parameter, one on the `no_unwind` rule
    (both under *Unsupported features met*), and one on a missing
    instantiation in `CredentialMap::new`.
  - The parser went through on its fourth run too: one stopped on `nat`
    against `int` in a lemma, and two on statements the agent had
    written too strongly (under *Spec review*) and on one lemma called
    outside its precondition. No proof needed a second idea.
  - A scripted trim then took each of the 235 single-statement hints out
    in turn, one per function per run. It tried 233 and removed 142. It
    ran 40 minutes in the background and was stopped by its time limit
    two hints short, in `lemma_sx10_remove_entry`; those two are kept
    untested. The blocks and bindings the trim had left empty or unused
    were removed by hand, 25 edits verified together, and a helper lemma
    nothing called any more was deleted.
  - The trim had removed all nine lemma calls from `feed`. Verus proves
    `feed`'s clauses without them, by unfolding `spec_feed`, but at 18.7
    million rlimit units against 1.2 million. The calls were put back.
  - The lemma added after the last advisor call (under
    *Model and effort*) verified on its first run, with an empty body.
  - Verification of the final sources, by `--time` on a focused run
    while another task's builds ran on the machine: 35.7 s in all, with
    37.1 s of solver time summed over three threads and 32.8 million
    rlimit units. The costliest functions are `lemma_sx10_remove_entry`
    (7.2 million), `lemma_sx1_feed_consumes_exactly_the_slice` (5.3
    million) and `advance` (5.1 million). No function has a raised
    rlimit. The gate run of `kyubi-socks` took 45 seconds by cargo's
    clock. `just verify` does not pass `--time`, so there is no solver
    total for it.
  - The baseline gate run on the empty crate took 8 minutes 14 seconds,
    nearly all of it building `vstd`.

- **Human help**: none. No person wrote or corrected a skeleton, an
  invariant or a lemma. verification.md expected none for this
  component.

- **Unsupported features met**:
  - **A call that may unwind cannot take a field of a type with a type
    invariant.** `self.entries.push(entry)` on the map is refused: "this
    function call takes a mutable reference to a field of a datatype
    with a user-defined type invariant; thus, this function should be
    marked `no_unwind`". The map's entries and the handshake's state are
    swapped out with `core::mem::swap`, changed, and swapped back, as
    `kyubi-core::layout` does.
  - **A proof function that reads a type invariant** needs its parameter
    `tracked`; a plain one fails with "expression has mode spec,
    expected mode proof".
  - **`Vec::remove` has a precondition**, so the API-safety check
    refuses it (gotcha 9). `remove_at` pops the tail into a second
    vector, truncates and pushes the tail back.
  - **The erased build sees no spec function.** A `use` of one needs
    `#[cfg(verus_only)]`, and rustdoc cannot resolve a link to a spec or
    proof function from the documentation of an exec item, so those are
    written in code font without a link.
  - **Clippy reaches the code inside `verus!`.** `single_match_else`,
    `match_same_arms`, `len_zero`, `redundant_pattern_matching`,
    `assign_op_pattern` and `cast_lossless` asked for rewrites, all
    made; `u16::from` on a `u8` has a `vstd` specification.
    `semicolon_if_nothing_returned` (in `creds`),
    `used_underscore_binding` (the ghost trace), `vec_init_then_push`
    and `new_without_default` are expected, each with its reason, as
    `kyubi-core` expects the first three.
  - **`cargo verus focus` and `cargo verus verify` do not share `vstd`'s
    build.** The first focused run after the baseline gate run rebuilt
    `vstd`, 6 minutes 38 seconds. After that each kept its own copy: the
    final `just verify` did not build `vstd` again.
  - **A guard on a `_` arm verifies.** `_ if cond => ..` is accepted;
    gotcha 11's refusal is of a guard on an or-pattern.
  - **A focused run on one function cost as much as a run on the crate**,
    48 to 72 seconds against about 60, while another task's builds held
    Cargo's package-cache lock. Runs were therefore made on the whole
    crate.
  - What worked without help: `by (bit_vector)` for the three facts of
    the XOR comparison, an array literal for an IPv4 and an IPv6 address
    with `=~=` against `bytes@.take(4)` and `take(16)`, and
    `-V check-api-safety` on focused runs.

- **Trusted assumptions added**: none. `trusted.rs` is untouched and the
  new code has no `assume`, `admit` or `external_body`. The proofs lean
  on `vstd`'s own specifications of `Vec::new`, `push`, `pop`,
  `truncate`, `as_slice`, `as_mut_slice` and `len`, slice `len`,
  `is_empty` and indexing, array `as_slice`, `Option::is_some`,
  `u16::from` and `core::mem::swap`.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared each spec function and each `ensures` with SX-1 to SX-8 as
    verification.md states them, with the SOCKS5 subset table and the
    helper's messages in privacy-and-security.md, and with RFC 1928 and
    RFC 1929 as fetched from rfc-editor.org on 2026-12-01;
  - planted `assert(false)` at the end of each of the 47 lemmas and
    before each of the 97 exits of the 38 exec functions (every
    `return`, every tail expression of a block and every match arm,
    placed by a script), on the formatted final source, and ran Verus
    with `--multiple-errors 60`. It rejected all 144, at the 144 planted
    lines, with no other error. The first such run, on the source as it
    then was, rejected 143 of 144. The one it accepted was a
    `Phase::Done` arm at the end of `advance`'s `match` that no path
    reached, because the function had already returned for a handshake
    that has ended. `advance` was rewritten with a guard arm, so that no
    arm is dead, and the check was repeated, then repeated again after
    the last edits. Each time the sources were restored from a copy and
    compared byte for byte and by SHA-256, and the gate ran on the
    restored sources;
  - ran a scratch program outside the repository, not committed, against
    the erased build: 96 checks written by hand from the RFCs and
    section 7, driving the handshake the way the helper's bridge will.
    They cover a domain, an IPv4 and an IPv6 request; each rejection
    with its reply bytes; the reads of a handshake (2, `NMETHODS`, 2,
    `ULEN`, 1, `PLEN`, 4, 1, the domain's length, 2); the longest
    handshake, 1,032 bytes in ten feeds; the pin on a domain and on an
    IPv4 address, with other slots unaffected; `insert` and `remove`,
    and credentials removed in the middle of a handshake; map
    construction and each refusal; `connect_reply`; and that no `Debug`
    output holds a username, a password or a host. 200,000 handshakes
    over random slices ended within ten feeds and 1,032 bytes without a
    panic.
  - Verus corrected two statements the agent had written too strongly: a
    connect request is 8 to 262 bytes, not 10 to 262 (a one-byte domain
    name), and the request section of a handshake that has ended is at
    most 262 bytes, not 260.

  Readings, where section 7 leaves a choice, for the parent to record:
  - **`feed` takes `&mut CredentialMap`**, where the sketch has
    `&CredentialMap`: the pin is written by the `feed` that returns
    `Connect`, so that no `Connect` exists without its pin.
  - **`Reply` does not say what to read next.** `Handshake::need` does,
    before the first `feed` too. After a `Need(n)`, `need()` is `n`.
  - **One field to a read.** An IPv4 or IPv6 address is read with its
    port, 6 or 18 bytes, both fixed sizes. A domain name is read alone
    and its port after it.
  - **A slice of the wrong length** closes with nothing to write, ends
    the handshake and is not consumed. A `feed` after the end does the
    same and changes nothing.
  - **A rejected method selection** (a version other than 5, no methods,
    or no `X'02'`) is answered `05 FF`, as privacy-and-security.md's
    table has it. A greeting with a wrong version is refused after its
    two bytes; its methods are not read.
  - **Every failed subnegotiation** (a version other than 1, an empty
    username, an empty password, a pair that is not registered) is
    answered `01 01`. RFC 1929 asks only that the status is not zero.
  - **The first field of a request that is not acceptable, in wire
    order, decides the reply**: `VER` gives `X'01'`, then `CMD` gives
    `X'07'`, then `RSV` gives `X'01'`, then `ATYP` gives `X'08'`. So
    `BIND` with an unknown address type is `X'07'`. Section 7 names no
    code for a wrong version or a non-zero `RSV`; `X'01'` is general
    failure.
  - **An empty domain name** is refused with `X'01'`.
  - **The credentials are checked twice**: when the password arrives,
    for the status reply, and again against the map given to the `feed`
    that ends the request. A pair removed in between gets `X'01'`. The
    handshake therefore holds the username and password until it ends,
    and drops them then.
  - **A slot is an ID and a kind**, `Slot { id: u64, kind }`, and
    "accounts are pairwise distinct" is read as slot IDs pairwise
    distinct. Passwords may repeat. The `u64` is this task's choice:
    privacy-and-security.md says only "a random slot ID".
  - **Three kinds, one bit on the wire.** The brief names an account's
    client, a throwaway client and a per-destination one, so `SlotKind`
    has three variants. The helper's `add_client` carries only
    `per_destination`, so the helper cannot tell the first two apart,
    and nothing here treats them differently. The parent decides whether
    the message gains a kind or `false` maps to `Account`.
  - **The pin compares bytes**: the same address type and the same
    bytes, with no case folding, so `A.example` is another host than
    `a.example`. It is on the host alone, not the port, and it is set
    when `Connect` is returned, before the stream is opened.
  - **Replies to a request** are ten bytes, with address type `X'01'`
    and a bound address and port of zeros.
  - **`CredentialMap::new` takes a slice and copies it**; `insert` takes
    its credential by value.

- **Upgrade breakage**: none; no version changed.

- **Left unverified**:
  - Timing. `ct_same` reads every byte of a registered username and
    password whatever the peer sent, and `find` compares against every
    entry. Verus proves the result. Nothing proves the compiler keeps
    the shape, and a username's or password's length shows in the time.
  - Wiping. The crate depends on `vstd` alone, so the map's and the
    handshake's copies of the credentials are dropped, not zeroed.
  - The `Debug`, `Display` and `Error` impls in `fmt.rs`, outside
    `verus!` (D30). They decide nothing; the scratch program checked
    that they print no credential and no host.
  - Everything the helper does around the parser, in `kyubi-tor` when it
    is written. Reading exactly `need()` bytes, writing a step's bytes
    before going on or closing, holding one map and passing it to every
    `feed`, taking the token by value in its connect function and
    turning a `Host` into an address without resolving it are I/O and
    conversion that decide nothing, so they fall under no class. The
    read deadline, the connection cap and the order of the awaits are
    EX-4. Parsing `add_client` and `remove_client` is EX-5. Which of a
    library's connect errors count as "host unreachable" is a choice
    over a library type, which the helper's task has to place: this
    crate takes the answer as a `ConnectOutcome`.
  - The property tests of this component. verification.md's table puts
    them in `kyubi-tor` (handshake bytes recorded from reqwest's SOCKS5
    client, random and truncated inputs, a fuzz target on `feed`), which
    is empty, and the brief had this task edit no other crate. Until
    they exist, the spec's only check against intent is the scratch
    program under *Spec review*.

- **Notes**:
  - Public items and their signatures are in the task's report.
  - The spec functions are `closed`, under rule 16 of Proof maintenance,
    except five that another module unfolds: `spec_valid_host` and
    `spec_wire_addr` in `host`, and `spec_pinned_elsewhere`,
    `spec_pins_after` and `spec_pins_kept` in `creds`.
  - `Authorized` and `Step` have no `Clone`. `Slot`, `SlotKind`,
    `MapError`, `Phase` and `ConnectOutcome` derive `Clone`, `Copy`,
    `PartialEq` and `Eq`.
  - verification.md estimated 200 to 300 exec lines and 600 to 1,500
    proof lines for this component. Measured: 708 and 2,078. The exec
    count by this ledger's method includes type definitions, constants
    and `use` lines, and the estimate does not cover the pin, `insert`,
    `remove` or `connect_reply`.
  - `CredentialMap` has a crate-private method named `permit`. It was
    first called `admit`, which an audit grep for Verus's `admit` would
    have matched.
  - Nothing outside `tor/kyubi-socks/src/` and this file was touched.
    The final `just verify` printed
    `verification results:: 124 verified, 0 errors` for `kyubi-socks`.
    `kyubi-core` was a cache hit there and printed no line. Its own run
    in this worktree, by the same command, had exited 0, but its result
    line was not kept. `just erasure`, clippy and rustdoc on
    `kyubi-socks` with warnings denied, and `cargo verus fmt --check`
    passed on the same sources. The baseline run on the empty crate had
    printed `0 verified, 0 errors`.

### 2026-12-01, Network decisions (redirect hops, the SOCKS port) and screen-capture exclusion, verified

- **Component and properties**:
  [13. Network decisions](verification.md#13-network-decisions), two
  additions to what
  [the entry before on it](#2026-12-01-network-decisions-ipv4-family-link-actions-helper-restart-verified)
  left proved, and a new component,
  [23. Screen-capture exclusion](verification.md#23-screen-capture-exclusion).
  Attempted and proved: EG-16 to EG-20 (*Redirect hops*, in the new
  submodule `egress::redirect`), NP-8 (in `network::policy_check`) and
  SC-1 to SC-4 (in the new module `kyubi-core::capture`). Not proved:
  none. Until this entry the redirect rule was written nowhere, and the
  other two decisions were made in shell crates: the port check in
  `kyubi-matrix`'s `admit` and the capture fallback in `kyubi-ui`'s
  `Workspace::apply_capture`. The task edited no shell crate, so both
  still stand there until the parent removes them.

  Redirect hops. `redirect_hop` takes the permit its client was built
  with, the current and the next URL, each an `Option`, and the number
  of URLs the chain has requested. Its `ensures` says that the answer is
  `spec_hop` of those, and states each flag over the arguments, one
  equivalence a flag, beside the clause that the hop is followed exactly
  when no flag is set. Over the spec model:
  - EG-16: `lemma_eg16_no_downgrade_except_to_onion` and
    `lemma_eg16_downgrade_reads_schemes_and_next_host`.
  - EG-17: `lemma_eg17_isolated_slot_stays_on_its_host`, for one hop.
    `lemma_eg17_third_party_over_tor_stays_on_its_host` ties the route
    to the request through `permit_safe`: a permit's route is
    `Tor(PerDestination)` exactly when it is a `tor` or `tor-external`
    permit for a third party (EG-4). `redirect_hop` states the same of
    its own permit, which it reads through `EgressPermit::facts`.
    `lemma_eg17_followed_chain_stays_on_one_host` is over a chain, by
    induction: when every hop of a chain was followed on an isolated
    slot, every URL of the chain is on the host of the first.
  - EG-18: `lemma_eg18_hop_limit`, for one hop, and
    `lemma_eg18_followed_chain_has_at_most_ten_hops`, over a chain: a
    chain every hop of which was followed holds at most eleven URLs.
  - EG-19: `lemma_eg19_unsplit_url_is_refused`.
  - EG-20: `redirect_hop` is public with no `requires`;
    `lemma_eg20_refusal_lists_every_failed_rule`, and
    `lemma_eg20_plain_hops_are_followed` for "refuses nothing else".
  - The comparison of hosts is `network::same_host`, new, which is how
    `same_server` already compared them.
    `lemma_np1_same_host_is_an_equivalence` says that it is reflexive,
    symmetric and transitive and that a trailing dot changes nothing.

  The two chain lemmas assume that the shell passes the count it must:
  the hop from the `i`-th URL of a chain is asked with `i + 1` URLs
  requested (`spec_hop_at`). Nothing proves that of the shell.

  NP-8. `PolicyRefusals` has an eighth flag, `proxy_port`, and
  `policy_check` states it over its arguments, with the clause that a
  `tor-external` account that may start has a `socks5h` URL with a port.
  Over the spec model: `lemma_np8_tor_external_socks_url_names_its_port`
  and `lemma_np8_port_decides_one_flag`. What changed in existing items,
  old to new:
  - `spec_refusals` builds the new field,
    `policy is TorExternal && proxy is Some && proxy->0.port is None`.
  - `refuses` was a disjunction of seven flags and is one of eight.
  - `policy_check` said
    `r.may_start <==> !(r.refusals.homeserver_scheme || ... || r.refusals.tor_over_tor)`
    and now ends that disjunction with `|| r.refusals.proxy_port`. So
    `may_start` implies everything it implied before, and an account
    that started before may be refused now, for this one reason. Every
    other clause of its `ensures` is textually unchanged.
  - `lemma_np7_refusal_lists_every_failed_rule` has the same change in
    its `may_start` clause, and a clause for the new flag.
  - `is_onion` went from private to `pub(crate)`.

  No other spec function, `ensures` or lemma of `network.rs` or
  `egress.rs` changed, and NP-1 to NP-7's other lemmas verify as they
  were. NP-8 was applied and run alone first, before any other new code
  existed: `network` gave 53 verified, 0 errors.

  Screen capture. `capture_exclusion` takes a `CaptureRead` (`Value`,
  `Failed`, or `Absent` with the registered default) and returns whether
  the window is hidden. Its `ensures` states SC-1 to SC-3 and that the
  answer is `false` only for `Value(false)` and
  `Absent { default: false }`. Over the spec model:
  `lemma_sc1_failed_read_hides_the_window`,
  `lemma_sc2_read_value_decides` and
  `lemma_sc3_no_settings_give_the_default`. SC-4 (totality) has no
  clause of its own.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, as the verus-prover in a T3
  Code child task (Claude Code harness) in a git worktree. The agent
  definition names `xhigh`; the session does not show the effort level
  it ran at. No switch of model. The harness's advisor tool, a reviewer
  model whose ID the session does not show, was called twice.
  - After the reading and before any code. It accepted the plan: the
    permit as the source of "isolated", `Option` URLs so that a failed
    split is refused in the core, EG-16 onward, and the limit at
    `chain_len > 10`. It added: apply NP-8 first and run it alone; read
    `Url::port()` in the registry instead of recalling it; put
    `same_host` and its lemmas in `network.rs`, where the comparison
    unfolds; prove a chain-level lemma, as the actual isolation
    property; reach `permit_safe` through `facts()`; read the constants
    of `network/restart.rs` first; leave the three rules as the design
    has them and report the gaps; and plant in the touched existing
    functions too, with `--multiple-errors`. All of it was followed.
  - At the end, before the report. It asked for no change to the sources
    and no further gate run. It had this entry corrected where it said
    more than had been checked: that no other crate builds a
    `PolicyRefusals` rests on a search, the reading of a URL that ends
    in a colon is inferred from the parser and was not run, and the
    formatter's times are now the measured ones. It also listed what the
    report to the parent must carry: the old-to-new list of NP-8 first,
    the commands and their results, what the shell crates and TODO.md
    need, the statements in the design documents that hold only once the
    shell is wired, and that reading a host without its trailing dots in
    the same-host test is a choice the parent may tighten.

- **Size**: 83 exec lines and 390 proof lines (57 spec, 333 proof),
  ratio 4.7, for this entry. `egress/redirect.rs` has 52 exec, 46 spec
  and 217 proof lines, and `capture.rs` 19, 7 and 25. `network.rs` gains
  10 exec, 4 spec and 91 proof lines, and now has 277, 202 and 777.
  `egress.rs` gains 2 exec lines, the declaration of the submodule and
  its re-export. Counted by the definition the first entry of 2026-11-29
  gives. The script was written again, and before it was used it
  reproduced the earlier figures of `appearance.rs`, `markers.rs`,
  `navigator.rs`, `egress.rs`, `egress/link.rs`, `network.rs` and
  `network/restart.rs` exactly. `fmt.rs` (33 lines added, outside
  `verus!`) and the lines of `lib.rs` are not counted. Component 13 as a
  whole now has 860 exec lines and 3,155 proof lines (636 spec, 2,519
  proof), ratio 3.7. Of the 10 lemmas of `redirect.rs`, 6 have an empty
  body; the 3 of `capture.rs` and the 2 for NP-8 all do. The `ensures`
  of `redirect_hop` is 27 lines.

- **Effort**: one agent task on 2026-12-01, from about 21:40 to 23:55
  UTC. The start is an estimate: the first timestamp, 22:02, was taken
  after the reading. Other agents were building on the machine
  throughout.
  - The baseline gate run in the fresh worktree: 1,737 verified, 0
    errors, in 13 minutes 18 seconds by cargo's clock, most of it
    building `vstd`. The two new modules were written during it, as
    files the crate did not yet declare.
  - NP-8 alone verified on its first focused run. The run took 9 minutes
    30 seconds by cargo's clock, most of it `cargo verus focus` building
    `vstd` again for itself.
  - The redirect rule, the capture decision and `same_host` verified on
    their first focused run together: 74 verified, 0 errors, in 5
    minutes 54 seconds by cargo's clock, since a focused run still
    compiles the whole crate. No proof needed a second attempt.
  - The trim took five rounds, each removing one hint from every
    function that had one: 16 hints tried, 2 removed. The other 14 are
    each needed: a run without any one of them fails.
  - `cargo verus fmt`, its `--check`, clippy and rustdoc with warnings
    denied, and the erasure build passed on their first runs.
  - The run with the 69 plants took more than ten minutes.
  - Final gate run of `kyubi-core`, with `--no-cheating`,
    `-V check-api-safety` and `--check-toolchain`: 1,760 verified, 0
    errors, in 7 minutes 31 seconds by cargo's clock. The crate went
    from 1,737 to 1,760 verified obligations. No function has a raised
    rlimit. `just verify` does not pass `--time`, so there is no solver
    total for it.
  - Verification of `network`, `egress::redirect` and `capture`, by
    `--time` on a focused run with the API-safety check: 74 verified,
    172.1 s in all, of which 12.3 s verifying over 3 threads, 6.9 s of
    that in the solver, and 3.27 million rlimit units.

- **Human help**: none. No person wrote or corrected a skeleton, an
  invariant or a lemma.

- **Unsupported features met**: nothing stopped the work. What a later
  prover may want to know:
  - **`cargo verus verify` takes no focus flag.** With
    `--verify-only-module` it stops with "Partial verification must use
    `cargo verus focus`". `focus` takes the flag several times, and
    `-V check-api-safety` and `--multiple-errors` with it.
  - **Closed specs across modules**, as the entry before found.
    `egress::redirect` cannot unfold `network::same_folded`, so telling
    `http` from `https` there takes NP-1's public lemmas, one call for
    each pair of byte strings; and `same_host` and its lemma live in
    `network.rs`, where `dotless` unfolds. `egress::redirect` does see
    `permit_safe`, its parent's.
  - **A quantifier over a chain got a name for its body.** The hop from
    `urls[i]` to `urls[i + 1]` is asked with `i + 1`.
    `spec_chain_followed` quantifies over `spec_hop_at(route, urls, i)`,
    so that the trigger holds no arithmetic, and each proof names the
    instance it needs with one `assert`. Whether Verus would have taken
    the quantifier without the name was not tried.
  - **Things that work and were not recorded before.** A field named
    `default`.
    `read matches CaptureRead::Value(value) ==> exclude == value` in an
    `ensures`, which binds the variant's field. A `usize` constant
    compared with an `int` in a spec function. `Option::is_none` passes
    the API-safety check, and so does a nested `match` on two
    `Option<&T>` arguments.
  - **verusfmt over the crate takes minutes now.**
    `cargo verus fmt -p kyubi-core` took 2 minutes 49 seconds and its
    `--check` 2 minutes 15 seconds, by timestamps around each.
  - **A scratch crate outside the repository does not see
    `rust-toolchain.toml`**, and the machine's default toolchain is too
    old for `kyubi-core`. The file was copied beside the scratch crate.

- **Trusted assumptions added**: none. `trusted.rs` is untouched and the
  new code has no `assume`, `admit` or `external_body`. The proofs lean
  on `vstd`'s specifications of `String::as_str`, `str::as_bytes`,
  `Option::is_none`, slice `len` and indexing and array `as_slice`, the
  last four through `network.rs`'s existing helpers.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared each spec function and each `ensures` with egress property
    7 and the *Redirects* paragraph of privacy-and-security.md, with D42
    and the *Screen capture* section, and with `admit` and
    `Workspace::apply_capture` as they stand in the shell;
  - read the sources the rules lean on, in the registry: reqwest
    0.13.5's `src/redirect.rs` for what `Attempt::previous()` holds and
    when `Policy::limited(10)` refuses (at `previous.len() > 10`), and
    for its own refusal of a scheme that is neither `http` nor `https`;
    url 2.5.9's `parse_port` and `default_port` for when `Url::port()`
    is `None`; and matrix-sdk 0.20.0's `src/`, which names no redirect
    policy;
  - planted `assert(false)` in `redirect.rs`, `capture.rs` and all of
    `network.rs`, the unchanged functions included, on the formatted
    final sources: at the end of each of the 40 lemmas, before each of
    the 10 `return`s, and before the tail expression of each of the 19
    exec functions. Verus rejected all 69, at the 69 planted lines, and
    nothing else, in one run with `--multiple-errors 20`. The script's
    first version missed `redirect_hop`, because it took the signature
    of the spec function before it for a longer item; the count of
    plants against the count of functions showed it, and the run was
    made with the corrected script. The files were restored from copies
    and compared byte for byte and by SHA-256, and the gate ran on them;
  - ran a scratch program outside the repository, not committed, against
    the erased build. For the hops it runs 6,006,080 cases against the
    rule written again over `str` methods: ten permits, of every route
    and both Tor policies, with 274 URLs as current and as next, among
    them several spellings of each scheme and host, trailing dots, hosts
    that only contain `.onion`, lookalikes outside ASCII and a missing
    URL, and eight chain lengths from 0 to `usize::MAX`. It checks each
    flag and the answer, and that a permit's route is the isolated slot
    exactly for a third party over Tor. 100 fixed cases are read off the
    design text, among them the leak probe's hop from `http` to `http`
    across hosts on an account slot, which is followed, and a chain
    driven as the closure will drive it, which follows ten hops and
    refuses the eleventh. For NP-8 it runs 31,488 answers of
    `policy_check`: every policy, environment and default policy, four
    homeservers, with and without a harness list, eight proxy schemes
    and five ports. The flag is set exactly for `tor-external` with no
    port, no other field of the answer moves with the port, and 144 of
    the accounts are refused for the port alone. For the capture
    decision it runs all five inputs. It also prints the new `Debug`
    output and checks that it holds no host. Every check passed on the
    first run.

  Readings and gaps, for the parent to record. On the redirect rule:
  - **The three rules are the design's, unchanged.** A fourth, EG-19, is
    this task's proposal: a URL that does not split is refused by the
    core, so the closure needs no failure path of its own.
  - **Not covered, and so followed.** A hop from an `http` onion URL to
    an `http` clear-web URL is no `https` to `http` hop, yet over Tor it
    sends the request to the exit in plain text. A `direct` or `proxy`
    client follows a hop to an `.onion` host, which NP-2 would refuse of
    a homeserver, and its resolver then sees the onion name. A hop to a
    scheme other than `http` and `https` is left to reqwest, which
    refuses it after the policy has answered. None was added, because
    the leak probe relies on an `http` to `http` hop across hosts being
    followed, and because each is a design change. They are the owner's
    to decide.
  - **"Isolated" is the permit's route**, `Tor(PerDestination)`, read
    from the permit and not passed by the shell.
  - **The core compares**: schemes and hosts by NP-1's comparison, a
    host without its trailing dots, and `.onion` by NP-1's `onion_host`.
    So the shell lowercases nothing. `name.onion.` counts as an onion
    host here as it does for NP-1, under the same open condition. The
    helper's per-destination pin compares bytes exactly (SX-9) and is
    the stricter barrier; under `tor-external` there is no pin.
  - **Trailing dots are this task's choice.** The brief asked only
    whether hosts compare case-insensitively. Reading them without their
    trailing dots as well makes one rule for hosts across the core, and
    a name and its absolute form are one DNS name. Its cost: under
    `tor-external`, where no pin stands behind the rule, a hop from
    `host` to `host.` is followed on an isolated slot. The stricter
    reading is a small change: `same_host` as `same_folded(a, b)` and
    `is_same_host` as `eq_folded(a, b)`, with the two trailing-dot
    clauses of `lemma_np1_same_host_is_an_equivalence` dropped.
  - **The host alone.** EG-17 reads no port and no scheme, as the pin
    reads none. A hop on an isolated slot to another port of its host is
    followed.
  - **The count is reqwest's.** `chain_len` is `previous().len()`: 1 at
    the first hop. A hop is refused at 11 and more, so ten are followed.
    A count of 0, which reqwest never passes, is within the limit; a hop
    without a current URL is refused by EG-19.
  - **The status is not read.** The sketch in privacy-and-security.md
    lists it among what the closure converts; no rule uses it.
  - **No token.** `redirect_hop` returns flags, not a capability: the
    effect is reqwest's `attempt.follow()`, which can take none.

  On NP-8:
  - **`None` is what the URL library reports.** url 2.5.9 gives `None`
    for a URL with no digits after the host, and for the default port of
    `http`, `https`, `ws`, `wss` and `ftp`. The second case reaches only
    schemes NP-3 already refuses for `tor-external`. That a URL ending
    in a bare colon, `socks5h://host:`, is also read as naming no port
    is inferred from `parse_port` and was not run.
  - **A port of 0 is not refused.** It is a port the URL names.
  - **Only `tor-external`.** A `proxy` URL without a port is not
    refused: reqwest is handed that URL whole.
  - **Independent of the scheme.** `socks5://host` under `tor-external`
    sets both `proxy_scheme` and `proxy_port`.

  On the capture decision:
  - **Three outcomes, as the shell has them.** `Absent` returns the
    default the shell passes. The core does not know the platform, and
    D42's default stays with the setting's registration in
    `kyubi-settings`.
  - **The notice is the shell's.** The function returns a `bool`. The
    shell shows its failed-read notice in the arm that converts the
    failure.

- **Upgrade breakage**: none; no version changed.

- **Left unverified**: that every client sets the redirect policy and
  that its closure passes the attempt's own URLs and count under the
  client's own permit, and follows only when the answer says so; that
  reqwest asks the policy on every hop; splitting a URL (EX-5); that
  `kyubi-matrix` passes the port as the URL library reports it; that
  `kyubi-ui` converts the read's outcome truthfully and applies the
  answer; the `Debug` impls in `fmt.rs`. Nothing in a shell crate calls
  `redirect_hop` or `capture_exclusion` yet, and `make_http_client`
  still keeps reqwest's default redirect policy.

- **Notes**:
  - Public items and their signatures are in the task's report.
  - `PolicyRefusals` has a new public field. A search of the other
    crates found none that builds one or reads a flag by name;
    `kyubi-matrix` prints it with `{:?}` in `BuildError::Refused`. No
    shell crate was built in this task, so that they still compile is
    not checked.
  - `HopRefusals`, `HopAnswer` and `CaptureRead` derive `Clone`, `Copy`,
    `PartialEq` and `Eq`, and their `Debug` impls are at the end of
    `fmt.rs`. None holds a URL or a host.
  - Every public spec function of the two new files is `closed`, under
    rule 16 of Proof maintenance, except `hop_url`, the view of an
    optional URL, which is open as `proxy_model` is.
  - The brief asked for no tests in `kyubi-core` and no edit to a shell
    crate. verification.md's table of property tests in the shell has no
    row for EG-16 to EG-20, NP-8 or SC yet.
  - The prefix list and the module list in
    [implementation/verus.md](implementation/verus.md) do not name `SC-`
    or `capture`; they already lacked the prefixes of components 19 to
    22. The task left that file alone.
  - Plain cargo runs (clippy, rustdoc, the erasure build, the scratch
    program) used a target directory outside the repository, so that
    they did not wait on the build lock of the Verus runs.

### 2026-12-02, Timing schedule (one delay) and Network decisions (failed spawns, lease admission, helper needed), partly verified

- **Component and properties**:
  [11. Timing schedule](verification.md#11-timing-schedule), a first
  attempt at part of it, in the new module `kyubi-core::timing`; and
  [13. Network decisions](verification.md#13-network-decisions), three
  additions to *Tor helper restart* in `network::restart`, after
  [the entry that proved RS-1 to RS-6](#2026-12-01-network-decisions-ipv4-family-link-actions-helper-restart-verified).
  Attempted and proved: TM-1, TM-5, TM-9 and TM-10, TM-4 as far as it
  speaks of one delay, and RS-7, RS-8 and RS-9. Not attempted: TM-2,
  TM-3, TM-6, TM-7 and TM-8, and what TM-4 says of a schedule; the brief
  asked for the one delay the Tor supervisor needs. So component 11 is
  partly verified, and every property of component 13 is proved. TM-9,
  TM-10 and RS-7 to RS-9 are new property IDs, written by this task.

  Until this entry the supervisor in `kyubi-net` made four decisions
  itself: the delay before a gate opens, which it took from its caller;
  that a spawn which fails is an exit without a code; whether a new
  lease is sent to the helper at once; and, left to its caller, when
  there is a helper at all. The task edited no shell crate, so all four
  still stand there until the parent wires the supervisor to the core.

  Timing. `delay_in(seed, lo, hi)` states the answer as
  `spec_delay_in(seed, lo, hi)` and, over its arguments, the bounds
  (TM-1), the fixed answer `lo` for bounds the wrong way round, and the
  formula `r - lo == seed % (hi - lo + 1)` (TM-9).
  `gate_open_delay(seed, max_secs)` is
  `delay_in(seed, GATE_OPEN_DELAY_MIN_SECS, max_secs)`, with the
  constant 0, and states `secs <= max_secs` and
  `secs == seed % (max_secs + 1)` (TM-10). Over the spec model:
  - TM-1: `lemma_tm1_delay_is_within_its_bounds`.
  - TM-4: no lemma. `delay_in` ensures that its answer is
    `spec_delay_in` of its three arguments, which is all that
    determinism says of one delay.
  - TM-5: no clause of its own. Both functions are public with no
    `requires`, and Verus checks the arithmetic, which counts the delays
    within the bounds in `u64`.
  - TM-9: `lemma_tm9_delay_is_the_seed_modulo_the_span`,
    `lemma_tm9_every_delay_within_the_bounds_is_reached`,
    `lemma_tm9_same_delay_exactly_a_multiple_of_the_span_apart` and
    `lemma_tm9_near_seeds_get_different_delays`.
  - TM-10: `lemma_tm10_gate_opens_within_the_startup_bounds`.

  Failed spawns. `HelperEvent` has a fifth variant,
  `SpawnFailed { at_secs }`, and `spec_step` answers it with
  `spec_exited(s, None, at_secs)`, as `restart_step` does with
  `exited(s, None, at_secs)`. `restart_step` gained two clauses for it:
  the event makes the supervisor give up exactly when it is the fifth
  exit within ten minutes, then with `GiveUp { maybe_outdated: false }`,
  and is followed by a spawn otherwise; and its commands never hold a
  `GiveUp` with `maybe_outdated` set. Over the spec model:
  - `lemma_rs7_failed_spawn_is_an_exit_without_a_code`: one step of
    `SpawnFailed` is one step of `Exited` without a code.
  - `lemma_rs7_failed_spawn_is_never_reported_outdated`.
  - `lemma_rs7_run_with_a_failed_spawn_is_not_outdated`: while the kept
    history holds an exit without a code, no event gets an outdated
    give-up.
  - `lemma_rs7_run_with_failed_spawns_is_a_run_of_exits`, over a run, by
    induction in the private
    `lemma_rs7_run_reaches_the_state_of_its_exits`: a run with every
    failed spawn replaced by an exit without a code reaches the same
    state and gets the same commands.
  - `lemma_rs7_five_exits_with_a_failed_spawn`: five exits or failed
    spawns in a row from an empty history, at least one a failed spawn.

  What changed in existing statements. Adding the variant and its two
  arms and nothing else, Verus reported six failed postconditions in
  five functions. A seventh clause was as false and was not reported:
  the spawn-wait clause of `restart_step` is proved by a call to
  `lemma_rs2_spawn_waits_the_backoff`, whose own statement had failed.
  In each of the seven, `ev is Exited` became
  `ev is Exited || ev is SpawnFailed`, so each says of `Exited`,
  `Listening`, `Bootstrap` and `UserRestart` exactly what it said. Old
  to new:
  - `restart_step`, the wait of a spawn:
    `after_secs == (if ev is Exited { spec_backoff(s@.restarts + 1) } else { 0 })`
    to `(if ev is Exited || ev is SpawnFailed { ... } else { 0 })`.
  - `restart_step`, who gives up: a `GiveUp` among the commands implied
    `ev is Exited && r.0@.phase is GaveUp`, and now implies
    `(ev is Exited || ev is SpawnFailed) && r.0@.phase is GaveUp`.
  - `lemma_rs2_spawn_waits_the_backoff`: the same change as the first.
  - `lemma_rs3_gave_up_until_user_restart`, two clauses: after giving
    up, the commands were
    `if ev is Exited { seq![CloseGates] } else { empty }` and are that
    with `ev is Exited || ev is SpawnFailed`; and a `GiveUp` implied
    `ev is Exited && ...` and now implies
    `(ev is Exited || ev is SpawnFailed) && ...`.
  - `lemma_rs3_no_spawn_until_user_restart`: the same change in
    `if events[i] is Exited { seq![CloseGates] } else { empty }`.
  - `lemma_rs5_gates_open_only_when_ready`: an event that ends `Ready`
    was `ev is Exited || ev is Listening` and is
    `ev is Exited || ev is SpawnFailed || ev is Listening`.

  The brief allowed an existing statement to change only as a
  strengthening and asked for a stop otherwise. Read over the five
  variants, the old text of these seven says that a failed spawn waits
  nothing, never gives up and never ends `Ready`, which is the opposite
  of what the brief asks of a failed spawn. The agent took that as the
  new variant joining the class the clauses name, not as a weakening,
  went on, and lists them here for the parent to overrule.

  Strengthened, each still implying its old text: the RS-1 clause of
  `restart_step` and `lemma_rs1_gates_close_first` hold for
  `SpawnFailed` too; `lemma_rs2_ready_ends_the_run_of_restarts` counts a
  failed spawn that is followed by a spawn;
  `lemma_rs5_gates_open_only_when_ready` says that a failed spawn leaves
  no helper listening and ends `Ready`; and the private
  `listening_since`, with
  `lemma_rs5_listening_phase_follows_a_listening_event` and the public
  `lemma_rs5_open_gates_follows_listening` that rest on it, say that no
  `SpawnFailed` lies between a `Listening` event and the `OpenGates` it
  leads to. No other spec function, `ensures` or lemma of `restart.rs`
  changed: `spec_exited` and the other spec functions, the 14 other
  lemmas and the 19 other exec functions are as they were.

  Lease admission. `lease_admission` returns a `LeaseAdmission` of two
  flags and states `send_now` exactly in `Listening` and `Ready`,
  `schedule_open` exactly in `Ready`, that a scheduled lease is a sent
  one, and that a sent one has a port. `restart_step` gained two
  clauses: every `Listening` event it acts on gets `Resend`, and only an
  event that gets `Resend` brings the supervisor from a phase where a
  lease is not sent to one where it is. Over the spec model:
  `lemma_rs8_lease_is_sent_now_or_by_the_next_resend`, for one event,
  and `lemma_rs8_gates_open_only_after_a_resend`, over a run, on the
  induction RS-5 already had.

  Helper needed. `helper_needed` ensures `spec_helper_needed` of the
  list and, over its argument, that the answer is true exactly when some
  entry is `Tor`. Over the spec model:
  `lemma_rs9_helper_is_needed_exactly_for_a_tor_account` and
  `lemma_rs9_helper_starts_with_the_first_tor_account_and_stops_with_the_last`.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, as the verus-prover in a T3
  Code child task (Claude Code harness) in a git worktree. The agent
  definition names `xhigh`; the session does not show the effort level
  it ran at. No switch of model. The harness's advisor tool, a reviewer
  model whose ID the session does not show, was called twice.
  - After the reading and before any code. It set the order: the new
    variant first and alone, with no clause edited, so that Verus would
    list the statements it makes false. It named the ones it expected,
    and all were among those found. It read the change to them as no
    weakening, to be shown old and new, and said to stop only if a
    guarantee of one of the four earlier events had to change. None did.
    It asked for `delay_in` to state its formula, since `return lo`
    meets the sketch's `ensures`; for a lemma that every delay is
    reached; for the upper bound of the gate's delay as an argument, not
    a baked-in 30; for a run-level statement of lease admission; for a
    lemma that `tor-external` needs no helper; for a format check of the
    clean tree before any edit; and for the worktree's own target
    directory. All of it was followed.
  - At the end, before the report. It asked for no change to a statement
    and found two faults in this entry. The cost it quoted for
    `lemma_rs7_five_exits_with_a_failed_spawn`, under 1 million rlimit
    units, had been measured before the last trim took a hint out of
    that proof; measured on the final bytes it was 6.0 million, and the
    hint went back (under *Effort*). And the entry said that the brief
    asked for no tests in `kyubi-core`, which is verification.md's rule
    and not this brief's. It also had the time formatting takes stated
    with its first run, and listed what the report to the parent must
    carry: the seven clauses old and new first, with the reading of the
    brief's stop condition; that the gate's delay has a constant lower
    bound and no constant maximum; what the supervisor passes to each
    function and does with each answer; the result lines; and the
    documents and questions left to the parent.

- **Size**: 52 exec lines and 371 proof lines (40 spec, 331 proof),
  ratio 7.1, for this entry. `timing.rs` has 23 exec, 13 spec and 79
  proof lines. `network/restart.rs` gains 29, 27 and 252, and now has
  319, 251 and 866. `network.rs` changes two lines of its re-export and
  keeps its counts. Counted by the definition the first entry of
  2026-11-29 gives. The script was written again, and before it was used
  it reproduced the earlier figures of `appearance.rs`, `capture.rs`,
  `dirs.rs`, `markers.rs`, `navigator.rs`, `egress/link.rs`,
  `egress/redirect.rs`, `network.rs` and `network/restart.rs` exactly,
  once it counted an attribute with the spec function it stands on.
  `fmt.rs` (14 lines added, outside `verus!`) and the lines of `lib.rs`
  are not counted. Component 13 as a whole now has 889 exec lines and
  3,434 proof lines (663 spec, 2,771 proof), ratio 3.9. Component 11 has
  23 and 92, against an estimate of 80 to 150 and 250 to 600 for all of
  it. Of the 6 lemmas of `timing.rs`, 2 have an empty body, and of the
  10 new ones of `restart.rs`, 2.

- **Effort**: one agent task on 2026-12-02, from about 02:00 to 03:45
  UTC. The start is an estimate: the first timestamp, 02:12, was taken
  during the reading. The parent and other agents were at work on the
  machine.
  - The baseline gate run in the fresh worktree: 1,760 verified, 0
    errors, in 4 minutes 39 seconds by cargo's clock, `vstd` built
    first.
  - The variant alone: 50 verified and 5 errors, the six postconditions
    above.
  - Everything else was then written in one go, the seven clauses, the
    new functions, their lemmas and `timing.rs`. The first focused run
    of it gave 76 verified, 0 errors. No proof needed a second attempt.
  - The trim took four runs. The first two removed one hint from every
    new proof. The third ran twelve temporary copies of three lemmas,
    each without one hint. Of 27 hints, 6 went.
  - Clippy, with warnings denied, then refused two casts in `delay_in`.
    `u64::from` replaced one, and the other got the `#[expect]` that
    `ids.rs` uses for a cast its proof bounds. Rustdoc and the erasure
    build passed on their first runs.
  - A per-function timing then showed
    `lemma_rs7_five_exits_with_a_failed_spawn` at 9.1 million rlimit
    units, five times its RS-3 twin, because each of its five events is
    one of two kinds. The run-level lemma was written for that: the
    proof now maps the run to its exits first, and with a call to RS-3's
    lemma for that run it takes 0.97 million. That lemma is also the
    stronger statement of RS-7.
  - A second trim, in two runs with twelve copies, found that call and
    one unfolding each spare, though not both, and the call was taken
    out, as the trim's rule says. The lemma then took 6.0 million units,
    which the agent did not measure until the advisor's last call asked.
    The call went back. It is the one hint of this entry that stays
    though the proof passes without it, for the sixfold cost, and a
    comment at it says so. So that trim removed nothing.
  - The plants and the gate were run three times: after the first trim,
    after the run-level lemma, and after the call went back. Figures
    below are the last runs'.
  - Final gate run of `kyubi-core`, with `--no-cheating`,
    `-V check-api-safety` and `--check-toolchain`: 1,783 verified, 0
    errors, in 1 minute 35 seconds by cargo's clock. The crate went from
    1,760 to 1,783 verified obligations. The format check, clippy and
    rustdoc with warnings denied and the erasure build passed on the
    same bytes. No function has a raised rlimit. `just verify` does not
    pass `--time`, so there is no solver total for it.
  - Verification of `network::restart` and `timing`, by
    `--time-expanded` on a focused run of the final bytes with the
    API-safety check: 78 verified, 30.1 s in all, of which 3.8 s in the
    solver over 2 threads, and 10.0 million rlimit units. Before the
    run-level lemma the same run took 8.9 s in the solver and 22.9
    million units. The costliest function is now RS-3's own five-exit
    lemma, at 1.6 million. What `restart.rs` took before this entry was
    not measured.

- **Human help**: none. No person wrote or corrected a skeleton, an
  invariant or a lemma.

- **Unsupported features met**: nothing stopped the work. What a later
  prover may want to know:
  - **A lemma can hide a false clause of its caller.** `restart_step`
    proves its spawn-wait clause by calling
    `lemma_rs2_spawn_waits_the_backoff`. When the new variant made both
    false, Verus reported the lemma and passed the caller, which may
    assume what the lemma claims. A clause that is not in the error list
    is not thereby true while a lemma it leans on fails.
  - **A field that three variants share** is read as
    `ev->SpawnFailed_at_secs`, as the entry before found for two.
  - **A remainder by a variable.** `seed % span` in exec code, with
    `span` a `u64` known to be positive, needs no lemma for its bound,
    and neither does `spec_delay_in`'s for TM-1. That the seed
    `delay - lo` gives `delay` needs `lemma_small_mod`, and that equal
    remainders mean a difference divisible by the span needs
    `lemma_mod_equivalence`, both of `vstd::arithmetic::div_mod`.
  - **`u64::from(u32)` verifies**, through `vstd`'s `impl_from_spec`,
    and passes the API-safety check.
  - **A case split multiplies.** Five events of two kinds each cost five
    times what five of one kind do. Proving once that the two kinds step
    alike, by induction over the run, and then reasoning about one kind
    brought the cost back.
  - **A sequence built by a closure.** `spec_as_exits` is
    `Seq::new(events.len(), |k: int| spec_as_exit(events[k]))`. That its
    `take` and `drop_last` are those of the mapped parts needs one `=~=`
    each.
  - **`--output-json` drops the result line.** With it the counts are in
    the JSON, as `verified` and `errors`. `--time-expanded` then gives
    each function's rlimit units.
  - **Copies of a lemma under other names** test every hint of a proof
    in one run: each copy lacks one hint. A recursive lemma's copy calls
    the original, which proves the same statement.
  - **verusfmt puts a blank line after a comment that follows a block**
    inside a function body, between the comment and the statement it
    describes. The comment moved into the doc comment.
  - **Formatting the crate took 35 to 60 seconds** once it had run. The
    first check, on the clean tree, took 2 minutes 35 seconds, as the
    entry before measured.
  - **A trim by "does it still verify" can raise the cost.** A hint that
    a proof can do without may still be what keeps it cheap. Measure
    each function's rlimit units after a trim, not only before.

- **Trusted assumptions added**: none. `trusted.rs` is untouched and the
  new code has no `assume`, `admit` or `external_body`. The proofs lean
  on `vstd`'s specifications of `u64::from(u32)`, the remainder on
  `u64`, slice `len` and indexing, and on its lemmas `lemma_small_mod`
  and `lemma_mod_equivalence`.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared each spec function and each `ensures` with TM-1 to TM-5,
    with the *Spawn* paragraph and the *Restart* steps of
    privacy-and-security.md, with D11, and with the supervisor as it
    stands in `kyubi-net`: its `GateDelay`, its `Msg::Lease` arm and its
    `spawn_failed`;
  - planted `assert(false)` in `timing.rs` and all of `restart.rs`, the
    unchanged functions included, on the formatted final sources: at the
    end of each of the 38 lemmas, before each of the 9 `return`s, and
    before the tail expression of each of the 24 exec functions. Verus
    rejected all 71, at the 71 planted lines, and nothing else, in one
    run with `--multiple-errors 60`. The count of plants was checked
    against a count of the functions made apart from the script. The
    files were restored from copies and compared byte for byte and by
    SHA-256, and the gate ran on them;
  - ran a scratch program outside the repository, not committed, against
    the erased build. For the delay it runs 4,004,472 cases against the
    formula written again in `u128`: every pair of bounds up to 7 with
    41 seeds, the ends of both types, and two million random draws. It
    checks that each range is covered and that one cycle of seeds gets
    each delay once, and that 310,000 gate delays with a maximum of 30
    fall between 9,845 and 10,246 times on each of the 31 seconds. For
    the restart rule it runs 40,000 pseudo-random runs, 2,778,179 steps,
    with failed spawns among the events, against a second statement of
    the rule that keeps the whole history and marks failed spawns; a
    twin supervisor is fed an exit without a code wherever the first is
    fed a failed spawn, and answers alike at every step. The runs saw
    114,006 give-ups, 934 reported as outdated, and 416,889 failed
    spawns, 37,762 of which gave up, none reported as outdated. In the
    same runs 464,259 leases are taken and dropped at random against a
    model of the shell that keeps which leases the current instance has
    been sent: at each of the 72,522 `OpenGates`, and while the gates
    are open, every lease held has been sent. Some runs have a clock
    that jumps. It also runs 17 fixed cases read off the design text and
    5,461 lists of up to six policies. Every random check passed on the
    first run. One fixed case failed, and the error was the case's: its
    five exits spanned 700 seconds, so no give-up was due.

  Readings and gaps, for the parent to record. On the delay:
  - **The formula is the task's.** The sketch gave bounds alone.
    `lo + seed mod (hi - lo + 1)` uses the whole seed and is not exactly
    even: with a seed drawn evenly from 64 bits, the delays differ in
    their share of seeds by at most one seed in about 2^64 / (hi - lo +
    1). No lemma counts the seeds of a delay; TM-9 gives their residue
    class.
  - **Whole units.** The gate's delay is whole seconds, so two accounts
    get the same second with a chance of about one in `max_secs + 1`.
    The section accepts that for start delays. Opening two gates in the
    same second is opening them at the same instant as far as the
    supervisor's timer goes. A finer unit needs no new function, only
    bounds in milliseconds.
  - **The bounds are read off "like the startup delay"**: none to the
    resolved `privacy.timing.startup_delay_max_secs`. No document named
    the gate's bounds before. The core has the constant 0 for the lower
    bound and takes the upper one as an argument; it holds no 30. So the
    setting now governs two delays, and 0 turns both off, which the
    setting's rows in configuration.md and privacy-and-security.md do
    not yet say.
  - **One draw an account, not one schedule.** TM-6 asks that several
    accounts with the same kind of timed action get their delays from
    one schedule. The gates get independent draws, as the supervisor
    keys leases by a random number and takes them one at a time. TM-6 is
    not claimed.
  - **A seed that cannot be drawn is not decided.** `gate_open_delay`
    takes a `u64`. What the supervisor does when the operating system's
    random source fails is still its own choice; leaving that gate
    closed is the one that fails closed.

  On failed spawns:
  - **Exactly an exit without a code**, in every phase. In `Ready` and
    `Listening`, where the shell cannot have a spawn fail, it closes the
    gates and spawns; after giving up it gets `CloseGates` alone.
  - **The record is not marked.** The history keeps a failed spawn as an
    exit without a code and cannot tell it from a helper killed by a
    signal. Both are never outdated, so nothing reads the difference.
  - **It leaves the five as any exit does.** Once four exits have come
    after it without a give-up, a later run of five with code 1 is
    reported as outdated again. The scratch program has that case.
  - **The first spawn.** `SupervisorState::started()` is still the state
    after the first spawn was made or tried. If it fails, the shell
    feeds `SpawnFailed` to that state and gets `CloseGates` and a spawn
    after 1 s.

  On lease admission:
  - **`send_now` in `Listening` rests on the shell having sent
    `configure`** with that instance's `Resend`, which RS-8 says was
    issued and nothing proves was carried out.
  - **The run lemma starts from any phase but `Listening`.** In
    `Listening` a lease is sent at once, and the gates may open with no
    further `Resend`.
  - **What a lease is, the core does not know.** It answers two flags
    for the state. That the supervisor puts the lease where `Resend`
    reads it before it handles another event is the shell's.
  - **After giving up** a lease is neither sent nor scheduled, and the
    account waits for the user's restart.

  On the helper being needed:
  - **Policies alone.** Whether a disabled or paused account is in the
    list is the caller's. Dormant mode, for paused `tor` accounts, is
    not part of this.
  - **No state.** The function says whether a helper is needed now. That
    one is started when the answer turns true and stopped when it turns
    false is the caller's.

- **Upgrade breakage**: none; no version changed.

- **Left unverified**: drawing the seeds, one for each account and each
  opening, and waiting as told; resolving the setting and passing it as
  `max_secs`; turning a failed `spawn` call into `SpawnFailed`, once and
  with the supervisor's clock; keeping the leases, writing their
  `add_client` lines when told and scheduling their gates when told;
  collecting every account's policy, and starting and stopping the
  supervisor by `helper_needed` (all EX-4, with the conversions around
  them); the `Debug` impls in `fmt.rs`. Nothing in a shell crate calls
  `delay_in`, `gate_open_delay`, `lease_admission` or `helper_needed`
  yet, and `kyubi-net` still feeds a failed spawn as
  `Exited { code: None, .. }`.

- **Notes**:
  - Public items and their signatures are in the task's report.
  - `HelperEvent` has a new variant. A search of the other crates found
    no `match` on it: `kyubi-net` builds four of the variants and reads
    none. No shell crate was built in this task, so that they still
    compile is not checked.
  - `LeaseAdmission` derives `Clone`, `Copy`, `PartialEq` and `Eq`, and
    its `Debug` is at the end of `fmt.rs`. The `Debug` of `HelperEvent`
    gained an arm in place. Neither holds an identifier.
  - Every new public spec function is `closed`, under rule 16 of Proof
    maintenance.
  - verification.md keeps property tests out of `kyubi-core`, and the
    brief asked for no edit to a shell crate, TODO.md or
    open-questions.md, so this task added no test. verification.md's
    table of property tests in the shell names what the new functions
    want tested, in `kyubi-net`.
  - These statements were left for the parent, since they describe the
    shell: the *Built* and *Not built* bullets of
    [The kyubi-tor helper](privacy-and-security.md#the-kyubi-tor-helper),
    which still say that a binary that cannot be started counts as an
    exit without a code by the supervisor's own reading and that
    `kyubi-core` has no timing schedule; the module documentation of
    `kyubi-net`'s `tor.rs`; and TODO.md's items on the helper and on the
    verified core.
  - Every cargo run used the worktree's own target directory, 638 MB at
    the end, the scratch program's build included. The disk had 9.9 GB
    free at the start and 8.8 GB at the end, with other agents building.
  - One shell command of the agent's hung in an interactive Python
    prompt, a slip in the command, before it had changed anything. It
    was stopped, the process list checked, and the step run again.

### 2026-12-02, Key-pool policy, verified

- **Component and properties**:
  [3. Key-pool policy](verification.md#3-key-pool-policy), a first
  attempt, in the new module `kyubi-core::key_pool`. Attempted: KS-17 to
  KS-29. Proved: KS-17 to KS-19 and KS-21 to KS-29 as the section stated
  them, and KS-20 in a corrected form. Not proved: KS-20 as the section
  stated it, which is false; its corrected form is proved. KS-0 to KS-16
  were D12's, superseded by D46, and were never attempted.

  One statement changed, and the parent may overrule it. KS-20 read:
  "Turning `enabled` off, signing an account out, locking it, or moving
  it to another profile never adds a candidate." Its last clause is
  false under the section's own model, in two ways: an account moved
  into the requester's profile becomes a candidate, by KS-17, and a
  requester that moves gets the accounts of the profile it moves to. It
  now reads: "Turning `enabled` off, signing an account out, locking it,
  or moving an account other than the requester to a profile the
  requester is not in never adds a candidate."
  `lemma_ks20_a_move_into_the_requesters_profile_adds` proves both
  counterexamples in a list of two accounts, so Verus refutes the old
  clause. The brief asked for a stop, or for a fix that only
  strengthens, where a property is wrong. This fix narrows the clause to
  what is true. The agent read that as the clause's intent, since the
  other three changes each make an account less available, went on, and
  reports it first.

  Added by the proof, each beside the statement it strengthens:
  - KS-22: the rule hides no more than it must
    (`lemma_ks22_hidden_only_when_the_requester_might_refuse`). A result
    that the decrypting account's client can return is shown exactly
    when no legacy flag would make the requester's requirement refuse
    what the decrypter's accepts.
  - KS-27: `retry_targets` returns each row once, in the order of
    `pending`.
  - KS-20: in a list that names no account twice, the account signed
    out, locked or moved away is itself no candidate afterwards.

  What carries each property. Each public function states its properties
  in its `ensures`, and the lemmas state them over the spec model:
  - KS-17: `candidates` ensures `candidate_list(f@, r@)`,
    `r@.to_iset() == candidate_set(f@)`, that `r@` contains an account
    exactly when it is a candidate, that it is empty with the pool off,
    and that it never holds the requester.
    `lemma_ks17_candidates_are_the_available_others_of_the_profile`
    states `is_candidate` in the open.
  - KS-18: `lemma_ks18_no_candidate_from_another_profile`; for permits,
    the last clause of
    `lemma_ks26_permit_names_two_accounts_of_one_profile`.
  - KS-19: `candidates` ensures `no_duplicates` and `listed_before` of
    every pair. `lemma_ks19_candidate_list_is_in_order_without_repeats`
    says what the order is, and
    `lemma_ks19_candidate_list_is_a_function_of_the_set_of_members` that
    two lists of facts with the same entries, in whatever order, have
    one candidate list. It rests on a private induction,
    `lemma_sorted_lists_of_one_set_are_equal`.
  - KS-20: `lemma_ks20_fewer_available_never_adds`, over the relation
    `no_more_available`;
    `lemma_ks20_off_signed_out_locked_or_moved_away_never_adds` for the
    four changes, each written out as an update of the list; and the
    counterexample lemma above.
  - KS-21: `permit`'s `ensures`.
  - KS-22: `show_pooled` ensures the rule, the rule over its arguments,
    and the implication for every legacy flag.
    `lemma_ks22_strict_trust_is_never_loosened`;
    `lemma_ks22_what_the_sdk_accepts`, which states the transcription as
    a table and that the accepted states nest along the safety order;
    and the exactness lemma.
  - KS-23: `lemma_ks23_trust_is_monotone` and `lemma_ks23_safety_order`.
  - KS-24: `needs_confirmation` and
    `lemma_ks24_confirmation_only_for_acting_on_a_pooled_row`.
  - KS-25: `download_plan`, `backup_fetch_allowed` and
    `lemma_ks25_no_pooled_attempt_fetches_from_a_backup`, which holds
    for every plan, a forged one too.
  - KS-26: the type invariant of `KeyPoolPermit` is `permit_ok` of its
    view and of the facts it was issued under, which it keeps as ghost
    state, as `AutomationPermit` keeps its question. `permit` ensures
    that those facts are `f@`. The three accessors state the invariant,
    and `lemma_ks26_permit_names_two_accounts_of_one_profile` says what
    it means.
  - KS-27: `retry_targets`' `ensures` and
    `lemma_ks27_retried_rows_are_the_pools_own`.
  - KS-28: no clause of its own. No public function has a `requires`,
    and Verus checks the rest; the candidate loop's termination is a
    four-part lexicographic measure.
  - KS-29: `pool_eligible` and
    `lemma_ks29_only_rows_that_lack_a_key_are_pooled`.

  What the unchecked sketch became. The section now shows the built
  signatures.
  - `PoolFacts` and `ProfileFacts` have private fields, a type invariant
    (no account listed twice) and a checked constructor, `new`, that
    returns `Err(FactsError::ListedTwice(acct))` otherwise. The sketch's
    plain structs left "the requester's profile" undefined for a list
    that names the requester twice. The agent first planned to keep
    plain structs and treat an account with differing entries as no
    candidate. The advisor pointed out that this breaks KS-20: signing a
    twice-listed requester out can make its entries agree and so add
    candidates. The checked constructor is its suggestion.
  - `AcctId` is new, in this module: the `acct-id`'s UUID as a `u128`.
    The sketch took it from "the storage module", which has none in the
    core. A profile is its name, a `String`, where the sketch had a
    `ProfileId`; a session ID is a `String`, where it had a `SessionId`
    that component 4 does not define. `RoomId` is component 4's.
  - `permit` takes the decrypter by value, since `AcctId` is `Copy`, and
    the room by value, since `RoomId` has no `Clone` and the permit
    keeps it.
  - `candidate_set` is an `ISet`, and the clause is
    `r@.to_iset() == candidate_set(f@)`.
  - `KeyPoolPermit` gained the ghost field.
  - `backup_fetch_allowed` takes the plan by value.
  - `retry_targets` takes `&[ReceivedKey]` where the sketch had a slice
    of pairs, and its `ensures` is stated over the texts of rooms and
    sessions, not over `==` on values that hold a `String`.

  The transcription. `sdk_accepts` was written from matrix-sdk-crypto
  0.20.0 in the cargo registry, `src/machine/mod.rs`, read on
  2026-12-02: the function `check_sender_trust_requirement` is lines
  2326 to 2404, and the arms transcribed are lines 2339 to 2342
  (`Verified` returns `Ok`), 2345 (`Untrusted`), 2347 to 2385
  (`CrossSignedOrLegacy`, with its match at 2369 to 2384) and 2390 to
  2397 (`CrossSigned`). verification.md cited L2326–2398, which stops at
  the end of the `ok` match; the last six lines turn `ok` into the
  result. Lines 2354 to 2358, which read the legacy flag off the
  session's `SenderData` (false for every variant but `DeviceInfo` and
  `UnknownDevice`), are not modelled: `legacy` is the flag they produce,
  and KS-22 holds for both values. `TrustRequirement` (`src/lib.rs`
  L137–151) has the three variants the model has, and
  `VerificationLevel` (matrix-sdk-common 0.20.0,
  `src/deserialized_responses.rs` L197–220) the five.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, as the verus-prover in a T3
  Code child task (Claude Code harness) in a git worktree. The agent
  definition names `xhigh`; the session shows a reasoning-effort setting
  of 80 and no level name. No switch of model. The harness's advisor
  tool, a reviewer model whose ID the session does not show, was called
  twice.
  - After the reading and before any code. It found the fault in the
    agent's plan for twice-listed accounts (above) and proposed the
    checked constructor. It said that KS-20's move clause is false in a
    second case, a requester that moves, which the agent had seen only
    in part, and to prove the corrected form and report it old and new
    without calling it verified as written. It asked that `permit`'s
    `ensures` tie the ghost facts to `f@`, that the permit's accessors
    carry the invariant, that KS-27 be stated over views, for one
    private candidate check shared by `permit` and `retry_targets`, and
    for a check of the claim that the UUID's number orders as its text
    does. All of it was followed.
  - At the end, before the report. It asked for no change to the code or
    the proofs, and found two statements of this entry that the agent's
    own later runs contradict. The entry said that the set clause of
    `candidates` takes a call to `to_set_ensures`, though the trim had
    removed that call; and it said "Not proved: none" of a property
    whose written form was refuted, not proved. Both are corrected. It
    also had the line range of the uuid source and verification.md's
    reason for the `ISet` corrected, had the scratch program run again
    on the final bytes, and asked for a search of the other documents
    for names of the old sketch. It listed what the report to the parent
    must carry: KS-20 old and new first, as not verified as written;
    that the new file is untracked; what the shell needs that this entry
    had not said, an accessor for the UUID's number and facts rebuilt
    for every ask; and the entries of TODO.md and open-questions.md that
    are the parent's to change.

- **Size**: 409 exec lines and 1,117 proof lines (245 spec, 872 proof),
  ratio 2.7, all in `key_pool.rs`, which has 2,110 lines with its
  comments. Before the trim it had 414 exec and 1,387 proof lines.
  Counted by the definition the first entry of 2026-11-29 gives. The
  script was written again, and before it was used it reproduced the
  earlier figures of `appearance.rs`, `capture.rs`, `dirs.rs`,
  `markers.rs`, `navigator.rs`, `timing.rs`, `egress/redirect.rs`,
  `network.rs` and `network/restart.rs` exactly. Its first version did
  not: it ended an item where its braces first balance, and a struct
  pattern in an `ensures` balances early. `fmt.rs` (139 lines added,
  outside `verus!`) and the lines of `lib.rs` are not counted. The
  section's estimate was 150 to 300 exec lines and 400 to 1,000 proof
  lines, so both figures are over it. The definition counts type
  definitions as exec, and the module defines 16 exec types. Of the 23
  lemmas, 19 are public and 13 have an empty body.

- **Effort**: one agent task on 2026-12-02, from about 15:15 to 16:50
  UTC. The start is an estimate: the first timestamp, 15:43, was taken
  after the reading and the baseline run. Other agents were building on
  the machine.
  - The baseline gate run in the fresh worktree: 1,783 verified, 0
    errors, in 3 minutes 51 seconds by cargo's clock, `vstd` built
    first.
  - The module was written in one go, about 2,300 lines with its
    comments, and took four focused runs to go through. The first
    stopped in rustc: `Set::new` returns an `Option` in the pinned
    `vstd` (below). The second gave 70 verified and 2 errors: the
    postcondition of the private `check_candidate`, and two assertions
    of the counterexample lemma. The third gave 71 and 1. The fourth,
    with the existential's witness named in `check_candidate`, gave 72
    verified, 0 errors. No public statement changed between the runs.
  - `cargo verus fmt`, clippy and rustdoc with warnings denied, and the
    erasure build passed on their first runs.
  - A scripted trim then took 19 runs. Each run removed one untested
    hint from every function that still had one, an outer
    `assert forall` block before the hints inside it, and kept the
    removal only if the function still verified. Of 151 hints (asserts,
    `assert forall` blocks and lemma calls), 59 stayed and 92 went: 66
    removed one at a time, and 26 inside a block that went whole. The
    lets and empty blocks left behind were taken out by hand and
    verified in one more run; none was needed.
  - The scratch program passed on its first run, and again after its
    retry cases were biased toward listed accounts (under
    *Spec review*).
  - The closing checks were run twice. The first pass had 60 plants, all
    rejected, and a gate run of 1,855 verified, 0 errors. Clippy then
    refused `candidates`: the tidying after the trim had left a `let`
    that was returned at once, which the first clippy run, made before
    the trim, could not have seen. The function now returns its `if`
    directly, and a private lemma that the trim had left without a
    caller was deleted. The plants, the gate and the other checks were
    then run again, and the figures here are the second pass's, on the
    final bytes.
  - Final gate run of `kyubi-core`, with `--no-cheating`,
    `-V check-api-safety` and `--check-toolchain`: 1,854 verified, 0
    errors, in 2 minutes 6 seconds by cargo's clock. The crate went from
    1,783 to 1,854 verified obligations. The format check, clippy and
    rustdoc with warnings denied and the erasure build passed on the
    same bytes. No function has a raised rlimit. `just verify` does not
    pass `--time`, so there is no solver total for it.
  - Verification of `key_pool`, by `--time-expanded` on a focused run of
    the final bytes with the API-safety check: 71 verified, 30.7 s in
    all, of which 0.8 s in the solver, and 2.38 million rlimit units.
    Before the trim the same run took 2.59 million. The costliest
    function is `lemma_sorted_lists_of_one_set_are_equal`, at 0.35
    million. One function costs more than it did with its hints,
    `lemma_ks20_off_signed_out_locked_or_moved_away_never_adds`, at 0.28
    million against 0.17; no hint went back for that.

- **Human help**: none. No person wrote or corrected a skeleton, an
  invariant or a lemma.

- **Unsupported features met**: nothing stopped the work. What a later
  prover may want to know:
  - **`Set` is finite in the pinned `vstd`, and `Set::new` returns an
    `Option`.** A set given by a predicate is an `ISet`, as `layout`
    already has it. `Seq::to_iset` is `to_set().to_iset()`, and `to_set`
    is closed. The first version called `to_set_ensures` to say that a
    sequence's set holds what the sequence contains. The trim removed
    both calls, so Verus has that fact without being asked.
  - **A lexicographic `decreases` works on a `while` loop.** The
    candidate loop lists four expressions: whether it is done, whether
    it has listed anything, and what is left of the last entry's `order`
    and of its account's number. Verus took it as written.
  - **A struct literal in an `ensures` can hide a witness.**
    `check_candidate` ensures
    `r == is_candidate(PoolModel { .. }, acct)`. The body had the term
    `pools_with(ms, requester, rp, j)`, yet Verus did not use it as the
    witness of the existential inside `is_candidate` until an assertion
    named `pools_with(f.members, f.requester, rp, j)` for the same
    literal `f`.
  - **Things that work and were not recorded before.** A `u128` field
    and its comparison in exec code.
    `r matches Err(FactsError::ListedTwice(acct)) ==> ..`, a pattern two
    constructors deep. A `String` field read in an `open` view as
    `self.profile@`. An `impl` block with an `open spec fn` on a ghost
    struct. `let (i, j) = choose|i: int, j: int| ..`. A struct update,
    `MemberModel { profile, ..entry }`, inside `Seq::update` in an
    `ensures`.
  - **`settings::seqs::str_eq` cannot be reached** from another module:
    `seqs` is private to `settings`. The module has its own `same_text`,
    the third copy of that loop in the crate, after `dirs::same_name`.
  - **Most of the hints were not needed.** The first version named a
    witness or an instance at nearly every step. Z3 found 92 of the 151
    itself, among them every use of "the list names no account twice" to
    identify two places of one account. What stayed are the witnesses of
    existentials (`pools_with`, `in_order`, `contains`), the instances
    of `Seq::push`, and the steps of the induction.
  - **An emptied `proof` block still counts as a statement for clippy.**
    `let r = ..; proof { .. } r` passes `let_and_return`, and the same
    code with the block deleted does not. Clippy has to run again after
    a trim.
  - **verusfmt still moves a comment that directly follows `ensures`**
    to column 0, as the first entry found. `retry_targets` states its
    first clause before any comment.

- **Trusted assumptions added**: none. `trusted.rs` is untouched and the
  new code has no `assume`, `admit` or `external_body`. The proofs lean
  on `vstd`'s specifications of `String::as_str`, `str::as_bytes`, slice
  `len` and indexing, `Vec::as_slice`, `Vec::push` and `Vec::len`, and
  on its lemma `encode_utf8_decode_utf8`.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared each spec function and each `ensures` with KS-17 to KS-29,
    with D46, and with *The local key pool* and
    *Backups and their download* in accounts-and-crypto.md;
  - read the sources the model leans on, in the registry: the SDK's
    check (above); `UnableToDecryptReason` in matrix-sdk-common 0.20.0
    (`src/deserialized_responses.rs` L1189–1235), whose
    `MissingMegolmSession` carries a withheld code that the design does
    not read; and uuid 1.29.3, the locked version, where `as_u128` is
    `u128::from_be_bytes` of the bytes (`src/lib.rs` L709–711), the
    hyphenated text writes those bytes in order as lower-case
    hexadecimal (`src/fmt.rs` L190–234) and `Ord` is derived over them.
    So the order of the numbers is the order of the `acct-id`s as text,
    and the order `kyubi_matrix::storage::AcctId` derives;
  - planted `assert(false)` on the formatted final source: at the end of
    each of the 23 lemmas, before each of the 6 `return`s, and before
    the tail expression of each of the 30 exec functions. Verus rejected
    all 59, at the 59 planted lines, and nothing else, in one run with
    `--multiple-errors 80`. The count of plants was checked against
    counts of the functions and the `return`s made apart from the
    script. The file was restored from a copy and compared byte for byte
    and by SHA-256, and the gate ran on it;
  - ran a scratch program outside the repository, not committed, against
    the erased build, built in the worktree's own target directory. For
    the candidates it runs 200,000 random lists of up to seven accounts,
    drawn from eight `acct-id`s whose order as numbers is decided in the
    low half, in the high half and in both, with four profile names, one
    outside ASCII and one empty, orders that tie, and a requester that
    is sometimes not listed. The 76,511 lists that name an account twice
    are each refused, with an account that is listed twice. For the
    other 123,489 the answer of `candidates` is that of a rule written
    again from accounts-and-crypto.md, a filter and a sort by `order`
    and `acct-id`; `permit` answers for each of the eight accounts
    exactly as that rule does, in 23,537 permits that name the
    requester, the decrypter and the room; a shuffled list gets the same
    answer; and a list with accounts signed out, locked or moved away at
    random, and the pool sometimes turned off, never has a candidate the
    first had not. For the retry it runs 100,000 cases with 348,884
    waiting rows, 4,886 of them asked again, against the design's
    sentence written again. For trust it runs all 54 triples against the
    design's prose rule and against the SDK's check written again from
    its comment's four rules: no shown result is one the requester's
    check refuses under either flag, and a result the decrypter can
    return is shown exactly when neither flag makes the requester the
    stricter. It runs the ten confirmations, the four backup answers and
    the four reasons, and prints the `Debug` output of a member, a row,
    a key, the facts and every permit, checking that none holds a
    profile name, a room ID or a session ID. Every check passed on the
    first run. That run asked only 1,490 rows again, so the retry cases
    were biased toward listed accounts and run again. It was run a third
    time on the final bytes, with the same figures.

  Readings and gaps, for the parent to record. On the facts:
  - **Checked, not plain.** A list that names an account twice gets no
    facts, so nobody is asked. The registry is keyed by `acct-id`, so
    the shell meets this only through a fault of its own.
  - **The requester's own state is not read.** A requester that is not
    signed in or not unlocked still has candidates. The section's model
    reads those two facts of a candidate alone, and the agent kept it.
  - **A profile is its name, compared byte for byte.** No case folding
    and no normalization: `default` and `Default` are two profiles.
  - **Every registered account, or the profile's alone.** An account of
    another profile changes no answer, so the shell may pass either
    list.
  - **Ties in `order`** are broken by the `acct-id`'s number. Two
    accounts never tie on both.

  On the permit:
  - **A room the core's parser refuses cannot be pooled.** `permit`
    takes a `kyubi_core::ids::RoomId`. The shell parses the room's ID
    for each permit; ID-4's limit of 255 bytes and the refusal of NUL
    apply.
  - **Per decrypter and room, not per row or session.** The shell's
    decrypt call takes it by value, so one permit is one attempt.
  - **It does not expire.** It records the facts it was issued under.
    Nothing proves that the shell uses it at once, and D46's properties
    have no counterpart of D12's `still_holds`.
  - **It does not read why the row failed.** Eligibility (KS-29) is a
    separate question that the shell asks first. A permit that took the
    reason would make "never pooled" a property of the token; KS-21 as
    written does not ask for it, so it was not done.

  On trust:
  - **`decrypter` is the requirement the decrypting account's client was
    built with.** KS-22 rests on that client having applied it. An
    account whose setting changed and whose client has not been rebuilt
    has two requirements, and the shell must pass the one in force.
  - **A state the decrypter's client would not have returned** still
    gets an answer by the rule, `true` when the decrypter is at least as
    strict as the requester. No such result exists to be shown.
  - **Conservative, as the design says.** A result from a laxer
    decrypter with `UnsignedDevice` or `NoDeviceInfo` is hidden from a
    `cross-signed-or-legacy` requester though its own client would
    accept a legacy session, because the flag is not in the result.
  - **`NoDeviceInfo` is `VerificationLevel::None` with either reason.**

  On confirmation, backups, retry and eligibility:
  - **Five actions.** `RowAction` has reply, quote, react, forward and
    read receipt. Editing, redacting, pinning or reporting a pooled row
    has no answer here; whether any of them asks is the owner's.
  - **`one_shot` is always true**, so the shell's branch for `false` is
    dead. A `DownloadPlan` has public fields, as the sketch has them; a
    forged one still never lets a pooled attempt fetch.
  - **`retry_targets` returns places, not permits.** The coordinator
    still takes a permit for each row it asks about.
  - **One `enabled`, for `received_by`'s profile.** A row of a requester
    in another profile is not returned whatever the flag says.
  - **Only keys.** A candidate that becomes available, or
    `key_pool.enabled` turning on, "retries every pending row of its
    profile" by the design. No function answers that; the shell can put
    each waiting row through `candidates` again, which decides nothing
    new. Nor does a function say whether a pooled row already shown may
    stay shown: the shell would ask `candidates` again and look for the
    decrypter.
  - **`MissingSession` whatever the withheld code.** The design names
    `MissingMegolmSession` as eligible and does not read its
    `withheld_code`. So a key that the sender withheld from this device,
    as from an unverified or blacklisted one, is pooled like any other
    missing key. That follows D46's reasoning, the user owns both
    accounts, but the owner has not been asked about it.

- **Upgrade breakage**: none; no version changed.

- **Left unverified**: building the facts from the registry, the actor
  states and the resolved setting; converting the UUID, the room ID, the
  SDK's `UnableToDecryptReason`, `VerificationState` and the two
  settings; asking `pool_eligible` first and the candidates in order;
  handing the permit to the decrypting actor, which decrypts in the
  permit's room and in no other; calling `get_encryption_info` before
  `decrypt_event`; showing or hiding as `show_pooled` says; asking for
  the confirmation; building the client by `download_plan` and fetching
  only when `backup_fetch_allowed` says so; subscribing to received keys
  and asking `retry_targets` (all EX-4, with the conversions around
  them); that `sdk_accepts` matches the SDK; the `Debug` and `Display`
  impls in `fmt.rs`. Nothing in a shell crate calls the module yet.

- **Notes**:
  - Public items and their signatures are in the task's report.
  - No shell crate was built in this task. The module is new and nothing
    imports it, so no other crate reads a type it could have changed;
    that rests on reading, not on a build.
  - `AcctId`, `FactsError`, `DownloadPlan` and the seven plain enums
    derive `Clone`, `Copy`, `PartialEq` and `Eq`. `PoolMember`,
    `PoolFacts`, `ProfileFacts`, `ReceivedKey` and `PendingRow` derive
    nothing, and neither does `KeyPoolPermit`. Their `Debug` impls, and
    `Display` for `FactsError`, are at the end of `fmt.rs`. An `acct-id`
    is written, as 32 hexadecimal digits. A profile name and a session
    ID are written as lengths, a room as component 4 writes it, by its
    length, and a permit shows its two accounts and nothing of its room.
  - Every public spec function is `closed`, under rule 16 of Proof
    maintenance, except the three that map a list of exec values to its
    models and `ProfileFactsModel::facts_for`, which the views and
    `ensures` clauses need unfolded.
  - verification.md's opening still says that every Verus block in it is
    quoted from upstream or is an unchecked sketch, and that no proof of
    a component exists. Section 3's block is now abridged from verified
    code. The task changed section 3 and its summary row and left the
    opening alone.
  - verification.md keeps property tests out of `kyubi-core`, and the
    brief asked for no edit to a shell crate, TODO.md or
    open-questions.md, so this task added no test. The table of property
    tests in the shell names what `kyubi-matrix` is to test.
  - accounts-and-crypto.md still cites L2326–2398 for the SDK's check,
    which is the function up to the end of its `ok` match, and
    `docs/implementation/matrix-sdk.md` names five of the module's
    functions as proposed. The task edited neither.
  - The prefix list and the module list of
    [implementation/verus.md](implementation/verus.md) already name
    `KS-` and `key_pool`.
  - Every cargo run used the worktree's own target directory, 693 MB
    after the scratch program's build. The disk had 9.7 GB free at the
    start and 8.8 GB at the end, with other agents building.
  - Two shell commands of the agent's hung, each a Python started with
    nothing but an empty standard input, which this harness's shell
    leaves waiting. Neither had changed anything. Each was stopped and
    the process list checked. The first was an edit given on standard
    input, which was then made another way; the second was a stray
    command after a script that had already stopped on its own
    assertion.

### 2026-12-02, Pending invites and verification actions, verified

- **Component and properties**: two new components,
  [24. Pending invites](verification.md#24-pending-invites) in the new
  module `kyubi-core::invite` and
  [25. Verification actions](verification.md#25-verification-actions) in
  the new module `kyubi-core::key_verification`. Attempted and proved:
  IV-1 to IV-10 and KV-1 to KV-8. Not proved: none. All eighteen are new
  property IDs, written by this task from the lists in its brief and
  sharpened where the reading called for it; what changed against the
  brief is listed below. Until this entry the account actor in
  `kyubi-matrix` made these decisions itself. `Actor::invite` and the
  arms of `Command::Invite`, `RetryInvite` and `InviteWithoutHistory`
  kept the failed invites and chose what to send, and the five
  verification commands went to the SDK unasked, which ignores a call
  its state does not take. The task edited no shell crate, so both still
  stand there until the parent wires the actor to the core.

  Pending invites. `step(&PendingInvites, InviteInput)` returns the next
  state and at most one `InviteAction`. Its `ensures` says that the
  answer is `spec_step`'s, and states over its arguments, one clause an
  input: what `UserInvite` gets while a key is left and when none is,
  what `UserRetry` and `UserWithoutHistory` get for a failed invite and
  for any other key, and what an `Outcome` gets for an invite in flight,
  sent or not, and for any other key. It also states that a `Send`
  answers only one of the three user inputs and names that input's
  invite, that a `Send` with `share` unset answers `UserWithoutHistory`
  for an invite that was failed, that the invite sent is in flight
  afterwards, that the counter never goes back and only `UserInvite`
  moves it, and that the state is well formed before and after. Over the
  spec model:
  - IV-1: `lemma_iv1_new_invite_shares`.
  - IV-2: `lemma_iv2_only_a_user_input_sends`.
  - IV-3: `lemma_iv3_choices_need_a_failed_invite`.
  - IV-4: `lemma_iv4_failed_outcome_keeps_the_invite`.
  - IV-5: `lemma_iv5_successful_outcome_removes_only_its_key`.
  - IV-6: `lemma_iv6_stray_outcome_does_nothing` and
    `lemma_iv6_outcome_is_taken_once`.
  - IV-7: `lemma_iv7_without_history_needs_the_choice`, for one step,
    and `lemma_iv7_without_history_follows_a_failed_outcome`, over a
    run, by induction in the private
    `lemma_iv7_failed_follows_a_failed_outcome`: an invite that is
    failed after a run from a state where it was not got there by a
    failed outcome, reported, with no action that concerns it since.
    `lemma_iv7_reported_failure_is_a_failed_outcome` says what the
    predicate of the run lemma, `spec_reported_failed_at`, means. The
    run lemma needs no well-formed state.
  - IV-8: `lemma_iv8_counter_never_goes_back`, for one step, and
    `lemma_iv8_key_is_never_reused`, over a run from a well-formed
    state, by induction in the private `lemma_iv8_targets_stay`: after a
    run, every invite an action of the run concerned has a key below the
    counter, and while it is pending it has that action's room and user.
  - IV-9: `lemma_iv9_other_invites_are_untouched` and
    `lemma_iv9_room_and_user_never_change`.
  - IV-10: `lemma_iv10_step_keeps_the_state_well_formed` and
    `lemma_iv10_run_keeps_the_state_well_formed`. `step`,
    `PendingInvites::empty`, `get` and `next_key` are public with no
    `requires`.

  What changed against the brief's sketch of `invite::step`:
  - **At most one action.** The brief had a list of actions. No step
    gets two, so the answer is an `Option`, and "at most one" is in the
    type.
  - **Two phases.** The brief's "pending" is two things here:
    *in flight*, from the `Send` to its `Outcome`, and *failed*, from a
    failed outcome to the user's choice. The state has to hold an invite
    while it is being sent, or it could not say of a failed outcome
    which room and user it was for. So the two choices act on a failed
    invite only, and an outcome on one in flight only: a choice made
    twice sends once, and an outcome that comes twice is reported once.
  - **`ReportFailed` carries the room and the user**, which the shell's
    `AccountEvent::InviteFailed` needs and the state would otherwise
    have to be asked for.
  - **`OutOfKeys`.** The key is a counter in the state, from 0. A new
    invite is refused, with this third action, once the counter has
    reached `u64::MAX`, so that key is never handed out and no `Send` is
    promised that cannot be made. The brief's "`UserInvite` always
    shares" is therefore "shares whenever it sends".
  - **Keys of rooms and users.** `room` and `user` are `u64`: the
    shell's interned `RoomKey` and `UserKey`.

  Verification actions. `flow_step(request, sas)` says where a flow
  stands from the two states the SDK keeps for it, `allowed(step)`
  returns the set of actions the step takes as five flags, and
  `permits(step, action)` is one flag of it. `allowed` and `permits`
  state the table over their arguments, one equivalence an action;
  `flow_step` states when the answer ends the flow, that the request
  decides while there is no SAS, and when the answer is `Emoji` with the
  emoji shown. Over the spec model:
  - KV-1: `lemma_kv1_the_table`, the twelve rows.
  - KV-2: `lemma_kv2_confirm_only_over_shown_emoji`.
  - KV-3: `lemma_kv3_nothing_after_the_end`.
  - KV-4: `lemma_kv4_cancel_until_the_end`.
  - KV-5: `lemma_kv5_one_way_forward`.
  - KV-6: no lemma. `permits` ensures both `spec_allows(step, action)`
    and that it is the flag of `spec_allowed(step)`, and the three
    functions are public with no `requires`.
  - KV-7: `lemma_kv7_either_end_ends_the_flow` and
    `lemma_kv7_the_sas_counts_once_there_is_one`.
  - KV-8: `lemma_kv8_confirm_needs_exchanged_keys_and_emoji`.

  What changed against the brief's list of steps. The brief had six:
  Requested, Ready, SasStarted, Emoji, Done, Cancelled, and asked that
  the list be checked against the SDK's flow in the locked source and
  corrected if it did not match. It did not:
  - **Twelve steps.** matrix-sdk 0.20.0 has six public request states
    and seven public SAS states, sharing `Cancelled`. The brief's list
    left out the request's `Created` (this side asked), a request that
    moved to a method without a SAS (`OtherMethod` here), and four SAS
    states: `Created` (this side started and waits), `Accepted` (the
    keys are being exchanged), `Confirmed` (this side confirmed and
    waits) and `Done`. Each of the first five takes `Cancel` alone, and
    `SasDone` nothing. The shell's own `VerificationStep` has ten of the
    twelve; it shows nothing for `Created` and for a method without a
    SAS.
  - **`Confirm` needs the emoji shown.** The SDK's `KeysExchanged`
    carries `emojis: Option<..>`, and the shell turns `None` into an
    empty list. `Emoji` therefore carries `shown`, and `Confirm` is
    allowed only when it is set. The brief's "Emoji → {Confirm, Cancel}"
    holds for shown emoji.
  - **Two states, merged in the core.** The actor holds a request and,
    later, a SAS, each with its own state. Which of the two counts is a
    choice, so `flow_step` makes it and the actor passes both raw
    (KV-7). The brief's `allowed(step)` is unchanged in shape.
  - **`permits`** was added for the actor, and `ActionSet::has` and
    `is_empty` for the panel.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, as the verus-prover in a T3
  Code child task (Claude Code harness) in a git worktree. The agent
  definition names `xhigh`; the session does not show the effort level
  it ran at. No switch of model. The harness's advisor tool, a reviewer
  model whose ID the session does not show, was called twice.
  - After the reading and before any code. It accepted the plan: two new
    components, a counter for the keys, two phases, the step list
    widened to the SDK's public states, and `Confirm` only over shown
    emoji. It added: a map from key to invite as the model, so that
    "only that key changes" is one equality; `step` on a borrowed state,
    as `restart_step` has it; the three cases the brief did not name
    pinned in the `ensures` (a choice for an invite in flight, an
    outcome for one that is not, an exhausted counter with an action of
    its own); the two run-level properties proved over a run, with a
    skeleton of the invariant; the room in `ReportFailed`; the merge of
    the two states either in the core or listed as not proved; and the
    baseline gate before any edit, one cargo command at a time. It was
    followed, with one exception: the format check of the clean tree it
    asked for before any edit was not run. The first format run came
    after the two files were added, and changed only those two. The
    invariant it sketched has three parts. The first two are the ones
    `lemma_iv8_targets_stay` proves. The third, that a failed invite's
    last event was its failed outcome, is `failed_since`.
  - At the end, before the report. It asked for no change to the sources
    and no further gate run, and had this entry and §25 corrected where
    they said more than had been checked. The cause of the ninth round's
    failure is an inference and is now marked so, as is the reading that
    a module's functions share a solver. Its own earlier point, that the
    SDK still cancels a request whose SAS has finished, rested on
    `InnerRequest::cancel` alone; `machine.rs` was then read, and the
    reading is corrected under *Spec review*. That `start_sas` acts on a
    `Transitioned` request had been read from a signature; its body was
    then read, and says so. The entry also said that both modules were
    written during the baseline run, and it was one. It listed what the
    report to the parent must carry: the checks that were not run, the
    wiring the parent could miss, and the choices that are the owner's.

- **Size**: 358 exec lines and 1,008 proof lines (241 spec, 767 proof),
  ratio 2.8. `invite.rs` has 236 exec, 162 spec and 595 proof lines, and
  `key_verification.rs` 122, 79 and 172. Counted by the definition the
  first entry of 2026-11-29 gives. The script was written again, and
  before it was used it reproduced the earlier figures of
  `appearance.rs`, `capture.rs`, `timing.rs`, `egress/redirect.rs` and
  `network/restart.rs` exactly. `fmt.rs` (138 lines added, outside
  `verus!`) and the four lines of `lib.rs` are not counted. Of the 23
  lemmas of `invite.rs`, 14 have an empty body, and of the 8 of
  `key_verification.rs`, 7. The `ensures` of `step` is 108 lines.

- **Effort**: one agent task on 2026-12-02, from about 16:15 to 18:50
  UTC. The start is an estimate: the first timestamp, 16:43, was taken
  after the reading. The parent and other agents were at work on the
  machine, and a second prover was writing `key_pool` in another
  worktree.
  - The baseline gate run in the fresh worktree: 1,783 verified, 0
    errors, in 3 minutes 52 seconds by cargo's clock, `vstd` built
    first. `invite.rs` was written during it, and `key_verification.rs`
    right after.
  - The first focused run did not compile: `Map::new` takes a `Set` at
    this pin, and the model was written from memory with a predicate
    (under *Unsupported features met*). With `IMap` in its place the
    second run gave 63 verified, 0 errors. No proof needed a second
    attempt.
  - The trim. A script took one hint out of every function in each round
    and kept a removal where the function still verified: 81 hints in 9
    rounds, 34 removed, 39 needed, 8 gone with a block that went. Three
    shells the rounds left behind, ghost `let`s and empty `if`s, went in
    one more run. Two lemmas that nothing called any more,
    `lemma_map_at` and `lemma_view_is_ok`, were deleted, and a third
    that never was called before that.
  - In the ninth round
    `lemma_iv7_without_history_follows_a_failed_outcome` exceeded its
    resource limit, though no hint of its own was out in that round and
    it had passed in the two rounds before. The cause was not profiled
    and the failure was not reproduced. What the agent inferred: its
    `ensures` held an `exists` whose trigger was `inputs[i]`, and the
    instance for one index unfolds the run up to that index, which names
    the input before it, which is the trigger again. The lemma was
    restated over a named predicate, `spec_reported_failed_at`, as the
    trigger, with `lemma_iv7_reported_failure_is_a_failed_outcome` to
    say what the predicate means. It cost about 0.2 million units before
    and after, so the cost shows nothing either way; the failure was not
    seen again in the forty or so runs that followed. Its two new hints
    were tested by hand and both are needed.
  - Per-function costs were then measured. `lemma_iv8_targets_stay` took
    0.63 million rlimit units before the trim and 0.84, 0.87 and 1.42
    million after it, on runs between which its own text did not change.
    Its case analysis moved into two private one-step lemmas,
    `lemma_iv8_step_keeps_a_target` and
    `lemma_iv8_step_sets_its_target`, and the run lemma then took under
    0.1 million. A second round of the trim over the reworked lemmas (16
    hints, 9 rounds) found that it passes without the calls to them.
    They stay, for the cost, and a comment at the run lemma says so:
    they are the two hints of this entry that are kept though the proof
    passes without them. The same was tried for
    `lemma_iv7_failed_follows_a_failed_outcome`, with a one-step lemma,
    and for `lemma_map_remove`, with one assert put back. Neither moved
    the cost beyond what the solver's seed moves it (0.56 to 1.03
    million with, 0.69 to 0.94 without, for the first), so both went out
    again, as the trim's rule says.
  - Dropping `invites_ok(s)` from the two IV-7 run lemmas was tried
    last, since their proofs had stopped using it, and they verify
    without it. So IV-7 holds over a run from any state.
  - Clippy, with warnings denied, refused three things on its first run:
    a `match` it wanted as `Option::map`, which got the `#[expect]` the
    crate uses where a closure would need a contract of its own, and
    `&self` on the five-byte `ActionSet`, which became `self` in `has`
    and `is_empty`. Rustdoc and the erasure build passed on their first
    runs.
  - The plants and the gate were run six times, after each change to the
    sources that followed the first trim. Figures below are the last
    runs'.
  - Final gate run of `kyubi-core`, with `--no-cheating`,
    `-V check-api-safety` and `--check-toolchain`: 1,846 verified, 0
    errors, in 2 minutes 40 seconds by cargo's clock. The crate went
    from 1,783 to 1,846 verified obligations. The format check, clippy
    and rustdoc with warnings denied and the erasure build passed on the
    same bytes. No function has a raised rlimit. `just verify` does not
    pass `--time`, so there is no solver total for it.
  - Verification of `invite` and `key_verification`, by
    `--time-expanded` on a focused run of the final bytes with the
    API-safety check: 63 verified, 42.7 s in all, of which 1.3 s in the
    solver, and 3.70 million rlimit units. The costliest function is
    `lemma_map_remove`, at 0.94 million. Under four other solver seeds
    (`--smt-option smt.random_seed`, 1 to 4) all verify, and the
    costliest function takes between 0.91 and 1.05 million.

- **Human help**: none. No person wrote or corrected a skeleton, an
  invariant or a lemma. The advisor's sketch of the run invariant is
  under *Model and effort*.

- **Unsupported features met**: nothing stopped the work. What a later
  prover may want to know:
  - **`Map` is finite at this pin.** `Map::new` takes a `Set<K>` and a
    function, and `Set::new` returns an `Option`, `Some` for a finite
    set. A map from a predicate is `IMap::new(|k| .., |k| ..)`, which is
    what `layout` uses. The model here is an `IMap`.
  - **A trigger that names the run's own input may make a loop.** See
    the ninth round above, where this is inferred and not shown. A named
    predicate is the safer trigger for an `exists` over the inputs of a
    run than `inputs[i]`.
  - **A function's cost depends on its neighbours.** One lemma, byte for
    byte, took 0.56 and then 1.01 million units when two unused lemmas
    elsewhere in the file were deleted, and a lemma exceeded its limit
    in a run where another function failed. That a module's functions
    are checked in one solver process is the agent's reading of this,
    not something it looked up. A cost is a range, and a trim is judged
    against the range.
  - **`cargo` goes by modification times.** A source restored by a copy
    keeps the copy's older time, and cargo then takes the last build, of
    other bytes, as fresh: a run that follows prints no result, as
    gotcha 10 of the companion says of an unchanged tree. Every restore
    here is followed by a touch.
  - **A trim leaves shells.** Taking the asserts out of a branch leaves
    `if c { }` and `let i = ..;` behind, which the rounds do not see as
    hints. The diff against the untrimmed file shows them.
  - **Things that work and were not recorded before.**
    `x matches Some(InviteAction::Send { key, share, .. }) ==> ..` in an
    `ensures`, with `..` in the pattern. A `match` on the input inside a
    lemma's `ensures`. `#[expect(clippy::manual_map, ..)]` on a method
    inside `verus!`. `matches!(step, FlowStep::Emoji { shown: true })`
    and a `matches!` with three alternatives in exec code, both under
    the API-safety check. A `self` receiver by value on a `Copy` struct.
    `--smt-option smt.random_seed=N` on a focused run.
  - **Removing an entry from a `Vec`** is a loop that pushes the others,
    since `Vec::remove` has a `requires` (gotcha 9). Its invariant is
    stated entry by entry, and `Seq::remove` and `Seq::update` then
    follow without a hint.

- **Trusted assumptions added**: none. `trusted.rs` is untouched and the
  new code has no `assume`, `admit` or `external_body`. The proofs lean
  on `vstd`'s specifications of `Vec::new`, `Vec::push`,
  `Vec::as_slice`, slice `len` and indexing, and on its `IMap` and `Seq`
  lemmas.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared each spec function and each `ensures` with D46, with Q70's
    answer and the section *When the history share fails (Q70)* of
    accounts-and-crypto.md, with its *Verification* section, and with
    the actor as it stands: `Actor::invite`, the three invite arms, the
    five verification arms, and `watch_flow`, `request_step` and
    `sas_step` in `crypto.rs`;
  - read the SDK's flow in the registry, at matrix-sdk 0.20.0 and
    matrix-sdk-crypto 0.20.0: `VerificationRequestState` and
    `InnerRequest`'s `accept`, `cancel` and `receive_done`,
    `cancel_with_code` of the request, which also cancels the flow's
    SAS, `SasState` and its conversion from `InnerSas`, and `InnerSas`'s
    `accept`, `confirm` and `cancel`. verification.md, §25, lists what
    each call does. Two things were read only after the advisor's last
    call, and neither changed a statement of the core: the body of
    `VerificationRequest::start_sas`, which acts on a request that is
    `Ready` or `Transitioned` and on no other, as the table and the
    scratch program had taken from its signature; and the `Done` arm of
    `VerificationMachine`'s event handler in `machine.rs`, which marks
    the request done first and its SAS second;
  - planted `assert(false)` in both files, on the formatted final
    sources: at the end of each of the 31 lemmas, before each of the 2
    `return`s, and before the tail expression of each of the 17 exec
    functions. Verus rejected all 50, at the 50 planted lines, and
    nothing else, in one run with `--multiple-errors 200`. The count of
    plants was checked against a count of the functions made apart from
    the script. The files were restored from copies and compared byte
    for byte and by SHA-256, and the gate ran on them;
  - ran a scratch program outside the repository, not committed, against
    the erased build. For the invites it runs 4,800,000 random steps in
    46,000 runs against a model written again from the prose, which
    keeps a hash map and a counter: three in ten steps are new invites,
    the others retries, invites without history, outcomes of sends that
    are owed, and stray outcomes for any key. After every step it
    compares the action and, through `get`, every key within reach of
    the counter. From the actions alone it checks that a key's first
    `Send` shares and answers `UserInvite`, that every later `Send`
    follows a report of that key and answers the matching choice, that a
    key keeps its room and user, and that no key is reported twice in a
    row. The runs saw 1,662,930 sends, 111,093 of them without history,
    and 660,306 reports. 14 fixed cases are read off the design text.
    For the verification actions it checks all 13 steps against the
    table written again, with `permits`, `has` and `is_empty`, and all
    54 pairs of a request state and a SAS state against the merge
    written again. For every pair the SDK can be in it checks that each
    action kyubi allows is one the SDK's call acts on, from the reading
    above; the 30 places where the SDK would act and kyubi does not are
    each one of the three narrowings §25 names. It also prints the new
    `Debug` output. Every check passed on the first run.

  `OutOfKeys` is not reached by the scratch program, which cannot build
  a state with a high counter. It rests on the proof alone.

  Readings and gaps, for the parent to record. On the invites:
  - **One error for two failures.** `ok: false` is whatever made the
    send fail. matrix-sdk 0.20 reports the share and the invite request
    as one error, so an invite whose request failed after its share went
    through is also offered "without history", and a retry shares again.
  - **Nothing drops a failed invite.** It waits for one of the two
    choices for as long as the actor lives. Q70's answer names two
    actions and no third.
  - **No input for a send that cannot start.** When the room of a `Send`
    is not known to the account any more, the shell feeds
    `Outcome { ok: false }`, and the invite stays, failed.
  - **Two invites of one user to one room are two invites**, with two
    keys, whether or not the first has ended.
  - **No limit on pending invites.** The state grows by one entry an
    invite that has not been sent, and each step copies it.
  - **No capability token.** `Send` is plain data. The shell's function
    for the invite request alone takes no permit, so nothing but review
    and the actor test keeps it behind a `Send` with `share` unset.
  - **The counter is the core's.** The actor's own `next_key`, shared
    with the flow keys, is no longer where an `InviteKey` comes from.

  On the verification actions:
  - **Nothing after either end, whether or not the SDK gets there.** The
    actor's `CancelVerification` calls `request.cancel()`, which at
    matrix-sdk 0.20 acts on every request that is still `Transitioned`,
    whatever its SAS says, and sends a cancellation. Whether a finished
    SAS can stand beside such a request for longer than a moment was not
    established. On the other side's `done` event the SDK marks the
    request done before its SAS, in one handler, so for a flow that
    began with a request the pair was not found to last; a SAS that
    finishes without a `done` event is the SDK's older flow without a
    request, which kyubi does not start. KV-7 ends the flow at either
    end and does not rest on the answer.
  - **A SAS beside a request that has not moved to one** is no pair the
    SDK produces. `flow_step` lets the SAS count.
  - **`OtherMethod` is reachable in type only.** The workspace turns the
    `qrcode` feature on, so `Verification::QrV1` exists, and
    `watch_flow` sends nothing for it. kyubi shows no QR code, so the
    other side has nothing to scan.
  - **No action for "they do not match".** The SDK has `mismatch()`,
    which cancels with its own code. The table has `Cancel`.
  - **Decimals.** When the two devices agree on decimals alone, the SDK
    gives no emoji, and kyubi can only cancel.
  - **The step the panel shows and the step the actor checks** can
    differ for a moment: the panel holds the last one streamed, and the
    actor reads the SDK's states when the command comes.

- **Upgrade breakage**: none; no version changed.

- **Left unverified**: feeding the user inputs only for the user's
  commands and one `Outcome` for each `Send`; carrying out a `Send` by
  the SDK's invite or by the invite request alone, as `share` says;
  showing `ReportFailed` with its two actions; interning rooms and
  users; converting the SDK's two states one to one and setting `emoji`
  from `SasVerification::emoji()`; asking `permits` before every call
  into a request or a SAS, and drawing the panel from `allowed` (all
  EX-4, with the conversions around them); the `Debug` impls in
  `fmt.rs`. Nothing in a shell crate calls `step`, `flow_step`,
  `allowed` or `permits` yet.

- **Notes**:
  - Public items and their signatures are in the task's report, with
    what the actor passes to each function and does with each answer.
  - Every type derives `Clone`, `Copy`, `PartialEq` and `Eq`, except
    `PendingInvites`, which holds a `Vec` and is copied only by `step`.
    Their `Debug` impls are at the end of `fmt.rs`. None holds a Matrix
    identifier: a room and a user are interned keys.
  - Every public spec function is `closed`, under rule 16 of Proof
    maintenance, except `only`, which names five flags and is open so
    that KV-1's rows read as the table.
  - The module is `key_verification`, after Matrix's name for the
    feature, since "verification" alone means Verus in this repository.
  - Neither decision was listed under *Decisions without a section yet*,
    so that list is unchanged. Its entry on cross-verifying own accounts
    is another decision.
  - verification.md keeps property tests out of `kyubi-core`, and the
    brief asked for no edit to a shell crate, TODO.md or
    open-questions.md, so this task added no test. The table of property
    tests in the shell has a row for each component.
  - Left for the parent, since they describe the shell: the *Built*
    paragraphs of *Verification* and of Q70 in accounts-and-crypto.md
    and open-questions.md, which say that the actor keeps the failed
    invites and that every verification step needs the user's command,
    without the core; TODO.md's items on the verification panel and the
    failed-invite notice; the sentence of `lib.rs`'s crate documentation
    that lists the components, which another task was editing; and the
    Contents list of verification.md, which stops at component 19.
  - Not run by this task: `just reuse`, `just deny`, `just test` and
    `just md-check` as recipes, and clippy and rustdoc on the whole
    workspace. Clippy, rustdoc and the erasure build ran on `kyubi-core`
    alone, with warnings denied, and rumdl on the three Markdown files
    changed. No shell crate was built; the change adds two modules and
    changes no existing item.
  - Every cargo run used the worktree's own target directory, 655 MB at
    the end, the scratch program's release build included. The disk had
    8.2 GB free at the start and 7.6 GB at the end, with other agents
    building.
  - One shell command of the agent's hung in an interactive Python
    prompt, an empty here-document left in the command, before it had
    changed anything. It was stopped, the process list checked, and the
    step run again from files.

### 2026-12-02, Key-pool policy (the coordinator's decisions), verified

- **Component and properties**:
  [3. Key-pool policy](verification.md#3-key-pool-policy), a second
  attempt, which adds to the module of the entry
  [Key-pool policy](#2026-12-02-key-pool-policy-verified) of the same
  day. Attempted and proved: KS-30 to KS-36. Not proved: none. KS-17 to
  KS-29 are unchanged: no public `spec fn`, `requires` or `ensures` of
  theirs was touched. One private helper that KS-19 rests on was:
  `lemma_sorted_lists_of_one_set_are_equal` is now stated over any type
  `T` where it was over `AcctId`, and its `requires` and `ensures` read
  as before with `T` for `AcctId`. All seven are new property IDs,
  written by this task from seven statements in its brief. Three are
  sharper than the brief's statement (KS-30, KS-31 and KS-33), one
  settles a question the brief left open (KS-34), and one adds a clause
  (KS-36). What changed is listed below, and the parent may overrule it.

  Until this entry the coordinator in `kyubi-matrix/src/key_pool.rs`
  (commit `f9273d9`), the account actor and `kyubi-ui` made these seven
  choices in shell code. The task edited no shell crate, so they still
  stand there until the parent has the shell wired to the core. Two of
  them stand there against the properties: the coordinator keeps a row
  the account has since decrypted itself among the waiting rows, and it
  counts an actor whose token the server rejected as signed in.

  What carries each property. Each public function states its property
  in its `ensures`, and the lemmas state it over the spec model:
  - KS-30, ask once: `SeenRows::sight` ensures that the answer is `true`
    exactly when the row was not seen before, that the row is seen
    afterwards, and that the list is otherwise unchanged.
    `lemma_ks30_a_sight_takes_up_an_unseen_row` says what one sight
    means, `lemma_ks30_the_rows_seen_are_the_rows_of_the_sights` that
    the rows seen after a run are the rows of its sights, each once, by
    induction over the run, and
    `lemma_ks30_a_row_is_taken_up_at_its_first_sight_alone` that a sight
    takes its row up exactly when no earlier sight showed that row, that
    no later sight of the row is taken up, and that every row shown is
    taken up at one sight.
  - KS-31, ask everything again: `retry_all` ensures that the answer
    holds exactly the rows whose requester has the account as a
    candidate, that these are the rows `retried` names for `keys_of` the
    rows, and that the answer is increasing.
    `lemma_ks31_with_every_key_a_row_is_asked_exactly_of_a_candidate`
    says what the two spec functions mean, and
    `lemma_ks31_asking_everything_again_is_a_retry_with_every_key` that
    an answer of `retry_all` and an answer of `retry_targets`, for keys
    among which every waiting row's room and session are, are one list.
  - KS-32, drop a result: `keeps_result` ensures `is_candidate(f@, by)`,
    the clause `permit` has for issuing.
    `lemma_ks32_a_result_stays_exactly_while_its_decrypter_is_a_candidate`
    lists when no result stays.
  - KS-33, a row waits exactly while nothing shows it: `row_standing`,
    `row_pending` and `row_provenance`, each over the two facts, and
    `lemma_ks33_a_row_waits_exactly_while_nothing_shows_it`, which also
    ties the provenance to KS-24's confirmation.
  - KS-34, unset means off: `pool_enabled` and
    `lemma_ks34_the_pool_is_on_only_for_a_value_read_as_true`, which
    adds that no account is a candidate while the read is not
    `Value(true)`.
  - KS-35, selectable rows: `selectable` and
    `lemma_ks35_the_selection_rests_on_messages_and_undecryptable_rows`.
  - KS-36, signed in: `availability`, `PoolMember::new` and
    `lemma_ks36_only_the_account_of_a_running_actor_is_a_candidate`,
    which states both sides: never a candidate for a rejected token or
    no actor, and for a running actor exactly KS-17's other conditions.
  - KS-28, totality: no clause of its own. None of the twelve new public
    functions has a `requires`.

  What changed against the brief's statements:
  - **KS-30 is "taken up", not "asked".** The brief had "a row is asked
    when first seen in a run, and again only when `retry_targets` names
    it". Under the code a first sight is not always an ask: the asker
    marks the row seen, then reads from the account's event cache why it
    failed, and asks only for a row the pool takes (KS-29). A row that
    was not taken at its first sight is not looked at again in the run.
    And a row is asked again by three routes: `retry_targets`,
    `retry_all` and a dropped result.
  - **KS-31 holds for more key lists than the one the brief names.** The
    brief had "equals `retry_targets` called with every pending row's
    (room, session)". The coordinator's list repeats a session that two
    rows share, so the lemma is stated for any keys among which every
    row's room and session are.
  - **KS-33 takes two facts, not a standing.** The brief had "a row is
    pending exactly when it is not shown (from its own decryption or a
    pooled one)". The advisor pointed out that choosing the account's
    own decryption over the pool's result is itself the decision, and
    that the shell makes it in three places: where `rows.rs` converts a
    row, where the actor asks `needs_confirmation`, and where the
    timeline panel does. So the core takes whether the account's own
    client holds the row as undecryptable and what the pool holds, and
    `row_standing` and `row_provenance` were added beside `row_pending`.
  - **KS-34 is settled as fail closed, and it agrees with D46.** The
    brief asked which case the shell's "unset" is. It is not "never
    written": the window resolves `key_pool.enabled` through the
    settings store, whose group defaults to `true`
    (`kyubi-settings/src/groups.rs`, `impl Default for KeyPool`), and
    tells the pool the result. The pool's map has no entry for a profile
    only until the window has told it, and the window tells it `false`
    when the read fails. So "unset" is "not read yet" or "read failed",
    and off is right for both: the value may be `false`, or locked to
    `false` by a policy file, and a pool that ran on the default
    meanwhile would overrule it. When the read arrives as `true`, the
    waiting rows are asked again, so nothing is lost. `EnabledRead` has
    three cases where the brief's question had two.
  - **KS-36 has a positive side.** The brief asked for "a rejected-token
    account is never a candidate". A mapping that makes every account
    unavailable satisfies that, so the lemma also says when a running
    actor's account is a candidate, and `availability` ensures both
    flags for `Running`.

  KS-32 and KS-35 are the brief's statements.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, as the verus-prover in a T3
  Code child task (Claude Code harness) in a git worktree. The agent
  definition names `xhigh`; the session shows a reasoning-effort setting
  of 80 and no level name. No switch of model. The harness's advisor
  tool, a reviewer model whose ID the session does not show, was called
  twice.
  - After the reading and before any code. It accepted the plan (seven
    properties in `key_pool`, a seen-set with a step, small functions
    for the rest) and changed it in five places. KS-30 was to be stated
    as "taken up", since the shell marks a row seen before it knows
    whether the pool takes it. KS-31's equality was to hold for any key
    list that holds the rows' keys. KS-33 was to take raw facts and not
    a standing the shell had chosen (above). KS-34's `Unresolved` folds
    two cases, and the agent was to check that only tests run without a
    settings store. KS-36 needed its positive side. It also had the
    agent read `invite.rs` and the last ledger entry before choosing the
    shape of the seen-set's step, check the registered default of
    `key_pool.enabled` in the source and not in a search hit, start the
    baseline gate before any edit, run cargo for `kyubi-core` alone, and
    fix the doc comment of `PendingRow`, which said that nothing had
    decrypted a waiting row though a hidden row was decrypted and still
    waits. All of it was followed.
  - At the end, before the report. It asked for no change to the sources
    and no further gate run, and had this entry corrected where it said
    more than was measured. The entry had "three are sharper" above five
    changes. It said that nothing of KS-17 to KS-29 was touched, though
    a private lemma's `requires` had been retyped. It gave a cost of
    `candidates` "under five seeds" for the proof before its change,
    which was measured under four. It gave two inferences as
    observations: that another agent was building, and why the first
    entry's plants had not shown the weakness of `candidates`. It did
    not say that the agent's first edits fell inside the baseline run.
    And it pointed out that the stray failure cuts both ways: a hint
    that a round found needed may have been blamed for another
    function's failure, which the trim's paragraph now says, with the
    count. It listed what the report to the parent must carry: the
    changes that go beyond the brief first, the three notes the pool
    does not get today, the checks that were not run, and the places in
    other files that still say KS-29.

- **Size**: this entry adds 154 exec lines and 501 proof lines (82 spec,
  419 proof), ratio 3.3, to `key_pool.rs`, which now has 563 exec, 327
  spec and 1,291 proof lines in 3,066 lines with its comments. Counted
  by the definition the first entry of 2026-11-29 gives. The script was
  written again, and before it was used it reproduced the earlier
  figures of `key_pool.rs` at its last commit, `invite.rs`,
  `key_verification.rs`, `appearance.rs`, `capture.rs`, `navigator.rs`
  and `timing.rs` exactly. Its first version did not: it counted the
  `#[verifier::type_invariant]` line above a spec function as exec,
  which put `key_pool.rs` three lines and `invite.rs` one line off.
  `fmt.rs` (54 lines added, outside `verus!`) is not counted. Of the 13
  new lemmas, 10 are public and 4 have an empty body.

- **Effort**: one agent task on 2026-12-02, from about 20:55 to 22:20
  UTC. The start is an estimate: the first timestamp, 21:16, was taken
  after the reading. The brief said another agent was at work in the
  shared tree; this session saw nothing of it. The disk was nearly full.
  - The baseline gate run in the fresh worktree, from 21:16:47 to
    21:23:11: 1,917 verified, 0 errors, in 6 minutes 17 seconds by
    cargo's clock, `vstd` built first. That is the 1,783 both earlier
    entries of this day started from, with their 71 and 63. The agent
    did not wait for it: its first edits to `key_pool.rs`, two to the
    module's doc comment, may have come before the run compiled the
    crate. Anything later could not have, since the run compiled, and
    the next edits named types that did not exist yet.
  - The seven functions, their types, the spec model and the lemmas were
    written in one go, about 1,000 lines with their comments. The first
    focused run gave 106 verified, 0 errors, where the module had 71. No
    proof needed a second attempt.
  - `cargo verus fmt` broke one clause badly: an `exists` in parentheses
    after `&&` came out with its binder on three lines. The clause was
    restated as an implication to a `forall`, which says the same.
    Clippy and rustdoc with warnings denied and the erasure build passed
    on their first runs.
  - The trim took nine rounds and two more runs. Each round removed one
    untested hint from every new function that still had one, an outer
    `assert forall` block before the hints inside it, and kept the
    removal only where the function still verified. Of 35 hints
    (asserts, `assert forall` blocks and lemma calls), 26 stayed and 9
    went: 7 removed one at a time and 2 inside a block that went whole.
    Three shells left behind, two `if`s that held only a `choose` and a
    `let` that was returned at once, were taken out by hand and verified
    in the next run. A verdict of "needed" is certain only where the
    hint's function was the first in the file to fail in its run, since
    a failure can make a later function fail (below). That holds for 8
    of the 26. The other 18 were judged in runs where a function before
    theirs failed too, so a hint among them may be kept without need.
    None was tested again. What speaks against it: in the second run of
    the plants, 29 of the module's 106 obligations failed, each one with
    a plant in it, and the other 77 verified.
  - In the first two rounds `candidates`, a function of the first entry
    that no round touched, was reported as failing three of its
    postconditions. It happened again in the first run of the plants.
    See *Unsupported features met* for what was found; `candidates` now
    names a witness it had left to the solver, in a proof block, with a
    comment that says why. No statement of it changed.
  - The plants were run twice, before and after that change. Figures
    under *Spec review* are the second run's.
  - Final gate run of `kyubi-core`, with `--no-cheating`,
    `-V check-api-safety` and `--check-toolchain`: 1,952 verified, 0
    errors, in 1 minute 57 seconds by cargo's clock. The crate went from
    1,917 to 1,952 verified obligations. The format check, clippy and
    rustdoc with warnings denied and the erasure build passed on the
    same bytes, in one script that printed the two files' SHA-256 at its
    end. No function has a raised rlimit. `just verify` does not pass
    `--time`, so there is no solver total for it.
  - Verification of `key_pool`, by `--time-expanded` on a focused run of
    the final bytes with the API-safety check: 106 verified, 31.8 s in
    all, of which 1.3 s in the solver, and 3.39 million rlimit units,
    against 2.38 million for the 71 of the first entry. The costliest
    function is `lemma_sorted_lists_of_one_set_are_equal`, at 0.41
    million; it was 0.35 million before this entry made it generic. Of
    the new functions `retry_all` costs most, 0.29 million. Under four
    other solver seeds (`--smt-option smt.random_seed`, 1 to 4) all 106
    verify, the total is between 3.27 and 3.39 million, and the
    costliest function takes between 0.31 and 0.37 million.

- **Human help**: none. No person wrote or corrected a skeleton, an
  invariant or a lemma. The advisor's part is under *Model and effort*.

- **Unsupported features met**: nothing stopped the work. What a later
  prover may want to know:
  - **A failure in one function can make a later one fail.** In three
    runs where a function before `candidates` in the file failed (two
    trim rounds in which `SeenRows::sight` lacked a hint, and the first
    run of the plants), Verus also reported `candidates` as failing
    three postconditions, though its text was the committed one. In the
    six runs of the trim where every failing function came after it,
    `candidates` passed. The same happens at the commit this task
    started from: with the committed `key_pool.rs` and `fmt.rs` put back
    for one run and a single `assert(false)` planted in `first_repeat`,
    `candidates` fails the same three clauses. So it predates this task.
    Its proof block ended in an `assert forall .. by {}` whose empty
    body left the witness of `qualifying` to the solver, which finds it
    in a run with no failure, at a cost that does not move with the seed
    (0.086 to 0.090 million under seeds 1 to 4, before the change), and
    did not find it after a failure. With the witness named, two lines,
    a planted failure before it leaves it alone, and it costs 0.091
    million under each of five seeds. Why an earlier failure changes
    what the solver finds was not looked into; the first entry's note
    that a function's cost depends on its neighbours is the nearest
    record. Why the first entry's plants did not show it is a guess:
    `candidates` held a plant itself in that run.
  - **A trim judges a hint by its own function only.** Because of the
    above, a round in which one function fails can blame another. A
    removal was counted as refused only for the function the hint was
    in, and the two rounds with the stray report refused nothing on its
    account.
  - **`&mut self` on a struct with a type invariant.** `sight` swaps the
    `Vec` out with `core::mem::swap`, pushes to the local, proves what
    the invariant needs and assigns the field back; the invariant is
    checked at the assignment. Calling `push` on the field in place was
    not tried. `use_type_invariant(&*self)` gives the invariant at
    entry, and the `ensures` writes `old(self)@` and `final(self)@`.
  - **A private lemma can be generic.**
    `lemma_sorted_lists_of_one_set_are_equal` was over `AcctId`; it is
    now over any `T`, with `before: spec_fn(T, T) -> bool`, and KS-31
    calls it with a closure over `usize`. Its two callers needed no
    change.
  - **A proof function can return a value.** `lemma_first_sight` returns
    the place of a row's first sight, by recursion on a `choose`.
  - **`--output-json` with `--time-expanded`** gives each function's
    rlimit count, which is how the costs here were read.
  - **verusfmt** puts the binder of an `exists` that follows `&& (` on
    lines of its own. An implication to a `forall` avoids it.
  - **Things that work and were not recorded before.** `str::to_owned`
    in exec code, with `vstd`'s specification. Two `forall` clauses with
    the same trigger in one `ensures`. A `let` block as the whole of a
    lemma's `ensures`, with `&&&`.

- **Trusted assumptions added**: none. `trusted.rs` is untouched and the
  new code has no `assume`, `admit` or `external_body`. The proofs lean
  on `vstd`'s specifications of `str::to_owned`, `String::as_str`,
  `str::as_bytes`, `core::mem::swap`, `Vec::new`, `Vec::push`,
  `Vec::len`, `Vec::as_slice`, slice `len` and indexing, and on its
  `Seq` axioms.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared each new spec function and `ensures` with the brief's seven
    statements, with D46, with *The local key pool* in
    accounts-and-crypto.md and its "As built" list, with the row of
    `key_pool.enabled` in configuration.md, and with
    *Keyboard selection and focusable rows* in ui-and-keyboard.md;
  - read the shell code that makes these choices today:
    `kyubi-matrix/src/key_pool.rs` whole, `account/rows.rs` whole, the
    forwarding task, `act_on_row` and the session task of
    `account/actor.rs`, `kyubi-ui`'s `workspace/row_actions.rs` whole
    and `refresh_markers` in `workspace.rs`, and where `kyubi`'s
    `main.rs` sets the settings store;
  - planted `assert(false)` on the formatted final source: at the end of
    each of the 13 new lemmas and of the lemma made generic, before each
    of the 2 new `return`s, before the tail expression of each of the 13
    new exec functions, and before that of `candidates`. Verus rejected
    all 30, at the 30 planted lines, with "assertion failed", and
    reported nothing else, in one run with `--multiple-errors 80`. The
    count of plants was checked against a list of the functions made
    apart from the script. The file was restored from a copy and
    compared byte for byte and by SHA-256, and the gate ran on it;
  - ran a scratch program outside the repository, not committed, against
    the erased build, built in the worktree's own target directory. For
    the seen-set it runs 20,000 runs of up to 39 sights drawn from nine
    event IDs, one empty, one outside ASCII and several that are
    prefixes of others, against a hash set: 392,082 sights, 140,394
    taken up, and a second sight of every ID refused. For the rest it
    runs 100,000 random lists of up to seven accounts, with four profile
    names, tied orders, the pool sometimes off and each actor running,
    rejected or stopped, every entry built with `PoolMember::new`. For
    each of eight requesters the answer of `candidates` is the design's
    sentence written again, with "signed in and unlocked" read as "the
    actor runs and its token was not rejected"; `keeps_result` and
    `permit` agree with it for each of eight decrypters, 269,659 results
    kept; and in 935,192 checks of an entry whose actor does not run,
    none is a candidate. For up to five waiting rows, `retry_all` is
    that sentence again for each of eight accounts, and equals
    `retry_targets` both with the rows' keys and with those keys
    doubled, shuffled and joined by a key no row has: 2,002,864 rows
    checked, 84,407 asked again. It runs the six standings with their
    thirty confirmations, the four reads, the four kinds and the three
    states against the brief's sentences, and compares the `Debug`
    output of the new types, where a `SeenRows` shows a count and no
    event ID. The program did not compile at first, for two borrows of
    its own generator; every check passed on its first run.

  Readings and gaps, for the parent to record. On asking:
  - **A row is its event ID, per asker and per run.** Two rooms cannot
    share an event ID in a room version that hashes events; the shell's
    set was keyed the same way.
  - **Seen is not asked** (above). A row whose reason the event cache
    could not give at its first sight is never pooled in that run.
  - **`retry_all` is per account, and the order across accounts is the
    shell's.** When `key_pool.enabled` turns on, the coordinator asks it
    for each account in turn and sends each answer with that account
    alone to ask. For one row with two candidates the asks then arrive
    in the order the coordinator goes through its accounts, which is the
    order they were registered in and not KS-19's. The first result that
    may be shown wins, so which account a badge names can differ from a
    first ask's. The coordinator can avoid it by asking, for that one
    occasion, every pending row again of all its candidates
    (`Ask::Retry` with `only: None`), which goes through `candidates`.
    No function here says so.
  - **A linear scan.** `sight` compares the event ID with every one
    seen, byte for byte. The shell's hash set did not; a room with tens
    of thousands of undecryptable rows will show it.

  On results and standings:
  - **`keeps_result` does not read the requester's state.** A requester
    whose actor stopped still has candidates in the model. The
    coordinator forgets a stopped requester's rows itself, which is not
    a choice between answers but is still shell code.
  - **The pool is never told of an own decryption today.** KS-33 needs
    the fact, so the forwarding task has to report a row that is no
    longer undecryptable.
  - **What follows a standing is the shell's.** That a dropped result is
    asked for again, that the first shown answer is kept, and what a
    hidden row says are carried out by the coordinator; only the
    standing, the pending test and the provenance are the core's. A step
    function over the row's state would cover more and was not written.

  On the setting, the selection and the actor:
  - **`Unresolved` is also "no settings in the process".** SC-3 gives a
    window without settings the registered default, which here would be
    on. `kyubi`'s `main.rs` always sets the store, so only a test runs
    without one, and there the pool is off unless the test says
    otherwise. The pool cannot tell the two cases apart.
  - **`Other` rows are not selectable, which ui-and-keyboard.md does not
    say.** Its proposed text skips virtual items only. The timeline
    draws no membership or state rows yet, so the brief's statement and
    the shell's `listed` agree with what is drawn. KS-35 changes when
    they are.
  - **A row the pool decrypts to something other than a message stops
    being selectable**, since it then shows as `Other`.
  - **Three states of an actor, and the pool decides nothing finer.**
    The shell's `AccountState` has six. `Starting`, `Syncing`, `Offline`
    and `Error` are all `Running` here once the actor has taken its
    seat, and an actor that has not is `Stopped`. Whether an offline
    account should decrypt for another was not asked of the owner; the
    design's "signed in and unlocked" reads as yes.
  - **A rejected token ends candidacy, soft or hard.** The design's
    candidates are the accounts that are signed in.
    accounts-and-crypto.md's "As built" list says the opposite of the
    shell as it stands, and waits on this.
  - **A rejected-token account is still a requester.** Its panels stay
    readable, and the pool goes on decrypting for them.

- **Upgrade breakage**: none; no version changed.

- **Left unverified**: everything the coordinator does with the answers
  (all EX-4, with the conversions around it). Keeping one `SeenRows` an
  asker and asking `sight` for each reported row; keeping the pool's
  result and the own-decryption fact of each row and passing them;
  asking `retry_all` on the three occasions and `keeps_result` on every
  change; dropping the plaintext; storing what the read of
  `key_pool.enabled` gave and asking `pool_enabled`; telling the pool of
  a rejected token; building each entry with `PoolMember::new`;
  converting a row's content to a `RowKind` and filtering the selection.
  The `Debug` impls in `fmt.rs`. None of the twelve public functions is
  called from a shell crate yet.

- **Notes**:
  - Public items and their signatures, and how the shell is to call each
    one, are in the task's report.
  - Beside the new items the task changed three things in the module:
    the doc comment of `PendingRow`, which now says that a hidden row
    still waits; `lemma_sorted_lists_of_one_set_are_equal`, made
    generic; and the proof block of `candidates` (above).
  - `PoolResult`, `RowStanding`, `EnabledRead`, `RowKind`, `ActorState`
    and `Availability` derive `Clone`, `Copy`, `PartialEq` and `Eq`.
    `SeenRows` derives nothing. Their `Debug` impls are at the end of
    `fmt.rs`.
  - `PoolMember` keeps its public fields, so the shell can still build
    an entry by hand. Making them private would break the coordinator as
    committed, which this task was not to edit.
  - Every public spec function added is `closed`, under rule 16 of Proof
    maintenance.
  - verification.md's section 3, its summary row, the row of D15's
    table, the order-of-work diagram and one line of its open questions
    now say KS-17 to KS-36, and "Decisions without a section yet" notes
    that one part of timeline selection has landed.
  - The brief asked for no edit to TODO.md, open-questions.md or a shell
    crate, and verification.md keeps property tests out of `kyubi-core`,
    so this task added no test. `docs/implementation/verus.md` needs no
    change: its prefix and module lists already name `KS-` and
    `key_pool`. accounts-and-crypto.md and TODO.md still describe the
    seven choices as the shell's.
  - No shell crate was built: the disk had 6.9 GB free at the start, and
    a build of the workspace takes about 10 GB. The new code adds items
    and changes no signature, so the coordinator as committed still
    compiles against it; that rests on reading, not on a build.
  - Every cargo run used the worktree's own target directory. It held
    692 MB at the end, the scratch program's build included. The disk
    had 6.9 GB free at the start and 5.8 GB at the end; what took the
    rest of the difference was not looked at.
  - `just fmt` and `just check` were not run, since they reach the whole
    tree and build the shell crates. `cargo verus fmt -p kyubi-core`,
    rumdl on the two Markdown files changed and the checks named above
    were run instead.

### 2026-12-03, Key-pool policy (the coordinator's bookkeeping), verified

- **Component and properties**:
  [3. Key-pool policy](verification.md#3-key-pool-policy), a third
  attempt, which adds to the module of the two entries of 2026-12-02,
  [Key-pool policy](#2026-12-02-key-pool-policy-verified) and
  [Key-pool policy (the coordinator's decisions)](#2026-12-02-key-pool-policy-the-coordinators-decisions-verified).
  Attempted and proved: KS-37 to KS-40. Not proved: none. KS-17 to KS-36
  are unchanged: no `spec fn`, `requires`, `ensures` or proof of theirs
  was touched. Five doc comments of theirs were. `UtdReason::Other` and
  `pool_eligible` now say that a row which names no Megolm session is
  `Other`, and `SeenRows::sight`, `retry_all` and `keeps_result` now
  name the new functions where they say how a row is asked again and
  when the results are checked.

  The brief named five things that the coordinator in
  `kyubi-matrix/src/key_pool.rs` and the account actor still do in shell
  code (TODO.md, "The key-pool coordinator's row bookkeeping into the
  core", commit `fc5728e`), and asked for a step function over plain
  data that covers them. Four became properties and the fifth needed
  none. The task edited no shell crate, so all five still stand in the
  shell until the parent has it wired.
  - KS-37, asking one row (`ask_row` and `prepare`). `RowAsk::begin`
    ensures that the list holds exactly the candidates under the facts,
    narrowed to `only`, each once and in KS-19's order. `RowAsk::next`
    ensures that it names the next account exactly while the row waits
    and one is left, and why it ends otherwise.
    `lemma_ks37_an_ask_goes_on_exactly_while_the_row_waits` says what
    one step means, and
    `lemma_ks37_an_ask_names_its_list_in_order_until_it_ends` gives the
    account step `i` of any run names in closed form: entry `i` of the
    list while the row waited at every step up to it, and nothing after.
  - KS-38, asking again when the pool turns on (`set_enabled` and
    `retry_profile`). `pool_switch` and `turned_on_targets`, with
    `lemma_ks38_the_pool_turns_on_for_the_rows_of_its_profile`, which
    adds that a requester in the profile has its candidates there and
    one outside it has none there.
  - KS-39, the actor's record (`Member::actor_state`, the rejected-token
    flag, and what `attach`, `token_rejected` and `Seat::leave` do
    next). `ActorRecord::step` and `ActorRecord::state`, with
    `lemma_ks39_one_step_of_an_actors_record`,
    `lemma_ks39_a_rejection_is_forgotten_only_by_a_stop`, by induction
    over a run of events, and
    `lemma_ks39_a_rejected_account_is_no_candidate_until_its_actor_stops`,
    which joins the run to KS-36.
  - KS-40, a stopped requester (`Seat::leave`). `rows_kept_at_stop`, the
    `forget_own_rows` order of `ActorRecord::step`, and
    `lemma_ks40_a_stop_forgets_the_stopped_accounts_rows_alone`, which
    adds that two answers are one list.
  - The undecryptable event of another algorithm than Megolm
    (`Forward::report`). No property. The shell is to report the row and
    convert it to `UtdReason::Other`, and KS-29's clause
    `reason is Other ==> !r` of `pool_eligible` already answers. The
    conversion decides nothing: `Other` is "any other reason", and a row
    without a Megolm session has none of the three named ones.
  - KS-28, totality: no clause of its own. None of the twelve new public
    functions has a `requires`.

  What changed against the brief's statements. The parent may overrule
  each.
  - **Two steps and two choices of rows, not one step.** The brief
    offered "one row/member state with a `step(state, event)`, if that
    is cleaner". One state would have to hold the members, the settings
    and the rows, which is the whole coordinator; its actions would be
    the answers of `retry_targets`, `retry_all` and `keeps_result`, to
    be proved equal to them again; and the shell would be rewritten
    around it. The five things split by what they read: an actor's
    events (`ActorRecord::step`), one ask (`RowAsk`), and two choices of
    rows. The advisor agreed before any code. What a row holds, and what
    follows a result that is recorded or dropped, is still carried out
    by the shell (*Left unverified*).
  - **KS-37 begins from the facts, not from a list.** The brief had
    "given a row's candidates in KS-19 order". `begin` takes the
    `PoolFacts` and asks `candidates` itself, so the list an ask goes
    through cannot be another one.
  - **KS-37 reads the row, not the last answer, and has a third end.**
    The brief had "it ends at the first candidate whose result is
    shown", "exactly when a result is shown or the list is exhausted".
    The shell also stopped when the account's own client had decrypted
    the row meanwhile: `prepare` refused each remaining candidate,
    because the row no longer waited. All three ends are KS-33's
    `row_pending`, so `next` takes the row's two facts and asks it.
    `AskEnd::NotWaiting` tells that end from `Exhausted`.
  - **An ask that ended is gone.** The first plan had `next(&mut self)`,
    which would have named an account again if the row waited again
    after an end, so "the asking ends" would have been the shell's
    `break`. The advisor pointed it out. `next` takes the ask by value
    and gives it back only inside `Ask`.
  - **KS-38 has `pool_switch`.** The brief had the rows only. The
    coordinator told a change of the setting from a repeated read by
    comparing two answers of `pool_enabled`.
  - **KS-39 has three orders.** The brief had the flag and its state.
    The step also says what the coordinator does after each event, with
    two safety clauses: no step ends an account's being signed in or
    unlocked without the check of the results, and none makes an account
    signed in without asking it for the waiting rows.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `0.2026.11.22.1ce6a59`,
  `vstd = "=0.0.0-2026-11-22-0344"`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, as the verus-prover in a T3
  Code child task (Claude Code harness) in a git worktree made from
  `633e0b6`. The agent definition names `xhigh`; the session shows a
  reasoning-effort setting of 80 and no level name. No switch of model.
  The harness's advisor tool, a reviewer model whose ID the session does
  not show, was called twice.
  - After the reading and before any code. It kept the decomposition and
    changed the plan in seven places. The ask was to end for good
    (above). Whether the row waits was to be tested before whether the
    list is exhausted, so that a shown result from the last candidate is
    `NotWaiting`. `Ask` was to be worded as naming a candidate, since
    `permit` can still refuse it, and `begin` was to state its list
    without an existential. The agent was to read component 18
    (`after_unknown_token`) and the header of `account/actor.rs` before
    fixing `ActorRecord`, so that the two neither repeat nor contradict
    each other. The verdict on the non-Megolm event was to rest on
    KS-29's clause alone, with the SDK's behaviour labelled as
    inference. KS-40 was to read every row and KS-38 the waiting ones,
    and a stop was to forget before it checks. And `pool_switch` and
    `NotWaiting` were to be listed here as additions. All of it was
    followed.
  - At the end, before the report. It asked for no change to a statement
    or a proof. It found this entry's own loose ends: the account of the
    call itself, and an end time that was a guess. It pointed out that
    the pool turning on is now a fourth route by which a row is asked
    again, while the doc comments of `SeenRows::sight` and `retry_all`
    and three passages of verification.md still told of three routes or
    of the shell's mechanism. The doc comments were brought in step, the
    passages got a dated pointer to KS-38, and the gate and the plants
    were run again on the new bytes. It had the agent look into the
    stale rejection, which this entry had as "not looked into"
    (*Spec review*, on the actor), and check that no shell crate imports
    the module by a glob, which backs the claim that the shell still
    compiles: none does. And it listed what the report must say about
    the wiring so that no decision creeps back into the shell: which
    calls share one lock, the two places where a row is dropped before
    `pool_eligible`, and which rows each function is given.

- **Size**: this entry adds 177 exec lines and 634 proof lines (139
  spec, 495 proof), ratio 3.6, to `key_pool.rs`, which now has 740 exec,
  466 spec and 1,786 proof lines in 4,189 lines with its comments.
  Before the trim the entry's proof lines were 79 more. Counted by the
  definition the first entry of 2026-11-29 gives. The script was written
  again, and before it was used it reproduced the earlier figures of
  `key_pool.rs` at the commit this task started from, `invite.rs`,
  `key_verification.rs`, `appearance.rs` and `capture.rs` exactly, in
  its first version. `fmt.rs` (62 lines added, outside `verus!`) is not
  counted. Of the 10 new lemmas, 7 are public and 3 have an empty body.

- **Effort**: one agent task on 2026-12-03, from about 00:50 to 02:10
  UTC. The start is an estimate: the first timestamp, 01:02, is the
  start of the baseline run, after most of the reading.
  - The baseline gate run in the fresh worktree, before any edit, from
    01:02:05 to 01:05:34: 1,952 verified, 0 errors, in 3 minutes 25
    seconds by cargo's clock, `vstd` built first. That is the figure the
    last entry ended on. The first edit came after 01:16.
  - The spec model, the types, the thirteen exec functions and the ten
    lemmas were written in one go, about 1,150 lines with their
    comments. The first focused run, at 01:21, gave 137 verified and 2
    functions failing. The fourth, at 01:24, gave 139 verified, 0
    errors, where the module had 106.
  - **A helper lemma was false as first stated.**
    `lemma_ask_after_a_run` gave the ask after a run in closed form:
    alive exactly when the row waited at every step and the list had an
    account for each. For a run of no steps and a model that had named
    more accounts than its list holds, the ask is unchanged and the
    closed form said it had ended. No `RowAsk` is such a model, by its
    type invariant, but the lemma is stated over every model. The second
    run rearranged the proof and failed the same way; the third, with
    `--expand-errors`, showed the failing half ("is `Some` implies is
    `Some`") and so the empty run. The statement now excepts it. The
    public lemma's statement was right from the start.
  - **Two clauses did not type as meant.** KS-40's lemma had two clauses
    over `i: int` that wrote `i as usize`, which truncates for a `Seq`
    longer than `usize::MAX`. Verus failed both and said so in a note.
    They repeated the first clause and were dropped.
  - `cargo verus fmt` reflowed nine places on its first run and broke
    none. Rustdoc with warnings denied and the erasure build passed on
    their first runs. Clippy gave one warning,
    `semicolon_if_nothing_returned`, on a `proof` block that ended an
    `if` body in exec code; the block was moved after the `if`.
  - The trim, from 01:32 to 01:47, by a script: in each round it removed
    one untested hint from every new function that still had one, an
    outer block before the hints inside it, ran the module, and kept a
    removal only where the hint's own function still verified. Of 46
    hints (asserts, `assert forall` blocks, `if` blocks that hold a
    `choose` and an assert, and lemma calls), 16 were removed by test, 5
    went inside a block that went whole, and 25 stayed. It took 12
    rounds. Since a failure can make a later function fail (the last
    entry), a verdict of "needed" from a run in which another function
    failed first was not trusted: each of those 16 hints was then
    removed alone, in a run of its own, and each time its function
    failed and no other did. The other 9 were judged in a run where
    their function was the first to fail. Three `if` shells left empty
    were taken out by hand and verified in the next run. Two removals
    are worth a note: the whole proof of
    `lemma_ks38_the_pool_turns_on_for_the_rows_of_its_profile`, 25 lines
    with two witnesses named, and the call of KS-36's lemma in
    `lemma_ks39_a_rejected_account_is_no_candidate_until_its_actor_stops`.
    The solver needs neither inside the module, where the closed spec
    functions are visible.
  - Final gate run of `kyubi-core`, as the justfile's `verify` recipe
    runs it (`--no-cheating`, `-V check-api-safety`,
    `--check-toolchain`), from 01:51 to 01:53: 1,985 verified, 0 errors,
    in 1 minute 43 seconds by cargo's clock. The crate went from 1,952
    to 1,985 verified obligations. The format check, clippy and rustdoc
    with warnings denied and the erasure build passed on the same bytes,
    in one script that printed the two files' SHA-256 before and after.
    The script ran once more, from 02:04 to 02:07, after three doc
    comments had changed (*Model and effort*): the same count, in 1
    minute 57 seconds, and the other four checks passed again. No
    function has a raised rlimit.
  - Verification of `key_pool`, by `--time-expanded` on a focused run of
    the final bytes with the API-safety check: 139 verified, 30.4 s in
    all, of which 1.6 s in the solver, and 4.80 million rlimit units,
    against 3.39 million for the 106 of the last entry. The costliest
    function is now
    `lemma_ks39_a_rejection_is_forgotten_only_by_a_stop`, at 0.54
    million; of the new exec functions `turned_on_targets` costs most,
    0.16 million. Under four other solver seeds
    (`--smt-option smt.random_seed=1` to `4`) all 139 verify, the total
    is between 4.77 and 4.90 million, and the costliest function, the
    same one each time, takes between 0.45 and 0.56 million.

- **Human help**: none. No person wrote or corrected a skeleton, an
  invariant or a lemma. The advisor's part is under *Model and effort*.

- **Unsupported features met**: nothing stopped the work. What a later
  prover may want to know:
  - **A closed form over a ghost model has to hold for ill-formed models
    too**, or carry the well-formedness as a `requires`. The exec type's
    invariant is no help in a lemma over its view (above).
  - **`i as usize` for an `int` index of a `Seq` truncates.** A `Seq`
    has no bound on its length. Quantify over `usize` and write
    `i as int` where a place in a list is meant.
  - **A method can take `self` by value on a type with an invariant.**
    `use_type_invariant(&self)` gives the invariant, and a new value
    built from the moved field is checked where it is built.
  - **An enum variant can hold a struct that has a type invariant**
    (`AskStep::Ask { candidate, rest }`), and an `ensures` can read it
    with `matches`.
  - **Clippy reads a `proof` block as a statement.** One that ends an
    `if` body in exec code trips `semicolon_if_nothing_returned`.
  - **`--expand-errors` splits an equality of `Option`s** into its "is
    `None`" and "is `Some`" halves and marks the one that fails, which
    is how the empty run was found.
  - **The last entry's stray failure did not show here.** Sixteen
    verdicts came from runs in which an earlier function failed, and
    each held when its hint was removed alone.

- **Trusted assumptions added**: none. `trusted.rs` is untouched and the
  new code has no `assume`, `admit` or `external_body`. The proofs lean
  on `vstd`'s specifications of `Vec::new`, `Vec::push`, `Vec::len`,
  `Vec::as_slice`, slice `len` and indexing, and on its `Seq` axioms.

- **Spec review**: not reviewed by a person. What the agent did:
  - compared each new spec function and `ensures` with the brief's five
    statements, with the TODO item, with D46, with *The local key pool*
    in accounts-and-crypto.md and its "As built" list, and with
    component 18's sketch of `after_unknown_token`;
  - read the shell code that does these things today:
    `kyubi-matrix/src/key_pool.rs` whole, and in `account/actor.rs` the
    session task, where the seat is taken, `Forward` and `act_on_row`;
  - read, for the non-Megolm event, the locked sources in the cargo
    registry: matrix-sdk-crypto 0.20.0 `src/machine/mod.rs`, lines 2495
    to 2505 (an unknown scheme returns
    `EventError::UnsupportedAlgorithm`) and 3442 to 3449 (an
    `EventError` becomes `MalformedEncryptedEvent`), and matrix-sdk-ui
    0.20.0 `src/timeline/event_item/content/mod.rs`, lines 496 to 536
    (`EncryptedMessage` has a session ID only for Megolm);
  - planted `assert(false)` on the formatted final source: at the end of
    each of the 10 new lemmas, before each of the 3 new `return`s, and
    before the tail expression of each of the 13 new exec functions.
    Verus rejected all 26, at the 26 planted lines, with "assertion
    failed", and reported nothing else, in one run with
    `--multiple-errors 80`. It was done twice, before and after the
    three doc comments changed, with the same result. Each time the file
    was restored from the bytes read before planting and compared by
    SHA-256 and byte for byte with a copy. The gate ran on the first
    bytes after their plants and on the final bytes before theirs, and
    the module verified again after them;
  - ran a scratch program outside the repository, not committed, against
    the erased build, built in the worktree's own target directory. It
    writes the shell's code again and compares. For the record: 200,000
    runs of up to 12 events against the shell's two fields as `attach`,
    `token_rejected` and `Seat::leave` set them, 1,201,347 steps, with
    the state, the three orders, the two safety clauses and "noted
    exactly when a rejection came since the last stop" checked at each,
    156,493 of them in a state where the rejection came before the seat.
    For the ask: 300,000 asks over random accounts, profiles, orders,
    actor states, settings and narrowings, with the row's start, what
    each account gives, and an own decryption in the middle drawn at
    random; the accounts the core names against the loop of `ask_row`,
    `prepare` and `settle` written again, and against the design's
    sentence for the candidates. 36,485 asks had two or more accounts
    listed and 22,766 were narrowed to one; 101,431 accounts were named,
    25,564 of them while the row held a hidden result; 70,384 asks ended
    as `NotWaiting` with a result shown, at the start or by an answer,
    43,762 as `NotWaiting` without one, and 185,854 as `Exhausted`.
    `turned_on_targets` against the filter of `retry_profile` for
    599,653 rows, 43,211 named. `pool_switch` for the 16 pairs of reads.
    `rows_kept_at_stop` against `retain` for 799,951 rows, 133,081
    forgotten. And the `Debug` output of the new types, where a `RowAsk`
    shows two counts. A first run with a sparser generator named only
    11,650 accounts in 300,000 asks, so the generator was made denser.
    The program compiled at its first build and every check passed on
    its first run.

  Readings and gaps, for the parent to record. On asking:
  - **`Ask` names; the coordinator still needs a permit.** The list is
    fixed when the ask begins, from facts built then. `permit` on facts
    built later can refuse an account, and the coordinator then calls
    `next` again with the row unchanged.
  - **An account that becomes a candidate during an ask is not named by
    it.** It is asked through its own `SeatTaken`.
  - **A row whose result was dropped between two steps waits again**,
    and the ask goes on to the next account. The shell returned at the
    first shown result whatever happened to it after.
  - **What the shell counts as "asked" in its log is its own.**
    `RowAsk::named` counts the accounts named, which includes one that
    `permit` then refused; the shell counted the permits issued. An
    ended ask is gone, so the count has to be read before the last
    `next`, or kept by the shell.
  - **A row the pool forgot while it was asked has no facts to pass.**
    The coordinator stops then. That is the absence of the row, and no
    function here says it.

  On the setting and the rows:
  - **`turned_on_targets` reads the waiting rows the coordinator passes
    to `retry_all`**, which leave out a row whose room the core's parser
    refuses. `retry_profile` did not leave it out. It makes no
    difference to what is asked: `prepare` refuses such a room.
  - **`pool_switch` says to check the results on `TurnedOn` too**, as
    the shell does, though turning on drops none (KS-20).
  - **`rows_kept_at_stop` takes the requesters, not the rows.** The
    coordinator maps the places back to its own list, as it does for
    `retry_targets`.

  On the actor:
  - **A rejection noted without a seat stays noted**, and only `Stopped`
    clears it. The pool hears of a stop through `Seat::leave`, which an
    actor that ended before it took its seat never calls. The session
    task is spawned before the seat is taken, so the order "rejected,
    then ended, then started again" would start the next actor as
    `TokenRejected`. By reading `account/actor.rs` at `633e0b6`:
    `start_with` has no early return between the spawn of the session
    task and `attach`, so an actor ends before it takes its seat only
    when its start is dropped while it awaits `sync.start()`. The other
    order is the likelier one. `serve` calls `Seat::leave`, then awaits
    `sync.stop()`, and only then aborts the session task, so a rejection
    reported in between is noted after the stop and stays for the next
    actor. Neither order was run. The record states what the shell does;
    the shell has to stop the session task before it feeds `Stopped`,
    and to feed `Stopped` for every actor that ends.
  - **A rejected token checks the results even without a seat**, as the
    shell does. Without a seat the account was no candidate, so the
    check drops nothing.
  - **The record is not component 18's account state.** Both read
    `SessionChange::UnknownToken`.

  On the non-Megolm event:
  - **That the timeline's algorithm and the event cache's reason agree
    is inferred.** By the lines read, the SDK gives an event of an
    unknown algorithm the reason `MalformedEncryptedEvent`, which
    `utd_reason` maps to `Other` as well. `Forward::report` reads the
    timeline item and the asker reads the cache, and no test compares
    the two. The verdict does not rest on it: the conversion gives
    `Other` for a row without a session whatever the cache says.
  - **Such a row is now seen.** Once the forwarding task reports it, the
    asker's `SeenRows` holds it, where today it is dropped before the
    asker hears of it.

- **Upgrade breakage**: none; no version changed.

- **Left unverified**: all of it EX-4, with the conversions around it.
  Calling these functions at all: none of the twelve is called from a
  shell crate yet. Once wired: keeping an `ActorRecord` an account and
  feeding it every event; carrying out a step's three orders; building
  the list of requesters and keeping the rows named; storing each
  profile's last read; passing `next` what the row holds and stopping at
  `Ended`; the conversion of an undecryptable row to a `UtdReason`. And
  what the brief did not list, which the shell still does beside the
  core's answers: recording a result as shown or hidden from
  `show_pooled`'s answer, replacing a hidden result by a later one,
  dropping a result and asking again on `keeps_result`'s `false`,
  marking a row as decrypted by the account's own client, skipping a row
  whose room the parser refuses, and the decrypting actor's check that a
  permit names it. A step over what one row holds would cover the first
  four and was not written. The `Debug` impls in `fmt.rs`.

- **Notes**:
  - Public items and their signatures, and how the shell is to call each
    one, are in the task's report.
  - Beside the new items the task changed six things in the module: its
    doc comment, and the doc comments of `UtdReason::Other`,
    `pool_eligible`, `SeenRows::sight`, `retry_all` and `keeps_result`.
  - No shell crate imports `kyubi_core::key_pool` by a glob
    (`rg 'key_pool::\*' crates/` finds none), so no new name can clash
    with one of a shell crate's own.
  - `AskEnd`, `PoolSwitch`, `ActorRecord`, `ActorEvent` and `ActorStep`
    derive `Clone`, `Copy`, `PartialEq` and `Eq`. `RowAsk` and `AskStep`
    derive nothing. Their `Debug` impls are at the end of `fmt.rs`.
  - Every public spec function added is `closed`, under rule 16 of Proof
    maintenance, and `AskModel` is a ghost struct with public fields, as
    the module's other models are.
  - `ActorRecord` has private fields and no invariant: each of its four
    values is a state the shell can be in.
  - verification.md's section 3, its summary row, the row of D15's
    table, the order-of-work diagram and one line of its open questions
    now say KS-17 to KS-40.
  - The brief asked for no edit to TODO.md, open-questions.md or a shell
    crate, and verification.md keeps property tests out of `kyubi-core`,
    so this task added no test. `docs/implementation/verus.md` needs no
    change. accounts-and-crypto.md, TODO.md and the module doc of
    `kyubi-matrix/src/key_pool.rs` still describe the five as the
    shell's, and the last says KS-17 to KS-36.
  - No shell crate was built: the disk had 7.5 GB free at the start, and
    a build of the workspace takes about 10 GB. The new code adds items
    and changes no signature, so the coordinator as committed still
    compiles against it; that rests on reading, not on a build.
  - Every cargo run used the worktree's own target directory, which held
    690 MB at the end, the scratch program's build included. The disk
    had 6.8 GB free at the end.
  - `just fmt` and `just check` were not run, since they reach the whole
    tree and build the shell crates. `cargo verus fmt -p kyubi-core`,
    rumdl on the two Markdown files changed and the checks named above
    were run instead.

### 2026-12-03, Space hierarchy paging, verified

- **Component and properties**:
  [28. Space hierarchy paging](verification.md#28-space-hierarchy-paging),
  a new component, `kyubi-core::space`. Attempted and proved: SH-1 to
  SH-4. Not proved: none. The task was to specify the core decisions of
  milestone M6's feature modules first and prove them second, so the
  specification was committed alone, frozen, as "M6 F1 specs"
  (`87429b2`), and this entry records the proof against it. The proof
  changed no `spec fn`, `requires` or `ensures` of that commit.
  - SH-1 and SH-2 are the `ensures` of `hierarchy_permit`, with
    `lemma_sh1_only_the_panels_account` and
    `lemma_sh2_at_most_one_account`; SH-3 is `browse_as` with
    `lemma_sh3_browse_as_retargets`; SH-4 is Rust privacy and the
    absence of a `requires`.
  - `HierarchyPermit` has no type invariant: its two fields are any
    account and any space, and the fact that makes it a permit, that the
    panel's context named them when it was issued, is not a property of
    the two fields.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: `claude-fable-5-2`, in Claude Code under T3
  Code, as the `verus-prover` subagent's role (effort as the harness set
  it for the task; the role file asks for `xhigh`). No switch of model.
- **Size**: 40 exec lines and 63 proof lines (13 spec, 50 proof), ratio
  1.6, in `space.rs`. Counted by a script written again for this task
  after the definition in the first entry of 2026-11-29. It was not made
  to reproduce the earlier figures exactly: it gives 238, 157 and 595
  for `invite.rs` where the ledger has 236, 162 and 595, and 119, 79 and
  172 for `key_verification.rs` where the ledger has 122, 79 and 172.
  `fmt.rs` is not counted.
- **Effort**: part of one agent task on 2026-12-03, from about 03:50
  UTC. Reading and the four specifications took until the first run, at
  04:21. The module verified on that first run, with empty lemma bodies,
  after one syntax fix: Verus refuses `matches` with `&&` on the right
  of `<==>` without parentheses. The gate run of the whole crate took 70
  seconds by the clock at the end.
- **Human help**: none.
- **Unsupported features met**: none.
- **Trusted assumptions added**: none.
- **Spec review**: none by a person. The agent wrote the specification
  from features-and-mscs.md, "Hierarchy pagination and D11", and checked
  each lemma's statement by hand before the freeze. The parent agent and
  the owner have not reviewed it.
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing in the core. The spaces module, which is
  to ask for the permit, does not exist yet.
- **Notes**: the decision is small enough that its proof is the solver's
  alone. What it buys is the shape: the paging call takes a token only
  this function issues, as receipts are to (SA-1).

### 2026-12-03, Thread rules, verified

- **Component and properties**:
  [27. Thread rules](verification.md#27-thread-rules), a new component,
  `kyubi-core::thread_rules`. Attempted and proved: TH-1 to TH-12. Not
  proved: none. Specified in "M6 F1 specs" (`87429b2`) and proved
  against it without a change to a `spec fn`, `requires` or `ensures`.
  - At the specification commit three functions failed: `room_badge`,
    `lemma_th6_room_sums` and `lemma_th7_quiet_thread_changes_nothing`.
    The other 24 of its 27 functions and lemmas verified, the lemmas
    with empty bodies.
  - The proof added three private lemmas, each an induction over the
    number of threads summed: `lemma_mentions_within_counts` (the
    mentions never sum to more than the counts),
    `lemma_count_needs_active` (a count above zero comes from a thread
    whose mark is `Unread` or `Mention`, which gives "a room with a
    count is unread") and `lemma_sums_of_prefix` (the sums over the
    first `n` threads read those threads alone, for TH-7's "a quiet
    thread changes nothing").
  - The sums are specified as `nat` and held in `u64` by
    `spec_saturate`, so the loop's invariant is an equation between the
    held number and the saturated sum, and the solver finds
    `saturate(saturate(x) + c) == saturate(x + c)` unaided.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: `claude-fable-5-2`, in Claude Code under T3
  Code, as the `verus-prover` subagent's role (effort as the harness set
  it). No switch of model.
- **Size**: 135 exec lines and 355 proof lines (96 spec, 259 proof),
  ratio 2.6, in `thread_rules.rs`. Counted as the entry above says.
- **Effort**: part of the same agent task. The three open proofs were
  written in one edit and went through on the first focused run, at
  about 04:32 UTC: 30 verified, 0 errors. No hint was trimmed
  afterwards.
- **Human help**: none.
- **Unsupported features met**: none.
- **Trusted assumptions added**: none.
- **Spec review**: none by a person. Two readings of
  features-and-mscs.md are isolated in one spec function each and
  flagged for the owner in section 27: the fallback is participation
  alone (`spec_treated_subscribed`, TH-2), and it does not count for
  notifications (`spec_follows`, TH-8). The task's brief gave the
  fallback as "participated or mentioned"; the design document says
  "started or replied in", and the specification follows the document.
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing in the core. The SDK's push-rule
  evaluation and unread counts are inputs (section 27, **Not proved**).
  The threads module does not exist yet.
- **Notes**: the first version of `add_saturating` took the unsaturated
  sum as a `Ghost` argument. It was dropped before the freeze for a
  plain postcondition, which the solver needed no help with.

### 2026-12-03, Gate evaluation, verified

- **Component and properties**:
  [8. Gate evaluation](verification.md#8-gate-evaluation), first
  attempt, `kyubi-core::gate`. Attempted and proved: GT-1 to GT-7. Not
  proved: none. Specified in "M6 F1 specs" (`87429b2`) and proved
  against it without a change to a `spec fn`, `requires` or `ensures`.
  - GT-1 to GT-4 are `resolve`'s `ensures` and `lemma_gt1_conjunction`,
    `lemma_gt2_tier`, `lemma_gt3_no_transport_beyond_http_over_tor` and
    `lemma_gt4_reason_is_first_failed_check`. GT-5 is
    `lemma_gt5_order_independent`, over `spec_same_facts`, which says
    two accounts' facts hold the same entries in any order and any
    number of times. GT-6 is `lemma_gt6_room_predicates`. GT-7 is
    `identifier_use` and `lemma_gt7_identifiers_from_the_tier`.
  - At the specification commit three functions failed: `can_send`,
    `predicate_holds` and `lemma_gt6_room_predicates`. Everything else
    verified with empty lemma bodies, GT-5 included: the solver matched
    the entries of the two fact sets through the triggers on their own.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: `claude-fable-5-2`, in Claude Code under T3
  Code, as the `verus-prover` subagent's role (effort as the harness set
  it). No switch of model.
- **Size**: 323 exec lines and 478 proof lines (190 spec, 288 proof),
  ratio 1.5, in `gate.rs`. Counted as the first entry of this date says.
- **Effort**: part of the same agent task. Five focused runs between
  04:33 and 04:37 UTC, one of them of a single lemma with
  `--expand-errors`, ending at 34 verified, 0 errors.
  - `can_send` needed the early return's fact, that the user is no
    creator with unlimited power, restated in the loop's invariant, and
    the listed level named at the exit that refuses.
  - `predicate_holds` recurses through `Vec<RoomPredicate>` inside a
    loop. Three things were needed, found in three runs. `decreases_to!`
    cannot be written in the crate: the macro expands to a path into
    `verus_builtin_macros`, which is no dependency, so the proof calls
    `vstd::std_specs::vec::axiom_vec_index_decreases` by name. The
    invariant has to name the field through its accessor
    (`predicate is All`, `predicate->All_0 == *parts`): with
    `*predicate == RoomPredicate::All(*parts)` the solver did not
    connect the height of `parts` to the height of `predicate`. And the
    postcondition at the early exits needed
    `reveal_with_fuel(spec_predicate, 2)`.
  - `lemma_gt6_room_predicates` was unstable as one obligation: with
    `--expand-errors` every clause passed alone and the whole failed, at
    a different clause from run to run. Each of the `All` and `Any`
    clauses is now its own `assert ... by` with its own fuel.
- **Human help**: none.
- **Unsupported features met**: `decreases_to!` outside `vstd` without
  `verus_builtin_macros` in scope (worked around as above). `matches`
  with `&&` on the right-hand side of `<==>` needs parentheses. A field
  named `spec` was avoided, since `spec` is a keyword inside `verus!`:
  `ServerRequirement::Tiered`'s version field is `version`.
- **Trusted assumptions added**: none. `same_text` compares two strings
  by their UTF-8 bytes, as `dirs.rs` does, and is copied from there with
  its proof.
- **Spec review**: none by a person. The agent reconciled section 8 with
  features-and-mscs.md's "The gate" and recorded the differences in the
  section. Choices made where neither document spoke: an entry listed
  twice counts as on if one says `true` (flags) and as disabled if one
  says disabled (capabilities); a type with no listed level cannot be
  sent, except by a creator with unlimited power; the tier is the
  server's whatever the earlier checks say.
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing in the core. The conversion of ruma's and
  matrix-sdk's types into `ServerFacts` and `RoomFacts` is the shell's
  (section 8, **Not proved**). No shell code calls the gate yet.
- **Notes**: `RoomPredicate` is the core's first recursive type through
  a `Vec`. Its spec function's termination was accepted as written; only
  the exec recursion needed the three hints above.

### 2026-12-03, Poll tally, verified

- **Component and properties**:
  [26. Poll tally](verification.md#26-poll-tally), a new component,
  `kyubi-core::poll`. Attempted and proved: PL-1 to PL-12. Not proved:
  none. Specified in "M6 F1 specs" (`87429b2`) and proved against it
  without a change to a `spec fn`, `requires` or `ensures` of that
  commit.
  - The specification has two layers. The tally's result is given by
    recursive spec functions that follow the responses in order
    (`spec_close_upto`, `spec_votes_upto`, `spec_voters_upto`), which
    the exec loops equal step by step. What the result means is given by
    lemmas in quantifiers: PL-2 `lemma_pl2_first_valid_end_closes`, PL-3
    `lemma_pl3_only_responses_in_time`, PL-4
    `lemma_pl4_latest_response_decides` and
    `lemma_pl4_every_user_in_time_has_a_deciding_response`, PL-5
    `lemma_pl5_unknown_answer_spoils`, PL-6
    `lemma_pl6_at_most_max_selections`, PL-7
    `lemma_pl7_one_vote_per_user`, PL-8
    `lemma_pl8_counts_never_exceed_voters`, PL-9
    `lemma_pl9_late_response_changes_nothing`, PL-10
    `lemma_pl10_first_twenty_answers`, PL-11
    `lemma_pl11_undisclosed_results_wait`. PL-1 is `may_end`'s `ensures`
    and PL-12 the absence of a `requires`.
  - At the specification commit nine functions failed: `kept_answers`,
    `ballot_names`, `tally` and the lemmas of PL-2, PL-4 (both), PL-7,
    PL-8 and PL-9. Those of PL-3, PL-5, PL-6, PL-10 and PL-11 verified
    with empty bodies.
  - The proof added eight private lemmas and three private spec
    functions. An answer's list and the voters have one shape, the
    senders of the picked responses in order, so one spec function
    `collect` over a `spec_fn(int) -> bool` carries both:
    `lemma_collect` proves once that such a list has no duplicates and
    holds exactly the senders of the picked responses when no two picked
    responses have one sender, and `lemma_votes_are_collected` and
    `lemma_voters_are_collected` show the two frozen functions are
    instances of it. "No vote is lost" is `lemma_deciding_exists`, a
    recursion that follows the response that takes the vote, decreasing
    lexicographically in the distance of its timestamp from `u64::MAX`
    and its index. "No answer has more votes than there are voters" goes
    through `vstd`: both lists have no duplicates, one's set is a subset
    of the other's (`Seq::to_set_ensures`, `set_lib::lemma_len_subset`,
    `Seq::unique_seq_to_set`).
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: `claude-fable-5-2`, in Claude Code under T3
  Code, as the `verus-prover` subagent's role (effort as the harness set
  it). No switch of model.
- **Size**: 217 exec lines and 1,018 proof lines (207 spec, 811 proof),
  ratio 4.7, in `poll.rs`, 1,483 lines with its comments. Counted as the
  first entry of this date says. The four components of this date
  together: 715 exec, 506 spec and 1,408 proof lines. `fmt.rs` (291
  lines added, outside `verus!`) is not counted.
- **Effort**: the last part of the same agent task. The nine open proofs
  were written in one edit of about 480 lines and took three focused
  runs, between 04:47 and 04:52 UTC, to 49 verified, 0 errors.
  - The first run left two failures. `decides`, which had verified at
    the specification commit, failed at its early exit once the module
    held more spec functions: the proof now names the response that
    takes the vote and keeps "response `i` is in time" in the loop's
    invariant. And `lemma_collect_agrees` could not use its own
    hypothesis in its recursive call.
  - That hypothesis was written `#[trigger] pick_a(i) == pick_b(i)`, and
    a second form with `#![trigger pick_a(i)]` failed the same way: a
    trigger on the application of a `spec_fn` value did not fire for the
    recursive call's obligation. Triggering on the response `a[i]`
    instead closed it on the third run.
  - The gate run at the end, `just verify`: 2,106 verified, 0 errors in
    `kyubi-core` (2,078 verified and 16 errors at the specification
    commit) and 124 in `kyubi-socks`, in 87 seconds by the clock for
    both with `vstd` built.
  - The hints were not trimmed: the task's budget went to the
    specifications first. Some asserts in `lemma_collect` and the
    membership halves of PL-7 and PL-8 are likely more than the solver
    needs.
  - Clippy on the crate asked for `is_empty` in place of
    `selections.len() > 0`; the length is bound to a name instead, since
    `vstd` was not checked for a specification of slice `is_empty`.
    Rustdoc refused an intra-doc link from `resolve` to a lemma, which
    does not exist in the erased build; `gate.rs` names it in code font
    now. Both were found after the gate's and before this commit, which
    carries the one-line change to `gate.rs`.
- **Human help**: none.
- **Unsupported features met**: a trigger on a `spec_fn` application did
  not serve a recursive lemma's precondition (worked around with a
  trigger on the sequence index). An argument read only by
  specifications (`closed_at` of `votes_for` and `voters_of`) has to be
  a `Ghost` parameter, or the erased build warns of an unused variable.
- **Trusted assumptions added**: none.
- **Spec review**: none by a person. The agent read MSC3381 at its
  `main` branch and ruma-events 0.36.0's `compile_poll_results` in the
  cargo registry on 2026-12-03 and wrote the readings into section 26.
  Two of them differ from the task's brief, which the parent may
  overrule: the brief said answers not in the poll are dropped, and the
  MSC and ruma spoil the whole vote; the brief said the latest *valid*
  response wins, and the MSC says the most recent counts "even if that
  event is invalid". The tie between two responses of one timestamp goes
  to the first given, as in ruma. A response at timestamp 0 counts here
  and not in ruma.
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing in the core. Which events the polls
  module feeds, in which order, and the interning of users and answers
  are the shell's (section 26, **Not proved**). The module does not
  exist yet.
- **Notes**: the specification was committed before any of these proofs
  existed, with the rule that a later prover may not change it. All
  fifteen functions that failed at that commit, across the three
  components, were then proved without touching it, which is one data
  point for writing the specification first: the only statements that
  needed thought twice were helper lemmas, never a frozen one.

### 2026-12-03, Thread rules, the fallback counts mentions, verified

- **Component and properties**:
  [27. Thread rules](verification.md#27-thread-rules), a change to
  `kyubi-core::thread_rules`, which the entry "Thread rules" of this
  date verified. Attempted and proved: TH-1 to TH-12 again, with TH-2
  and TH-10 changed. Not proved: none.
  - This is a change of specification, made on the owner's decision of
    2026-12-03 and not to get a proof through: where the account does
    not use thread subscriptions, a thread someone mentioned the user in
    counts as subscribed, as one the user took part in does. The owner
    also confirmed TH-8 as the earlier entry had it: the fallback raises
    badges and never notifications. The earlier entry's two flagged
    readings are settled by that decision.
  - `ThreadFacts` gains `mentioned`. `spec_treated_subscribed` and
    `treated_as_subscribed` take it as a third argument, and
    `spec_listed` and `listed` as a fourth. `Mine` now shows the threads
    treated as subscribed and those the user took part in, so on a
    server without subscriptions a thread the user was mentioned in is
    listed. `lemma_th2_fallback_is_participation` became
    `lemma_th2_fallback_is_participation_or_mention`, and the lemmas of
    TH-1 and TH-10 take the new argument. `spec_follows` and
    `reply_notifies` are unchanged and read neither flag.
  - The change went into the commit "M6 F2 specs" (`415e046`) with its
    proofs, which needed no new hint.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: `claude-fable-5-2`, in Claude Code under T3
  Code, as the `verus-prover` subagent's role (effort as the harness set
  it for the task; the role file asks for `xhigh`). No switch of model.
  The harness's advisor tool, a reviewer model whose ID the session does
  not show, reviewed the plan for this task's four components once,
  before any code was written.
- **Size**: 171 exec lines and 370 proof lines (94 spec, 276 proof),
  ratio 2.2, in `thread_rules.rs`; the same script gives 153, 89 and 251
  for the file as the earlier entry left it. Counted by a script written
  again for this task after the definition in the first entry of
  2026-11-29. It does not reproduce the earlier figures exactly: for the
  earlier file that entry has 135, 96 and 259. `fmt.rs` is not counted.
- **Effort**: part of one agent task on 2026-12-03. The edit took a few
  minutes from 15:20 UTC. The module verified on the first run that
  reached it, the focused run of the frozen text at 16:27 UTC. Most of
  the hour between was waiting: the worktree's first run built `vstd`
  cold, and cargo waited on its package cache, which other builds on the
  machine held.
- **Human help**: none. The decision itself is the owner's.
- **Unsupported features met**: none.
- **Trusted assumptions added**: none.
- **Spec review**: the owner decided TH-2's fallback and confirmed TH-8;
  nobody has reviewed the changed `spec fn`s and `ensures` against that
  decision. Where the account uses thread subscriptions a mention still
  decides nothing here, since the server's answer does (TH-1).
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing in the core. The shell has to supply
  `mentioned`, and the SDK keeps a count of unread mentions only, so the
  threads module must remember that a thread held a mention once it is
  read (section 27, **Not proved**). The module does not exist yet.
- **Notes**: a thread on a server without subscriptions whose only
  mention was read long ago now counts every later reply in its room's
  badge. That is what "at any time" asks for.

### 2026-12-03, Registry duplicates, verified

- **Component and properties**:
  [29. Registry duplicates](verification.md#29-registry-duplicates), a
  new component, `kyubi-core::registry`. Attempted and proved: RG-1 to
  RG-8. Not proved: none. Specified in "M6 F2 specs" (`415e046`),
  frozen, and proved against it without a change to a `spec fn`,
  `requires` or `ensures` of that commit.
  - RG-2 to RG-5 are `check_registry`'s `ensures`, stated in quantifiers
    over the two lists it returns, with
    `lemma_rg2_one_first_registration`, `lemma_rg4_reported` and
    `lemma_rg5_duplicate_free_is_all_first`. RG-1 is
    `lemma_rg1_same_key`. RG-6 and RG-7 are `outcome` and
    `lemma_rg6_outcome`. RG-8 is the absence of a `requires`.
  - At the specification commit three functions failed:
    `check_registry`, whose loop had no invariant yet, and the lemmas of
    RG-2 and RG-5. `first_of`, `outcome` and the other three lemmas
    verified as written.
  - The proof added the loop's invariant, which is the postcondition
    over the registrations seen so far, one private lemma
    (`lemma_first_exists`, an induction that follows an entry back to
    the first registration of its key) and two `assert forall` blocks in
    the lemma of RG-5.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: `claude-fable-5-2`, in Claude Code under T3
  Code, as the `verus-prover` subagent's role (effort as the harness set
  it). No switch of model.
- **Size**: 146 exec lines and 277 proof lines (29 spec, 248 proof),
  ratio 1.9, in `registry.rs`. Counted as the entry above says.
- **Effort**: part of the same agent task. The proofs were written while
  the run of the frozen text waited, and applied in one edit after the
  freeze. Five focused runs between 16:29 and 16:37 UTC:
  - the first left one failure, `check_registry`'s clause that every
    first registration is kept;
  - with `--expand-errors` that was the only clause of the nine;
  - a hint that such a registration is in range verified and changed
    nothing, so the facts held of the loop's list and were not carried
    to the returned struct's;
  - naming the witness for the returned list closed it;
  - the last run, of the task's four modules with the range hint removed
    again, gave 92 verified, 0 errors.
- **Human help**: none.
- **Unsupported features met**: an `exists` over `r.kept@[k]`, proved of
  the local `kept` before it moved into the returned struct, was not
  found again for the struct's field; the same shape over
  `r.duplicates@[d]` was. The witness is named by hand. `matches!` on a
  pair of enum values stands in for `==`, which the crate does not use
  on derived types in exec code.
- **Trusted assumptions added**: none. `same_text` is the third copy of
  the comparison by UTF-8 bytes, after `dirs.rs` and `gate.rs`, and is
  `pub(crate)` here so that `timeline.rs` uses it.
- **Spec review**: none by a person. The agent wrote the specification
  from features-and-mscs.md, "The FeatureModule trait" and "Renderer
  registry", and section 29 records where the two passages differ and
  what was chosen: one check, and a renderer clash refused in every
  build (RG-7). The task's brief asked for three properties, kept
  entries duplicate-free, each the first of its key, every dropped one
  reported; an empty answer has all three, so RG-2 and RG-5 add the
  converses, on the advisor's review.
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing of the duplicate check. The check of each
  module's egress declaration, which the design gives to the same
  startup check, has no properties and no code yet (verification.md,
  "Decisions without a section yet"). Building the list of keys and
  carrying the outcome out are the shell's (section 29, **Not proved**).
  No shell code calls the module yet.
- **Notes**: the specification is one layer, quantifiers over the
  returned lists, where the poll tally's was two, recursive functions
  the loops equal and lemmas over them. The loop's invariant is then the
  postcondition with `keys.len()` replaced by the position, and no
  induction over a spec function was needed for `check_registry`.

### 2026-12-03, Timeline filter, verified

- **Component and properties**:
  [30. Timeline filter](verification.md#30-timeline-filter), a new
  component, `kyubi-core::timeline`. Attempted and proved: EF-1 to EF-9.
  Not proved: none. Specified in "M6 F2 specs" (`415e046`), frozen, and
  proved against it without a change to a `spec fn`, `requires` or
  `ensures` of that commit.
  - EF-1 is `lemma_ef1_first_registration_decides`, EF-2
    `lemma_ef2_active_claims`, EF-3 `lemma_ef3_deny_list` with
    `protocol_denied` and `protocol_deny_list`, EF-4 to EF-6
    `lemma_ef4_claim_first_then_fallback` and `admits`'s `ensures`, EF-7
    `lemma_ef7_fallback_and_aggregations`, EF-8
    `lemma_ef8_claim_set_answers_as_its_table` and the clause of
    `admits` that quantifies over every table a claim set was built
    from. EF-9 is the absence of a `requires`.
  - At the specification commit two functions failed: `claim_set`, whose
    loop had no invariant yet, and `protocol_deny_list`. The six lemmas
    verified with empty bodies, the ones of EF-7 and EF-8 included, and
    so did `admits`, `protocol_denied` and the four private helpers.
  - The proof of `claim_set` added two private spec functions, term 2
    and the modules' aggregations over the first `n` entries, and three
    private lemmas: what a list holds after a push, for the two lists,
    and what one more entry adds to the two functions, whose body is
    empty. The loop's invariant equates what the lists hold with those
    functions at the position.
  - `protocol_deny_list` builds its list with 21 pushes. Its proof
    asserts each entry and then gives, for each name of the table, the
    position that holds it.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: `claude-fable-5-2`, in Claude Code under T3
  Code, as the `verus-prover` subagent's role (effort as the harness set
  it). No switch of model.
- **Size**: 211 exec lines and 501 proof lines (114 spec, 387 proof),
  ratio 2.4, in `timeline.rs`. Counted as the first entry of this task
  says.
- **Effort**: part of the same agent task. Both open proofs were written
  before the freeze commit, held back, and applied after it. They went
  through on the first focused run, at 16:30 UTC. The body of
  `claim_set`'s loop was rewritten before the freeze, from a `match` on
  the role to two flags, so that the proof would have one case for each
  list.
- **Human help**: none.
- **Unsupported features met**: none. The table is written as string
  literals compared through their views, and nothing needed
  `reveal_strlit`: no property says that a name is absent from the
  table, which would need the literals to be told apart.
- **Trusted assumptions added**: none.
- **Spec review**: none by a person. The agent read
  features-and-mscs.md, "Timeline filter composition", and ruma-events
  0.36.0's `enums.rs` in the cargo registry on 2026-12-03, and section
  30 records three places where the specification departs from or
  chooses between the design's words: no `msgtype` among the facts, both
  names of `m.call.notify` and `m.encrypted` in the table, and the claim
  tested before the deny list (EF-5). The advisor's review asked for the
  last to be a numbered property.
- **Upgrade breakage**: none yet. A ruma upgrade that adds a
  message-like type changes the table, which a test in `kyubi-matrix` is
  to pin; that test does not exist yet.
- **Left unverified**: nothing in the core. The closure that calls
  `default_event_filter` and `admits`, the conversion of an event to
  `EventFacts`, and the flattening of the modules' tables are the
  shell's (section 30, **Not proved**). Whether a gate change altered an
  open timeline's claim set, so that it is reopened, is a decision with
  no properties yet. No shell code calls the module yet.
- **Notes**: "first registered wins" is stated here once more, for types
  and not for keys, so that the filter is right in a release build that
  started with a duplicate, whether or not the shell dropped the later
  entry (EF-1). `ClaimSet` has private fields and no type invariant: the
  fact that makes it a claim set is a relation to a table it does not
  hold, which `built_from` states and `claim_set` ensures.

### 2026-12-03, Renderer choice and fallback row, verified

- **Component and properties**:
  [31. Renderer choice and fallback row](verification.md#31-renderer-choice-and-fallback-row),
  a new component, `kyubi-core::renderer`. Attempted and proved: RN-1 to
  RN-9. Not proved: none. Specified in "M6 F2 specs" (`415e046`),
  frozen, and proved against it without a change to a `spec fn`,
  `requires` or `ensures` of that commit.
  - RN-1 is `renderer_key` and `lemma_rn1_key_from_shape`; RN-2 and RN-3
    are `render_with` and `lemma_rn2_renderer_or_fallback`; RN-4 to RN-7
    are `fallback_row`, `lemma_rn4_rows_and_the_setting` and
    `lemma_rn6_body_then_text`; RN-8 is `lemma_rn8_one_row`; RN-9 is the
    absence of a `requires`.
  - Every function and lemma verified at the specification commit, the
    five lemmas with empty bodies. Nothing was added after it.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: `claude-fable-5-2`, in Claude Code under T3
  Code, as the `verus-prover` subagent's role (effort as the harness set
  it). No switch of model.
- **Size**: 128 exec lines and 189 proof lines (60 spec, 129 proof),
  ratio 1.5, in `renderer.rs`. Counted as the first entry of this task
  says. The three new components together: 485 exec, 203 spec and 764
  proof lines. `fmt.rs` (165 lines added, outside `verus!`) is not
  counted.
- **Effort**: part of the same agent task. No proof was written: the
  solver closed all of it on the first run.
  - The gate run at the end, `just verify`: 2,169 verified, 0 errors in
    `kyubi-core` (2,106 at the base of this task, and 83 verified with 5
    errors in the task's four modules at the specification commit) and
    124 verified, 0 errors in `kyubi-socks`, whose sources did not
    change. The run of `kyubi-core` took about three and a half minutes
    by the clock on a machine busy with other builds.
  - Clippy on the crate, with warnings denied as CI runs it, refused
    nine places in the new exec code after the first gate run: three
    `match`es it wants as `matches!` or with merged arms, a `proof`
    block as the last statement of a branch, twice, `len() == 0` and
    `len() > 0`, where the length is now bound to a name as in the poll
    tally, and the deny list built by pushes, which keeps its pushes
    under `#[expect]` because the API-safety check rejects `vec!`. The
    fixes changed exec bodies only, and the gate, the erasure build and
    rustdoc were run again on the text after them.
  - The hints of the other two components were not trimmed, beyond the
    one removed from `check_registry`: the task's budget went to the
    specifications first.
- **Human help**: none.
- **Unsupported features met**: none. `RendererKey<'a>` borrows its
  name, and a struct with a lifetime parameter that derives `Clone` and
  `Copy` inside `verus!` verified and built as written.
- **Trusted assumptions added**: none.
- **Spec review**: none by a person. The agent wrote the specification
  from features-and-mscs.md, "Renderer registry" and "The generic
  fallback and view source". The fallback's row is a relation,
  `spec_fallback_row`, and not a function, because which representation
  of an `m.text` is shown is stated by quantifiers; RN-8 proves the
  relation picks one row. Section 31 lists the choices made where the
  design did not speak, which the owner may want otherwise: a state
  event before a replacement, "relation-only" read as `rel_type`
  `m.replace`, an unknown state event's stub shown even under `hide`.
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing in the core. The `Parse` step, the
  extraction of `body`, `m.text` and `m.relates_to`, and the drawing are
  the shell's (section 31, **Not proved**). No shell code calls the
  module yet.
- **Notes**: `renderer_key` decides little, a slot for each shape of
  content, and returns the row's own string. It is in the core so that
  the lookup key has one definition, which the registry check's
  `KeyKind::Renderer` shares (RG-1).

### 2026-12-04, Sending-account checks, verified

- **Component and properties**:
  [9. Sending-account checks](verification.md#9-sending-account-checks),
  first attempt, a new module `kyubi-core::send`. Attempted and proved:
  SA-1 to SA-8. Not proved: none.
  - SA-1 to SA-3 are the `ensures` of `receipt_permit`, with
    `lemma_sa1_focused_context_only`, `lemma_sa2_conditions` and
    `lemma_sa3_one_account`. D61's thread is part of SA-1: a request
    names the focused panel's whole context, account, room and thread or
    main timeline, and `lemma_sa1_read_receipt_names_the_thread` states
    that a focused thread panel allows no read receipt for the main
    timeline or another thread, and a panel on the main timeline none
    for any thread.
  - SA-4 to SA-6 are the `ensures` of `send_check`, which also equals
    the spec function `spec_send`, with `lemma_sa4_binding`,
    `lemma_sa5_no_cross_context_relation` and `lemma_sa6_confirmation`.
  - SA-7 is stated as written: each permit carries, as ghost state, the
    facts it was issued under, and a `#[verifier::type_invariant]` says
    that the decision allowed it under them, as `KeyPoolPermit` does
    (KS-26). Every accessor's `ensures` gives the invariant to its
    caller, and `lemma_sa7_permits_record_their_facts` says what follows
    from it. SA-8 is the absence of a `requires`.
  - The spec and the proof landed in one commit. The order of work for
    this task is the specification first, frozen, then the proof; here
    every function and lemma verified on the first run that parsed, so
    there was no failing proof to keep apart from its spec.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, `xhigh`, as the verus-prover
  in a T3 Code child task (Claude Code harness), run F4b of milestone
  M6, in the shared checkout beside two other verus-prover runs. No
  switch of model. The harness's advisor tool, a reviewer model whose ID
  the session does not show, reviewed the plan for this task's three
  components (9, 10 and 14) once, before any code was written.

- **Size**: 201 exec lines and 297 proof lines (78 spec, 219 proof),
  ratio 1.5, in `send.rs`. Counted by a script written again for this
  task after the definition in the first entry of 2026-11-29. It does
  not reproduce the earlier figures exactly: it gives 45, 11 and 51 for
  `space.rs` where the ledger has 40, 13 and 50, and 154, 102 and 285
  for `thread_rules.rs` where it has 135, 96 and 259 for an earlier
  text. `fmt.rs` is not counted.

- **Effort**: part of one agent task on 2026-12-04, from 20:02 UTC.
  Reading took until about 20:20, when the module was written in one
  edit. The first run stopped on syntax (below); the second, a focused
  run at about 20:25, verified everything: 24 verified, 0 errors. No
  hint was added afterwards: the only proof text in the exec functions
  is `use_type_invariant` in the accessors and the key pool's
  `lemma_acct_id_is_its_number` where two `acct-id`s are compared. One
  edit followed: clippy asked for `?` in place of a `let ... else` in
  `receipt_permit`, which the API-safety check refuses, so the early
  return became a `match`; the module verified again unchanged
  otherwise. Verification of the module: 0.6 s in the solver (`--time`
  on a focused run). The unfocused gate over the whole crate, with the
  other two runs' uncommitted modules in the tree, took 260 s and
  reported 2,373 verified and 2 errors, both in those modules
  (`space.rs` and `thread_rules.rs`) and none in `send.rs`. Most of the
  task's clock went to waiting for the build lock that several agents
  shared.

- **Human help**: none.

- **Unsupported features met**: Verus refuses `matches` with `&&` on the
  right of `==>` without parentheses, as the space-paging entry found
  for `<==>`. A proof function imported by name from another module
  needs `#[cfg(verus_only)]` on its `use`: the plain build erases it and
  the import then names nothing, which the erasure build caught and the
  Verus run did not.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. Three readings are the
  agent's and are stated in section 9 for the owner:
  - a typing permit names the focused panel's whole context, its thread
    included, though the notice is the room's on the wire (`spec_names`,
    one function for both kinds);
  - a refusal comes before a confirmation, in the order wrong account,
    room not joined, relation (`spec_send`); the design gives the three
    refusals and the confirmation without an order;
  - the command carries the account the user's confirmation named, and a
    confirmation for another account counts for nothing
    (`spec_carries_confirmation`); §9's sketch had no such input.

  The accounts differ between the two decisions on purpose: `kyubi-ui`
  asks for receipts and holds the layout's interned `AcctRef`, and an
  actor asks the send-as check and holds its `acct-id`. The tests in
  `kyubi-matrix/tests/send.rs` run every focus state and every command
  of a small universe against references written from the prose of the
  two design documents, and agree.

- **Upgrade breakage**: none yet.

- **Left unverified**: nothing in the core. No shell code calls either
  function: `kyubi-ui` tracks neither the tail of a timeline nor the
  window's activation, the actor has no automatic receipt or typing
  path, and its send commands carry no `acct-id` (TODO.md, "Threads: the
  rest of the module" and "Wire the send-as check"). Whether a receipt
  sent on the user's command needs a permit is
  [Q135](open-questions.md#for-the-user).

- **Notes**: the decision is boolean and the solver proves it alone.
  What the component buys is the tokens: the thread a receipt marks read
  is now part of what the core permits (D61), not something the shell
  picks.

  *Added 2026-12-05, after a second review by the harness's advisor
  tool.* The first review, before any code, shaped this specification,
  and **Spec review** above should have said so. It proposed the shape
  of the request (the asker names account, room and thread, and gets a
  permit only when that equals the focused context, as
  `hierarchy_permit` does), the lemma that a focused thread panel allows
  no read receipt for the main timeline, isolating the typing choice in
  one spec function, the "carries the confirmation" input with a refusal
  before a confirmation, a real type invariant for SA-7, and asking Q135
  instead of settling it. The readings listed are the agent's in that it
  chose them; no person reviewed any. The size was counted again on the
  committed text and is unchanged. The property tests table promised
  `kyubi-ui` focus scenarios and an actor test for this component; only
  the `kyubi-matrix` tables exist, and the table now says so.

### 2026-12-04, Attachment decisions, verified

- **Component and properties**:
  [17. Attachment decisions](verification.md#17-attachment-decisions),
  never attempted before, in a new module `kyubi-core::attachment`.
  Attempted and proved: AT-1 to AT-8. Not proved: none.
  - AT-1 and AT-3 are the `ensures` of `neutral_name` and
    `lemma_at1_names_are_few_and_plain` (the name is in the finite
    language, in the alphabet, 1 to 18 characters, and `file.bin`
    without an allow-list entry), with
    `lemma_at1_bytes_are_the_characters` for the bytes.
  - AT-2 is `lemma_at2_original_name_never_leaks` and the clauses of
    `outbound_name` and `body_and_filename` that give the answer without
    naming `original` when `keep_name` is false.
  - AT-4 is `lemma_at4_body_and_filename` and the `ensures` of
    `body_and_filename`.
  - AT-5 is the `ensures` of `generated_text`, which equates its text
    with the table `spec_generated`, and three lemmas over the table:
    `lemma_at5_fixed_texts` (the four constants),
    `lemma_at5_poll_fallback_by_answer` (a poll's fallback is the
    question, and each further answer adds exactly a line break, its
    number, `.`, a space and the answer) and
    `lemma_at5_decimal_is_the_numeral` (a number is written in digits
    only, at least one, with no leading zero, and reads back as the
    number). AT-5's clause on times is vacuous: no kind takes a time, so
    no UTC ISO 8601 writer was built.
  - AT-6 is the `ensures` of `attachment_permit` (a permit exactly when
    `spec_clean_or_confirmed`, and a refusal's reason is true),
    `lemma_at6_clean_or_confirmed` and
    `lemma_at6_a_refused_item_is_not_clean`.
  - AT-7 is the type invariant of `AttachmentPermit`, `spec_permit_ok`
    over the facts the permit was issued under, which it carries as
    ghost state the way `KeyPoolPermit` does, and the clauses of
    `attachment_permit` that name the account, destination, item, name,
    `body` and `filename`.
  - AT-8 is the absence of a `requires` on the six public functions and
    the permit's accessors.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover (a
  T3 Code child task in the Claude Code harness, run F4c of milestone
  M6, in the shared checkout). No switch of model. The harness's advisor
  tool, a reviewer model whose ID the session does not show, reviewed
  the plan for the run's four components once, before any code was
  written.
- **Size**: 355 exec lines and 552 proof lines (256 spec, 296 proof),
  ratio 1.6, in `attachment.rs` as committed. Counted by a script
  written again for this task from the definition in the first entry of
  2026-11-29. Run on `renderer.rs` as `5cc2810` has it, it gives 148
  exec, 60 spec and 109 proof lines where that file's entry gives 128,
  60 and 129, so the exec and proof figures of this task's entries are
  not comparable with earlier ones to better than about 20 lines.
  `fmt.rs` (about 130 lines added, outside `verus!`) is not counted.
- **Effort**: one agent session; about 10 minutes of reading shared by
  the run's four components.
  - Generated text: about 10 minutes to the first verified version. The
    exec function, its loop invariant and the specs verified on the
    first run, and so did the four lemmas when they were added. Two
    asserts of `lemma_at5_poll_fallback_by_answer` were then removed as
    unneeded; the two of `lemma_at5_decimal_is_the_numeral` stay, since
    the proof fails without either.
  - Names, `body` and `filename`, and the permit: about 25 minutes and
    five runs. The first run failed on a `matches` binding used past its
    scope in a lemma's `ensures`. The second failed in two places: the
    emptiness test was written `len() > 0`, which `vstd` specifies over
    bytes while the specification speaks of characters (`is_empty()` is
    specified over characters and replaced it), and the refusal that
    names the first unconfirmed finding lacked its witness. The witness
    alone did not close it: the loop's invariant did not restate that
    the re-parse had succeeded and that the policy was `Ask` (loop
    isolation). The alphabet lemma was admitted until then and proved
    last, on its first run, with `reveal_strlit` for the 24 literals.
  - The module was written and verified as single files with the
    release's `verus` binary and its bundled `vstd` (6 to 20 s a run),
    outside the crate, because a run in the crate compiles the other two
    runs' unfinished modules and waits for their builds; then verified
    in the crate. Verification of the module alone: 44 verified, 7.4 s
    in the solver on a machine busy with three other builds.
- **Human help**: none.
- **Unsupported features met**:
  - `str::len` is specified by `vstd` over the UTF-8 bytes
    (`spec_bytes().len()`), `str::is_empty` over the characters. A proof
    about an empty text uses the second.
  - An enum with a lifetime parameter that borrows a `str` and a slice
    of `String` (`Generated<'a>`), with a `View` onto a ghost enum,
    verified and built as written, and so did a struct that borrows
    (`Upload<'a>`). A recursive exec function with `decreases` writes
    the decimal digits. Slice indexing passes the API-safety check, as
    the companion's gotcha 9 says.
- **Trusted assumptions added**: none.
- **Spec review**: none by a person. The agent departed from section
  17's sketch in four places, each written into the section in the same
  commit: `generated_text(kind, fields: &[UserField])` with a template
  became one argument, an enum whose kinds carry their own typed inputs,
  because a poll's fallback takes any number of answers and a public
  function cannot require a field count; `body_and_filename` takes the
  sniffed type and not a neutral name as a string; the upload's facts
  are one struct; and `outbound_name` is a function of its own. Three
  readings were made where the section left room, and are recorded in it
  for the owner: a kept name that is empty counts as not kept, so that
  `body` is never empty (AT-4); a failed re-parse is never made good by
  a confirmation (AT-6); and a finding of kind `Unknown` counts like any
  other (AT-6). The allow-list of sniffed types and their extensions did
  not exist: the agent wrote 17 entries, which privacy-and-security.md
  now lists and which wait for the owner's review. The generated texts
  were checked against their sources on 2026-12-04: the poll fallback
  against `PollData::fallback_text` in matrix-sdk-ffi at the tag
  `matrix-sdk-0.20.0` and against MSC3381's examples; `Voice message`,
  `Location` and `location attachment` are the constants
  research/privacy-content-metadata.md lists; `The poll has ended.` is
  the constant the actor already sent. Tests compare the exec functions
  with tables written apart from the specification:
  `polls::the_poll_fallback_is_the_bindings_text` in `kyubi-matrix` (the
  bindings' fold, written out again, for 0 to 101 answers) and
  `attachment::` in `kyubi-media` (every stem and extension, seeded
  original names, the permit's cases).
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing in the core. The actor's `create` and
  `end` (`kyubi_matrix::account::polls`) build ruma's content types
  around the generated text, which is library glue. No shell code calls
  the names or the permit yet: `kyubi-media` is empty, and the upload
  path that takes the permit by value does not exist. The rest of
  privacy-and-security.md's table of attachment decisions (strip,
  re-encode, ask or refuse; the keep allow-lists; the orientation
  transform) has no properties yet.
- **Notes**: a second advisor review preceded the commit: it asked for
  the staged copies to be checked apart from the working tree and for
  Q140 and Q141. The first review asked for the typed inputs, for the
  poll fallback to be wired where the event is built, for the end
  event's text to stay as it was (the bindings take that text from the
  application, so the SDK's source does not show what Element X sends),
  for the fail-closed reading of AT-6, and for the permit to carry its
  facts as `KeyPoolPermit` does. `FindingKind` names what
  privacy-and-security.md says a file can leak; the decision reads only
  a finding's ID, and the kinds are there for the review panel and so
  that `Unknown` can be named.

### 2026-12-04, Account state, verified

- **Component and properties**:
  [18. Account state](verification.md#18-account-state), never attempted
  before, in a new module `kyubi-core::account_state`. Attempted and
  proved: AS-1 to AS-3. Not proved: none. AS-1 is the `ensures` of
  `after_unknown_token`, `lemma_as1_soft_only_when_the_server_said_so`
  and `lemma_as1_hard_stays_hard`; AS-2 is the clause
  `!spec_syncs_or_sends(next)` and `lemma_as2_never_syncs_or_sends`,
  which also says which four states the predicate holds for; AS-3 is the
  absence of a `requires` and a `match` over all nine states.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F4c of milestone M6, as the entry "Attachment decisions" of this
  date says). No switch of model.
- **Size**: 35 exec lines and 46 proof lines (13 spec, 33 proof), ratio
  1.3, in `account_state.rs`. Counted as the entry "Attachment
  decisions" of this date says.
- **Effort**: part of the same agent session, about 5 minutes. The
  function and the three lemmas, whose bodies are empty, verified on the
  first run. Verification of the module alone: 5 verified, 0.3 s in the
  solver.
- **Human help**: none.
- **Unsupported features met**: none. The function matches on the state
  where the sketch compares with `!=`, as the other modules do, since
  `==` on a derived `PartialEq` needs a specification in exec code.
- **Trusted assumptions added**: none.
- **Spec review**: none by a person. The `ensures` is section 18's
  sketch; the agent added `spec_syncs_or_sends` for AS-2, which names
  the four states section 18 lists. A test in `kyubi-matrix`
  (`account_state::`) runs all nine states with both flags against the
  prose of accounts-and-crypto.md.
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing in the core. The actor does not call the
  function: its `AccountState` is not the States diagram's enum, and
  mapping one onto the other is a choice that needs a place in the core
  or the diagram first (TODO.md). Until then the actor publishes
  `TokenRejected` with the server's flag unread, as before. The other
  transitions of the States diagram have no properties.
- **Notes**: the advisor's review asked for the component to be proved
  and for the wiring to be left unless it was confined to the session
  task, which it is not: the state's name `token_rejected` is read by
  the automation protocol, and the session task does not hold the
  actor's current state.

### 2026-12-04, Device-name generator, verified

- **Component and properties**:
  [5. Device-name generator](verification.md#5-device-name-generator),
  never attempted before, in a new module `kyubi-core::device_name`.
  Attempted and proved: DN-1 to DN-8. Not proved: none.
  - DN-1 is `lemma_dn1_generated_names_are_in_the_language` and the
    clause `spec_language(name@)` of `generate`; DN-2 and DN-3 are
    `lemma_dn2_dn3_names_are_plain_and_short` (every character `a` to
    `z` or `-`, 7 to 19 characters, the UTF-8 bytes equal to the
    characters and at most 64) over 32 lemmas that reveal the 512
    literals, 16 at a time; DN-4 is `lemma_dn4_every_name_is_generated`;
    DN-5 and DN-8 are the absence of a `requires`.
  - DN-6 is the `ensures` of `check_typed` (a flagged position flags and
    no earlier one does; `Clear` means none does),
    `lemma_dn6_what_flags_a_name` and `lemma_dn6_what_occurs`, which
    open the closed specifications for a reader. DN-7 is the function's
    type: it returns a `Verdict` and no string.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F4c of milestone M6, as the entry "Attachment decisions" of this
  date says). No switch of model.
- **Size**: 850 exec lines and 2,326 proof lines (1,229 spec, 1,097
  proof), ratio 2.7, in `device_name.rs` as committed. Counted as the
  entry "Attachment decisions" of this date says. Almost all of it is
  the 512 words written three times by a generator script: once in a
  specification table, once in an exec table and once in a
  `reveal_strlit`. Without the tables the module is 72 exec lines and
  182 proof lines (39 spec, 143 proof).
- **Effort**: part of the same agent session, about 35 minutes and six
  runs.
  - The first complete version put each list in one specification
    function, an `if` chain of 256 arms, with one exec `match` of 256
    arms and lemmas of 32 words. It took 150 s to verify and two lemmas
    that only mention the lists ran out of resources (rlimit): every
    proof that named a list unfolded all of it.
  - The second version splits each list into 16 opaque tables of 16
    words under an opaque dispatcher, with exec functions and lemmas
    split the same way, so no proof looks at more than 16 words. It
    verifies in 4 s (83 functions) on a quiet machine and 7 s on a busy
    one, at the default rlimit.
  - Two runs before those failed on triggers: a quantifier over two
    indices whose trigger named one, and an `exists` over a position
    that occurs only in arithmetic, which became a lemma about
    `spec_occurs_at` and one about what it means.
  - One overflow: `at + k` in the comparison loop needed
    `name@.len() <= usize::MAX` in the precondition and the invariant.
  - The plain build then refused two things Verus had accepted: an
    import of a specification function (`vstd::utf8::encode_utf8`), now
    written with its path where it is used, and a variable read only by
    an invariant.
- **Human help**: none.
- **Unsupported features met**:
  - A specification table with hundreds of string literals needs
    `#[verifier::opaque]` and a split: the literals are cheap, the long
    `if` chain is not.
  - `assert(...) by (compute)` over the lists, which section 5 named as
    a possibility, was not tried: `reveal_strlit` gives each literal's
    length and characters directly.
- **Trusted assumptions added**: none.
- **Spec review**: none by a person. The lists did not exist: the agent
  wrote 512 words (256 plain adjectives, 256 nouns of nature and plain
  things), with no third-party list as a source, and a script checked
  that each is 3 to 9 letters `a` to `z`, that none occurs twice in or
  across the lists, and that none is `kyubi`, `fox`, `tail`, `nine`,
  `kitsune`, `matrix`, `element`, `tor` or `onion`. They wait for the
  owner's review by hand, which section 5 requires
  (`crates/kyubi-matrix/tests/golden/device-name-words.txt` is the copy
  to review). Section 5 changed in the same commit where the code
  departs from it: the lists are tables of literals and not constant
  arrays of byte strings, the language is stated over characters with a
  lemma for the bytes, and DN-6 now says that `k` is the position in
  `avoid` as given and that an empty entry flags nothing. Tests in
  `kyubi-matrix` (`device_name::`) hold all 65,536 names to the copy
  under review, check that they are distinct, and run the checker on
  seeded strings in mixed case.
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing in the core. No shell code calls the
  module: the rename view, the draw of the two indices from the
  operating system's generator and the collection of the avoid list are
  not built. That the words are inoffensive, that the two lists hold no
  word twice (tested), and that the checker catches a listed string
  written with letters outside ASCII in another case are section 5's
  **Not proved**.
- **Notes**: the advisor's review asked for the tables to be generated
  by a script, for the machine checks, for a scale test at 256 arms
  before the approach was adopted (which found the 150 s), and for the
  bytes of DN-2 and DN-3 to be bridged to the characters with `vstd`'s
  ASCII lemmas. The generator script is not in the repository: the
  tables in `device_name.rs` are the source, and a change to a word is a
  change to its three places, which the test against the reviewed copy
  catches if one is missed in the exec table and Verus if the
  specification and the exec table disagree.

### 2026-12-04, Rich-text sanitizer, partly verified

- **Component and properties**:
  [16. Rich-text sanitizer](verification.md#16-rich-text-sanitizer),
  never attempted before, in a new module `kyubi-core::rich_text`.
  Attempted and proved: HS-1, HS-2, HS-4, HS-5, HS-6, HS-7, HS-8, and of
  HS-3 the half that refuses. Not proved, because not built: HS-3's
  other half, a Matrix link that becomes a mention or in-app navigation,
  which needs component 4's parser for `matrix:` URIs and `matrix.to`
  links (ID-9, ID-11), and that parser is not written.
  - `sanitize` is proved equal to one specification function,
    `spec_sanitize`: a run over the input's tokens (`spec_run`, a fold
    of `spec_step`), then a `Close` for every node still open. Every
    property is a lemma over that function, and the conjunction
    `spec_sanitized_ok` is in the `ensures` of `sanitize` too, through
    `lemma_hs_the_answer_is_sanitized`.
  - HS-1 is `lemma_hs1_only_the_allowlist_makes_nodes` over the
    classification table and the clause of `spec_sanitized_ok` that
    every token comes from the input element its `source` names, which
    the table classifies as that token.
  - HS-2 is `lemma_hs2_what_survives_of_the_attributes`; HS-3's refusal
    is `lemma_hs3_a_matrix_uri_is_no_link`.
  - HS-4 is the two depth clauses of `spec_sanitized_ok`, with
    `lemma_hs4_every_start_is_within_depth` to spell the first out.
  - HS-5 is the three size clauses, the character boundary in
    `spec_token_from`, `lemma_hs5_a_cut_is_at_a_character_boundary` and
    `lemma_hs5_a_run_stops_only_at_a_limit`.
  - HS-6 is the two text clauses, with `lemma_hs6_what_a_start_is`.
  - HS-7 is `lemma_hs7_kept_colours_are_readable` over
    `lemma_hs7_adjusted_colours_contrast`, whose core is that white or
    black reaches 4.5:1 against every background.
  - HS-8 is the absence of a `requires`, and no recursion over the
    input.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F4c of milestone M6, as the entry "Attachment decisions" of this
  date says). No switch of model.

- **Size**: 1,099 exec lines and 2,252 proof lines (1,458 spec, 794
  proof), ratio 2.0, in `rich_text.rs` as committed. Counted as the
  entry "Attachment decisions" of this date says. Of these, 389 exec and
  706 proof lines are the table of 256 linear channel values, written by
  a generator script as a specification table, an exec table and their
  dispatchers. Without the table the module is 710 exec lines and 1,546
  proof lines (863 spec, 683 proof), ratio 2.2.

- **Effort**: part of the same agent session, about 75 minutes from the
  first experiment to the whole module verifying, in about 16 runs, and
  about 40 minutes more for what the advisor's second review and
  clippy's pedantic lints asked for, in 5 runs that all verified.
  - The design changed once before any proof. The first experiment cut a
    text by iterating its characters, and `str::chars` panics the
    API-safety check at the pinned release (below). The output's text
    runs then became references into the input, a position and a byte
    count, which needs no string to be built in the core.
  - The colour part (34 functions) failed once, on the bounds of the
    blend's products, closed with four `nonlinear_arith` asserts.
  - The attribute parsers failed once in two loops: an early `return`
    inside each needed the loop's invariant to say what the bytes are
    the bytes of (loop isolation).
  - The classification (a table of 38 tag comparisons and its exec
    mirror) verified on its first run.
  - The run: the exec loop was proved equal to `spec_run` on the first
    run that compiled (one before it stopped on `String::as_bytes`,
    which `vstd` does not specify; `as_str().as_bytes()` is).
  - The properties: the inductive step first exceeded the resource
    limit. The classification table was then marked
    `#[verifier::opaque]`, after which one case of thirteen failed, a
    text that fits whole, for want of the fact that a text is a start of
    itself. Thirteen asserts added to find that case were removed again.
  - After the proofs, exec code was reshaped for clippy's pedantic
    lints, which run on the verified crate too: `matches!` for matches
    that answer `true` or `false`, `u64::from` for widening casts, a
    `match` over a tuple for nested `Option`s, and helper functions
    where a `match` arm was a block. Each shape was first tried on a
    plain file with `clippy-driver`, which needs no cargo lock. None
    changed a specification.
  - Verification of the module alone, with the release's `verus` binary:
    110 verified, 17 to 22 s of verify time over three runs on a machine
    busy with other builds. In a profile of the version before the
    reshaping, `sanitize` took 3.6 s, the two lemmas that reveal the
    classification table 3.0 s and 2.7 s, and the inductive step 2.1 s.
    That is more than the 10 seconds verification.md's maintenance rule
    8 asks a change to explain: the cost is the classification table's
    string comparisons and the thirteen-case step, and neither was
    trimmed further.

- **Human help**: none. The inductive invariant (`spec_run_ok`) was the
  agent's: the run's counters are what they count, the output's depths
  are within the limit, every token comes from its input token, and the
  output's text is a start of the kept text, equal to it until the run
  stops.

- **Unsupported features met**:
  - Iterating a `str` by characters (`str::chars` in a `loop` with
    `next`) panics the API-safety check at the pinned release
    (`vir/src/safe_api.rs`, line 212: "no entry found for key"), the
    panic the companion's gotcha 9 records for `String == String`. The
    module reads bytes.
  - `String::as_bytes` has no specification in `vstd`; `as_str()` then
    `as_bytes()` has.
  - A `str` cannot be sliced without a call that carries a `requires`
    (`split_at`) or an unspecified result (`get`), so the core returns a
    byte count and the shell slices.
  - A specification function with dozens of string-literal comparisons
    is expensive wherever it is unfolded; `#[verifier::opaque]` and a
    `reveal` in the three places that read it keeps it out of the other
    proofs.

- **Trusted assumptions added**: none.

- **Spec review**: none by a person. Section 16 was rewritten in the
  same commit where the code departs from its sketch or fills what it
  left open, and each point is for the owner to confirm:
  - the input and the output are flat token lists, not trees;
  - the rule of HS-7, which no document had: the integer table, the
    4.5:1 test in integers, and the adjustment toward white or black an
    eighth at a time (Q142);
  - a background colour is not kept (Q142). The first version kept it,
    with a text colour adjusted against it, and the advisor's second
    review showed that HS-7 then failed for a text colour nested inside
    such an element: it was adjusted against the theme's background and
    drawn on another. The lemma had been true element by element and the
    property was not;
  - `div` is a paragraph, `thead` and `tbody` make no node, and
    `data-mx-maths` and an image's `width`, `height` and `title` are not
    kept;
  - a link's scheme is matched at the very start of the target, a code
    language is taken only from a class that is `language-` and a plain
    name, and a list's `start` only from one to nine digits;
  - a span is an inline node, a text run, a line break or an image.

  Tests in `kyubi-ui` (`rich_text_tests`) run token lists written by
  hand against expectations written apart from the specification, and
  compare the kept colours with WCAG's formula in floating point.

- **Upgrade breakage**: none yet.

- **Left unverified**: nothing in the core but HS-3's other half. No
  shell code calls the module: the HTML parser, the flattening of its
  tree into tokens and the renderer are not built, and section 16's
  **Not proved** lists what of them no proof covers.

- **Notes**: the advisor's review, before any code, asked for an input
  that needs no recursion or a recorded depth cap, for HS-7's rule to be
  written down with a fallback that always reaches the contrast, and for
  HS-3's dependency to be recorded and its clause kept. The functional
  specification was chosen over a relation so that "content is kept
  until a limit" (HS-5) and "any other tag keeps its text" (HS-1) need
  no clause of their own: the step function says what every token adds,
  and the exec code is that function.

### 2026-12-04, Room list (the navigator's lists and space edits), verified

- **Component and properties**:
  [14. Room list](verification.md#14-room-list), first attempt, a new
  module `kyubi-core::room_list`. The section was written for the merged
  cross-account room list, which [D38](architecture.md#decision-records)
  replaced with the navigator and whose space list view D59 dropped, so
  the task was to specify only what the navigator and space edits still
  need. Attempted and proved: RL-7, RL-8 and the new RL-10 to RL-15. Not
  proved: none of those attempted.
  - Withdrawn as superseded by D38, and not attempted: RL-2 (folding a
    room two accounts joined into one entry; the navigator lists it once
    for each account), RL-4 (the merged order across accounts; a tab
    keeps the order of the one account's list), RL-5 (which account
    opens a shared entry; an entry opens through its own account) and
    RL-9 (the account-filter override; the navigator has no account
    filter and no linked account list).
  - Waiting for a decision, and not attempted: RL-1 and RL-3 in their
    all-accounts forms, and RL-6. They are not superseded. D38's "all
    accounts" rail item is proposed and not accepted; if it is built,
    coverage is RL-13 once for each account and the counts are one
    account's (TH-6), and RL-6's union is needed only if a space two
    accounts joined is to be one tab there, which D59 leaves open.
  - RL-10 is `nav_tabs` with `lemma_rl10_tab_order`; RL-11 and RL-12 are
    `tab_lists` with `lemma_rl11_pinned_tab` and `lemma_rl12_space_tab`;
    RL-13 is the `ensures` of `tab_entries`; RL-14 is `kept_tab` with
    `lemma_rl14_kept_tab`; RL-7 is `space_editors` with
    `lemma_rl7_space_edits`; RL-15 is `space_edit_permit`, the type
    invariant of `SpaceEditPermit` and
    `lemma_rl15_only_offered_accounts_edit`. RL-8 is the absence of a
    `requires`.
  - The spec and the proof landed in one commit: the three failures of
    the first run that parsed were missing loop invariants, fixed
    without a change to any `spec fn` or `ensures`.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, `xhigh`, as the verus-prover
  in a T3 Code child task (Claude Code harness), run F4b of milestone
  M6. No switch of model. The advisor's review of the plan is recorded
  in the entry "Sending-account checks" of this date.

- **Size**: 185 exec lines and 322 proof lines (56 spec, 266 proof),
  ratio 1.7, in `room_list.rs`. Counted as the entry "Sending-account
  checks" of this date says.

- **Effort**: part of the same agent task. The module was written in one
  edit at about 20:50 UTC, while the build lock was held by other
  agents' runs, and first ran at 22:15: 24 of 27 functions and lemmas
  verified, and `kept_tab` and `tab_lists` failed postconditions at
  returns from inside their loops, because the invariants did not
  restate what was known before the loop (which tab is browsed, that the
  room is not left and is no space). With three invariants extended the
  second run verified everything: 27 verified, 0 errors. Verification of
  the module: 0.8 s in the solver (`--time` on a focused run). The
  unfocused gate over the whole crate, with this module, the
  notification decision and the other runs' modules in the tree, took
  208 s: 2,554 verified, 0 errors.

- **Human help**: none.

- **Unsupported features met**: a trigger may not hold arithmetic, so
  "tab `i + 1` is space `i`" is written "tab `k` is space `k - 1`", for
  `k` from 1.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. The properties RL-10 to
  RL-13 follow the spec TODO.md's item "Rewrite verification.md §14 for
  the navigator" gave, read against the filter the account actor builds
  (`tab_filter` in `kyubi_matrix::account::actor`) and matrix-sdk-ui
  0.20.0's `SpaceFilter`. Readings that are the agent's, stated in
  section 14 for the owner:
  - a tab lists a room unless the account has *left* it, as the actor's
    filter does, where the design's prose says "joined": an invited room
    is listed ([Q137](open-questions.md#for-the-user));
  - a space's tab reads the lists of that space that are top-level ones,
    and lists a room when some such list holds it, where the actor takes
    the first such list;
  - RL-7 takes "has joined the space" as an input of its own, so that an
    account outside the space is never offered whatever level is
    reported for it;
  - an account the candidates name twice gets a permit only if every
    entry for it may edit (`spec_edit_allowed`), as GT-6 reads a level
    listed twice.

  RL-14 (`kept_tab`) and the permit of RL-15 are additions: the first is
  the decision the open TODO item on a space left from elsewhere needs,
  and the second is rule 4's token for "an edit is sent only through an
  offered account". The tests in `kyubi-matrix/tests/room_list.rs` run
  one account's lists against a naive reading of the actor's filter and
  the candidates under every combination of membership, level and
  creator flags.

- **Upgrade breakage**: none yet.

- **Left unverified**: nothing in the core. The actor's `tab_filter` and
  `kyubi-ui`'s `nav_tabs` still decide the same things in the shell, and
  no space edit exists (TODO.md, "The navigator's lists from the core"
  and "Spaces: the rest of the module").

- **Notes**: "exactly these, in this order" is stated as the key pool
  states it (`retry_all`): places in the input, each admitted place
  held, each held place admitted, strictly ascending. The two loops were
  copied from there and needed no other hint.

  *Added 2026-12-05, after a second review by the harness's advisor
  tool.* **Spec review** above should have said what the first review,
  before any code, changed: that RL-6 and the all-accounts forms of RL-1
  and RL-3 are deferred and not superseded, that the withdrawn numbers
  are retired in place and the new ones start at RL-10, that the lists
  be stated in the shape the key pool already proves, and that a new
  permit goes into the token lists of verification.md and the Verus
  companion. The size was counted again on the committed text and is
  unchanged.

### 2026-12-04, Notification decision, verified

- **Component and properties**:
  [10. Notification decision](verification.md#10-notification-decision),
  first attempt, a new module `kyubi-core::notify`. Attempted and
  proved: NT-1 to NT-8 and a new NT-9. Not proved: none.
  - `decide_notification` equals the spec function `spec_notify`, and
    its `ensures` states NT-1, NT-3 and NT-4's answer directly; the rest
    is in lemmas over the spec model:
    `lemma_nt1_shown_only_when_allowed`, `lemma_nt2_content`,
    `lemma_nt2_merge_respects_every_account`, `lemma_nt3_own_accounts`,
    `lemma_nt4_one_notification_an_event`,
    `lemma_nt4_names_every_account`,
    `lemma_nt4_names_only_those_accounts`,
    `lemma_nt4_names_keep_their_order`,
    `lemma_nt4_a_kept_record_ends_the_event`,
    `lemma_nt7_label_and_images`, `lemma_nt8_activation` and
    `lemma_nt9_thread_replies`. NT-5 is `badge_total` with
    `lemma_nt5_totals`. NT-6 is the absence of a `requires`.
  - NT-9 is new: an event the shell reports as a thread reply is put to
    the thread rules' `reply_notifies` (TH-8, TH-9) over the same
    push-rule result NT-1 reads. It closes, on the core's side, the line
    of section 27's **Not proved** that the threads module asks
    `reply_notifies` before the notification decision.
  - NT-5 is amended: the total is held at the largest `u64` when the sum
    is larger, as TH-6 holds a room's count, since no `ensures` without
    a `requires` can promise an exact sum of any number of `u64`s.
  - The spec and the proof landed in one commit. The exec functions and
    every function of the spec model verified on the first run that
    compiled; what failed afterwards was one property lemma and its
    helper, and no `spec fn` of the decision and no `ensures` of an exec
    function changed while they were repaired.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**: `claude-fable-5-2`, `xhigh`, as the verus-prover
  in a T3 Code child task (Claude Code harness), run F4b of milestone
  M6. No switch of model. The advisor's review of the plan is recorded
  in the entry "Sending-account checks" of this date.

- **Size**: 271 exec lines and 719 proof lines (219 spec, 500 proof),
  ratio 2.7, in `notify.rs`. Counted as the entry "Sending-account
  checks" of this date says.

- **Effort**: part of the same agent task. The module was written in one
  edit at about 20:40 UTC and first ran at 22:02, after the first
  component was committed. Seven runs, each a few minutes of waiting for
  the build lock other agents shared:
  1. a compile error: a name bound by `matches` is not in scope on the
     right of `==>` when `&&` follows the pattern;
  2. Verus could not infer a trigger for a `forall` whose body is one
     nested `exists`; the two got explicit triggers;
  3. 30 of 31 verified, the two exec functions with their loops among
     them, with no hint in either loop.
     `lemma_nt4_one_notification_an_event`, which then stated all of
     NT-4, exceeded the resource limit;
  4. split into three lemmas, 32 of 33: the lemma for the names still
     exceeded the limit. The cause was a matching loop: its helper gave
     the solver "every record that names the event is named" and "every
     name comes from such a record" together, and each instance of one
     makes a term that the other fires on;
  5. the helper split by direction, 37 of 38: the "comes from a record"
     direction now failed its own postcondition, in the case where the
     last record does not name the event, where no record in view makes
     the conclusion's inner term relevant to the solver;
  6. the same with the case split on the last record restored: no
     change;
  7. the inner `exists` named as a predicate, `spec_from_a_record`, so
     that the conclusion holds the indexed name as a plain term: 38
     verified, 0 errors.

  No hint was trimmed afterwards: each run cost minutes of queueing.
  Clippy then asked for two edits of exec code, one arm for each answer
  in `meet` and `is_empty` for a length test, and the module verified
  again unchanged otherwise: 38 verified, 0 errors, 2.9 s in the solver
  (`--time` on a focused run). The unfocused gate over the whole crate,
  with this module, the room list and the other runs' modules in the
  tree: 2,554 verified, 0 errors, in 208 s through `cargo verus` and
  again, on the final text, in 272 s with the `verus` binary run on the
  crate root (`--cfg verus_only`, `--no-cheating`,
  `-V check-api-safety`), which waits for no cargo lock.

- **Human help**: none.

- **Unsupported features met**: the two syntax limits of runs 1 and 2.
  `'_` is accepted for an elided lifetime in an `impl View for T<'_>`,
  which clippy asks for.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. Readings that are the
  agent's, each isolated in one spec function and stated in section 10
  for the owner:
  - `content_allowed` is named by NT-2 and defined nowhere, so the
    module takes the literal reading of "no content for encrypted
    rooms": the message text is shown only at `full` and never for an
    encrypted room (`spec_shows_body`), and the sender from `sender` up
    (`spec_shows_sender`). [Q136](open-questions.md#for-the-user) asks
    the owner;
  - a notification that names several accounts is cut to the lowest of
    their content levels and carries an image only if all of them allow
    one (`spec_merged_level`, `spec_merged_images`), since any other
    rule shows something one of the named accounts' settings forbid;
  - an image is the sender's, so it is carried only where the sender is
    named;
  - a merged notification opens the context of the first account named,
    so that its target does not change under the user;
  - an account already named for an event gets nothing more
    (`AlreadyNamed`), and the checks of NT-1 and NT-3 come before the
    merge, so a muted account is never merged in.

  The inputs differ from the sketch: the event and its sender are
  identities interned for the whole profile, not Matrix identifiers,
  because NT-3 and NT-4 compare them across accounts and the actors'
  keys are per account; `already` holds what each named account's
  context allowed, which the merge needs. Text goes in and comes out as
  borrowed `&str` and is never compared. The tests in
  `kyubi-matrix/tests/notify.rs` are scenario tables written from the
  two design documents' prose.

- **Upgrade breakage**: none yet.

- **Left unverified**: nothing in the core. No shell code calls the
  functions: kyubi posts no notification (TODO.md, "Desktop
  notifications"). The profile-wide interner, the truth of the push
  rules' result and what the OS does with a notification are in section
  10's **Not proved**.

- **Notes**: the decision's exec code needed no proof text at all; the
  whole cost was in lemmas that say what the list of named accounts
  holds. A `forall` whose conclusion is an `exists` over another index
  is where it went wrong twice: as a pair of facts it loops, and alone
  it cannot be instantiated when its hypothesis has no indexed term. A
  named predicate for the inner `exists` settled both.

  *Added 2026-12-05, after a second review by the harness's advisor
  tool, which asked for the corrections and the trimming below.*
  - There were eight runs, not seven. Between runs 5 and 6 one more
    restated the helper's assertion in the postcondition's own terms and
    failed in the same way.
  - The two causes given for runs 4 and 5, a matching loop and a
    conclusion whose inner term the solver does not take up, are
    inferred from which changes made the failures go away. Neither was
    profiled.
  - "No hint was trimmed" no longer holds. The `verus` binary run on the
    crate root waits for no build lock, so the module was trimmed in six
    runs of about a minute each, one of which failed. 51 lines of proof
    text went: every assertion in the bodies of
    `lemma_nt3_own_accounts`, `lemma_nt4_a_kept_record_ends_the_event`
    and `lemma_nt4_names_keep_their_order`, the restated equations of
    the two names lemmas and of `lemma_nt8_activation`, and the whole
    witness block of `lemma_named_come_from_records`. The witness
    assertions of `lemma_records_are_named` are needed: without them its
    `assert forall` fails. The predicate `spec_from_a_record` moved up
    into the spec model (rule 15). The module verifies as before, 38
    verified and 0 errors, 1.2 s in the solver, and no `spec fn` of the
    decision and no `ensures` changed.
  - Size on the final text: 270 exec lines and 668 proof lines (219
    spec, 449 proof), ratio 2.5.
  - **Spec review** above should have said what the first review, before
    any code, changed: text goes in and comes out, where the plan had
    flags; a merged notification is cut to the lowest level among its
    accounts; events and senders are profile-wide identities; NT-5
    saturates; the thread rule got a number of its own, NT-9, and reads
    the push-rule result NT-1 reads; and `content_allowed` got one spec
    function and a question for the owner.
  - `kyubi-core` as committed before the trim (`0dabe10`) was verified
    apart from the shared working tree: exported from the commit and run
    through the `verus` binary with `--no-cheating` and
    `-V check-api-safety`, 2,498 verified, 0 errors.

### 2026-12-04, Key-pool policy (D55 and D56) and the fallback row's kind, verified

- **Component and properties**:
  [3. Key-pool policy](verification.md#3-key-pool-policy), a change to
  `kyubi-core::key_pool`, and
  [31. Renderer choice and fallback row](verification.md#31-renderer-choice-and-fallback-row),
  an addition to `kyubi-core::renderer`. Attempted and proved: KS-24 and
  KS-35 as changed, and RN-10, which is new. Not proved: none.
  - Both changes of specification are the owner's decisions of
    2026-12-03, not made to get a proof through. D55: the selection
    reaches the rows a feature module's renderer or the generic fallback
    draws. `RowKind` gains `Module`, `Fallback` and `Undrawn`;
    `spec_selectable` and `selectable` admit the first two and refuse
    the third, a row that nothing draws. D56: pinning or reporting a
    pooled row asks first. `RowAction` gains `Pin`, `Unpin` and
    `Report`. `spec_needs_confirmation` is unchanged ("the row is pooled
    and the action is not a read receipt"), so the new actions ask by
    it; the enumerated clauses of `needs_confirmation` and of
    `lemma_ks24_confirmation_only_for_acting_on_a_pooled_row` now name
    them.
  - RN-10 is `fallback_kind`: the row kind of a row of the fallback's
    table is `Undrawn` for the hidden row and `Fallback` for every
    other. It is in the core so that the shell does not decide which
    fallback rows are there to select.
    `lemma_rn10_the_selection_rests_on_what_the_fallback_draws` joins it
    to RN-4, RN-5 and RN-7: a row the table hides is never selected, and
    an unknown state event's stub always may be.
  - `lemma_ks35_the_selection_rests_on_messages_and_undecryptable_rows`
    became `lemma_ks35_the_selection_rests_on_the_rows_that_are_drawn`.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F4a of milestone M6, in Claude Code under T3 Code). No switch of
  model. The harness's advisor tool, a reviewer model whose ID the
  session does not show, reviewed the plan for this run's components
  once, before any code was written. It asked that the fallback's kind
  be derived from the core's own answer rather than chosen in the shell,
  which became RN-10, and that a hidden fallback row not be selectable.
- **Size**: 15 exec lines and 16 proof lines added to `key_pool.rs`, and
  12 exec and 35 proof lines to `renderer.rs`; ratio 1.9. Counted by a
  script written for this run, which is not in the repository, over the
  lines `git diff` adds: the lines of `spec fn` and `proof fn` items,
  `requires`, `ensures`, `invariant` and `decreases` clauses, `proof`
  blocks and `assert` statements are proof lines; every other code line
  is an exec line; comments and blank lines are not counted. `fmt.rs` is
  not counted.
- **Effort**: part of one agent session on 2026-12-04. Both modules
  verified on the first focused run (`key_pool` 139 verified, `renderer`
  20 verified, no errors). The gate run on the whole crate, with this
  run's other three changes in the tree, took a few minutes, most of it
  waiting on the build directory's lock; its result is in the commit
  message.
- **Human help**: none. The two decisions are the owner's.
- **Unsupported features met**: none.
- **Trusted assumptions added**: none.
- **Spec review**: the owner decided D55 and D56; nobody has reviewed
  the changed `spec fn`s and `ensures` against them. Three readings go
  beyond the decisions' text and are the owner's to confirm (the first
  two are [Q138](open-questions.md#for-the-user)):
  - D56 names pinning and reporting. `Unpin` asks first too, as
    TODO.md's pins item has it and as the actor refused it before. An
    unpin does not put the event's ID into room state, so it shows less
    than a pin; asking is the careful side.
  - `Report` covers a report of the row's event and a report of its
    sender made from the row. The second sends the sender's ID, not the
    event's, so it shows nothing about the row to the homeserver; the
    actor refused both before, and both ask now.
  - "A row nothing draws" (`Undrawn`) is not in D55. It covers the
    fallback's hidden row and a module's or the fallback's row in a view
    that draws none (the thread panel today), so that the selection
    never rests on an empty place.
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing in the core. The shell's side is tested,
  not verified: `kyubi-ui`'s `row_kind` converts a row and the
  dispatch's choice to a `RowKind` (a renderer's row to `Module`, the
  fallback's through `fallback_kind`), and the actor passes `confirmed`
  to `needs_confirmation` for a pin, an unpin and a report (EX-4).
- **Notes**: a module's renderer can still answer `Hidden` when it draws
  its row (an edit it applies itself). The core is told `Module` for
  such a row, since the renderer needs the window to answer, so the
  selection can rest on a row that draws as nothing (section 3,
  **Not proved**).

### 2026-12-04, Gate wiring, the room's unsupported-events setting and the timeline refill, verified

- **Component and properties**:
  [8. Gate evaluation](verification.md#8-gate-evaluation), a new
  submodule `kyubi-core::gate::wiring`;
  [31. Renderer choice and fallback row](verification.md#31-renderer-choice-and-fallback-row),
  an addition to `kyubi-core::renderer`; and
  [30. Timeline filter](verification.md#30-timeline-filter), an addition
  to `kyubi-core::timeline`. Attempted and proved: GT-8 to GT-13, RN-11
  and EF-10, all new. Not proved: none.
  - These are decisions the M6 shell made itself, in `kyubi-ui`'s
    feature state and in the account actor, which D15 places in the
    core. Each is a table or a one-line rule: `flag_value` (GT-8),
    `room_ready` (GT-9), `SettingsMemo` with `lookup_due` and
    `after_lookup` (GT-10), `gate_change` (GT-11), `ready_step` (GT-12),
    `refresh_due` (GT-13), `unsupported_events` (RN-11) and
    `refills_first_screen` (EF-10).
  - The lemmas state what the rules are for:
    `lemma_gt8_only_a_flag_read_as_true_is_on` joins GT-8 to GT-1 (with
    the flag off nothing is active);
    `lemma_gt10_a_lookup_after_every_change_and_none_repeated`;
    `lemma_gt11_services_run_exactly_while_active` (if services ran
    exactly while the earlier account-level resolution was active, they
    run exactly while the new one is);
    `lemma_gt12_ready_hooks_run_once`;
    `lemma_gt13_facts_are_read_again_on_recovery`;
    `lemma_rn11_the_rooms_value_else_the_accounts`;
    `lemma_ef10_a_refill_follows_a_replaced_list`.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F4a of milestone M6, in Claude Code under T3 Code). No switch of
  model. The harness's advisor tool reviewed the plan once before any
  code was written. It asked that the settings watch be a step with its
  state rather than a predicate, that one flag rule serve the account's
  flags and a room's, and that the unsupported-events rule say what a
  room's unreadable value does.
- **Size**: 134 exec lines and 199 proof lines in `gate/wiring.rs`, 23
  exec and 41 proof lines added to `renderer.rs`, and 26 exec and 43
  proof lines added to `timeline.rs`; ratio 1.5. Counted by the script
  that the entry "Key-pool policy (D55 and D56) and the fallback row's
  kind" of this date describes. `fmt.rs` is not counted.
- **Effort**: part of one agent session on 2026-12-04. `gate::wiring`
  verified on its first focused run (23 verified). The first version
  drew three clippy style warnings (two `match`es that are `matches!`,
  and a `new` without `Default`, renamed `unasked`). Verification time
  of the final version: see the commit's `just verify` run.
- **Human help**: none.
- **Unsupported features met**: the core does not use exec `==` on a
  struct of enums (the API-safety check); `gate_change` compares two
  `Resolution`s with private `same_tier`, `same_reason` and
  `same_resolution`, each proved equal to `==`.
- **Trusted assumptions added**: none.
- **Spec review**: none by a person. Readings fixed here, for the owner:
  a module without services is no longer told to stop them (GT-11; the
  shell sent `StopServices` to such a module before, which did nothing);
  `on_ready` counts the account as resolved once its server facts have
  arrived, as the shell did (GT-12); a room's
  `timeline.unsupported_events` that was read as a text which is none of
  the three values is `show` and does not fall back to the account's
  value, while a room whose lookup resolved nothing does fall back
  (RN-11, both as the shell did).
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing in the core. The shell's conversions and
  its carrying out of each answer are tested, not verified (sections 8,
  30 and 31, **Not proved**; EX-4).
- **Notes**: `SettingsMemo` keeps only the generation. The room's inputs
  hold Matrix identifiers and stay in the actor, which tells the core
  whether they equal those of the last answered lookup.

### 2026-12-04, Thread rules (the next unread thread) and the layout's thread tab, verified

- **Component and properties**:
  [27. Thread rules](verification.md#27-thread-rules), an addition to
  `kyubi-core::thread_rules`, and
  [1. Workspace and layout tree](verification.md#1-workspace-and-layout-tree),
  an addition to `kyubi-core::layout` (`layout/open.rs`). Attempted and
  proved: TH-13 and LT-43, both new. Not proved: none.
  - TH-13 is `next_unread`. Its specification orders the listed threads
    by `spec_steps_to`, the number of steps from the selected thread in
    the move's direction, wrapping, written piecewise without a modulo;
    `spec_nearest_unread` is a thread with an unread mark, other than
    the selected one, that no other such thread is nearer than. The exec
    code scans at most two ranges with `first_unread` or `last_unread`.
    `lemma_th13_the_nearest_unread_thread_is_one` shows that step counts
    are between 1 and the list's length and differ for different
    threads, so the answer is unique.
  - LT-43 is `Layout::open_thread_tab`, for
    [D60](architecture.md#decision-records). It is a new public edit
    with its own plan, `thread_tab_plan`, and its own post-state,
    `thread_tab_post`, which is built from the existing `open`
    machinery: `open_focus_post` for a context that is open (LT-19) and
    `open_create_post` with kind `Thread` for a new panel. The exec code
    reuses the private `find_op`, `open_existing`, `marked_by_op`,
    `create_plan_op` and `open_create`, so the well-formedness invariant
    (WF-1 to WF-17) is re-established by code that was already proved.
    Two small lemmas are new: `lemma_thread_tab_plan_lands` (the
    timeline's group is a live centre group that does not hold the start
    panel alone, so the plan can be carried out and lands where LT-16
    allows) and `lemma_thread_tab_lands` (the new panel is in the
    timeline's group, carries its thread mark, and the repair makes no
    link).
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F4a of milestone M6, in Claude Code under T3 Code). No switch of
  model. The harness's advisor tool reviewed the plan once before any
  code was written. For the thread tab it pointed at LT-16 (a tab in a
  docked timeline's group would break it), at WF-12 (an earlier thread
  panel elsewhere must lose its mark, so "no other mark changes" is
  "unchanged or cleared"), and at the option of a separate public edit
  that reuses the open machinery, which is what was built.
- **Size**: `thread_rules.rs` gains 60 exec lines and 128 proof lines,
  and `layout/open.rs` 62 exec lines and 202 proof lines; ratio 2.7.
  Counted by the script that the entry "Key-pool policy (D55 and D56)
  and the fallback row's kind" of this date describes.
- **Effort**: part of one agent session on 2026-12-04. `next_unread`
  failed its first gate run on the postcondition "none exactly when no
  other thread has an unread mark"; a proof block that names the witness
  and the case split fixed it on the second. Clippy then refused the
  code that brought the selection into range (it asked for
  `Option::filter`, whose closure Verus's exec code does not take), so
  the function was rewritten as a `match` with a guard and verified
  again. The thread tab was written twice. The first version put every
  thread tab in the timeline's own group and weakened the private
  `open_create`'s precondition to a dock-blind `plan_live`; it was
  dropped for the version that keeps LT-16 (below), which verified on
  its first run. Four gate runs on the crate in all (2373 verified and 2
  errors, then no errors), each several minutes of waiting on the build
  directory's lock, which two other prover runs shared.
- **Human help**: none.
- **Unsupported features met**: none. The exec code avoids `==` on
  enums, as elsewhere in the crate.
- **Trusted assumptions added**: none.
- **Spec review**: none by a person. Readings for the owner:
  - D60 and TODO.md's item say a thread tab is added to the timeline's
    own group. LT-16 (D17) keeps opened content out of a dock unless the
    opener's target link names it. So from a timeline in a dock
    `open_thread_tab` lands where a `Thread` open does, in the thread
    place or the centre, and LT-16 is unchanged. The other reading, a
    tab in the docked timeline's group, would have amended LT-16. One
    consequence: from a docked timeline with no thread place,
    `threads.tab_replaces` never replaces, since each thread lands in
    the default target and LT-30 replaces only in a thread place
    ([Q139](open-questions.md#for-the-user)).
  - "No other panel's mark changes" is stated as LT-30 states it: a mark
    changes only by being cleared, and the timeline's earlier thread
    panel, wherever it is, no longer carries the mark.
  - The new tab goes after the active tab of the group, as every open
    into a group does; the shell's earlier `insert` put it last.
  - TH-13: with no thread selected `Next` gives the first unread thread
    and `Prev` the last; the selected thread is never the answer, even
    when it is the only unread one.
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing in the core. `kyubi-ui`'s
  `tests/layout_props.rs` exercises LT-43 on four scenarios, which is
  tested, not verified. The thread list's conversion of its entries to
  marks, and the choice between `open_thread_tab` and `insert` by
  `threads.tab_replaces`, are the shell's (EX-4).
- **Notes**: the first version of the thread tab is worth recording as a
  near miss: it verified nothing wrong, but it would have changed what
  LT-16 says for one edit to get a simpler plan. Reading LT-16's text
  again, and the sentence in ui-and-keyboard.md that a docked timeline's
  threads open in the centre, settled it before any proof was run.

### 2026-12-04, Space hierarchy paging (descendants and the joined accounts), verified

- **Component and properties**:
  [28. Space hierarchy paging](verification.md#28-space-hierarchy-paging),
  additions to `kyubi-core::space`, which the entry "Space hierarchy
  paging" of 2026-12-03 verified. Attempted and proved: SH-5, SH-6 and
  SH-7, all new; SH-1 to SH-4 again, with SH-4's text changed to name
  the second constructor of the permit. Not proved: none.
  - `descendant_permit` (SH-5, SH-6) takes the panel's context, the
    asking account, the space to page and the chain of `ChildLink`s the
    browser holds down to it. `spec_chain_leads` is written without
    recursion: the first link starts at the panel's space, the last ends
    at the space asked about, each link's child is the next link's
    parent, and every link was listed by the asking account's page. The
    exec code walks the chain once.
  - `joined_by` (SH-7) is a filter over the accounts' joined sets.
    `spec_joined_by` is recursive over the list, and
    `lemma_sh7_exactly_the_accounts_that_joined` proves by induction
    that the answer holds every entry that joined, nothing else, and
    that the answer for a prefix of the list is a prefix of the answer,
    which is the order.
  - `lemma_sh5_a_descendant_is_paged_over_the_panels_chain` and
    `lemma_sh6_one_account_for_the_whole_tree` restate SH-1 and SH-2
    across both permit functions: the one-account clause holds for the
    tree as it held for the panel's own space.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F4a of milestone M6, in Claude Code under T3 Code). No switch of
  model. The harness's advisor tool reviewed the plan once before any
  code was written. It asked that each link carry the account whose page
  listed it, without which "another account's chain never grants a
  permit" would say nothing, and that "computed from local data alone"
  be listed as not proved.
- **Size**: `space.rs` gains 74 exec lines and 218 proof lines; ratio
  2.9. Counted by the script that the entry "Key-pool policy (D55 and
  D56) and the fallback row's kind" of this date describes.
- **Effort**: part of one agent session on 2026-12-04.
  `descendant_permit` failed its first gate run at the early return
  inside its loop: the loop's invariant did not restate that the panel's
  context is the asking account's, which loop isolation hides from the
  body. Two invariant lines fixed it. Clippy then asked for
  `let ... else` in place of the `match` that returned early, and of a
  `let ... else` it asks for `?`, which the API-safety check refuses. So
  the walk over the chain moved into a private `chain_leads`, whose loop
  needs no fact about the panel, and the permit function became one
  `match`; that version verified on its first run. `joined_by` and the
  induction lemma verified on the first run.
- **Human help**: none.
- **Unsupported features met**: none.
- **Trusted assumptions added**: none.
- **Spec review**: none by a person. Readings for the owner: "registry
  order" is the order of the list the shell passes, and the answer is a
  subsequence of it; an account listed twice is named once for each
  entry that joined; a chain link names its parent, so a browser cannot
  pass off a child of one space as a child of another.
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing in the core. No shell code calls either
  function yet (TODO.md, the spaces module): building the chain from the
  browser's own pages, and gathering the joined sets without a request,
  are the shell's, and section 28 lists them under **Not proved**.
- **Notes**: `HierarchyPermit` now has two constructors. Both name the
  panel's own account, which is all the paging call reads of it besides
  the space.

### 2026-12-05, Network decisions and the settings resolver (D48), verified

- **Component and properties**:
  [13. Network decisions](verification.md#the-egress-route), a change to
  `kyubi-core::egress`, and
  [2. Settings resolver](verification.md#2-settings-resolver), a change
  to `kyubi-core::settings` (`settings/derived.rs`). Attempted and
  proved: EG-6 and SR-15 as amended for
  [D48](architecture.md#decision-records), and with them every other
  property of the two components again (EG-1 to EG-20 and SR-0 to
  SR-22), since the changed definitions are read by their lemmas. Not
  proved: none.
  - This is a change of specification, made on the owner's decision of
    2026-12-03 and not to get a proof through. verification.md has
    stated the amended properties since then, and the code contradicted
    them until now.
  - EG-6: `spec_denial`'s `proxy_udp` is "`proxy` and UDP", without the
    exception for a third party, so `permit_safe` says that no `proxy`
    permit is for UDP. `spec_bypasses_proxy` no longer reads the
    transport: under `proxy` it is set exactly for a request the
    operating system carries out. `lemma_eg6_proxy_never_direct` now
    concludes that a `proxy` permit is never for UDP, and
    `lemma_eg6_proxy_udp_only_for_enabled_third_party` became
    `lemma_eg6_proxy_gets_no_udp`.
    `lemma_eg14_udp_only_for_a_third_party` now says that a UDP request
    is allowed only to a `direct` account; EG-14's own text, which
    speaks of `direct`, is unchanged.
  - SR-15: `calls_are_off` holds for `proxy` too, so `derived_policy`
    pins `features.calls = false` for it.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F4a of milestone M6, in Claude Code under T3 Code). No switch of
  model. The harness's advisor tool, asked midway through the run what
  to take next, put this change first, because the documents already
  stated the property and the code did not have it.
- **Size**: 2 exec lines and 27 proof lines changed in `egress.rs`, and
  4 exec and 2 proof lines in `settings/derived.rs`. Counted by the
  script that the entry "Key-pool policy (D55 and D56) and the fallback
  row's kind" of 2026-12-04 describes, which counts the lines a diff
  adds, so a changed line counts once.
- **Effort**: part of one agent session, on 2026-12-05. The edits were
  twelve replacements in `egress.rs` and three in `settings/derived.rs`.
  The first gate run failed on one lemma that the edits had missed:
  `lemma_eg14_udp_only_for_a_third_party` still said that a UDP request
  is allowed to a `proxy` or a `direct` account, which D48 makes false.
  It now says `direct` alone, and the second run passed (2554 verified,
  no errors). The failure is what the proof is for: the statement was
  not in the list of things to change.
- **Human help**: none. The decision is the owner's.
- **Unsupported features met**: none.
- **Trusted assumptions added**: none.
- **Spec review**: the owner decided D48; nobody has reviewed the
  changed `spec fn`s and `ensures` against it. One reading: D48 speaks
  of calls, and the egress rule is wider, refusing a `proxy` account
  every UDP permit. verification.md had already put it that way ("no UDP
  permit at all, since calls are its only UDP use"); a later feature
  that wants UDP behind a proxy needs its own decision.
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing in the core. No shell code asked for a
  `proxy` UDP permit, and no calls module exists; that a future one asks
  `route` before any UDP socket is the egress review's matter (D16).
- **Notes**: `bypasses_proxy` keeps its `transport` argument in
  `spec_bypasses_proxy`, unread, so that the permit's invariant and the
  callers' statements keep their shape.

### 2026-12-05, The composer's draft and a module's declaration, verified

- **Component and properties**:
  [32. The composer's draft](verification.md#32-the-composers-draft), a
  new module `kyubi-core::composer`, and
  [29. Registry duplicates](verification.md#29-registry-duplicates), a
  new submodule `kyubi-core::registry::declaration`. Attempted and
  proved: SL-1 to SL-5, RG-9 and RG-10, all new. Not proved: none.
  - `split_draft` (SL-1 to SL-5) classifies the composer's draft from
    its bytes and gives a command's name and arguments as offsets.
    `lemma_sl4_every_draft_is_one_of_three` and
    `lemma_sl3_a_commands_name_ends_in_one_place` state the partition
    and that the name's end is unique.
  - `check_declaration` (RG-9, RG-10) reads a module's egress entries
    once for each of six questions (`any_entry` over an `EntryQuery`)
    and reports seven faults; `sound` says there is none.
    `lemma_rg9_a_sound_declaration_switches_what_reaches_third_parties`
    and
    `lemma_rg10_a_sensitive_modules_flag_starts_off_and_only_tightens`
    say what a declaration without fault guarantees.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F4a of milestone M6, in Claude Code under T3 Code). No switch of
  model. The harness's advisor tool, asked midway through the run,
  advised verifying these two drafts in one gate run or deleting them.
- **Size**: 35 exec lines and 74 proof lines in `composer.rs`, and 117
  exec and 152 proof lines in `registry/declaration.rs`; ratio 1.5.
  Counted by the script that the entry "Key-pool policy (D55 and D56)
  and the fallback row's kind" of 2026-12-04 describes. `fmt.rs` is not
  counted.
- **Effort**: part of one agent session, written on 2026-12-04 as files
  the crate did not yet declare, and verified on 2026-12-05. The first
  gate run verified the declaration check and failed `split_draft` at
  its return inside the loop: the invariant did not restate that the
  draft starts with one slash, which loop isolation hides from the body
  (the same omission as in `descendant_permit` the day before). Two
  invariant lines fixed it, and the second run passed.
- **Human help**: none.
- **Unsupported features met**: none. `split_draft` takes bytes and
  returns offsets, because slicing a `&str` in exec code needs `vstd`
  specifications this crate does not use.
- **Trusted assumptions added**: none.
- **Spec review**: none by a person. Readings for the owner are in
  section 32 (which bytes end a command's name, one separator skipped, a
  lone slash) and these two for RG-9 and RG-10: a webview's two entries
  must be switched by the module's own flag, as the design's "under its
  flag" is read; the flag's restricted bit, which TODO.md listed as an
  input, has no rule in the design and is not read.
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing in the core. No shell code calls either
  function yet (TODO.md, Feature modules): the composer's use of the
  split and the startup check's use of `check_declaration` are shell
  tasks, and sections 29 and 32 list what they must do under
  **Not proved**. That a command's offsets fall between UTF-8 characters
  is argued in section 32 and not proved.
- **Notes**: `Maturity` and the transport and class enums repeat
  `kyubi-feature-api`'s by name; the shell converts name for name.

### 2026-12-05, The reveal permit and the idle settle rule, verified

- **Component and properties**:
  [19. Data root and the automation gate](verification.md#19-data-root-and-the-automation-gate),
  an addition to `kyubi-core::dirs`, and
  [33. The idle settle rule](verification.md#33-the-idle-settle-rule), a
  new module `kyubi-core::settle`. Attempted and proved: AG-5 to AG-8
  and IS-1 to IS-6, all new. Not proved: none.
  - `may_reveal` (AG-5 to AG-8) is the start gate asked again:
    `spec_fixture_session` is `gate_open` with its flag given, over the
    accounts held now, so the two cannot drift apart. The exec code
    calls `automation_may_start` and builds the permit from its answer.
    `RevealPermit` carries what was asked as an exec field, which
    `reveals` compares, and the whole question as ghost state under a
    type invariant.
    `lemma_ag5_a_fixture_session_is_the_start_gate_asked_again`,
    `lemma_ag6_nothing_is_shown_beside_real_accounts` and
    `lemma_ag7_a_refusal_never_names_the_flag` state the properties over
    the specification.
  - `Settle` (IS-1 to IS-6) keeps the whole history of observations as
    ghost state, and `observe` answers `spec_settled` of it. The
    specification is over the history's *still run*, `spec_run_start`, a
    recursive function. The exec state is the run's two revisions and
    the time of its first observation, tied to the history by the type
    invariant. `lemma_run` says what the run is (it starts in the
    history, everything from its start on is still, the observation
    before it is not), and the property lemmas follow from it:
    `lemma_is1_never_while_busy`,
    `lemma_is2_settled_only_after_a_quiet_period`,
    `lemma_is2_no_quiet_period`, `lemma_is3_a_quiet_period_settles`,
    `lemma_is4_a_run_needs_two_observations` and
    `lemma_is5_a_clock_set_back_is_no_time`.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F5b of milestone M6, in Claude Code under T3 Code). No switch of
  model. The harness's advisor tool, a reviewer model whose ID the
  session does not show, reviewed the plan for this run's components
  once, before any code was written. For these two it asked that the
  reveal specification be written over `gate_open`, that what is asked
  be an exec field the converters can match on, that the converters take
  the permit, that the OS-tree subcommands be listed as not proved, and
  that the settle rule be total for a clock that goes back and for a
  quiet period of zero.
- **Size**: `settle.rs` has 50 exec lines and 192 proof lines, and
  `dirs.rs` gains 54 exec and 115 proof lines; ratio 2.9. Counted by a
  script written for this run, which is not in the repository: the lines
  of `spec fn` and `proof fn` items, of `requires`, `ensures`,
  `invariant` and `decreases` clauses, of `proof` blocks, and of
  `assert` and `let ghost` statements are proof lines; every other code
  line is an exec line; comments and blank lines are not counted. For a
  changed file only the lines a line diff adds are counted. `fmt.rs` is
  not counted.
- **Effort**: part of one agent session on 2026-12-05. Both were written
  and iterated outside the crate, with the release's `verus` binary on
  one file (8 s a run), and declared in the crate once they verified.
  The reveal decision verified on its first run. The settle rule took
  three: a helper lemma lacked a call, and then the step itself failed
  its postcondition. That second failure was a defect in the exec code,
  not in the proof: the first version answered "not settled" when the
  clock had gone back, where the specification (and `kyubi-ctl`'s
  earlier rule, which saturates) settle a wait whose quiet period is
  zero. The code was changed to saturate. A script then deleted each
  one-line `assert` and lemma call in turn and kept the deletion when
  the module still verified: 15 of the settle rule's proof lines went,
  and one helper lemma with them. Clippy asked for `saturating_sub` in
  the step, which `vstd` specifies. Verification time of the final
  version: see the commit's `just verify` run.
- **Human help**: none.
- **Unsupported features met**: none. `reveals` compares two values of
  an enum with `matches!`, since the core does not use exec `==` on
  enums.
- **Trusted assumptions added**: none.
- **Spec review**: none by a person. Readings for the owner:
  - The same conditions hold for all four things a request may ask to
    see. `Reveal` is an input so that a permit is for one of them, and
    so that a later rule can tell them apart.
  - A refusal reuses `GateRefusal`, and is never `NoFlag`.
  - A session with no account is a fixture session, as the start gate
    has it.
  - Settle: a quiet period of zero still takes two observations that
    agree; a clock that went back counts as no time passed; the busy
    counter is taken as a `u64`.
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing in the core. `kyubi-automation` asks
  `may_reveal` on each request that shows something in clear, and its
  converters take the permit (`shown`, `convert`, `convert_model`,
  `convert_node`, `outline_fields`, `rasterize`); `kyubi-ctl`'s
  `until_idle` feeds `Settle`. Both are tested, not verified (EX-4). The
  OS-channel `a11y` subcommands read the operating system's tree in
  `kyubi-ctl`, where no permit reaches: they act on a flag the endpoint
  derives from a permit for `OsTree` (section 19, **Not proved**).
- **Notes**: `kyubi-ctl` now depends on `kyubi-core`, a new edge in the
  crate map. The step returns the next state and the answer as a pair
  rather than taking `&mut self`, as the core's other steps do.

### 2026-12-05, Matrix identifier and URI parsers (Matrix links), verified

- **Component and properties**:
  [4. Matrix identifier and URI parsers](verification.md#4-matrix-identifier-and-uri-parsers),
  in two new files of `kyubi-core::ids`, `ids/uri.rs` and
  `ids/percent.rs`. This entry continues
  [the one that proved ID-1 to ID-8 and ID-10](#2026-11-30-matrix-identifier-parsers-partly-verified).
  Attempted and proved: ID-9, ID-11 and ID-12. ID-12 is new: it covers
  `matrix.to` links, which the section had listed as a later addition
  and HS-3 needs. Not proved: none. With this entry every property of
  the section, ID-1 to ID-12, is proved.
  - ID-9 is `MatrixUri::parse`. Its `ensures` says that its answer, the
    value or the reason, is `spec_parse_matrix` of the bytes of the
    text, and that an accepted value is well formed (`uri_model_ok`).
    Over the specification: `lemma_id9_accepted_uri_is_well_formed` (the
    type sequence, each identifier UTF-8 that its grammar accepts, an
    action only where it fits, `via` values that are server names) and
    `lemma_id9_unknown_query_items_are_ignored`. The flag of the
    deprecated form is `deprecated_form`, which `MatrixUri::deprecated`
    returns.
  - "The decoded bytes are valid UTF-8" is `utf8_ok`, proved equal to
    `vstd::utf8::valid_utf8`. It is a loop over the scalars with vstd's
    `partial_valid_utf8` as its invariant, and one lemma,
    `lemma_first_scalar`, that relates the byte ranges the code reads to
    vstd's bit-level definitions through six `bit_vector` assertions.
  - ID-11 is `MatrixUri::format`, whose text has the bytes `spec_format`
    of the value, and `lemma_id11_uri_round_trip`:
    `spec_parse_matrix(spec_format(m)) == Ok(m)` for every well-formed
    `m`. It rests on `lemma_pct_round_trip` (decoding what was encoded
    gives the bytes back), `lemma_pct_encode_bytes` (what is written
    holds no byte that ends a piece) and `lemma_piece` (a piece without
    such a byte, followed by one or by the end, ends there).
  - ID-12 is `MatrixUri::parse_matrix_to` against
    `spec_parse_matrix_to`, with
    `lemma_id12_accepted_link_is_well_formed` and
    `lemma_id12_the_two_forms_are_apart`. `MatrixUri::parse_link`
    answers as `spec_parse_link`.
  - ID-3 (totality) has no clause of its own: no public function has a
    `requires`, and no function recurses over the text.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F5a of milestone M6, in Claude Code under T3 Code). No switch of
  model. The harness's advisor tool, a reviewer model whose ID the
  session does not show, reviewed the plan once, before any code. It
  said to probe three things before fixing the design (a UTF-8 check
  proved against vstd, the `u8 as char` cast, a type invariant over
  bytes); to state the path by explicit positions and write no general
  split; that a `matrix.to` link lies in a fragment and is no `matrix:`
  URI behind a prefix; and to run the specification's examples through
  the code.

- **Size**: `ids/uri.rs` has 568 exec lines and 1,201 proof lines (422
  spec, 779 proof), and `ids/percent.rs` 134 and 348 (104 spec, 244
  proof): together 702 exec and 1,549 proof, ratio 2.2. Counted by a
  script written again to the definition the first entry of 2026-11-29
  gives. It reproduces the figures earlier entries give for
  `appearance.rs` (30, 10, 25) and for `keys.rs` as it then was (281,
  292, 772), and is within six lines of those for `ids.rs`. Arrays of
  byte literals, which verusfmt writes one byte a line, count as exec
  lines. The 50 new lines of `fmt.rs` are not counted.

  Corrected on 2026-12-05, the day it was written. The first version of
  the script ended a function at the closing brace of a `match` inside
  its `ensures` and counted the body after it as exec, so this entry
  first gave 796 exec and 1,455 proof lines. The sizes of the four
  entries after it that name this script were corrected with it.

- **Effort**: about two and a half hours of one agent session on
  2026-12-05, after about forty minutes of reading shared with the
  session's other components.
  - A probe file with the UTF-8 check verified on its third run. The
    first two failed on the same mistake in the `bit_vector` assertions
    (below) and on three missing bounds.
  - `percent.rs` (25 obligations) verified on its first run.
  - `uri.rs` stopped five times before it reached the solver: three
    times on the keyword `via`, once on an `int` where a `nat` was
    inferred, and once on a moved value in a `proof` block together with
    a private name in a public lemma. The first run that reached the
    solver proved 58 of 60 obligations. The other two, `format` and the
    round-trip lemma, were over the resource limit.
  - Both were split into smaller functions. A profile then showed the
    round-trip lemma at the limit again (30 million units), and it was
    split a second time, into `lemma_type_word`,
    `lemma_formatted_entities` and the lemma itself.
  - The final two modules are 97 obligations and 27.9 million rlimit
    units. The costliest is `lemma_read_formatted_query` at 5.4 million.
    No function has a raised rlimit.
  - The gate on the whole crate passed twice on a machine that two other
    builds shared: 2692 verified and no errors in 264 s when the code
    was done, and 2748 in 289 s before the commit, after another run's
    modules had joined the crate.

- **Human help**: none.

- **Unsupported features met**:
  - **`via` is a keyword.** A variable of that name is a syntax error at
    the start of a `decreases` or an `ensures` clause, where Verus reads
    `decreases .. via ..`. The variables are `routes` and `servers`; the
    field and the accessor keep the name.
  - **No verified way from bytes to a `String`.** vstd specifies no safe
    `from_utf8` and no `char::from_u32`, `from_utf8_unchecked` is
    `unsafe`, and `u8 as char` covers ASCII only. So a link's
    identifiers stay bytes ([Q144](open-questions.md#for-the-user)), and
    `format` builds its text from ASCII bytes, one `u8 as char` at a
    time.
  - **A byte-string literal has no value in a specification.** For
    `let w: [u8; 4] = *b"via=";` the assertion
    `w@ =~= seq![b'v', b'i', b'a', b'=']` fails, while an array of byte
    literals has its value. The module expects clippy's
    `byte_char_slices`, which asks for the byte string.
  - **`use_type_invariant` on a value bound out of a `Result`** in a
    `proof` block is refused ("cannot move from exec place at this
    binding in non-executable context"). The invariant is read where the
    value is made and passed up in `ensures`.
  - **`==>` binds tighter than `<==>`**: `a ==> b <==> c` is
    `(a ==> b) <==> c`. Five `bit_vector` assertions were false as first
    written.
  - **A proof near its limit**, as earlier entries found: `format`
    passed one run and failed the next after an edit elsewhere in the
    module.
  - **Clippy in the erased build** asked for `is_ok()` where `matches!`
    stood, which vstd specifies, and for `is_empty()` on a slice, which
    it does not; the length is bound and compared with 0.

- **Trusted assumptions added**: none. `trusted.rs` is untouched. The
  proofs lean on vstd's UTF-8 lemmas (`partial_valid_utf8_extend`,
  `partial_valid_partial_invalid_utf8`, `is_ascii_chars_encode_utf8`),
  all proved in vstd, and on its specifications of `String::new`,
  `String::push`, `Vec::push`, `Result::is_ok`, `Result::ok`,
  `Option::is_some` and `Option::is_none`.

- **Spec review**: not reviewed by a person. What the agent did:
  - read the appendix of the specification at v1.19 (*URIs*) on
    2026-12-05 and wrote the two specification functions from it;
  - planted `false` as an extra postcondition in each of the 71 exec and
    proof functions of the two modules that have an `ensures`, one
    function a run: Verus rejected all 71;
  - wrote tests in `kyubi-matrix` (`tests/matrix_uri.rs`) with
    expectations written apart from the specification: the appendix's
    four `matrix:` and eight `matrix.to` examples, 38 texts that are
    refused with the reason each gets, `format` read back for values
    that need encoding, and 20,020 byte strings, percent-encoded into an
    alias, accepted exactly when `std::str::from_utf8` accepts them. All
    passed on their first run.

  The readings the specification leaves open are listed in section 4 of
  verification.md for the owner: the authority and the fragment are
  dropped, `join` is kept for a room with an event, the strict path, raw
  bytes that stand for themselves, group links, query keys as written,
  and the first known action.

- **Upgrade breakage**: none yet.

- **Left unverified**: turning a link's bytes into text and typed
  identifiers, in the shell (Q144). Nothing calls the parsers but the
  sanitizer ([TODO.md](../TODO.md)). The agreement with ruma's
  `MatrixUri` and `MatrixToUri` is not tested. There is no writer of
  `matrix.to` links and no way to make a value but by parsing.

- **Notes**: the specification is one function from the bytes to a value
  or a reason, where the identifier grammars are predicates with
  existential split points. So the reasons are exact, where an `IdError`
  only names a defect the text has, and the round trip is one equation.
  The pieces of a text are found by `stop_at`, the first byte from a
  position that ends a piece, and the round trip uses it through
  `lemma_piece` without arithmetic on positions.

  2026-12-07: the ID-11 proof recorded here is superseded. ID-15 changed
  what `format` writes (`spec_format` encodes an identifier with
  `to_encode` and writes a routing server as it stands) and removed
  `pct_encode` with `lemma_pct_round_trip` and `lemma_pct_encode_bytes`,
  on which this proof's round trip rested. ID-11 was proved again over
  the new text, by the same structure through `lemma_piece`, with
  `lemma_to_round_trip` and `lemma_to_encode_bytes` in their place; that
  proof is recorded in
  [the entry on the `matrix:` writer's encoding](#2026-12-07-matrix-identifier-and-uri-parsers-the-matrix-writer-takes-rumas-encoding-verified).

### 2026-12-05, Rich-text sanitizer (Matrix links), verified

- **Component and properties**:
  [16. Rich-text sanitizer](verification.md#16-rich-text-sanitizer), in
  `kyubi-core::rich_text`. This entry continues
  [the one that proved HS-1, HS-2 and HS-4 to HS-8](#2026-12-04-rich-text-sanitizer-partly-verified)
  and closes the half of HS-3 it left open. Attempted and proved: HS-3.
  Not proved: none. With this entry every property of the section, HS-1
  to HS-8, is proved.
  - `spec_link` has a branch ahead of the one HS-2 had: an `a` whose
    `href` satisfies `spec_matrix_link`, which is
    `spec_parse_link(..) is Some` of component 4, becomes the new kind
    `MatrixLink` with that `href`. `spec_link_ok` is unchanged.
  - `lemma_hs3_matrix_links_come_from_the_parser` says that only such an
    `a` becomes a `MatrixLink`, that its target is the `href`, and what
    an `a` becomes in each of the three cases.
    `lemma_hs2_what_survives_of_the_attributes` gained the clause that a
    `Link` is no Matrix link. `lemma_hs3_a_matrix_uri_is_no_link` holds
    as it was.
  - A `MatrixLink` is an inline (`spec_is_inline`), so it counts as a
    span under HS-5.

- **Kind**: core (`kyubi-core`).

- **Versions**: as the entry above.

- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover, in
  the same session as the entry above. No switch of model. The advisor's
  review of the plan asked for the parser's branch to stand ahead of
  `spec_link_ok` and leave it untouched, and for a variant that holds
  only the `href`.

- **Size**: `rich_text.rs` gained 10 exec lines and 37 proof lines (10
  spec, 27 proof), by the script of the entry above, as corrected there.

- **Effort**: about fifteen minutes of the session. The module verified
  on its first run with the change, in the gate run of the entry above.
  No existing proof needed a change: the classification is opaque to the
  inductive step.

- **Human help**: none.

- **Unsupported features met**: none.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. The tests of `kyubi-ui`
  (`rich_text_tests`) gained `matrix_links_come_from_the_parser`: eight
  targets of both forms that become Matrix links, each also put to
  `MatrixUri::parse_link`. The table of
  `links_keep_only_allowed_schemes` now holds refused Matrix links:
  three `matrix.to` targets that stay ordinary links and three `matrix:`
  targets that are no link.

- **Upgrade breakage**: none yet.

- **Left unverified**: nothing in the core. The shell asks
  `MatrixUri::parse_link` again for what a `MatrixLink` names; that it
  asks with the node's own `href` is the shell's.

- **Notes**: the node carries the target and not the parsed value, so
  the model stays a list of plain tokens and the property is one
  equivalence with the parser's specification.

### 2026-12-05, Poll ballots and drafts, verified

- **Component and properties**:
  [26. Poll tally](verification.md#26-poll-tally), additions to
  `kyubi-core::poll`, which the entry "Poll tally" of 2026-12-03
  verified. Attempted and proved: PL-13 to PL-17, all new. Not proved:
  none.
  - `next_ballot` (PL-13 to PL-16) is the ballot an account sends when
    the user toggles one answer. `spec_next_ballot` reads the ballot the
    account holds from its counted selections (`spec_held`, a recursive
    function that keeps the selections naming an answer, each once, up
    to `max_selections`), then takes the answer out (`spec_without`) or
    puts it in. The exec code follows it with two loops, and its
    postcondition says the answer is `spec_next_ballot`'s.
  - `lemma_pl16_a_ballot_is_counted_as_sent` ties the result to the
    tally's own specification: the ballot is not `spec_spoiled` and
    `spec_ballot` of it is the ballot itself, so PL-5 and PL-6 cut
    nothing from what is sent. `lemma_pl13_the_held_ballot`,
    `lemma_pl14_toggling_takes_out_or_puts_in` and
    `lemma_pl15_when_no_ballot_is_sent` state the other properties.
  - `check_poll_draft` (PL-17) reports the first failing condition of a
    drafted poll. Blank text is decided over UTF-8 bytes, read through
    `str::as_bytes`, so the proof needs no fact about UTF-8.
    `lemma_pl17_a_draft_that_is_sent` joins it to PL-10: a poll that
    passes has every answer it lists.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F5b of milestone M6, in Claude Code under T3 Code). No switch of
  model. The harness's advisor tool reviewed the plan once before any
  code was written. It asked that a toggle at a full ballot have its own
  numbered property, that the result be free of duplicates because two
  answers can share a key, that the creation bounds be read from ruma's
  source and the MSC's text, and that the actor's create path enforce
  the check.
- **Size**: `poll.rs` gains 116 exec lines and 459 proof lines; ratio
  4.0. Counted by the script that the entry "The reveal permit and the
  idle settle rule" of this date describes.
- **Effort**: part of one agent session on 2026-12-05, written and
  iterated outside the crate on a copy of the module (8 s a run for its
  74 functions). The first two runs stopped on syntax (`matches` with
  `&&` on the right of `==>` needs parentheses; a `choose` over
  `ballot.take(n - 1)[i]` had no trigger until the sequence had a name).
  The third verified everything. The trimming script then removed 12
  one-line asserts from the helper lemmas. Clippy, run on the crate
  afterwards, refused two forms in exec code: a `Vec::new()` followed by
  a `push` (it asks for `vec!`, which the API-safety check rejects, so
  `next_ballot` carries an `#[expect]`), and `as_str().as_bytes()` on a
  `String` (it asks for `String::as_bytes`, which `vstd` does not
  specify, so the `&str` is bound to a name first). The module verified
  again after both. Verification time of the final version: see the
  commit's `just verify` run.
- **Human help**: none.
- **Unsupported features met**: none new. The lists are `Vec<u64>` read
  through slices, as in the tally.
- **Trusted assumptions added**: none.
- **Spec review**: none by a person. Readings for the owner are in
  section 26: a toggle at a full ballot is refused; in a poll of one
  selection a new answer replaces the old; the draft check refuses a
  number of selections above the number of answers, a blank question and
  a blank answer, none of which MSC3381 spells out; blank is decided
  over bytes, so other Unicode spaces are text.
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing in the core.
  `kyubi_matrix::account::polls` asks `check_poll_draft` before it
  builds a poll start, which is tested, not verified (EX-4). No shell
  code calls `next_ballot` yet: `polls::Vote` still sends exactly one
  answer (TODO.md, "Voting for more than one answer").
- **Notes**: the property test in `kyubi-feature-polls`
  (`tests/ballot.rs`) checks `next_ballot` against a model written with
  sets, and against the core's own `tally`: every answer of the ballot
  it sends, and no other, counts the voter.

### 2026-12-05, The timeline's rebuild rule and the registry's command and binding keys, verified

- **Component and properties**:
  [30. Timeline filter](verification.md#30-timeline-filter), an addition
  to `kyubi-core::timeline`, and
  [29. Registry duplicates](verification.md#29-registry-duplicates), a
  change to `kyubi-core::registry`. Attempted and proved: EF-11 and
  RG-11, both new, and with RG-11 the properties RG-1 to RG-8 again,
  since `spec_same_key` changed under them. Not proved: none.
  - EF-11 is `rebuild_due`. Its specification, `spec_filter_differs`,
    quantifies over every type: some kind and name is admitted under one
    list of gates and not under the other. The exec code cannot try
    every name, so it walks the table for an entry that makes the
    difference (`spec_entry_differs`: the first registration of its
    type, an item, its module active under one list alone, and a type
    the fallback does not admit anyway), and
    `lemma_filter_differs_by_an_entry` proves the two the same.
    `lemma_ef11_a_rebuild_follows_a_changed_answer` and
    `lemma_ef11_the_filter_in_place_still_answers` state what the shell
    relies on: without a rebuild, the claim set in place admits every
    event as a new one would.
  - RG-11 adds `KeyKind::Command` and `KeyKind::Binding`, and a
    `context` field to `RegistryKey`, which `spec_same_key` reads for
    two bindings alone. This is a change of an existing specification,
    made to extend the keys and not to get a proof through: for every
    kind that existed, `spec_same_key` says what it said, which
    `lemma_rg1_same_key` now states with the binding set apart, and
    `lemma_rg11_commands_and_bindings` states the new kinds. The check
    and the outcome are unchanged.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F5b of milestone M6, in Claude Code under T3 Code). No switch of
  model. The harness's advisor tool reviewed the plan once before any
  code was written. It pointed out that "the filter's answer changed" is
  not the trigger the documents named ("the claim set changed") and is
  sound only if the filter is the claim set's sole reader, which was
  then checked in `kyubi-matrix`; it asked that the binding's context be
  a field of its own and not a string the shell joins, and that a
  duplicate command follow TODO.md's "reported like an action", with the
  conflict against the design's "startup error" recorded.
- **Size**: `timeline.rs` gains 19 exec lines and 123 proof lines, and
  `registry.rs` 11 exec and 12 proof lines; ratio 4.5. Counted by the
  script that the entry "The reveal permit and the idle settle rule" of
  this date describes.
- **Effort**: part of one agent session on 2026-12-05, iterated outside
  the crate on copies of the two modules. Both verified on their first
  run. The trimming script removed three asserts from the rebuild rule's
  lemmas. Verification time of the final version: see the commit's
  `just verify` run.
- **Human help**: none.
- **Unsupported features met**: none. `KeyKind` stays `Copy`, so a
  binding's context could not be its payload; it is a field of the key.
- **Trusted assumptions added**: none.
- **Spec review**: none by a person. Readings for the owner:
  - EF-11 departs from the wording of the design and of TODO.md, which
    asked for "the claim set changed". The claim set can change while
    terms 2 and 3 answer the same for every event, and then a rebuild
    builds the same items again. With the modules of this release no
    gate change makes a rebuild due: the only item types a module
    declares are the two names of the poll start, which the SDK or the
    fallback admits anyway. Section 30 records the reading and why it is
    sound.
  - The core cannot see term 1, the SDK's own filter, which keeps every
    state event. So a state type's claim makes a rebuild due that
    changes nothing: one rebuild too many, never one too few.
  - RG-11 treats a duplicate slash command like a duplicate action (a
    debug build refuses, a release build keeps the first), where the
    design says "is a startup error". Section 29 records the conflict.
  - Bindings are compared as text. Two spellings of one keystroke, or
    two predicates that match one panel, are not found.
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing in the core. `kyubi-feature-api`'s
  `Modules::check` passes commands and bindings and
  `Modules::rebuild_due` converts the table, and `kyubi-ui`'s feature
  state asks it before it reopens a timeline: tested, not verified
  (EX-4). The core's own slash commands and default bindings are not
  passed to the check.
- **Notes**: `spec_filter_differs` is symmetric and never holds between
  equal lists, so comparing against the gates the open timeline was
  built with, and keeping those when no rebuild is due, is the same as
  comparing step by step.

### 2026-12-05, Announcements, verified

- **Component and properties**:
  [34. Announcements](verification.md#34-announcements), a new module
  `kyubi-core::announce`. Attempted and proved: AN-1 to AN-8, all new.
  Not proved: none.
  - The announcer is one step, `Announcer::step`, whose three answers
    (what it keeps, what it says, when to step again) are those of
    `spec_step`. `spec_step` is built from small specification
    functions, one for each rule: `spec_heard` and `spec_hold` (a
    message for the focused room joins what waits), `spec_kept` (what
    waited for another room is dropped), `spec_assertive`,
    `spec_polite_due` and `spec_wait`.
  - The rate limit is a property of a run of steps, not of one.
    `spec_run` folds `spec_step` over a sequence of what each step was
    asked, from an announcer that has said nothing.
    `lemma_run_records_the_last_polite` shows by induction that the time
    the announcer keeps is that of the latest step that spoke politely,
    and `lemma_an2_at_most_once_every_two_seconds` concludes that two
    polite announcements with none between them are at least
    `POLITE_GAP_MS` apart. The exec side joins the run through `start`,
    whose result is `spec_run(steps, 0)` for every `steps`, and `step`.
  - The other lemmas state one property each over `spec_step`:
    `lemma_an1_only_the_focused_room`,
    `lemma_an1_a_room_left_is_forgotten`,
    `lemma_an2_polite_only_when_due`,
    `lemma_an3_messages_are_counted_once`,
    `lemma_an4_failures_are_assertive_and_immediate`,
    `lemma_an5_typing_is_never_announced` and
    `lemma_an6_what_waits_is_said_when_due`.
- **Kind**: core (`kyubi-core`).
- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.
- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F5b of milestone M6, in Claude Code under T3 Code). No switch of
  model. The harness's advisor tool reviewed the plan once before any
  code was written. It asked that the two-second limit be proved over a
  run of steps, as for the settle rule, that a step return a wake time,
  that counts be kept and not lists, and that the entry say what a move
  of the focus does to waiting messages and whether assertive
  announcements bypass the limit.
- **Size**: `announce.rs` has 229 exec lines and 377 proof lines; ratio
  1.6. Counted by the script that the entry "The reveal permit and the
  idle settle rule" of this date describes. The exec count is high
  because the module's types are plain data with many fields.
- **Effort**: part of one agent session on 2026-12-05, written and
  iterated outside the crate (7 s a run). Three runs stopped on syntax:
  `matches` beside `&&` and `==>` does not parse without parentheses, so
  the lemmas were restated with `is` and `->`; a trigger on a struct
  literal is refused. The fourth run verified all 25 functions, the run
  lemma included. The trimming script then removed six lines; tidying
  after it took one of them out together with a `let` that had been the
  trigger for the rest, and the proof failed until the step's own lemma
  call was put back. A trimmed proof can lean on a term nobody wrote as
  a hint. Clippy, run on the crate afterwards, asked for
  `saturating_sub` in the wake time's subtraction, which `vstd`
  specifies and which replaced one branch of the exec code, and for
  `Option::map` with a closure in `step` (below). The module verified
  again after both. Verification time of the final version: see the
  commit's `just verify` run.
- **Human help**: none.
- **Unsupported features met**: clippy's `manual_map` asks for
  `Option::map` with a closure where `step` computes the wake time; a
  closure in exec code would need a contract of its own, so `step` keeps
  the `match` under an `#[expect]`. Exec code matches on `Option` and
  enum values and does not compare them with `==`.
- **Trusted assumptions added**: none.
- **Spec review**: none by a person. Readings for the owner are in
  section 34: a message is judged against the focus of the step that
  hears it; messages that wait when the focus leaves their room are
  dropped; assertive announcements are not limited in rate; typing is
  never announced, where the design says "by default"; no sender is
  named when several users sent the waiting messages.
- **Upgrade breakage**: none yet.
- **Left unverified**: nothing in the core. No shell code calls the
  module: the announcer element, its timer and the text it writes are
  not built (TODO.md, the live-region announcer), and section 34 lists
  what they must do under **Not proved**.
- **Notes**: a step that says an assertive announcement leaves the
  waiting messages for a later step, and names a wake time that may be
  zero, so that a step says one thing.

### 2026-12-05, Timing schedule (the schedules and the phase), verified

- **Component and properties**:
  [11. Timing schedule](verification.md#11-timing-schedule), in
  `kyubi-core::timing`. This entry continues
  [the one that proved one delay](#2026-12-02-timing-schedule-one-delay-and-network-decisions-failed-spawns-lease-admission-helper-needed-partly-verified).
  Attempted and proved: TM-2, TM-3, TM-7, and TM-1, TM-4, TM-5 and TM-9
  for the schedules. TM-6 is proved as far as the core can state it:
  TM-2 for every schedule and TM-3 for every fan-out, of any number of
  accounts. Not proved: none that the core can state. TM-8 stays
  withdrawn.
  - `phase_in` states its answer as `spec_phase_in` and, over its
    arguments, the bound and the formula `seed mod period` (TM-7), with
    `lemma_tm7_phase_is_within_its_period` and
    `lemma_tm7_every_phase_is_reached`.
  - `startup_schedule` ensures `startup_ok`: every step is an account
    with its start delay, every account the draws name has a step, and
    the steps stand in the order of their delays, which also makes each
    account stand once.
  - `fan_out_schedule` ensures `fan_out_ok`: the same, with the gap that
    the account's least seed gives and the order of those seeds.
  - TM-1: `lemma_tm1_start_delays_are_within_bounds` and
    `lemma_tm1_gaps_are_within_bounds`.
  - TM-2: `lemma_tm2_a_start_lists_each_account_once` and
    `lemma_tm2_a_fan_out_lists_each_account_once`.
  - TM-3: `lemma_tm3_fan_out_steps_are_apart`, for any two steps of a
    fan-out, over `spec_time`, the sum of the waits up to a step.
  - TM-4: `lemma_tm4_a_start_depends_on_the_draws_alone` and
    `lemma_tm4_a_fan_out_depends_on_the_draws_alone`: two lists that
    hold the same draws give the same schedule.
  - TM-9: `lemma_tm9_a_start_delay_comes_from_the_accounts_own_seed` and
    `lemma_tm9_a_gap_comes_from_the_accounts_own_seed`.
  - TM-5 (totality) has no clause of its own: the three functions are
    public with no `requires`, and the selection's loop has a measure.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F5a of milestone M6). No switch of model. The advisor's review of
  the plan, before any code, said to test the function that would derive
  each account's delay from one seed: a linear mix passes TM-1, TM-2 and
  TM-4 while the accounts' delays keep the same differences at every
  launch. It said to take one seed for each account from the shell if no
  property ruled that out, which is what was built.

- **Size**: `timing.rs` went from 23 exec lines and 92 proof lines (13
  spec, 79 proof) to 160 exec lines and 1,006 proof lines (144 spec, 862
  proof), ratio 6.3, by the script of the entry "Matrix identifier and
  URI parsers (Matrix links)" of this date, as corrected there. The
  entry of 2026-12-02 counted the first version with another script, as
  34 and 78.

- **Effort**: about an hour of the session, most of it while the check
  of the earlier commit waited for the build directory. The module was
  developed with the release's `verus` binary on a copy, with a stub of
  `AcctId`.
  - The first run that reached the solver proved 54 of 56 obligations.
    The termination of `spec_time` failed (below), and so did the
    separation lemma.
  - The second run failed three: the comparison of two places in the
    order, which needs two `nonlinear_arith` facts and got its own lemma
    (`lemma_order_key`); the lemma that two ordered lists with the same
    things are the same list, over the resource limit as an induction on
    the lists and rewritten as an induction on the length of the prefix
    they agree on; and the separation lemma again, whose arithmetic
    moved into `lemma_one_more_gap`.
  - The third run passed: 60 obligations in the scratch copy, 3.0
    million rlimit units, the costliest `select` at 1.2 million. No
    function has a raised rlimit.
  - Clippy's pedantic lints then refused the shape of `select`'s loop: a
    `match` whose second arm only returns, and a `proof` block that ends
    a branch. The loop became an `if let`, with the proof of each step
    ahead of the `push` it supports, about `before.push(best)`. It
    verified at once.
  - The gate on the whole crate then failed where the copy had passed:
    2841 verified, 1 error. `lemma_tm3_fan_out_steps_are_apart` could
    not show the precondition of `lemma_one_more_gap`. The products
    `(k - 1 - i) * floor` and `(count - 1) * floor` are one number, and
    in the crate's context the solver did not see it. The lemma now
    names the count and the time before, and takes its two cases apart.
    The next gate passed: 2843 verified, 0 errors, in 369 s, with this
    module at 61 obligations.

- **Human help**: none.

- **Unsupported features met**:
  - **A measure on `int` must not go below zero.** `decreases i` on a
    specification function that calls itself with `i - 1` at `i == 0` is
    refused ("could not prove termination"), since the check is
    `0 <= new < old`. The measure is `i + 1`.
  - **`x as int < y`** in a `requires` of an `assert .. by` is a syntax
    error (the `<` is read as the start of generic arguments). The cast
    is in parentheses.
  - **`vec[i]`** fails the API-safety check, as gotcha 9 of the
    companion says; the chosen entries are read through `as_slice()`.
  - **A product with a specification constant is nonlinear.**
    `rank * raw_span()` needs `nonlinear_arith` although `raw_span()` is
    two to the 128.
  - **A copy outside the crate is not the gate.** The lemma that failed
    in the crate had passed three runs of the release's `verus` binary
    on the same text. The solver's context differs, and a proof that
    leans on two products being recognised as equal is one that can go
    either way.

- **Trusted assumptions added**: none. The proofs lean on
  `kyubi-core::key_pool`'s `lemma_acct_id_is_its_number` and on vstd's
  specifications of `Vec::new`, `Vec::push` and slice indexing.

- **Spec review**: not reviewed by a person. What the agent did:
  - planted `false` as an extra postcondition in each of the 36 exec and
    proof functions of the module that have an `ensures`, one function a
    run, on the sources as committed: Verus rejected all 36;
  - wrote tests in `kyubi-net` (`tests/timing.rs`) against a reference
    written from the timing table of accounts-and-crypto.md: 4,000
    starts and 4,000 fan-outs of up to seven draws over five accounts,
    under four bounds of a start and five of a gap, each also in three
    other orders, and 4,000 seeds under five periods.

  The readings are in section 11 of verification.md for the owner: one
  seed for each account, the least delay or seed of an account that is
  listed twice, the least gap of one unit, a gap before the first
  account too, and the order of a fan-out by the seeds.

- **Upgrade breakage**: none yet.

- **Left unverified**: drawing the seeds, waiting, and putting every
  account of one kind of action into one schedule, in the shell. Nothing
  calls the schedules or the phase yet ([TODO.md](../TODO.md)).

- **Notes**: both schedules are one selection, `select`, over entries of
  a rank and an account: it takes the entry that stands first among the
  accounts not taken yet, until none is left. Its loop ends because each
  entry taken stands after the one before, by a measure on the place in
  the order, so no counting argument is needed. That a schedule depends
  on the set of its draws rests on `lemma_ordered_lists_agree`: two
  lists in one strict order that hold the same things are the same list.

### 2026-12-05, Keyboard tools (hint mode), verified

- **Component and properties**:
  [15. Keyboard tools](verification.md#15-keyboard-tools), in a new file
  of `kyubi-core::keys`, `keys/hints.rs`. This entry continues
  [the one that proved which-key and the ranking](#2026-11-29-keyboard-tools-partly-verified).
  Attempted and proved: KT-4, KT-5, KT-6 and KT-7, and what KT-8 says of
  hint mode. Not proved: none. With this entry every property of the
  section, KT-1 to KT-11, is proved.
  - `hint_labels` ensures that it refuses exactly an alphabet with fewer
    than two distinct letters (KT-7), and otherwise `labels_ok`: one
    label for each target, the targets in reading order, and the label
    of each place the number of the place written in the alphabet's
    distinct letters with the labels' common length.
  - KT-4 is `lemma_kt4_one_distinct_label_per_target`: each target is
    named once, the labels have the one length `spec_label_len` fixes,
    no two are the same, and none starts another. Its core is
    `lemma_digits_tell_numbers_apart`: two different numbers below `k`
    to the `len` differ in a digit.
  - KT-5 is the order clause of `labels_ok` and
    `lemma_kt5_labels_follow_reading_order`, over
    `lemma_digits_follow_numbers`: of two numbers the lesser has the
    lesser digit at the greatest place where they differ.
  - KT-6 is `hint_narrow`, which ensures `narrowed_ok`, and
    `lemma_kt6_what_a_key_does`.
  - KT-7 is the first clause of `hint_labels` and
    `lemma_kt7_distinct_letters`.
  - KT-8: neither function has a `requires`, the length of a label is
    found by a loop with a measure, and its arithmetic is checked.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F5a of milestone M6). No switch of model. The advisor's review of
  the plan, before any code, said to check whether ui-and-keyboard.md
  defines reading order for targets (it does for tab groups only, so the
  rule is a reading and Q145), and to count the alphabet's letters after
  removing repeats.

- **Size**: `keys/hints.rs` has 233 exec lines and 844 proof lines (138
  spec, 706 proof), ratio 3.6, by the script of the entry "Matrix
  identifier and URI parsers (Matrix links)" of this date, as corrected
  there.

- **Effort**: about fifty minutes of the session, with the release's
  `verus` binary on a copy of the file.
  - Two runs stopped on quantifiers without a trigger: a `forall` whose
    variable occurred only under an `exists`, which got the predicate
    `labelled`, and one over `int` whose only term was a cast to
    `usize`, which is quantified over `usize`.
  - The first run that reached the solver proved 41 of 47 obligations.
    The six failures were a loop measure that went below zero, facts
    about the key that the loop of `hint_narrow` did not restate, a cast
    of a place to `usize` in a specification over a sequence of any
    length, and two lemmas that needed their witnesses named.
  - The fourth run passed: 47 obligations, 2.3 million rlimit units, the
    costliest `reading_order` at 0.3 million. No function has a raised
    rlimit.
  - Clippy's pedantic lints then asked for the reshaping the timing
    module had needed, in `reading_order` and `hint_narrow`: an `if let`
    for a `match` whose second arm only returns, and the proof of a step
    ahead of the `push` it supports. They also asked for
    `saturating_sub`, `*=` and `/=`, which vstd specifies or Verus
    takes. The file verified on the next run and in the gate on the
    whole crate (2843 verified, 0 errors). One line of the tests was
    reshaped for `assert_is_empty`.

- **Human help**: none.

- **Unsupported features met**:
  - **A loop's measure must not go below zero either**:
    `decreases count - reach` fails when the last step takes `reach`
    past `count`. The measure is the difference or 0.
  - **No sort without `Vec::set`**, as the entry "Keyboard tools" found.
    Reading order is found by taking, `n` times, the first target not
    taken yet. A list of flags says which are taken, and it is rebuilt
    with `push` at each step. That every target is taken follows from
    counting the set flags, not from a pigeonhole argument.
  - **`Seq::index_of` gives little to the solver**; a `choose` with the
    bounds written out proved where it did not.

- **Trusted assumptions added**: none. The proofs lean on vstd's
  specifications of `Vec::new`, `Vec::push`, `Vec::as_slice`, `Vec::len`
  and slice indexing.

- **Spec review**: not reviewed by a person. What the agent did:
  - planted `false` as an extra postcondition in each of the 21 exec and
    proof functions of the file that have an `ensures`, one function a
    run, on the sources as committed: Verus rejected all 21;
  - wrote tests in `kyubi-ui` (`hint_tests`): fourteen target counts
    from 0 to 200 under five alphabets, one with a repeated letter and
    one with a letter outside ASCII, with the label length worked out by
    multiplying and reading order by a sort; the alphabets that are
    refused; and every label of twelve targets typed letter by letter,
    with `backspace`, `escape` and letters that leave no label.

  The readings are in section 15 of verification.md for the owner, and
  the reading order of targets is Q145.

- **Upgrade breakage**: none yet.

- **Left unverified**: collecting the visible targets and their bounds,
  rounding the bounds to whole pixels (EX-1), reading the alphabet from
  `keyboard.hint_alphabet`, drawing the labels and dispatching the
  completed target's action, in the shell, which has no hint mode yet
  ([TODO.md](../TODO.md)).

- **Notes**: `hint_narrow` keeps no state: the shell holds the typed
  letters and passes them with each key, and the answer is a function of
  the labels, those letters and the key. The labels it is given need not
  come from `hint_labels`, since the function is public and total, so
  its contract says what happens when two labels are the same.

### 2026-12-05, Workspace and layout tree (the side of a new group), verified

- **Component and properties**:
  [1. Workspace and layout tree](verification.md#1-workspace-and-layout-tree),
  in `kyubi-core::layout` (`layout/edit.rs`, `layout/moves.rs`). This
  entry continues
  [the one on rects and transfer](#2026-11-30-workspace-and-layout-tree-rects-and-transfer-verified).
  The ledger lists no property of the section as open: LT-0 to LT-42
  were proved by 2026-11-30 and LT-43 on 2026-12-04. What its entries
  left for a later task is one strengthening, named in the notes of the
  entry "remaining gaps": the public `split` and `split_out` did not say
  on which side the new group stands, though the arena's edits did.
  Attempted and proved:
  - `Layout::split` (LT-3) now ensures `split_frame`: the new group
    stands beside the named one along the axis and on the side asked
    for, every tab group that was there keeps its panels, and every
    split but that group's parent is as it was. A refusal for a live
    group, a panel that is no start panel and a counter that is not
    spent now ensures `beside_err`, which says which of `TooSmall`,
    `DepthLimit` and `Full` it is.
  - `Layout::split_out` (LT-26) now ensures `placed_beside` for the new
    group and the panel's old group. `Arena::split_out_op` gained the
    same clause.
  - `Layout::insert` (LT-3) now ensures `insert_frame`.

  Not proved: none. No `ensures` was weakened, no `requires` grew, and
  no exec code changed.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F5a of milestone M6). No switch of model. The advisor agreed
  before any code that the ledger shows nothing open for this component
  and that the strengthening should come last.

- **Size**: the two files gained 13 proof lines, 11 lines of clauses and
  two asserted lines, and one `use` of two specification functions with
  its attribute, which the script counts as 2 exec lines. No executable
  statement changed. Counted by the script of the entry "Matrix
  identifier and URI parsers (Matrix links)" of this date, as corrected
  there.

- **Effort**: about twenty minutes of the session, with the release's
  `verus` binary on a copy of the 35 layout files. One run stopped on
  two missing imports. The next verified the two changed modules, 38
  obligations, with no error and no new hint beyond the two asserted
  lines in `split_out_op`: that the nodes after the last step are the
  nodes after the group was added, and so the placement holds. The gate
  on the whole crate passed with it (2843 verified, 0 errors). Rustdoc
  then refused three links from the edits' documentation to
  specification functions, which the companion warns of; the names are
  in code font now.

- **Human help**: none.

- **Unsupported features met**: none.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. The agent checked with `rg`
  that the callers of the three edits, in `kyubi-ui` and in the layout
  itself, need nothing of the old contracts that the new ones lack: each
  new contract is the old one and more.

- **Upgrade breakage**: none yet.

- **Left unverified**: nothing of the section. What a new group beside
  another leaves open is unchanged from the entry on rects and transfer:
  the frame fixes every split but the named group's parent and does not
  give that parent's new children and weights.

- **Notes**: the facts were already proved one level down, in
  `split_op`, `insert_op` and `add_group_beside`. The public edits only
  had to pass them on through `commit`, which keeps the arrangement it
  is given.

### 2026-12-05, Account state (the actor's steps), verified

- **Component and properties**:
  [18. Account state](verification.md#18-account-state), in
  `kyubi-core::account_state`. This entry continues
  [the one that proved AS-1 to AS-3](#2026-12-04-account-state-verified).
  That entry left the account actor with a state enum of its own, six
  states of which `Error` and `Stopped` had no counterpart in the core,
  and so with no call of `after_unknown_token`. Attempted and proved:
  AS-4 to AS-8, which are new, and AS-1 to AS-3 again over the larger
  enum. Not proved: none.
  - The enum has the States diagram's nine states and `Error` and
    `Stopped`. `SyncReport` is matrix-sdk-ui's `sync_service::State` by
    its variant names.
  - AS-4 (signed out stays) is in the `ensures` of `after_sync` and
    `after_stop`, and `lemma_as4_signed_out_stays` over one step of the
    machine.
  - AS-5 (sync reports) is `after_sync`, whose `ensures` gives the
    answer for each report and says that no answer syncs or sends unless
    the state did; `lemma_as5_sync_reports`.
  - AS-6 (stop) is `after_stop`; `lemma_as6_stop` adds that nothing but
    a rejected token leaves `Stopped`.
  - AS-7 (the phase) is `sync_phase`, which gives GT-13's `refresh_due`
    its `SyncPhase`; `lemma_as7_phase`.
  - AS-8 (the machine) is `at_start`, `spec_step` and `spec_run`, with
    `lemma_as8_no_step_restarts`, `lemma_as8_a_run_never_restarts` over
    a run and what follows it, and
    `lemma_as8_the_states_the_actor_enters`.
  - AS-2 now counts `Error` among the states that sync or send, and is
    stated of `after_stop` too.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F6 of milestone M6, in the Claude Code harness). No switch of
  model. The harness's advisor tool reviewed the plan for the run's four
  components once, before any specification was written. It asked that
  `Stopped` not be made a state that a restarted sync could never leave
  without saying so, and that the actor's three publishers read, step
  and publish in one atomic step; both are in the readings and in the
  shell.

- **Size**: the module is 110 exec lines and 223 proof lines, ratio 2.0;
  the change added 76 exec and 181 proof lines to the 35 and 46 of the
  entry above. Counted by the script of the entry "Matrix identifier and
  URI parsers (Matrix links)" of this date, as corrected there: a line
  diff against the committed file.

- **Effort**: about 25 minutes of one session for the specification and
  the proofs, after about an hour of reading shared by the run's four
  components. The proofs went through on the first run of the release's
  `verus` binary on a copy of the module with a stub for `SyncPhase` (18
  obligations, then 19 with `at_start`). Verification of the module:
  0.44 s, 0.1 s of it in the solver. The gate on the whole crate passed
  with it (2856 verified, 0 errors).

- **Human help**: none.

- **Unsupported features met**: none. The steps are matches over two
  enums, and the run lemmas are inductions over `Seq::drop_last`.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the agent did:
  - planted `false` as an extra postcondition in each of the 15
    functions of the module that have an `ensures`, one a run: Verus
    rejected all 15;
  - rewrote `kyubi-matrix/tests/account_state.rs`: every state under
    every step against tables written from the prose, every run of four
    events from every state (51,480 steps) for AS-4 and AS-8, the states
    reached from `Starting`, and the phase against GT-13 for every pair
    of states.

  The readings the proof fixed are in section 18 for the owner: `Error`
  and `Stopped` as states of the diagram, an idle sync service changing
  nothing, a sync that ended by itself stopping the account, no report
  starting a stopped account, and a stop keeping a signed-out account
  signed out.

- **Upgrade breakage**: none yet.

- **Left unverified**: the actor's `StateCell`
  (`kyubi-matrix/src/account/actor/state.rs`), which reads the state,
  asks the core and publishes the answer under one lock, converts the
  sync service's state to a `SyncReport` by its variant, and names a
  state for logs and snapshots. It decides nothing, so it falls under no
  exception class; that the three publishers go through it and in what
  order their steps happen is async control flow (EX-4), tested by
  driving the cell (`account_state::the_cell_`). The edges of the States
  diagram that are not built have no function in the core.

- **Notes**: before this change the sync task and the session task each
  published a state of their own, so the sync service's `Error`, which
  follows a rejected token, replaced `TokenRejected` in the UI. One cell
  and AS-4 end that. The actor used to publish `Starting` for an idle
  service and `Stopped` at every shutdown; both changed, and the
  automation protocol's `token_rejected` is `soft_logged_out` or
  `signed_out`. The actor still does not stop its send path by the
  state.

### 2026-12-05, Room list (the kept tab over batches), verified

- **Component and properties**:
  [14. Room list](verification.md#14-room-list), in
  `kyubi-core::room_list`. This entry continues
  [the one that proved RL-7, RL-8 and RL-10 to RL-15](#2026-12-04-room-list-the-navigators-lists-and-space-edits-verified).
  `kept_tab` (RL-14) was verified there and never called: matrix-sdk-ui
  replaces an account's list of spaces with a clear and an append, its
  stream may hand the two over in separate batches, and asked between
  them `kept_tab` finds no space and leaves the tab. Attempted and
  proved: RL-16, which is new. Not proved: none.
  - RL-16 is `kept_tab_after`, over the tab browsed, the kinds of one
    batch's changes (`timeline::DiffKind`) and the spaces once the batch
    is applied. Its `ensures` says that the answer is
    `spec_kept_tab_after`, that it is `Wait` exactly when the batch
    holds nothing or its last change is a clear, `Keep` exactly when it
    does not wait and the tab is still one of the account's, and
    otherwise `Browse` of RL-14's tab, which is the pinned tab, one of
    the account's tabs and not the tab browsed.
  - `lemma_rl16_waits_or_follows_rl14` says the same of the
    specification, with `spec_tab_after`: the tab the navigator browses
    after a step is the one browsed when it waits or keeps, and RL-14's
    otherwise.
  - `lemma_rl16_a_split_replacement_is_one_change`: through a first
    batch on which it waits the navigator keeps its tab, whatever the
    list holds in between, and the two steps end where one step over
    both batches ends.
  - `lemma_rl16_a_cleared_list_would_leave_the_tab` records why the wait
    is there.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F6 of milestone M6). No switch of model. The advisor's review of
  the run's plan changed this component's answer type: the first design
  returned a tab, which would have named the tab of a cleared list as
  kept and so broken RL-14's "always one of the account's tabs".

- **Size**: the change added 28 exec lines and 91 proof lines, ratio
  3.2, to a module of 181 and 326. Counted by the script of the entry
  "Matrix identifier and URI parsers (Matrix links)" of this date, as
  corrected there.

- **Effort**: about 25 minutes of the session, with the release's
  `verus` binary on a copy of the module and stubs for `AcctRef` and
  `DiffKind`. The proofs went through on the first run (35 obligations
  in the module), and again after the answer was changed from two
  variants to three so that the shell compares nothing: with `Wait` and
  `Browse` only, the shell had to see for itself whether the tab named
  was the tab browsed. Hints: one line, that the last change of two
  joined batches is the last of the second.

- **Human help**: none.

- **Unsupported features met**: none.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the agent did:
  - planted `false` as an extra postcondition in the function and its
    three lemmas, one a run: Verus rejected each;
  - wrote tests in `kyubi-matrix` (`room_list::rl16_`): every kind of
    last change after nothing, a clear or an append, for three tabs and
    three lists of spaces, against the rule written apart, and the tab
    after the step against `kept_tab`;
  - wrote tests in `kyubi-ui` (`nav_tab::tests`) that apply the SDK's
    clear and append to the mirror of an account's spaces as
    `AccountModel::apply` does, in one batch and in two, with the tab's
    space kept, gone, and the account's last space gone.

  The rule rests on the SDK following every clear of the list with an
  append. eyeball-im 0.9.1's `ObservableVector::append` broadcasts an
  append even when it adds nothing, and matrix-sdk-ui 0.20.0's
  `update_space_state_if_needed` appends after each clear (both read
  2026-12-05); the section lists it as not proved.

- **Upgrade breakage**: none yet.

- **Left unverified**: `kyubi-ui`'s `workspace/nav_tab.rs`, which
  converts each diff of a batch to its kind, the tabs to the core's and
  back, asks, and browses the tab the answer names. It decides nothing.
  The tab strip, which draws `nav_tabs` of the mirrored list, shows the
  pinned tab alone between the two batches ([TODO.md](../TODO.md)).

- **Notes**: the function keeps no state. Whether the navigator waits is
  read from the batch alone, so nothing has to remember that a
  replacement is under way, and a batch for an account the navigator
  does not browse is not asked about.

### 2026-12-05, Sending-account checks and the room list (the shell's decisions), verified

- **Component and properties**:
  [9. Sending-account checks](verification.md#9-sending-account-checks),
  in `kyubi-core::send`, and
  [14. Room list](verification.md#14-room-list), in
  `kyubi-core::room_list`. This entry continues
  [the one on the sending-account checks](#2026-12-04-sending-account-checks-verified)
  and the entry "Room list (the kept tab over batches)" of this date.
  The M6 shell task that wired both components listed the decisions it
  had written in `kyubi-matrix` between a core answer and its effect
  ([TODO.md](../TODO.md), "Shell-side decisions of the M6 wiring").
  Attempted and proved, all new: SA-9 to SA-12, RL-17 and RL-18. Not
  attempted: when `kyubi-ui` asks for a receipt permit, the first
  decision of that list, which stays in `workspace/receipts.rs` and open
  in TODO.md.
  - SA-9 is `receipt_public` over a `PrivacyRead`;
    `lemma_sa9_only_a_read_true_is_on`.
  - SA-10 is `typing_step`, which takes the `ReceiptPermit` by reference
    so that a notice is turned on only under a typing permit; its
    `ensures` is `spec_typing_step` with each flag spelled out, and
    `lemma_sa10_typing_follows_the_permit` says what is on afterwards.
  - SA-11 and SA-12 are `SendSession::check`, whose `ensures` gives the
    answer as `spec_session_send` and the session's confirmation as
    `spec_confirmed_after`;
    `lemma_sa11_an_unread_setting_permits_nothing` and
    `lemma_sa12_confirmed_by_a_permitted_confirmation`. It calls the
    unchanged `send_check` for a permit, so a permit's invariant (SA-7)
    is the old one.
  - RL-17 is `room_facts` over a `Membership`;
    `lemma_rl17_a_left_or_banned_room_is_on_no_tab`.
  - RL-18 is `required_level`;
    `lemma_rl18_a_missing_level_is_the_highest`.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F6 of milestone M6). No switch of model. The advisor's review of
  the run's plan asked that the core's API only grow here, since two
  shell tasks were compiling against `send_check`, `RoomFacts` and
  `EditorFacts`: the session wraps `send_check`, and the two room-list
  functions compute a field of the existing facts.

- **Size**: `send.rs` gained 104 exec lines and 212 proof lines (ratio
  2.0, now 296 and 518); `room_list.rs` gained 19 and 50 (ratio 2.6, now
  228 and 467). Counted by the script of the entry "Matrix identifier
  and URI parsers (Matrix links)" of this date, as corrected there.

- **Effort**: about 40 minutes of the session, with the release's
  `verus` binary on copies of the two modules and stubs for `AcctRef`,
  `AcctId` and `DiffKind`. Both went through on the first run (42
  obligations in `send`, 40 in `room_list`) with no hint beyond the
  calls of `lemma_acct_id_is_its_number` that `send_check` already
  makes. A first `editor_facts`, which built the whole `EditorFacts`,
  was replaced by `required_level` before any commit: the shell's
  conversion needs only the one field decided.

- **Human help**: none.

- **Unsupported features met**: none.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the agent did:
  - planted `false` as an extra postcondition in the 14 functions the
    change added, one a run: Verus rejected each;
  - wrote tests in `kyubi-matrix`: `send::sa11_sa12_` (every command of
    the existing universe, for both actors, joined or not, under each of
    the five outcomes of reading the setting, in a session that has and
    has not confirmed a send, against the rules written apart),
    `send::sa12_first_in_session_`, `send::sa9_sa10_`,
    `room_list::rl17_` and `room_list::rl18_`.

  The readings are in sections 9 and 14 for the owner. Two deserve a
  look: an actor without settings sends without a confirmation, the
  permissive end of `composer.confirm_send`, while a failed read
  refuses; and a command that is refused anyway now reports that reason,
  where the shell reported the unread setting first.

- **Upgrade breakage**: none yet.

- **Left unverified**: reading the settings through the room-scope
  lookups and turning the outcome into a `ConfirmRead` or a
  `PrivacyRead`; the SDK's membership into a `Membership`, variant by
  variant; the awaits between a decision and its effect (EX-4). When
  `kyubi-ui` asks for a receipt permit is still decided in the shell and
  is open, not an exception. That every typing permit costs a settings
  lookup is a cost, not a decision.

- **Notes**: `Refusal` gained `SettingUnread`, which `send_check` never
  answers with. The actor's typing notice is now keyed by the room's
  interned key beside the SDK's room, so the core compares keys.
  `kyubi_matrix::account::spaces` still reads a banned room as one the
  account knows when it previews a space's child, a choice of RL-17's
  kind that this run left where it was.

### 2026-12-05, Matrix identifier and URI parsers (the `matrix.to` writer and the constructors), verified

- **Component and properties**:
  [4. Matrix identifier and URI parsers](verification.md#4-matrix-identifier-and-uri-parsers),
  in `kyubi-core::ids` (`ids.rs`, `ids/uri.rs`, `ids/percent.rs`). This
  entry continues
  [the one on Matrix links](#2026-12-05-matrix-identifier-and-uri-parsers-matrix-links-verified),
  which left a value coming only from a parser and written only as a
  `matrix:` URI. Attempted and proved: ID-13 and ID-14, both new and
  written into section 4 before the code. Not proved: none.
  - ID-13 is `MatrixUri::format_matrix_to`, whose `ensures` says the
    text's bytes are `spec_format_matrix_to` of the value, and
    `lemma_id13_matrix_to_round_trip`: for every well-formed value `m`,
    `spec_parse_matrix_to(spec_format_matrix_to(m))` is `Ok` of `m`
    without its action. Under it: `lemma_to_round_trip` (decoding what
    `to_encode` wrote gives the bytes back), `lemma_to_encode_bytes`,
    `lemma_pct_decode_plain` (a text without `%` stands for itself,
    which a server name is), `lemma_read_via_item`,
    `lemma_read_to_query` and `lemma_to_formatted_query`.
  - ID-14 is `MatrixUri::of_user`, `of_alias`, `of_room` and `of_event`,
    each with the value it makes as its `ensures` and `uri_model_ok` of
    it, and `as_bytes` on `ServerName`, `UserId`, `RoomAlias`, `RoomId`
    and `EventId`, which gives the bytes with the fact that the
    identifier's grammar accepts them.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F6 of milestone M6). No switch of model. The advisor's review of
  the run's plan changed the specification before it was written: the
  writer was to reuse `format`'s encoding, and the advisor pointed out
  that a mention's link goes out in a message, so an encoding ruma would
  not write names kyubi (D23). The set is ruma's, read from its source.

- **Size**: 160 exec lines and 524 proof lines added, ratio 3.3:
  `ids/uri.rs` 117 and 369, `ids/percent.rs` 23 and 125, `ids.rs` 20 and
  30. Counted by the script of the entry "Matrix identifier and URI
  parsers (Matrix links)" of this date, as corrected there.

- **Effort**: about an hour of the session, with the release's `verus`
  binary on a copy of `ids.rs` and its two submodules. Four runs: a name
  that an exec function of the file already had, a `nat` where an `int`
  was declared, then 194 of 195 obligations with `lemma_read_to_query`
  over its resource limit, then all 196 once the reading of one `via`
  item was its own lemma (`lemma_read_via_item`). The largest new
  function then takes 5.0 million rlimit units of the 30 million a
  function has (`--time-expanded --output-json`). The writer, the
  constructors and the round-trip lemma went through as first written,
  on the lemmas the entry on Matrix links had left: `lemma_piece`,
  `lemma_sigil_first` and the shape of `lemma_read_formatted_query`.
  Verification of the three files: 35 s for 196 obligations.

- **Human help**: none.

- **Unsupported features met**:
  - **A typed identifier keeps a `String`, a link bytes.** The
    constructors go from text to bytes, which needs no trusted
    specification: `str::as_bytes` is specified, and vstd's
    `encode_utf8_valid_utf8` says the bytes are UTF-8. The other
    direction is still Q144.
  - **`use_type_invariant` of another module's type** was not tried:
    each typed identifier got an `as_bytes` in its own module instead,
    which states the grammar fact in its `ensures`.
  - **A lemma over its resource limit** in the first full run, with a
    server name's grammar, the percent-decoding and the stops of a query
    item in one context. Split, not given a higher limit.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the agent did:
  - read ruma's writer at the locked version (ruma-common 0.21.0,
    `percent_encode.rs` and `identifiers/matrix_uri.rs`) and wrote
    `is_to_plain` from its `PATH_PERCENT_ENCODE_SET`;
  - planted `false` as an extra postcondition in 22 of the 26 functions
    the change added, one a run (all but four of the five `as_bytes`,
    which are alike): Verus rejected each;
  - wrote `kyubi-matrix/tests/matrix_to.rs`: links to five users, three
    aliases, and three rooms with three lists of routing servers and
    three events each, every one compared with the text ruma's
    `MatrixToUri` writes for the same identifiers and read back by
    kyubi's parser and by ruma's; a `%` in an identifier; an action
    dropped; a constructed value through `format` and `parse`.

  The readings are in section 4 for the owner: ruma's encoding for
  `matrix.to` and not for `format`, `%` written as `%25`, and the action
  dropped.

- **Upgrade breakage**: none yet.

- **Left unverified**: that the shell writes mentions and permalinks
  with these functions, which nothing does yet; agreement with ruma
  beyond the samples of the test. A ruma upgrade that changes its encode
  set changes what D23 asks of `is_to_plain`: the test would show it.

- **Notes**: `format` still writes a `matrix:` URI with the stricter
  encoding of the earlier entry, so for an identifier that holds `=`,
  `+` or `!` it is not the text ruma writes. Nothing sends a `matrix:`
  URI today; TODO.md has the item. There is no constructor for an event
  in a room named by its alias, the deprecated form, and none that sets
  an action: a link kyubi writes names neither.

### 2026-12-05, Sending-account checks (when a permit is asked), verified

- **Component and properties**:
  [9. Sending-account checks](verification.md#9-sending-account-checks),
  in `kyubi-core::send`. This entry continues the entry "Sending-account
  checks and the room list (the shell's decisions)" of this date, which
  left one decision of the M6 shell task's list in `kyubi-ui`: when the
  window asks for a receipt permit. Attempted and proved, both new:
  SA-13 and SA-14. Not proved: none.
  - Both are `ReceiptWatch::step`, over what the watch notes, the focus
    state, the focused panel's newest row and whether its draft changed.
    Its `ensures` gives the watch afterwards and each of the three
    things it hands out as `spec_watch_step` says, that a read permit is
    the focused panel's and is not the one noted, that a typing permit
    is the focused panel's after a change of its draft, and that the
    notice noted as on afterwards is one a typing permit is issued for.
  - `lemma_sa13_a_read_receipt_is_asked_once`: when a read permit goes
    out, that a second step with the same focus and newest row hands out
    none, and that a step under which none is issued leaves nothing
    noted.
  - `lemma_sa14_no_typing_notice_outlives_its_permit`: when a typing
    permit goes out, exactly when the notice that is on is ended, and
    what is noted afterwards.
  - The permits are still issued by `receipt_permit`, which the step
    calls, so SA-1, SA-2 and a permit's invariant (SA-7) are untouched.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F6 of milestone M6). No switch of model. The advisor's review of
  the run's plan asked for the result of the hand-over to be fed back to
  the watch, since the shell had noted a receipt only once the actor
  took its permit; `read_not_taken` and `typing_not_taken` are that.

- **Size**: 108 exec lines and 140 proof lines added, ratio 1.3;
  `send.rs` is 404 and 658 with it. Counted by the script of the entry
  "Matrix identifier and URI parsers (Matrix links)" of this date, as
  corrected there.

- **Effort**: about 30 minutes of the session, with the release's
  `verus` binary on a copy of the module. The proofs went through on the
  first run, 51 obligations in the module, with no hint: the step is
  matches and comparisons, and both lemmas follow from unfolding the
  specification. Clippy then asked for an `if let` in place of a `match`
  with one pattern, which verified unchanged. Verification of the
  module: 1.4 s, 0.5 s of it in the solver.

- **Human help**: none.

- **Unsupported features met**: none. Two contexts are compared field by
  field, as `receipt_permit` does, since `==` on a derived type has no
  specification in exec code.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the agent did:
  - planted `false` as an extra postcondition in the seven functions the
    change added, one a run: Verus rejected each;
  - wrote two tests in `kyubi-ui` (`workspace::receipts::tests`) that
    step a watch through the facts the workspace reports: new rows, a
    window that loses and regains activation, focus moving to the same
    room through another account and back, a panel without a context, a
    draft typed, emptied and left for another account's room, and
    permits that were not taken.

  The specification was written from the code it replaces (`update_read`
  and `update_typing` of `workspace/receipts.rs`), and differs from it
  in one place, which section 9 lists as a reading: a permit the actor
  did not take leaves nothing noted, where the shell kept its earlier
  note.

- **Upgrade breakage**: none yet.

- **Left unverified**: `kyubi-ui`'s `workspace/receipts.rs`, which
  builds the focus facts, says whether the focused panel's draft
  changed, runs the step and carries its answer out in order. Whether
  the panel whose composer changed is the panel that has focus is one
  comparison of two panel numbers there, reported to the core as a flag.
  That the step runs after every change, and the order of the hand-overs
  against the actors' own awaits, is the UI's and the actors' (EX-4).

- **Notes**: with this entry every decision the M6 shell task listed
  under "Shell-side decisions of the M6 wiring" is the core's, except
  the two that TODO.md still names: the cost of a settings lookup for
  each typing permit, which is no decision, and the membership a space's
  child preview reads, which this run did not touch.

### 2026-12-05, The flag as read, the preview's source, the editor shown and new messages (the shell's decisions), verified

- **Component and properties**:
  [29. Registry duplicates](verification.md#29-registry-duplicates), in
  `kyubi-core::registry` (RG-12);
  [28. Space hierarchy paging](verification.md#28-space-hierarchy-paging),
  in `kyubi-core::space` (SH-8);
  [14. Room list](verification.md#14-room-list), in
  `kyubi-core::room_list` (RL-19); and
  [34. Announcements](verification.md#34-announcements), in
  `kyubi-core::announce` (AN-9). The M6 shell tasks listed decisions
  they had written in shell crates ([TODO.md](../TODO.md), "Shell-side
  decisions of the M6 wiring", the item on the live-region announcer and
  the finished item on the startup check of declarations). Run F7 moves
  them into the core. Attempted and proved, all new: RG-12, SH-8, RL-19
  and AN-9.
  - RG-12 is `flag_as_read` over a `FlagRead`.
    `lemma_rg12_a_flag_as_read_only_adds_faults` says that a declaration
    read with no flag has every fault it has with any flag the shell
    could have found, and `lemma_rg12_what_each_reading_gives` says what
    each reading is.
  - SH-8 is `preview_source` over an optional `Membership`;
    `lemma_sh8_the_store_answers_for_a_joined_or_banned_room`.
  - RL-19 is `first_editor` and `next_editor`;
    `lemma_rl19_every_offered_account_has_its_turn`.
  - AN-9 is `new_messages`, in the new submodule `announce::rows`. It
    calls EF-10's `refills_first_screen` for the refill rule and does
    not state that rule a second time;
    `lemma_an9_history_is_never_announced`.

  Wired without a new proof: `kyubi-ui`'s `threads::MarkRead` reports a
  `PrivacyRead` and asks SA-9's `receipt_public`, where it read
  `privacy.receipts.public` and decided for itself.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F7 of milestone M6, in Claude Code under T3 Code). No switch of
  model. The harness's advisor tool, a reviewer model whose ID the
  session does not show, reviewed the run's plan once, before any code.
  It said to add to the core's API and change none of it, since a shell
  task was compiling against it; to pass what the shell does not know,
  could not read or does not have as a fact, and let the core pick what
  it counts as; to call EF-10 for the refill rule; and that
  `declaration_of` made three choices (no flag, an unreadable default,
  the merge kinds), not one.

- **Size**: 179 exec lines and 204 proof lines added (63 spec, 141
  proof), ratio 1.1: `registry/declaration.rs` 49 and 59, `space.rs` 18
  and 18, `room_list.rs` 18 and 58, and the new `announce/rows.rs` 94
  and 69. Counted by a script written again to the definition the first
  entry of 2026-11-29 gives. Before it was used it gave 467 proof lines
  for `room_list.rs` as it stood, the figure the entry "Sending-account
  checks and the room list (the shell's decisions)" gives, and 225 exec
  lines against that entry's 228; for `announce.rs` it gave 231 and 381
  against the 229 and 377 of the entry "Announcements".

- **Effort**: one session for the whole run. After about 25 minutes of
  reading for the run's six items, these four took about 10 minutes to
  write, with the release's `verus` binary on a harness of the new
  blocks and stubs for what they import (6 s a run). All four verified
  on the first run, with no hint beyond the two `vstd` lemmas RL-19's
  wrap names and the witness asserts copied from `space_editors`. The
  harness held 42 obligations then, the functions that already stood in
  `registry/declaration.rs` among them; the new code is 8 in
  `announce::rows`, 8 for SH-8 and RL-19 together and 5 for RG-12. The
  gate in the crate gave 2,942 verified, 0 errors.

- **Human help**: none.

- **Unsupported features met**: none in Verus. verusfmt 0.7.4 lays out a
  `matches!` that follows `&&` in a `let` with its arguments at the
  statement's indent, so that test became a private function
  (`adds_at_end`).

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the agent did:
  - planted `false` as an extra postcondition in each of the 13
    functions the change added, and in the 7 that stand beside them in
    `registry/declaration.rs`, one a run: Verus rejected all 20;
  - wrote tests against rules written apart from the specifications:
    `declaration::rg12_` in `kyubi-feature-api` (every reading, and
    every test module's faults under it against its faults with no flag;
    a module that registers no flag), `room_list::rl19_` and
    `room_list::sh8_` in `kyubi-matrix`, and `announce_tests::an9_` in
    `kyubi-ui` (a property test over random batches, and examples of a
    first load, a refill, back-pagination, an own message and a local
    echo).

  The readings are in sections 14, 28, 29 and 34 for the owner, and
  TODO.md lists them ("Review what the M6 F7 run wrote").

- **Upgrade breakage**: none yet.

- **Left unverified**: finding a module's flag among the settings it
  registers and reading its default's JSON (EX-5); the conversions of
  the SDK's `RoomState`, eyeball-im's `VectorDiff` and the actor's
  `RowContent` and `SendState` into the core's enums, variant by
  variant, which decide nothing; the awaits between a decision and its
  effect (EX-4). That matrix-sdk previews a joined and a banned room
  from its store, and that its timeline adds new events at the end and
  history elsewhere, are facts about the library that SH-8 and AN-9 rest
  on and do not prove.

- **Notes**: `new_messages` takes each row with the place of its diff,
  so the core reads one flat list and the proof is the one
  `space_editors` has. A first design took the diffs with their rows
  nested, which would have needed a loop in a loop for the same
  property.

### 2026-12-05, Notification decision (what the notification path decides), verified

- **Component and properties**:
  [10. Notification decision](verification.md#10-notification-decision),
  in the new submodule `kyubi-core::notify::report`. This entry
  continues
  [the one on the notification decision](#2026-12-04-notification-decision-verified).
  The M6 shell task that built desktop notifications listed what it had
  decided in `kyubi-matrix` and `kyubi-ui` around `decide_notification`
  ([TODO.md](../TODO.md), "Shell-side decisions of the M6 wiring" and
  "Desktop notifications"). Attempted and proved, all new: NT-10 to
  NT-15.
  - NT-10 and NT-14 are `NotifySession::step`, a step over each flagged
    event and each state of the account's room list in the order they
    arrive. `lemma_nt10_nothing_before_the_first_completed_sync` is over
    any run of things heard from `start`: an event is reported exactly
    when it is a timeline event and a state that follows a completed
    sync was heard before it. `lemma_nt14_an_invite_is_not_reported`.
  - NT-11 is `counts_as_encrypted`;
    `lemma_nt11_an_unknown_room_shows_no_text` joins it to NT-2 through
    `lemma_nt2_content`.
  - NT-12 is `settings_as_read` over a `NotifyReads`;
    `lemma_nt12_a_setting_as_read`.
  - NT-13 is `thread_rules_apply`;
    `lemma_nt13_the_rooms_answer_decides_when_known`.
  - NT-15 is `posted_text`, which builds the two strings and whose
    `ensures` gives each as a specification over the notification's
    view; `lemma_nt15_what_is_posted`.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F7 of milestone M6). No switch of model. The advisor's review of
  the run's plan, described in the entry above, said of this component:
  not to bake the account-level thread flag into the core as if it were
  the room's answer, but to make the fallback the core's visible choice;
  to check whether sliding sync delivers old events after the first
  response, and if so to record it as not proved and as a question, and
  not to pick the timestamp rule; and to check whether the existing
  mock-server tests deliver their event in the first sync.

- **Size**: the module is 180 exec lines and 334 proof lines (116 spec,
  218 proof), ratio 1.9. `notify.rs` gained the 8 lines that declare and
  re-export it. Counted by the script of the entry above.

- **Effort**: about 10 minutes to write, in the same session, with the
  release's `verus` binary on a copy of `notify.rs` and
  `thread_rules.rs` with a stub for `AcctRef` (10 s a run). The module
  verified on its first run: 25 obligations as committed, of the 103 the
  harness holds. `posted_text`'s loop needed the two facts about `push`
  and `drop_last` that its invariant names, written with the code. Two
  changes after the first run, neither to a specification: the test of a
  state became a private function, for the formatter (the entry above);
  and the loop's `if let` inside an `if`, which clippy refused in the
  gate's lint stage, became an option bound first and one `if let`. The
  gate in the crate gave 2,977 verified, 0 errors, with this module and
  the one of the entry below.

- **Human help**: none.

- **Unsupported features met**: a `let` chain. Clippy's `collapsible_if`
  asks for `if a && let Some(x) = y` where an `if let` is the whole body
  of an `if`, and Verus answers "Verus does not currently support `let`
  expressions in conditions". The option is bound first
  (`labels[at].as_ref()` under the condition, else `None`) and matched
  by one `if let`; `Option::as_ref` has a specification in vstd and
  passes the API-safety check. A generic enum (`Read<T>`) with a generic
  specification function and a generic private exec function verified
  and passed the API-safety check; the type has no derive, since
  `NotifyReads` is passed by value once.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the agent did:
  - planted `false` as an extra postcondition in each function and lemma
    of the module, one a run: Verus rejected every one;
  - wrote tests in `kyubi-matrix` against rules written apart from the
    specifications: `notify::nt10_nt14_` (every run of four things
    heard, 4,096 runs), `notify::nt11_`, `notify::nt12_` (the defaults
    against configuration.md's, each single failed read),
    `notify::nt13_` and `notify::nt15_` (the title and body of shown and
    merged notifications), and the mock-server test
    `notify::facts::nothing_from_the_first_sync_is_reported`.

  The readings are in section 10 for the owner, and one is a question:
  [Q147](open-questions.md#for-the-user).

- **Upgrade breakage**: none yet.

- **Left unverified**: the order in which events and states reach the
  session, which is the task's one channel (EX-4); reading a setting's
  JSON value into a `Read` (EX-5); the SDK's `State`,
  `RawAnySyncOrStrippedTimelineEvent` and `EncryptionState` into the
  core's enums, variant by variant; the sender's display name, which the
  actor takes from the room's member list or, without one, from the user
  ID. An event that does not parse is dropped before any decision: it
  has no event ID to report.

- **Notes**: NT-10 is the rule TODO.md proposed, and it holds back the
  first response of a session, no more. matrix-sdk-ui 0.20.0 sets the
  room list to growing mode after the first response
  (`room_list_service/state.rs`), so later responses bring rooms the
  session has not seen, each with its latest events, and the push rules
  flag those like new ones. The rule that would hold them back needs a
  fact the notification handler is not given, or the event's timestamp,
  and is the owner's choice (Q147). `settings_as_read` is stricter than
  the shell was in one case: a `threads.notify` that has a value which
  is no text is a failed read, where the shell read it as `subscribed`.

### 2026-12-05, Network decisions (what a Matrix link opens), verified

- **Component and properties**:
  [13. Network decisions](verification.md#13-network-decisions), "Link
  actions", in the new submodule `kyubi-core::egress::open`. This entry
  continues the link actions of
  [the entry of 2026-12-01](#2026-12-01-network-decisions-ipv4-family-link-actions-helper-restart-verified).
  The shell task that opened Matrix links in the app listed what
  `kyubi_matrix::account::links` and `kyubi-ui`'s `timeline::OpenLink`
  decided ([TODO.md](../TODO.md), "Matrix links in the shell").
  Attempted and proved, all new: LA-8 to LA-11.
  - LA-8, LA-9 and LA-10 are `link_opens` over the parsed link, the
    rooms the account's client holds for it and whether the user
    confirmed. Its `ensures` gives the answer as `spec_link_opens` of
    the link's kind and of whether it names an event, and spells out
    that a room is answered exactly when one is joined, the first one,
    and that `Join` and `Chat` are answered only when confirmed.
    `lemma_la8_a_joined_room_opens` and
    `lemma_la9_nothing_starts_without_asking`.
  - LA-11 is `link_action_for` over a `PanelPolicy`, which calls the
    unchanged `link_action`;
    `lemma_la11_an_unknown_policy_is_the_strictest`, on LA-1's, LA-6's
    and LA-7's lemmas.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**: claude-fable-5-2, xhigh, as the verus-prover
  (run F7 of milestone M6). No switch of model. The advisor's review of
  the run's plan said of this component: the split of a link's scheme
  before its first colon is EX-5 by the table's own example and needs
  its comment, not a core function; and the core should answer "ask
  before a join" and "ask before a chat", mapped to the refusals the
  shell shows today, with no dialog built.

- **Size**: the module is 58 exec lines and 173 proof lines (34 spec,
  139 proof), ratio 3.0. `egress.rs` gained the 2 lines that declare and
  re-export it. Counted by the script of the entry "The flag as read,
  the preview's source, the editor shown and new messages" of this date.

- **Effort**: about 10 minutes to write, in the same session, checked
  with the release's `verus` binary on a copy of the whole crate (76 s a
  run, since the module leans on `link`'s lemmas and on `ids`). The
  module verified on its first run, 10 obligations. The specification
  names the first joined room with a `choose`, and one private lemma
  says that the place the search stops at is that choice.

- **Human help**: none.

- **Unsupported features met**: none.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the agent did:
  - planted `false` as an extra postcondition in each function and lemma
    of the module, one a run: Verus rejected every one;
  - wrote tests in `kyubi-matrix`, in `matrix_uri::la8_la9_la10_` (eight
    links, with and without an action and an event, over seven lists of
    held rooms, confirmed or not, against the rule written apart) and
    `matrix_uri::la11_` (every scheme of the table, flag and policy,
    against `link_action` itself).

  The readings are in section 13 for the owner.

- **Upgrade breakage**: none yet.

- **Left unverified**: the scheme of a clicked link, split off before
  its first colon in `kyubi-ui`'s `workspace/rich_rows.rs` (EX-5: the
  class table names "splitting a URL into scheme and host", and the code
  now names the class); collecting the rooms the client holds for an
  identifier, and ruma's parse of the identifier (conversion and library
  calls); the dialogs that would ask about a join or a new chat, which
  do not exist, so the shell passes `confirmed` as false and shows the
  two questions as refusals.

- **Notes**: `LinkOpens` has `Join` and `Chat`, which no shell code can
  be answered yet. They are there so that LA-9 is a property of the
  function and not of a missing variant: the join and the chat are in
  the answer's type, and the function gives them only after a
  confirmation. The actor now collects every room the client holds under
  an alias, joined or not, where it searched the joined rooms alone; the
  answer is the same, since the core takes the first joined one.

### 2026-12-06, Notification decision (the session's start, do not disturb, an account's count, delivery and the mute), verified

- **Component and properties**:
  [10. Notification decision](verification.md#10-notification-decision),
  in `kyubi-core::notify` and its submodule `report`. This entry
  continues
  [the one on what the notification path decides](#2026-12-05-notification-decision-what-the-notification-path-decides-verified).
  Attempted and proved, all new: NT-16 to NT-20.
  - NT-16 is the owner's [D65](architecture.md#decision-records),
    answered on 2026-12-06 to Q147. `NotifySession` gains a private
    start, `start` takes it and `step` takes each event's time.
    `spec_reports` and the lemmas of NT-10 and NT-14 are as they were:
    the step reports exactly when `spec_reports` holds and
    `spec_not_older` does. `lemma_nt16_nothing_older_than_the_start` and
    `lemma_nt16_a_session_reports`, which joins the three properties
    over any run of things heard.
  - NT-17 is `dnd_holds` over a `DoNotDisturb` (off, until exit, or set
    at a time for a number of minutes);
    `lemma_nt17_do_not_disturb_holds_exactly_until_its_end`.
  - NT-18 is `account_counts`, an account's highlight sum over its
    rooms, which the M6 shell work had written in `kyubi-ui`.
    `lemma_nt18_the_total_is_over_every_room` says that `badge_total`
    over accounts counted so is the capped sum over every room of the
    unmuted accounts.
  - NT-19 is `delivery_for` and `delivery_of`, the rule of
    [D64](architecture.md#decision-records) and the default the shell
    had; `lemma_nt19_only_a_process_that_chose_to_post_delivers`.
  - NT-20 is `muted_as_read` and `muted_for_badge`, what the mute of
    [D66](architecture.md#decision-records) counts as when it was read,
    which the shell task that read the setting had decided twice;
    `lemma_nt20_the_mute_as_read`.

  Checked and left as it is: the core took the mute per account before
  D66, as `NotifySettings::muted` for an event's context and
  `AccountCounts::muted` for the badge, and neither changed. What an
  unreadable `notifications.muted` counts as was not the core's; it is
  NT-20 now.

  Spec diff of existing items, all D65's: `NotifySession::start` takes
  the start and `step` takes the event's time; `step`'s clause
  `r.reports == spec_reports(..)` became
  `r.reports == (spec_reports(..) && spec_not_older(..))`, and it gained
  `r.session.started() == self.started()` and two clauses for NT-16.
  Every other clause of the step and every earlier specification
  function and lemma is unchanged. NT-10's sentence "every timeline
  event heard after it is" no longer holds alone, and section 10 says
  so.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**: claude-fable-5-2, run F8 of milestone M6, as the
  verus-prover in a T3 Code child task (Claude Code harness) in the
  checkout another agent's shell task was working in. The run's brief
  sets the effort to xhigh; the session does not show its effort level
  by name. No switch of model. The harness's advisor tool, a reviewer
  model whose ID the session does not show, reviewed the run's plan
  once, before any code. Of this component it said: to add a conjunct to
  the step and leave `spec_reports` and the lemmas of NT-10 and NT-14
  alone, with the time as a separate argument; to fix the unit of the
  clock in the documentation and to expect the end-to-end tier's
  homeserver clock to differ from this machine's; that the client's own
  highlight count is where an input comes from, to be listed under "Not
  proved", and no function; and to treat D66 as a check and a record.
  The agent had planned to change `Passed` and to write a function that
  returns one of two counts.

- **Size**: 90 exec lines and 218 proof lines added (67 spec, 151
  proof), ratio 2.4: `notify.rs` 59 and 148, `notify/report.rs` 31 and
  70. Counted by a script written again to the definition the first
  entry of 2026-11-29 gives, over the lines each file gained. Before
  it was used it gave 172 exec, 116 spec and 226 proof lines for
  `notify/report.rs` as it stood, against the 180, 116 and 218 of
  the entry of 2026-12-05.

- **Effort**: one session for the whole run. After about 50 minutes of
  reading for the run's five items, these functions took about 15
  minutes to write, on a copy of the crate outside the repository,
  checked with the release's `verus` binary (about 90 s a module).
  `report` verified on its first run (30 obligations, 31 with
  `muted_for_badge`) and so did `notify` (51). No proof needed a second
  attempt: the lemma for NT-18 is one induction with the three facts it
  needs in its `ensures`, and `dnd_holds` compares whole minutes passed
  with the length, which the solver takes for the property over
  milliseconds without a hint. One change after the first runs, not to
  what a specification says: clippy's `needless_pass_by_value` refused
  `muted_for_badge` in the gate's lint stage, since it only reads its
  argument, and it takes a reference now. The gate in the crate gave
  3,031 verified, 0 errors with the three entries of this date.

- **Human help**: none.

- **Unsupported features met**: none in this component.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the agent did:
  - planted `false` as an extra postcondition in each of the sixteen new
    functions and lemmas, all of a module in one run: Verus rejected
    every one but `lemma_nt18_the_total_is_over_every_room`, which calls
    a helper that was planted too and so proved anything; planted alone,
    it was rejected. `muted_for_badge` and the lemma of NT-20 as it
    stands were planted in a run of their own, after the function was
    added, and rejected;
  - wrote tests in `kyubi-matrix` against rules written apart from the
    specifications: `notify::nt16_` (every pair of a start and a time
    from a table of the edges, and the same answer after further steps),
    `notify::nt17_` (a grid of times and lengths against 128-bit
    arithmetic), `notify::nt18_` (the count and the total against
    128-bit sums), `notify::nt19_`, `notify::nt20_`, and the mock-server
    test
    `notify::facts::an_event_older_than_the_session_is_not_reported`.

  The readings are in section 10 for the owner. The one that matters
  most is a question, [Q153](open-questions.md#for-the-user): NT-16
  compares a timestamp the sending server chose with this machine's
  clock and allows for no difference between them.

- **Upgrade breakage**: none yet.

- **Left unverified**: reading the wall clock and one field of an
  event's JSON into the two times (EX-5 for the field; the clock is a
  call into the standard library); the conversion of the shell's
  `Delivery` into the core's and back, variant by variant; collecting an
  account's rooms' counts into a list. Which of the SDK's two highlight
  counts the window reads is no decision over data the core is given and
  falls under no exception class: it is where an input comes from, and
  section 10 lists it under "Not proved". A timed "do not disturb" has
  no caller: the shell has no state for one.

- **Notes**: in `just e2e` the homeserver runs in a WSL distribution
  whose clock can run behind Windows'. NT-16 then holds back a peer's
  fresh message, and the T1b step that expects a notification fails.
  This was not seen: measured once on this date, the two clocks were
  within a second of each other, and the gui tier was not run by this
  task. TODO.md records it. The mock-server tests date their events at
  1,000 ms, so `watch_from` takes the session's start and `watch` reads
  the clock.

### 2026-12-06, Poll tally (vote readiness and the ballot a vote starts from), verified

- **Component and properties**:
  [26. Poll tally](verification.md#26-poll-tally), in
  `kyubi-core::poll`. This entry continues
  [the one on ballots and drafts](#2026-12-05-poll-ballots-and-drafts-verified).
  The owner decided on 2026-12-06
  ([D67](architecture.md#decision-records), answering Q150) which ballot
  a vote starts from and that a vote is refused after a failed
  back-fill. Attempted and proved, both new: PL-18 and PL-19.
  - Both are `vote_ballot`, over the poll, the related events the
    account holds, its user, where the back-fill stands (`Backfill`) and
    the selections of each of its own responses that is still on its
    way. It asks `tally` and `next_ballot`, which are unchanged, and its
    `ensures` gives the answer as `spec_vote_ballot` and restates PL-15
    and PL-16 for the ballot sent.
  - PL-18: `lemma_pl18_no_vote_before_the_backfill_ended`.
  - PL-19: `lemma_pl19_the_ballot_a_vote_starts_from` (the answers the
    tally counts the account for are exactly the poll's answers whose
    list of votes holds it, and a queued response stands in for them)
    and `lemma_pl19_a_second_toggle_keeps_the_first`, which is D67's
    reason as a statement: the ballot a first toggle queued is held as
    it is, so a second toggle keeps its other answers.

  Proved along the way, where the shell computed before: which answers
  the tally counts the account for (`counted_for`, a filter over the
  tally's lists that `kyubi_matrix::account::poll_start` wrote with
  `zip` and `filter`), and that the poll counts as closed exactly when
  the tally closes it.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**: claude-fable-5-2, run F8 of milestone M6, as the
  verus-prover; harness, effort and advisor as in the entry above. The
  advisor said of this component: to leave `next_ballot` and
  `BallotRefusal` untouched and compose a new function with a refusal
  type of its own, so that PL-13 to PL-16 stay frozen, and to state the
  order of the refusals; that D67's "before the server's echo" covers
  the time between the server's answer and the echo, so the core's input
  is the account's own responses that are not among the events held, and
  reading the send queue alone would leave the decision partly wired; to
  check that the refusal reaches the status line; and to record that a
  failed back-fill is never retried.

- **Size**: 69 exec lines and 309 proof lines added (75 spec, 234
  proof), ratio 4.5, all in `poll.rs`. Counted by the script of the
  entry above. Most of the proof lines are the three long `ensures`
  lists that name nine arguments each.

- **Effort**: about 15 minutes to write, in the same session, on the
  copy of the crate. The module verified on its first run, 85
  obligations with the 7 new ones. The two public lemmas of PL-19 lean
  on PL-13's, PL-14's and PL-16's lemmas as they stand, and one helper
  lemma says what the counted answers hold. Nothing was retried.

- **Human help**: none.

- **Unsupported features met**: none.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the agent did:
  - planted `false` in each new function and lemma, all in one run:
    Verus rejected six of the seven, and
    `lemma_pl19_the_ballot_a_vote_starts_from`, which calls a planted
    helper, when it was planted alone;
  - wrote property tests in `kyubi-feature-polls` (`ballot::`): random
    polls, ends, responses, queued responses and back-fill states
    against a model of the tally's count for one user written apart, and
    a second toggle before the echo that keeps the first answer;
  - wrote actor tests in `kyubi-matrix` against a mock server:
    `polls::a_vote_after_a_failed_backfill_is_refused`,
    `an_echoed_response_no_longer_stands_in_for_the_tally`, and
    `a_toggle_sends_the_cores_next_ballot`, whose second ballot was `[]`
    before D67 (the first toggle's answer dropped) and is `["b"]`.

  The readings are in section 26 for the owner.

- **Upgrade breakage**: none yet.

- **Left unverified**: how the actor knows which of its own responses
  are on their way (EX-4: it notes a response when the room's send queue
  takes it and follows the queue's reports in a task of its own, through
  the aggregator's channel); the conversion of answer IDs to keys and
  back, and of the aggregator's two flags to a `Backfill`. A response
  still queued from an earlier run of kyubi is not noted, a report of
  the queue the actor misses leaves a note in place, and nothing retries
  a failed back-fill: TODO.md has each.

- **Notes**: the first wiring matched a response's echo by the
  transaction ID in its `unsigned`. It was replaced before it was
  committed by the send queue's own report of the event the server made
  of the response, which does not depend on what a server puts in
  `unsigned`. In the run with `false` planted in every new function, an
  untouched lemma that came after two failing functions
  (`lemma_collect_agrees`, of 2026-12-03) was reported as failing a
  precondition of its own recursive call; alone, in the same file, it
  verified, as it does in every clean run. A result that follows a
  failure in the same run of a module is not to be trusted.

### 2026-12-06, Space hierarchy paging (a browser's rows) and the send that waits, verified

- **Component and properties**:
  [28. Space hierarchy paging](verification.md#28-space-hierarchy-paging),
  in `kyubi-core::space` (SH-9 to SH-13), and
  [9. Sending-account checks](verification.md#9-sending-account-checks),
  in `kyubi-core::send` (SA-15). This entry continues
  [the one on descendants and the joined accounts](#2026-12-04-space-hierarchy-paging-descendants-and-the-joined-accounts-verified).
  The M6 shell work that expanded subspaces in place and held a module's
  send behind the confirmation decided these in `kyubi-ui`. Attempted
  and proved, all new: SH-9 to SH-13 and SA-15.
  - SH-9 is `may_ask_page` over a `ListPaging`;
    `lemma_sh9_no_page_while_one_loads`.
  - SH-10 is `list_holding` over the rows shown; its `ensures` gives the
    answer as `spec_list_holding` and spells out that it is the list of
    the first row that names the room.
    `lemma_sh10_the_first_row_that_names_the_room`.
  - SH-11 is `collapse_target` and `dropped_with`. The second is one
    pass over the expansions in the order they were made;
    `lemma_sh11_collapsing_drops_what_is_under_the_target` says the
    target is dropped where it is listed, an expansion whose parent was
    dropped before it is dropped, and every expansion dropped is one of
    those.
  - SH-12 is `may_remove` and SH-13 is `expand_answer`;
    `lemma_sh12_sh13_what_a_row_takes`.
  - SA-15 is `hold_send`, generic over the shell's send;
    `lemma_sa15_one_send_waits`.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**: claude-fable-5-2, run F8 of milestone M6, as the
  verus-prover; harness, effort and advisor as in the first entry of
  this date. The advisor said of these: to specify a collapse as one
  forward pass over the expansions in order, as `spec_named` reads its
  records, since a parent always stands before its children, and not as
  a fixed point, "where this run could sink"; to land `hold_send` with
  its tests and leave its callers to the shell task that was changing
  them at that moment; and to check what a replaced send does to a
  reply's target before choosing the property. The check found that a
  replaced reply lost its target, so the function hands the replaced
  send back as cancelled where the agent had planned to drop it.

- **Size**: 103 exec lines and 302 proof lines added (63 spec, 239
  proof), ratio 2.9: `space.rs` 95 and 284, `send.rs` 8 and 18. Counted
  by the script of the first entry of this date.

- **Effort**: about 25 minutes to write, in the same session, on the
  copy of the crate. `space` failed its first run on one obligation: the
  loop invariant of `list_holding` before the loop, which wanted the
  fact that a list's whole range is the list; with that line it
  verified, 45 obligations. `send` verified on its first run, 48. One
  change after that, not to a specification: clippy's `manual_map`
  refused `collapse_target`'s `if let` chain in the gate's lint stage,
  and it became one `match` over the pair.

- **Human help**: none.

- **Unsupported features met**: clippy asks for `Option::map` with a
  closure where an `else if let` gives `Some` and the `else` gives
  `None`; exec code takes no closure, so the function matches on the
  pair of options. A generic struct with public fields (`Held<T>`), a
  generic specification function, a generic exec function and a generic
  lemma over it verified and passed the API-safety check; the entry of
  2026-12-05 had tried a generic enum.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the agent did:
  - planted `false` in each new function and lemma, all of a module in
    one run: Verus rejected all twelve in `space` and both in `send`;
  - wrote tests in `kyubi-matrix` against rules written apart:
    `room_list::sh9_` to `sh12_sh13_` (every sequence of up to four rows
    against a search; every way to nest five expansions, for every
    target, against a fixed point and against the chain of each
    expansion's parents) and `send::sa15_`; and kept the shell's own
    test of a collapse, which now runs through the core.

  The readings are in sections 28 and 9 for the owner, and SA-15's is a
  question, [Q154](open-questions.md#for-the-user). One changes
  behaviour: a join of a room that no row names any more is refused,
  where the shell sent it to the browser's own list.

- **Upgrade breakage**: none yet.

- **Left unverified**: `hold_send` has no caller: `kyubi-ui` still
  replaces a waiting send itself, in four places (TODO.md). The
  browser's conversion of its lists and rows into the core's plain data,
  and of the actor's paging state variant by variant. Two older
  decisions of the browser are still in the shell and are listed in
  TODO.md: that the selection reaching the last row asks the browser's
  own list for a page, and what `spaces::Open` and `spaces::Join` do
  with a child's membership.

- **Notes**: `dropped_with` is exact only for expansions given in the
  order they were made. For any other order it drops what is reached
  through parents listed earlier, which the lemma states as it is; the
  shell's list is in that order because it only ever appends.

### 2026-12-07, Notification decision (the session-start rule allows five minutes), verified

- **Component and properties**:
  [10. Notification decision](verification.md#10-notification-decision),
  in `kyubi-core::notify::report`. This entry continues
  [the one on the session's start](#2026-12-06-notification-decision-the-sessions-start-do-not-disturb-an-accounts-count-delivery-and-the-mute-verified).
  Attempted: NT-16, changed. **This changes a specification that was
  proved, on the owner's decision.** The owner answered
  [Q153](open-questions.md#for-the-user) on 2026-12-06 with
  [D69](architecture.md#decision-records): the rule of D65 holds an
  event back only when its `origin_server_ts` is more than five minutes
  older than the session's start, so that a sending server whose clock
  runs a little behind this machine's does not silence new messages. The
  rule proved on 2026-12-06 had no allowance. No proof had failed and
  nothing was weakened to make one pass: the property itself changed.

  Spec diff, all of it NT-16's:
  - `spec_not_older(started, sent)`, which said `at >= start`, is
    `spec_not_too_old(started, sent)`, which says
    `start - at <= START_ALLOWANCE_MS` over the integers. The name
    changed with the meaning: the events it lets through may be older
    than the start.
  - `START_ALLOWANCE_MS` is new, a public constant of 300,000.
  - `NotifySession::step`: the clause
    `r.reports == (spec_reports(..) && spec_not_older(..))` names the
    new function, and the clause `r.reports ==> (.. at >= start)` became
    `r.reports ==> (.. start - at <= 300_000)`. Every other clause is
    unchanged, as are `start`, `spec_reports`, `spec_synced_after`,
    `spec_session_run` and the lemmas of NT-10 and NT-14.
  - `lemma_nt16_nothing_older_than_the_start` is
    `lemma_nt16_nothing_more_than_five_minutes_older`. It states the
    constant as five times sixty thousand, the rule as an equivalence,
    both unknown times, the two sides of the line, the two edges
    (exactly 300,000 ms older is reported, 300,001 is not), that an
    event dated at or after the start is never held back, and that an
    event which is not too old stays so at every later time.
  - `lemma_nt16_a_session_reports` states the joined rule with the new
    bound.

  Proved at the frozen-spec commit: all of the above. Not proved: none.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)) in a T3 Code child task
    (Claude Code harness) in a git worktree of its own. The agent
    definition sets the effort to xhigh; the session does not show its
    effort level by name. No switch of model. The harness's advisor
    tool, a reviewer model whose ID the session does not show, reviewed
    the plan for this task's four groups once, before any code. Of this
    one it said: that the rule is in three places beside the
    specification function (the step's NT-16 clauses and both lemmas),
    each of which would have stated the old rule; to write the rule over
    `int` and keep the exec body free of a subtraction that can
    underflow; and that the actor test's row for a session started at
    1,001 flips to reported, so it needs rows at 301,000 and 301,001.
  - Proof: none was written. The specifier committed the obvious body,
    and Verus accepted it and both lemmas without a hint. The gate was
    run by the verus-prover, claude-opus-5-5, in a T3 Code child task
    (Claude Code harness) in the specifier's worktree. The session was a
    delegated T3 Code task told to read the agent definition and follow
    it, not one started from that definition, so the definition's effort
    (xhigh) did not apply: the harness ran it with a reasoning-effort
    setting of 40. On the tip of this run's frozen specs with the
    prover's proofs of SA-15 and `kyubi-core::ctl` on top, the gate gave
    3,097 verified and 0 errors: `NotifySession::step`, `not_too_old`
    and both NT-16 lemmas verify as committed, and the prover added
    nothing to them.

- **Size**: 4 exec lines and 28 proof lines added or changed (2 spec, 26
  proof, of which 24 are the two lemmas' statements), ratio 7.0, all in
  `notify/report.rs`. Counted by hand from the diff, by the definition
  the first entry of 2026-11-29 gives.

- **Effort**: one session for this task's four groups. After the reading
  for all of them, this change took about 20 minutes with its documents.
  It verified on its first run: the gate in the crate gave 3,032
  verified, 0 errors in 3 minutes 24 seconds, on a machine other agents
  were building on.

- **Human help**: none. The decision is the owner's; the specification
  is the agent's.

- **Unsupported features met**: none.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - D69's wording, "more than five minutes older": the bound is not
    strict, so an event exactly five minutes older is reported, and the
    lemma pins both edges;
  - Q153's answer, "the two smaller readings stand": an event dated at
    the start is reported and one whose time cannot be read is not, both
    still clauses of the step and the lemma;
  - the largest and smallest times: the specification subtracts over the
    integers and the body subtracts only where the start is the later
    time, which Verus's overflow check accepts;
  - a rule written apart from it: the table test
    `notify::nt16_only_an_event_more_than_five_minutes_older_is_held_back`
    in `kyubi-matrix` compares every pair from thirteen times, the edges
    at five minutes and both ends of the clock among them, with
    `start <= at + 300_000` over 128-bit numbers. It passed against the
    changed core in a scratch crate that depends on `kyubi-core` alone.
    The mock-server test of the actor was changed to the new edges
    (301,000 reported and 301,001 held back for a message dated 1,000)
    and has not run: this machine does not build matrix-sdk since
    [D72](architecture.md#decision-records), so CI runs it first.

  The readings are in section 10 for the owner: the bound to the
  millisecond, the allowance on one side only, and that the rule still
  reads the session's start alone.

- **Upgrade breakage**: none yet.

- **Left unverified**: as in the entry this one continues: reading the
  wall clock and the event's field. That the two clocks differ by less
  than the allowance is not the core's to know, and section 10 lists it
  under "Not proved".

- **Notes**: this is the first change of a proved specification under
  D71, and the first frozen-spec commit. With D69 the end-to-end tier's
  risk shrinks: the harness homeserver's clock would have to run more
  than five minutes behind this machine's for a fresh message to be held
  back.

  Added later on 2026-12-07: the frozen-spec commit failed a lint that
  its checks had not shown. `START_ALLOWANCE_MS` was `pub` in the
  private module `notify::report` and not exported, which clippy refuses
  (`unreachable_pub`). `just quick` had passed: its clippy stage, in the
  build directory this worktree shares with another agent's, reported
  `kyubi-core` fresh and checked nothing (TODO.md, Workspace). The next
  commit exports the constant from `notify`; no specification changed.

### 2026-12-07, Sending-account checks (a send that arrives while one waits is refused), verified

- **Component and properties**:
  [9. Sending-account checks](verification.md#9-sending-account-checks),
  in `kyubi-core::send`. This entry continues
  [the one on the send that waits](#2026-12-06-space-hierarchy-paging-a-browsers-rows-and-the-send-that-waits-verified).
  Attempted: SA-15, changed. **This changes a specification that was
  proved, on the owner's decision.** The owner answered
  [Q154](open-questions.md#for-the-user) on 2026-12-06 with
  [D70](architecture.md#decision-records): while a panel holds a send
  behind a confirmation, a second send that would also have to wait is
  refused, with a reason in the status line, and the held send and its
  dialog stay as they are. The function proved on 2026-12-06 let the
  send that arrived take the place and handed the one that waited back
  as cancelled, a reading that run had marked as a question. No proof
  had failed and nothing was weakened to make one pass.

  Spec diff, all of it SA-15's:
  - `spec_hold_send(waiting, arriving)`, which was
    `Held { waits: arriving, cancelled: waiting }`, keeps the send that
    waits and gives `refused: Some(arriving)`; with none waiting it
    gives `Held { waits: arriving, refused: None }`.
  - `Held<T>`'s field `cancelled` is `refused`, with the other meaning.
  - `hold_send`'s clauses `held.waits == arriving` and
    `held.cancelled == waiting` are replaced by three: while one waits
    it stays and the arriving send is refused; with none waiting the
    arriving send waits and nothing is refused; and a send is refused
    exactly while another waits.
  - `lemma_sa15_one_send_waits` is replaced by
    `lemma_sa15_the_send_that_waits_stays`.
  - New: `spec_waits_after`, the send that waits after a run of
    arrivals, and `lemma_sa15_the_first_send_waits_through_any_run` over
    it.

  Proved at the frozen-spec commit, without a hint: `hold_send` against
  its `ensures`, and `lemma_sa15_the_send_that_waits_stays`. Not proved,
  left to the verus-prover:
  `lemma_sa15_the_first_send_waits_through_any_run`, whose body is empty
  and whose first two postconditions Verus reports as not satisfied. It
  is the only failure the commit leaves in the crate.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it: that lemma. Not proved: none.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)); harness, effort and
    advisor as in the first entry of this date. The advisor said of this
    one: to commit it apart from NT-16, as its own component and
    D-record, and to use the obvious body and no stub, since clippy
    denies warnings and the test file calls the function.
  - Proof: claude-opus-5-5, as the verus-prover
    ([D71](architecture.md#decision-records)), in a T3 Code child task
    (Claude Code harness) in the specifier's worktree. The session was a
    delegated T3 Code task told to read the agent definition and follow
    it, not one started from that definition, so the definition's effort
    (xhigh) did not apply: the harness ran it with a reasoning-effort
    setting of 40. No switch of model and no escalation to the
    specifier. The proof is a private helper,
    `lemma_sa15_what_waits_after_a_run`, which states by induction over
    the run what waits after it: the send that waited at its beginning,
    or with none the run's first send, or none for an empty run. The
    lemma's body calls it on the whole run and, inside an
    `assert forall`, on each prefix `arrivals.take(i)`. The harness's
    advisor tool reviewed the proofs once, after they verified, and
    asked for no change to this one.

- **Size**: 5 exec lines and 47 proof lines added or changed (15 spec,
  32 proof), ratio 9.4, all in `send.rs`; `fmt.rs` changed one field
  name. Counted by hand from the diff, by the definition the first entry
  of 2026-11-29 gives. The proof added 21 proof lines and no exec line
  (non-blank lines that are not comments, counted from the diff).

- **Effort**: about 40 minutes in the session of the first entry of this
  date, with its documents. The focused run on the module gave 49
  verified, 1 error (the lemma left open). The proof verified on the
  prover's first run with it, a focused run on `send` and `ctl`
  together; a trim pass then showed its one assertion (that the run
  without its last send begins with the run's first) unneeded, and it
  was removed. The gate is in `kyubi-ctl`'s entry of this date.

- **Human help**: none. The decision is the owner's; the specification
  is the agent's.

- **Unsupported features met**: none.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - D70's sentences one by one. "A second send that would also have to
    wait is refused": `refused == Some(arriving)` while one waits. "The
    held send and its dialog stay as they are": `waits` is the send that
    waited, in one call and, by the run lemma, over any number of
    arrivals. "With a reason in the status line" is the panel's, listed
    under "Not proved";
  - that nothing is lost: the function hands back both sends it was
    given whenever it was given two, so a refused reply can keep its
    target, which the change of 2026-12-06 was made for;
  - that the open lemma is true. The specifier proved it once in a
    working copy, by induction over the run with one assertion about the
    first arrival and an `assert forall` for the refusals (50 verified,
    0 errors on the module), and discarded that proof. The prover does
    not get it: how far the prover reaches is the experiment's result;
  - a rule written apart from it:
    `send::sa15_a_send_that_arrives_while_one_waits_is_refused` in
    `kyubi-matrix` holds five sends in turn, checks that the first waits
    throughout and the other four were refused in order, and that a send
    after the answer is held. It passed against the changed core in a
    scratch crate that depends on `kyubi-core` alone; CI is the first to
    run it in its own crate ([D72](architecture.md#decision-records)).

  The readings are in section 9 for the owner: the refused send is
  handed back and not dropped, a module's send is refused like a
  composer's, and a send after the answer is held.

- **Upgrade breakage**: none yet.

- **Left unverified**: the callers, since the prover's shell commit of
  2026-12-07: `kyubi-ui` asks `hold_send` in the four places that hold a
  send and carries out its answer, tested by two view tests that run
  first in CI.

- **Notes**: the frozen-spec commit fails `just verify` on purpose, with
  this one lemma; the prover's commit makes it pass. `spec_waits_after`
  reads the run as the panel makes it: every arrival passes what the
  call before left waiting. A panel that passed none while a send waited
  would not be refused, which is why "passes the send it holds" is
  listed under "Not proved".

### 2026-12-07, Space hierarchy paging (the page a selection asks for, and what Open and Join do), verified

- **Component and properties**:
  [28. Space hierarchy paging](verification.md#28-space-hierarchy-paging),
  in `kyubi-core::space`. This entry continues
  [the one on a browser's rows](#2026-12-06-space-hierarchy-paging-a-browsers-rows-and-the-send-that-waits-verified),
  which listed these two decisions as left in the shell. Attempted and
  proved at the frozen-spec commit, both new: SH-14 and SH-15.
  - SH-14 is `select_asks_page` over the selection's place and the
    number of rows shown; `lemma_sh14_the_last_row_asks_for_a_page`.
  - SH-15 is `open_answer` and `join_answer` over a `SelectedChild`
    (whether the row is a space, and the account's membership as
    `Option<Membership>`, the type SH-8 reads), or none without a
    selection; `lemma_sh15_what_open_and_join_do`.

  No existing specification changed.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)); harness, effort and
    advisor as in the first entry of this date. The advisor said of this
    one: to pass the child's whole membership and not a flag the shell
    worked out, and to put the case of no selection in the core.
  - Proof: none was written. The three functions are straight-line, and
    Verus accepted them and both lemmas as committed, without a hint.
    The gate was run by the verus-prover (model, harness and effort as
    in NT-16's entry of this date) on the tip of the frozen specs with
    its proofs on top: 3,097 verified, 0 errors. `select_asks_page`,
    `open_answer`, `join_answer` and both lemmas verify as committed,
    and the prover added nothing to them.

- **Size**: 67 exec lines and 66 proof lines added (25 spec, 41 proof),
  ratio 1.0, in `space.rs`; `fmt.rs` gained the three `Debug` impls.
  Counted by a script written for this task to the definition the first
  entry of 2026-11-29 gives, over the lines the file gained; the exec
  lines include the three type definitions.

- **Effort**: about 40 minutes in the session of the first entry of this
  date, with its documents. The focused run on the module gave 54
  verified, 0 errors on its first run. The gate in the crate gave 3,042
  verified and 1 error, the lemma that SA-15's entry leaves open.

- **Human help**: none.

- **Unsupported features met**: none.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - the shell's code it replaces, line by line: `browser_select`'s
    `ui.selection + 1 >= len` after `move_in`, with `len == 0` giving
    true; `browser_open`'s three branches and `browser_join`'s refusal,
    each of which compares `child.membership` with `Joined` alone;
  - the largest numbers: `select_asks_page` compares `selection` with
    `shown - 1` only where `shown` is not zero, and the specification
    adds over the integers;
  - rules written apart from it, in `kyubi-matrix`'s
    `tests/room_list.rs`: `sh14_` counts the rows after the selection
    for every selection over every number of rows up to eight and at the
    largest numbers, and `sh15_` runs both functions over every
    membership and both kinds of row against a table written from the
    rule's sentence. Both passed against the core in a scratch crate
    that depends on `kyubi-core` alone; CI is the first to run them in
    their own crate ([D72](architecture.md#decision-records)).

  The readings are in section 28 for the owner. None changes what the
  shell did: an empty browser asks for a page on any move, a subspace
  opens a browser whether or not the account has joined it, and a room
  the account is banned from is asked about like any other it has not
  joined.

- **Upgrade breakage**: none yet.

- **Left unverified**: the callers, since the prover's shell commit of
  2026-12-07: `browser_select`, `browser_open` and `browser_join` ask
  the core and do what it answers, tested by a view test that runs first
  in CI. The conversion of the shell's membership, variant by variant,
  and of the selected row. The choice of the selected row's list for
  `spaces::LoadMore` and `spaces::Preview` is still read off the
  selection in the shell.

- **Notes**: SH-14 answers only whether the selection asks. Which list
  is asked (the browser's own) is in its documentation and in section
  28, and whether that list is asked at all stays `may_ask_page`'s
  answer, which the browser's `page` already asks.

### 2026-12-07, kyubi-ctl's decisions, verified

- **Component and properties**:
  [35. kyubi-ctl's decisions](verification.md#35-kyubi-ctls-decisions),
  in the new module `kyubi-core::ctl`. A first entry: the decisions were
  `kyubi-ctl`'s own code until now, and TODO.md listed them as the
  core's since 2026-12-06. Attempted, all new: CT-1 to CT-11.
  - CT-1 is `root_source` over a `RootGiven`;
    `lemma_ct1_the_order_of_the_sources`.
  - CT-2 is `discovery_choice` over a root's discovery files and the
    call's `--pid`. Its `ensures` gives the answer as
    `spec_discovery_choice`, a pass over the files in order, and spells
    out what that means: none exactly when the call may use no file, and
    otherwise a file it may use that no usable file is newer than and no
    earlier usable file is as new as.
    `lemma_ct2_the_newest_file_of_the_process` states the same of the
    specification function.
  - CT-3 is `scan_choice` over what the scan found at each root. It
    returns the live roots and the choice, and the choice is tied to the
    live roots' number.
    `lemma_ct3_the_live_roots_are_those_that_answered`.
  - CT-4 to CT-9 are the `wait` conditions: `text_present` and
    `text_gone`, `focus_matches`, `account_in_state` (with
    `spec_account_ref` for the `acct:` prefix), `revision_reached`,
    `text_contains` and `action_available`, with a lemma each except
    CT-7, whose `ensures` is the whole property.
  - CT-10 is `open_dialogs` over the tree's nodes;
    `lemma_ct10_the_open_dialogs_are_those_a_panel_holds`.
  - CT-11, totality, has no clause of its own: every public function is
    without a `requires`, and Verus checks the rest.

  Proved at the frozen-spec commit, without a hint: `root_source`,
  `text_gone`, `focus_matches`, `revision_reached`, the private
  `of_process`, `has_acct_prefix` and `dialog_role`, and the lemmas of
  CT-1, CT-4, CT-5, CT-6 and CT-9. Not proved, left to the verus-prover,
  each failing on body obligations alone: `discovery_choice`,
  `scan_choice`, `text_present`, `names_account`, `account_in_state`,
  `occurs_at`, `text_contains`, `action_available`, `open_dialogs`, and
  the lemmas of CT-2, CT-3, CT-8 and CT-10. So CT-1, CT-5 and CT-7 are
  proved, and CT-2, CT-3, CT-4, CT-6, CT-8, CT-9 and CT-10 are not yet.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it: all thirteen, so CT-1 to CT-11 are proved.
  Not proved: none.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)); harness, effort and
    advisor as in the first entry of this date. The advisor said of this
    one: to pass raw facts and not flags the shell had worked out (the
    environment variable as unset, empty or a value; `launch` as a fact,
    with its refusal; discovery files as process and start time with a
    stated tie; each scanned root with whether it answered); to specify
    `blocking` over the nodes and not over a count, which would have
    been a trivially true `ensures`; to say that `wait text` is
    whole-string equality and that the empty pattern is contained; to
    keep the view-match rule in the core if the ref's parse stays in the
    shell under EX-5; to probe the slice-of-strings signature under the
    API-safety check before building on it; and to give every loop a
    `decreases` and no invariant. The agent had planned one flag for
    "named or launch" and a boolean for a live root.
  - Proof: claude-opus-5-5, as the verus-prover; harness, worktree and
    effort as in SA-15's entry of this date. No switch of model and no
    escalation to the specifier. The proof is a loop invariant for each
    of the seven loops; for each of the three passes over a list
    (`spec_discovery_choice`, `spec_live`, `spec_open_dialogs`), a
    private helper lemma that states the public lemma's clauses for the
    first `n` items, by induction over `n`, which the public lemma calls
    on the whole list and the exec function calls after its loop; and a
    private lemma that `acct:` begins `acct:` followed by any text, for
    `names_account`'s refusal. No `decreases` went on a public lemma.
    The harness's advisor tool reviewed the proofs once, after they
    verified, and asked for no change.

- **Size**: 328 exec lines and 330 proof lines (128 spec, 202 proof),
  ratio 1.0, in the new `ctl.rs`. The proof lines are the functions'
  `ensures` and `decreases` clauses and the lemmas' statements: no proof
  body is written yet. The exec lines include the fourteen type
  definitions. `fmt.rs` gained their `Debug` impls, and `settings`
  re-exports its proved `bytes_eq` to the crate. Counted by the script
  of the entry before this one. The proof added 223 proof lines and
  changed 3 exec lines (non-blank lines that are not comments, counted
  from the diff): `scan_choice`'s arm for one live root became a block,
  to hold one assertion, and does what it did. The module's ratio is now
  about 1.7.

- **Effort**: about two hours in the session of the first entry of this
  date, reading `kyubi-ctl` included. The module was drafted outside the
  repository against the release's `verus` binary with the API-safety
  check, on a root file that holds the module and a copy of the one
  function it imports (about 10 s a run): two runs, 34 verified and 17
  errors each, none of them a well-formedness, trigger or API-safety
  error. In the crate: the focused run on the module gave 32 verified
  and 17 errors (Verus counts a loop apart from its function), in the
  thirteen functions named above, and the gate gave 3,074 verified and
  18 errors: those 17 and the lemma that SA-15's entry leaves open.

  The prover's work took about half an hour of one session, from the
  first reading to the gate's result. Its runs were focused on `ctl` and
  `send`, in a build directory of its own, 2 to 4 minutes each. The
  first run with the proofs gave 101 verified and 3 errors, all in
  `ctl`: an overflow at `occurs_at`'s `at + i`, since inside the loop
  nothing bounded the text's length by `usize::MAX` (the invariant now
  states its bound with `text.len()`, which vstd lets a specification
  use and whose axiom bounds it); `text_contains` returning false at the
  last place for the empty pattern, since the loop did not know that the
  empty pattern stands at every place (one assertion that the empty part
  of the text is the pattern); and the CT-10 lemma's `!spec_dialog_role`
  of the empty role (two assertions of the literals' lengths). The
  second run verified, 104 and 0. A trim pass then took out 30 hint
  assertions at once; 19 of them, all in the lemmas and their helpers,
  were needed and went back over two runs, and the scaffolding the other
  11 left empty went with them, three `assert forall`s included. The run
  after that verified, 104 and 0. The gate, cold in that build
  directory, gave 3,097 verified and 0 errors in about 7 minutes, with
  `--no-cheating`, `-V check-api-safety` and `--check-toolchain`.

- **Human help**: none.

- **Unsupported features met**: none new. `&[&[u8]]` and structs with
  borrowed byte slices (`AccountSeen<'_>`, `ActionSeen<'_>`,
  `NodeSeen<'_>`) as arguments of public functions pass the API-safety
  check, and a specification function takes `Seq<&[u8]>` and
  `Seq<AccountSeen<'_>>`; the earlier entries had only
  `&[Option<String>]`. `Vec::is_empty` is specified by vstd and clippy
  asks for it.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - `kyubi-ctl`'s code, function by function: `resolve_root` and the
    `launch` arm of `run` for CT-1, `discover` for CT-2, `scan_roots`
    for CT-3, the arms of `wait` and `contains_text` for CT-4 to CT-9,
    and `focus_part` for CT-10; and
    [testing-and-automation.md](testing-and-automation.md#shape) for the
    order of the sources;
  - that each failing obligation is the body's: Verus reported only
    postconditions, index bounds, an overflow and one private
    precondition, in the thirteen functions listed above;
  - that the statements left open are true. Two of the thirteen were
    checked by proof. Before the commit the specifier proved
    `discovery_choice` and `lemma_ct2_the_newest_file_of_the_process`
    once, in a copy of the module outside the repository: a loop
    invariant, and a private helper lemma that states the lemma's
    clauses for the first `n` files, by induction over `n`. That run
    gave 38 verified and 14 errors, the errors being the other eleven.
    The proof was discarded and the prover does not get it. The other
    eleven were read and not proved; the run lemmas over a list
    (`spec_live`, `spec_open_dialogs`) are passes in the list's order,
    of the shape `spec_dropped` has in `space`. Corrected later on
    2026-12-07: as first committed, this item said that none of the
    thirteen had been proved anywhere. It was drafted before the check
    and not brought up to date;
  - rules written apart from it, in `kyubi-ctl`'s `tests/decisions.rs`,
    over every input of a small universe each: every combination of the
    flags and the variable; every list of up to four discovery files
    under four `--pid`s; every list of up to five scanned roots; whole
    strings against parts and other case; the focus cases; account
    arguments with and without the prefix; revisions at both ends; every
    text of up to five bytes against every pattern of up to three, by a
    search over windows; the action list; and every list of up to three
    nodes of six roles. They passed against the module's bodies in a
    scratch crate that depends on `kyubi-core` alone, which tests the
    obvious bodies and the rules against each other, not the proofs. CI
    is the first to run them in their own crate
    ([D72](architecture.md#decision-records)).

  The readings are in section 35 for the owner. One changes behaviour: a
  dialog outside every panel is not listed and does not block.

- **Upgrade breakage**: none yet.

- **Left unverified**: `kyubi-ctl` calls each function since the
  prover's shell commit of 2026-12-07, which converts what it read and
  carries out the answers; its tests run first in CI. Staying in
  `kyubi-ctl`: the parse of a ref (EX-5), the lower-casing of the layout
  text and the pattern (EX-3), reading flags, the environment, discovery
  files and the app's answers, the names taken for a fixture or an
  instance that was not given, and the polling around a `wait` with its
  timeout, which is a decision this entry does not cover.

- **Notes**: the frozen-spec commit fails `just verify` on purpose, with
  the thirteen functions above and the lemma SA-15's entry left open;
  the prover's commit makes it pass. Text is compared as UTF-8 bytes
  throughout, so the module needs neither `str::chars` nor a comparison
  of two `String`s, both of which panic the API-safety check
  (docs/implementation/verus.md).

### 2026-12-07, kyubi-ctl's decisions (the panel a ref names), verified

- **Component and properties**:
  [35. kyubi-ctl's decisions](verification.md#35-kyubi-ctls-decisions),
  in `kyubi-core::ctl`. This entry continues
  [the one that specified and proved CT-1 to CT-11](#2026-12-07-kyubi-ctls-decisions-verified).
  Attempted, new: CT-12, `find_panel`. The shell agent that wired
  `kyubi-ctl` to the core found that its own `find_panel` still compares
  a full ref's view with the view of the panel of its number, for
  `do --panel` and `snapshot --panel`, and listed it in TODO.md for the
  specifier.
  - `find_panel` takes the layout's panels as `PanelSeen` (number and
    view) and a ref's number and named view as parsed. Its `ensures`
    gives the answer as `spec_find_panel`, a pass over the panels for
    the first of the number and then a check of the view
    (`spec_panel_numbered`, `spec_view_allows`), and spells it out: the
    panel found has the number, none before it has, and its view is the
    one the ref names, if it names one; and a ref that names no view
    finds a panel exactly when one has its number.
  - `lemma_ct12_a_ref_finds_the_panel_of_its_number_and_view` states the
    same of the specification function, and that a ref with a view finds
    the panel its bare number finds, when that panel has the view, and
    nothing otherwise.
  - `lemma_ct12_the_focus_matches_a_ref_that_finds_the_focused_panel`
    ties it to CT-5: where the focus carries the view of the panel of
    the focused number, `spec_focus_matches` of a panel's ref holds
    exactly when the ref gives the focused number and finds a panel.

  Proved at the frozen-spec commit, without a hint: the private
  `view_allows` and the lemma that ties CT-12 to CT-5. Not proved, left
  to the verus-prover, each failing on postconditions alone: the private
  `panel_numbered` (its loop has a `decreases` and no invariant),
  `find_panel` and
  `lemma_ct12_a_ref_finds_the_panel_of_its_number_and_view`. So CT-12 is
  not proved yet.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it: all three, so CT-12 is proved. Not proved:
  none.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)) in a T3 Code child task
    (Claude Code harness) in a git worktree of its own. The session was
    a delegated task told to read the agent definition and follow it,
    not one started from that definition, so the definition's effort
    (xhigh) did not apply: the harness ran it with a reasoning-effort
    setting of 80. No switch of model. An API overload stopped the
    session once, after the checks below had run and before the commit;
    it went on from the worktree as it was. The harness's advisor tool,
    a reviewer model whose ID the session does not show, reviewed the
    plan for this task's three specifications (this one, RL-20 and
    component 36) once, before any of them was written. Of this one it
    said only to add no field to `FocusSeen` and no variant to
    `FocusRef`, which the shell matches on, so that the specification
    lands without a change to `kyubi-ctl`; the function takes its own
    `PanelSeen`.
  - Proof: claude-opus-5-5, as the verus-prover
    ([D71](architecture.md#decision-records)), in a T3 Code child task
    (Claude Code harness) in a git worktree of its own, made from master
    and brought to the frozen specs by a fast-forward. The session was a
    delegated task told to read the agent definition and follow it, not
    one started from that definition, so the definition's effort
    (xhigh), which the brief also named, did not apply: the harness ran
    it with a reasoning-effort setting of 40. No switch of model and no
    escalation to the specifier. The proof is a loop invariant for
    `panel_numbered` (no panel before the loop's place has the number);
    a private helper lemma, `lemma_ct12_numbered_among_the_first`, that
    states the pass's clauses for the first `n` panels by induction over
    `n`, which `panel_numbered` calls at both of its returns and the
    public lemma calls on the whole list; and a call of the public lemma
    ahead of `find_panel`'s `match`. The harness's advisor tool reviewed
    the plan for this run's three components (this one, RL-20 and the
    timeline list) once, before any proof was written, and named the
    shapes the proofs took. Corrected later on 2026-12-07, in the commit
    after the proofs: as first committed, this line said that the
    session did not show its reasoning-effort setting. The advisor,
    reviewing the commit once more, found the setting (40) in the
    session's system turns. It is the mistake the prover's earlier run
    of this date made and corrected in its own entries, and the
    experiment reads this line.

- **Size**: 31 exec lines and 90 proof lines (33 spec, 57 proof, of
  which 36 are the two lemmas' statements), ratio 2.9, all added to
  `ctl.rs`. Counted by hand from the diff, by the definition the first
  entry of 2026-11-29 gives. `fmt.rs` gained `PanelSeen`'s `Debug` impl.
  The proof added 30 proof lines and no exec line (non-blank lines that
  are not comments, counted from the diff), so the addition's ratio is
  now 3.9.

- **Effort**: about half an hour of one session, after the reading for
  the three specifications. The addition was checked outside the crate
  first, with the release's `verus` binary and the API-safety check on a
  root file that holds `ctl` and a copy of `bytes_eq` (about 10 s a
  run): one run, 59 verified and 4 errors, all postconditions and none a
  well-formedness, trigger or API-safety error. In the crate, the gate
  in a build directory of this worktree's own gave 3,101 verified and 4
  errors: the three functions above, `panel_numbered` counted twice,
  once for its loop.

  The prover's work on this run's three components took about 50 minutes
  of one session, from the first reading to the gate's result. This one
  was proved outside the crate first, on a root file that holds `ctl`
  and a copy of `bytes_eq` (about 7 s a run): the first run with the
  proof verified, 62 and 0, and taking out each of its three lemma calls
  alone left one error each time (61 and 1), so all three stay. The gate
  is in the timeline list's entry of this date.

- **Human help**: none.

- **Unsupported features met**: none new. A `match` arm with a guard
  that calls a private exec function and indexes a slice
  (`Some(at) if view_allows(view, panels[at]) => ..`) verifies its
  bounds from the callee's `ensures` and passes the API-safety check and
  clippy; it is the form the companion gives for clippy's
  `manual_filter`.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - `kyubi-ctl`'s `find_panel`, `panel_ref_parts` and `panel_by_id`
    (`view.rs`): the first panel of the number in the order the regions
    are walked, then the view compared when the ref names one;
  - CT-5, by the lemma that ties the two, which Verus accepts as
    committed;
  - that each failing obligation is the body's: Verus reported six
    postconditions in the three functions above and nothing else;
  - that the statements left open are true: all three were proved once
    in a copy of the module outside the repository, with a loop
    invariant and a private helper lemma that states the pass's clauses
    for the first `n` panels by induction over `n` (64 verified, 0
    errors). The proof was discarded and the prover does not get it;
  - a rule written apart from it, in `kyubi-ctl`'s `tests/decisions.rs`
    (`ct12_`): every list of up to three panels of two numbers and three
    views against every ref of three numbers and four views, by the
    standard library's `position` and a comparison of the view; and for
    a focus on each number, that `focus_matches` of the ref holds
    exactly when the ref gives the focused number and finds a panel. It
    passed with the other ten tests of that file against the module's
    bodies in a scratch crate that depends on `kyubi-core` alone, which
    tests the obvious bodies and the rule against each other, not the
    proofs. CI is the first to run it in its own crate
    ([D72](architecture.md#decision-records)).

  The readings are in section 35 for the owner: of two panels with one
  number the first decides, and a ref that names the empty view names
  that view. Neither arises from a layout `kyubi-ctl` reads or a ref it
  parses.

- **Upgrade breakage**: none yet.

- **Left unverified**: `kyubi-ctl` does not call `find_panel` yet; its
  own function keeps the comparison until the proof has landed
  (TODO.md). Staying in `kyubi-ctl`: the parse of the ref (EX-5,
  [Q155](open-questions.md#for-the-user)) and the walk of the snapshot's
  regions that lists the panels.

- **Notes**: the frozen-spec commit fails `just verify` on purpose, with
  the three functions above; the prover's commit makes it pass. The
  addition is a new function and a new type beside the proved ones: no
  signature, specification function or lemma of CT-1 to CT-11 changed.

### 2026-12-07, Room list (the tab strip over batches), verified

- **Component and properties**:
  [14. Room list](verification.md#14-room-list), in
  `kyubi-core::room_list`. This entry continues
  [the one on the kept tab over batches](#2026-12-05-room-list-the-kept-tab-over-batches-verified).
  Attempted, new: RL-20, `strip_after`. RL-16 keeps the navigator on its
  tab while matrix-sdk-ui replaces the list of spaces with a clear and
  an append, but the tab strip, which `kyubi-ui` draws from the mirrored
  list, showed the pinned tab alone between the two batches (TODO.md,
  "The navigator's lists from the core").
  - `strip_after` takes the kinds of one batch and answers `Hold` or
    `Show` (`StripStep`). Its `ensures` gives the answer as
    `spec_strip_after`, says when it holds (the batch holds nothing or
    ends in a clear), and ties it to RL-16 for every tab and every list
    of spaces: it holds exactly when `spec_kept_tab_after` is `Wait`.
  - `spec_strip_spaces` is the list of spaces the strip shows once a
    step is carried out, which the lemmas read.
  - `lemma_rl20_the_tab_browsed_is_on_the_strip` states the property
    over the strip and the tab browsed together: both unchanged while
    the navigator waits; otherwise the strip is the account's spaces and
    the tab browsed is one of its tabs; so a tab on the strip stays on
    it.
  - `lemma_rl20_the_strip_holds_through_a_split_replacement` states that
    a replacement in two batches is one change for the strip.
  - `lemma_rl20_a_cleared_list_would_show_the_pinned_tab_alone` states
    why: the tabs of an empty list are the pinned tab alone, and the
    held strip still has the space's tab.

  Proved at the frozen-spec commit, without a hint: `strip_after` and
  the first two lemmas. Not proved, left to the verus-prover: the third
  lemma, which fails on one postcondition. So RL-20's rule and its two
  statements over the strip and the tab are proved, and its illustration
  is not yet.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it: that lemma, so RL-20 is proved. Not proved:
  none.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)); harness, worktree, effort
    setting and advisor as in the entry before this one. The agent had
    planned a function of the batch alone with the one clause "`Hold`
    exactly when the batch waits". The advisor said to state RL-20 over
    the pair, the tabs shown and the tab browsed, and not as
    `spec_waits` under another name; to add no variant to `TabStep` or
    `DiffKind`, which the shell matches on; and to tell the shell task
    that the spaces a strip shows are kept for each account and stepped
    on every account's batch, and that everything that reads the
    navigator's tabs reads the strip. The function still takes the batch
    alone, since nothing else bears on the answer; its `ensures` ties it
    to `kept_tab_after` for every tab and list, and the lemmas state the
    pair.
  - Proof: claude-opus-5-5, as the verus-prover; harness, worktree and
    effort as in CT-12's entry of this date. No switch of model and no
    escalation to the specifier. The proof is one assertion,
    `seq![space][0] == space`, which gives the held strip's tab its
    place, as in `lemma_rl16_a_cleared_list_would_leave_the_tab`.

- **Size**: 16 exec lines and 79 proof lines (15 spec, 64 proof, of
  which 58 are the three lemmas' statements), ratio 4.9, all added to
  `room_list.rs`. Counted by hand from the diff, by the definition the
  first entry of 2026-11-29 gives. `fmt.rs` gained `StripStep`'s `Debug`
  impl. The proof added 1 proof line and no exec line (non-blank lines
  that are not comments, counted from the diff).

- **Effort**: about half an hour of the session of the entry before this
  one. The addition was drafted outside the crate, on a root file with
  copies of the room list's types and specification functions it reads
  (about 6 s a run): one run, 7 verified and 1 error, the open lemma's
  postcondition. In the crate, the gate in this worktree's own build
  directory gave 3,105 verified and 5 errors: this lemma, and the four
  the entry before this one leaves open in `ctl`.

  The prover's run focused on the lemma in the crate, in this worktree's
  own build directory, verified it at the first try (1 verified, 0
  errors; about 2 minutes, and 4 for the first run, which compiled the
  crate). The gate is in the timeline list's entry of this date.

- **Human help**: none.

- **Unsupported features met**: none. A `forall` over a tab and a list
  of spaces in the `ensures` of an exec function, triggered on the
  specification function it speaks of, verified without a hint.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - TODO.md's wording of what is wanted ("the tab strip holds through a
    replacement") and `kyubi-ui`'s `nav_tab.rs`, `Workspace::nav_tabs`
    and the navigator's snapshot, which read the mirrored list;
  - RL-16: the strip's step and the tab's step are tied by the
    function's own `ensures`, which Verus accepts as committed;
  - that the one failing obligation is the body's: a postcondition of
    the open lemma, about `seq![space]`;
  - that the open statement is true: it was proved once in a copy
    outside the repository with two assertions about the literals (8
    verified, 0 errors), which were discarded;
  - a rule written apart from it, in `kyubi-matrix`'s
    `tests/room_list.rs` (`rl20_`): the answer for every batch of up to
    two kinds against `kept_tab_after`'s; and over every run of up to
    three batches from nine (a clear, appends, a clear with an append, a
    reset, a removal, a push followed by a clear, an empty batch),
    applied to a plain list from three starts and every tab of each,
    that the strip is the list as it stood after the last batch that
    settled it, and that the tab the navigator browses is always among
    `nav_tabs` of the strip. They passed against the module's bodies in
    a scratch crate that depends on `kyubi-core` alone. CI is the first
    to run them in their own crate
    ([D72](architecture.md#decision-records)).

  The readings are in section 14 for the owner: the strip holds all of
  its tabs and not only the tab browsed, an empty batch holds, and the
  answer is the same for an account that is not browsed.

- **Upgrade breakage**: none yet.

- **Left unverified**: `kyubi-ui` does not call `strip_after` yet; the
  strip is still drawn from the mirrored list (TODO.md). Keeping the
  spaces a strip shows, with their names, for each account, and reading
  the navigator's tabs from them, is the shell's. The wait itself rests
  on the SDK following every clear with an append, as RL-16's does.

- **Notes**: the frozen-spec commit fails `just verify` on purpose, with
  the open lemma and the three functions of the entry before this one;
  the prover's commit makes it pass. Nothing of RL-16 changed: a new
  function, a new type and two new specification functions beside
  `kept_tab_after`.

### 2026-12-07, Timeline list, verified

- **Component and properties**:
  [36. Timeline list](verification.md#36-timeline-list), in the new
  module `kyubi-core::timeline_list`. A first entry: verification.md
  listed these decisions as without a section since 2026-11-29
  (ui-and-keyboard.md, "What kyubi-core decides"), and the timeline
  panel draws its last 50 rows in a plain column meanwhile. Attempted,
  all new: TL-1 to TL-14.
  - TL-1 to TL-3 are `list_call` over a `ListDiff`: the `ListState` call
    for one diff and the row count after it. `spec_applied` models what
    eyeball-im's `apply` leaves and `spec_called` what the call leaves,
    both over row keys. `lemma_tl1_the_call_for_each_diff` is the table;
    `lemma_tl2_the_call_leaves_the_list_the_diff_leaves` states that the
    two models agree for the call answered, with the length;
    `lemma_tl2_a_splice_leaves_the_rows_outside_its_range` that only the
    range is touched; and
    `lemma_tl3_a_diff_that_does_not_fit_is_refused` which diffs fit.
  - TL-4 to TL-7 are `selection_place` and `move_selection` over
    `ListRow`s (key and KS-35's kind), answering a `Selected` (the place
    and whether it is the newest row the selection may rest on). The
    specification is three passes: the first row of a key
    (`spec_place_of`), the nearest row from a place on
    (`spec_rest_from`) and before a place (`spec_rest_before`).
    `lemma_tl4_the_selected_row_is_the_first_of_its_key`,
    `lemma_tl5_the_nearest_row_on_either_side` and
    `lemma_tl5_a_move_goes_to_the_nearest_row` state what the passes
    mean with quantifiers.
  - TL-8 to TL-10 are `selection_after` over the old keys, the rows as
    they are and the selected key: `spec_selection_after`, with
    `spec_left_from` and `spec_left_before` for the nearest old row that
    is left. `lemma_tl8_the_selected_row_stays_selected` and
    `lemma_tl9_a_vanished_row_gives_way_to_the_nearest_left`.
  - TL-11 to TL-13 are `PageWatch`, state with private fields and a
    `View` to the ghost `PageModel`: `idle`, `step`, `answered` and
    `replaced`, each equal to its specification function, with
    `lemma_tl11_a_page_is_asked_near_the_start`,
    `lemma_tl12_one_request_at_a_time` and
    `lemma_tl13_nothing_is_asked_past_the_start`.
  - TL-14, totality, has no clause of its own: every public function is
    without a `requires`, and Verus checks the rest.

  Proved at the frozen-spec commit, without a hint: `list_call`, the
  private `rests_at`, `PageWatch`'s four functions, and the lemmas of
  TL-1, TL-2 (both), TL-3, TL-11, TL-12 and TL-13. Not proved, left to
  the verus-prover, each failing on body obligations alone: the private
  `place_of`, `rest_from`, `rest_before`, `key_place`, `left_from` and
  `left_before`; `selection_place`, `move_selection` and
  `selection_after`; and the lemmas of TL-4, TL-5 (both), TL-8 and TL-9.
  So TL-1 to TL-3 and TL-11 to TL-13 are proved, and TL-4 to TL-10 are
  not yet.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it: all fourteen, so TL-1 to TL-14 are proved.
  Not proved: none.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)); harness, worktree, effort
    setting and advisor as in the first entry of this run, on CT-12. The
    advisor said of this one: to give the gap after a clear its own
    property, after reading in matrix-sdk-ui whether a row's key
    survives a clear (it does not, TL-10); to make `selection_after`
    usable when the rows' kinds change without a diff; to make a diff
    that does not fit a refusal that covers the mirror, where the agent
    had planned "no call", after checking that eyeball-im panics on it;
    to add no variant to `Step` or `DiffKind`, which the shell matches
    on; to number the readings and ask the owner where one changes
    behaviour; and to say outright whether the tail state for read
    receipts is a rule of this component (it is not). The agent had also
    planned the in-flight flag as an input, as the design has it, and
    chose core state after reading `ReceiptWatch`.
  - Proof: claude-opus-5-5, as the verus-prover; harness, worktree and
    effort as in CT-12's entry of this date. No switch of model and no
    escalation to the specifier. The proof:
    - a loop invariant for each of the six loops. For the two passes
      whose specification recurs over a prefix (`place_of`, `key_place`)
      it says that no item before the loop's place matches; for the four
      whose specification recurs the way the loop walks (`rest_from`,
      `rest_before`, `left_from`, `left_before`) it says that the
      specification function at the loop's place equals it where the
      loop began, which one unfolding a step keeps. No early return was
      needed for a place past the end;
    - six private helper lemmas, each stating a pass's clauses by
      induction (`lemma_tl4_place_among_the_first`,
      `lemma_tl5_rest_from`, `lemma_tl5_rest_before`,
      `lemma_tl9_key_among_the_first`, `lemma_tl9_left_from`,
      `lemma_tl9_left_before`). The two of TL-9 take the place `j` that
      TL-9's lemma names and state that the first (or last) old row left
      from a place gives the answer;
    - two private lemmas that return the place in the old list whose key
      gives `spec_left_from`'s and `spec_left_before`'s answer, and
      `lemma_tl10_the_row_found_is_left`, which uses them to state that
      the row `spec_selection_after` names may be rested on and has the
      selected key or a key the old list held. TL-8's and TL-9's lemmas
      and `selection_after` call it;
    - in the exec functions, calls of the public lemmas once the place
      is known, and one assertion in `selection_after` that the old
      keys' view has the slice's length, for `was + 1`.

- **Size**: 337 exec lines and 671 proof lines (285 spec, 386 proof, of
  which 246 are the twelve lemmas' statements), ratio 2.0, in the new
  `timeline_list.rs`. No proof body is written yet. The exec lines
  include the nine type definitions. Counted by a script over the
  formatted source, by the definition the first entry of 2026-11-29
  gives. `fmt.rs` gained the types' `Debug` impls. The proof added 232
  proof lines and no exec line (non-blank lines that are not comments,
  counted from the diff), so the module's ratio is now 2.7.

- **Effort**: about an hour and a quarter of one session for this
  component, its documents and its tests, between and after the two
  entries before this one. Before its first specification the session
  read for the three of them (the time it began is not on record), and
  it waited once for a cold build of its own build directory: 27 minutes
  for clippy on the root workspace and 11 for `tor/`. The module was
  drafted outside the repository against the release's `verus` binary
  with the API-safety check, on a root file with a copy of KS-35's
  `RowKind` and `selectable` (about 15 s a run). The first run stopped
  on a syntax error (`matches` with `&&` after `==>`); the second gave
  30 verified and 19 errors, none of them a well-formedness, trigger or
  API-safety error; with `selection_place` added, 30 and 20. In the
  crate, the gate in this worktree's own build directory gave 3,133
  verified and 25 errors: those 20 and the five the two entries before
  this one leave open.

  The prover drafted the proof outside the crate, on the specifier's
  kind of root file (the module and a copy of KS-35's `RowKind` and
  `selectable`, about 8 s a run). The first run with the proof verified,
  57 and 0. A trim pass then took out each of the 38 lemma calls and
  assertions the proof had added, one at a time: 36 were needed, and two
  were not (an assertion of `rows`' length in `move_selection`, whose
  `at + 1` is bounded without it, most likely through the `rows.len()`
  the function calls in another arm, and a call in the TL-10 helper),
  and went. The run after that verified, 57 and 0, twice. The costliest
  function, `move_selection`, took about 2 million rlimit units. In the
  crate, the gate (`--no-cheating`, `-V check-api-safety`,
  `--check-toolchain`) in this worktree's own build directory gave 3,168
  verified and 0 errors for the tip of this run's frozen specs with the
  prover's proofs of CT-12, RL-20 and this module on top (3,133 and 25
  before).

- **Human help**: none.

- **Unsupported features met**: `matches` with `&&` on the right of
  `==>` needs parentheses, and `if e matches Some(x) { .. }` binds
  nothing in the block (both in docs/implementation/verus.md). A struct
  with `&mut self` steps and a ghost view, and a match arm whose guard
  calls an exec function, verified as written.

- **Trusted assumptions added**: none. What eyeball-im's `apply` and
  GPUI's `splice` do is modelled in specification functions and checked
  by a shell test against the real `apply`; nothing is assumed of either
  library in the core.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - the design's table of calls and its text on selection and
    back-pagination (ui-and-keyboard.md, "The timeline"), and the
    panel's code as built (`workspace.rs`, `row_actions.rs`): the rows
    it lists, how it keeps and moves the selection today;
  - the libraries, read on 2026-12-07 in the cargo registry: eyeball-im
    0.9.1's `VectorDiff::apply` and imbl 7.0.2's `insert`, `set`,
    `remove`, `truncate` and the pops for TL-1 to TL-3; `gpui-pre`
    0.3.14's `ListState::splice`, `splice_focusable`, `reset`,
    `ListScrollEvent` and `is_following_tail`; matrix-sdk-ui 0.20.0's
    `paginate_backwards` for what an answer says, and its unique ids
    (`controller/metadata.rs`, `controller/state_transaction.rs`) for
    which keys survive a change (TL-10);
  - that each failing obligation is the body's: Verus reported
    postconditions, two index bounds and two overflows, in the fourteen
    functions listed above, and nothing in the thirteen it accepts;
  - that the statements left open are true: all fourteen were proved
    once in a copy of the module outside the repository, with a loop
    invariant for each of the six loops and six private helper lemmas
    that state each pass's clauses by induction (56 verified, 0 errors).
    The proof was discarded and the prover does not get it. It added one
    early return to `rest_from` and to `left_from` for a place past the
    end, which the frozen bodies do not have and may not need;
  - rules written apart from it, in `kyubi-matrix`'s
    `tests/timeline_list.rs`. For TL-1 to TL-3, the real library: over
    every run of up to three `VectorDiff`s from each variant with places
    up to two past the end, on lists of up to three rows, the core
    refuses exactly the diffs on which eyeball-im's `apply` panics, and
    otherwise its call, carried out on a plain list with rows read from
    the mirror, leaves the mirror's rows and length; and the table row
    by row. For TL-4 to TL-7, the selected row's place and every move on
    every list of up to five rows of two kinds, against a rule over the
    list of places the selection may rest on, with every kind of KS-35
    and a list that holds a key twice. For TL-8 to TL-10, every list of
    up to three rows over five keys after a list of four, against a rule
    written with the standard library's searches, and the cases a stream
    brings (rows put in front, a removal, the newest row removed, a set
    with and without its key, a kind that changes without a diff, a
    reset, a clear and what arrives after it). For TL-11 to TL-13, every
    run of up to five events from nine against a history of the run kept
    apart from the watch. They passed against the module's bodies in a
    scratch crate that depends on `kyubi-core` and eyeball-im alone,
    which tests the obvious bodies and the rules against each other, not
    the proofs. CI is the first to run them in their own crate
    ([D72](architecture.md#decision-records)).

  The thirteen readings are in section 36 for the owner. Two change what
  a user sees and are questions: [Q157](open-questions.md#for-the-user)
  (a cleared list is left without a selection, where the design proposes
  that a focused timeline always has one) and
  [Q158](open-questions.md#for-the-user) (`j` from no selection goes to
  the newest row, where the navigator's rule sent it to the oldest).

- **Upgrade breakage**: none yet.

- **Left unverified**: nothing calls the module yet: the `ListState`
  timeline is the shell's next task (TODO.md, "The account actor's next
  steps"). Staying in the shell: converting a `VectorDiff` and a row to
  the core's forms, the GPUI calls themselves, reading the scroll event,
  and what the panel does when a diff does not fit. The tail state for
  read receipts is a fact the panel reads from the list, not a decision
  of this component.

- **Notes**: the frozen-spec commit fails `just verify` on purpose, with
  the fourteen functions above and the four the two entries before this
  one leave open; the prover's commit makes it pass. The module is new
  and nothing else changed, so the shell crates build as they were. The
  selection's specification is three small passes and two that use the
  first, written so that each exec loop mirrors one pass; the lemmas
  then say what the passes mean, which is what a reader should check
  against section 36.

  Corrected later on 2026-12-07, in the commit after the frozen spec:
  the harness's advisor tool reviewed the three frozen specifications
  once more after they were committed and found that the documentation
  of `PageWatch::step`, section 36 and TODO.md told the shell to step
  the watch after an answer as well. With that, a failed page would have
  been asked for again at once, without end, and a first row on screen
  noted before a page arrived would have asked for the next page with no
  one scrolling. The watch's own properties (TL-11 to TL-13) hold either
  way, and the shell test of the watch cannot see who steps it, so
  neither showed it. The correction is wording alone: the shell steps
  after a scroll event, a move of the selection and a batch that changed
  the rows, never because an answer came, and gives the first row on
  screen only while the rows are as they were at the scroll event that
  gave it. No specification function, `requires` or `ensures` changed,
  and the gate's counts are the same.

### 2026-12-07, Storage decisions (the Unix mode), verified

- **Component and properties**:
  [20. Storage decisions](verification.md#20-storage-decisions), in
  `kyubi-core::storage`. This entry continues
  [the first one on storage](#2026-11-30-storage-decisions-verified).
  Attempted, both new: ST-11 and ST-12, the Unix counterpart of ST-1's
  ACL check, which verification.md listed since 2026-11-29 among the
  decisions without a section ("the Unix mode-bit predicate").
  - ST-11 is `mode_refusals` and `mode_acceptable` over the mode as the
    operating system reports it; `lemma_st11_only_the_owner_gets_in`.
  - ST-12 is `lemma_st12_only_six_bits_are_read`: the answer for a mode
    is the answer for its six group and world permission bits.

  No existing specification changed. Proved at the frozen-spec commit,
  without a hint: `mode_refusals`. Not proved, left to the verus-prover,
  each failing on a postcondition that needs a fact about `&` on 32-bit
  numbers: `mode_acceptable` (its clause `r <==> mode & 0o077 == 0`),
  `lemma_st11_only_the_owner_gets_in` and
  `lemma_st12_only_six_bits_are_read`. So neither property is proved
  yet.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it: all three, so ST-11 and ST-12 are proved. Not
  proved: none.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)), in a T3 Code child task
    (Claude Code harness) in a git worktree of its own: milestone M6,
    task R2-B, the privacy-and-security batch of decisions. The session
    was a delegated task told to read the agent definition and follow
    it, not one started from that definition, so the definition's effort
    (xhigh) did not apply: the harness ran it with a reasoning-effort
    setting of 80. No switch of model. The harness's advisor tool was
    called once, after the reading and before any code, and timed out
    without an answer.
  - Proof: claude-opus-5-5, as the verus-prover
    ([D71](architecture.md#decision-records)), in a T3 Code child task
    (Claude Code harness) in a git worktree of its own, made from master
    and brought to the frozen specs by a fast-forward: milestone M6,
    task R3-B, the proofs of the whole batch. The session was a
    delegated task told to read the agent definition and follow it, not
    one started from that definition, so the definition's effort
    (xhigh), which the brief also named, did not apply: the harness ran
    it with a reasoning-effort setting of 40. No switch of model and no
    escalation to the specifier. The harness's advisor tool reviewed the
    run twice. Once after every proof of the batch had verified outside
    the crate and before the gate ran in it: it asked for the gate and
    clippy in the crate before any trim (clippy then refused the three
    trailing `proof` blocks it named, which the trim removed), for the
    rlimit figures, and for what the documents were to say. Once after
    the proof commit: it found two status lines still saying the proofs
    were to be written (privacy-and-security.md and TODO.md) and figures
    in this field that did not match the run's logs, corrected in a
    second commit. It changed no proof. The proof here is a private
    lemma, `lemma_six_bits`, whose six `bit_vector` assertions state
    what the clauses relate (the two masks of a mode against `0o077`,
    each mask against its three bits, and a mode's masks against those
    of `mode & 0o077` and of another mode with the same six bits),
    called by `mode_acceptable` and both lemmas, and two `bit_vector`
    assertions on the constants `0o700` and `0o600`.

- **Size**: 14 exec lines and 34 proof lines added (6 spec, 28 proof, of
  which 21 are the two lemmas' statements), ratio 2.4, in `storage.rs`;
  `fmt.rs` gained one `Debug` impl. Counted by hand from the diff, by
  the definition the first entry of 2026-11-29 gives; the exec lines
  include the type definition. The proof added 32 proof lines and no
  exec line (non-blank lines that are not comments, counted from the
  diff by a script; the batch's other entries use the same count), so
  the addition's ratio is now 4.7.

- **Effort**: one session for the batch's specifications. After the
  reading for all of them, this one took about 25 minutes with its
  documents. It was drafted outside the repository against the release's
  `verus` binary (7 s a run): 2 verified, 3 errors. In the crate the
  focused run on the module gave 36 verified and 3 errors, the three
  items above, in 3 minutes 56 seconds.

  The prover's run for the whole batch was one session of about an hour
  and a quarter, documents included. About five minutes of reading came
  first, and more while the gate ran at the frozen specs in the
  worktree's own `target/quick` (seeded from the main checkout's in 43
  s): 3,207 verified and 27 errors. Every open item of the batch was
  then proved in about 16 minutes and 15 runs (two of them the trims of
  `ids::uri`), outside the crate, on a copy of `kyubi-core` that the
  release's `verus` binary verified with `--verify-module` for the
  modules at hand (20 to 90 s a run). The gate in the crate then gave
  3,259 verified and 0 errors (about 3 minutes), the trim pass took 16
  runs over about 25 minutes (Verus companion, findings of 2026-12-07),
  and the gate after it gave the same count. This entry's proof went
  through on its first run (30 s for the module). Its five functions
  take 43 ms and about 50,000 rlimit units together in the final
  version, from a `--time-expanded` run of the batch's modules outside
  the crate.

- **Human help**: none.

- **Unsupported features met**: none. Octal literals (`0o077`) are
  accepted in specifications and in exec code. A statement that relates
  two masks of one number is not proved without a `bit_vector` hint,
  which is why three items are open.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - the design's sentence, "refuses to open a store whose directory is
    group- or world-accessible" with directories created `0700` and
    files `0600`
    ([File permissions](privacy-and-security.md#file-permissions)): any
    of the six bits refuses, and both modes pass;
  - that the three open statements are true: each was proved once in a
    copy outside the repository, with one `bit_vector` assertion for
    each fact about the masks (15 verified, 0 errors), and the proof was
    discarded. The prover does not get it;
  - a rule written apart from it, in `kyubi-matrix`'s
    `tests/storage.rs`: `st11_` takes every mode of twelve bits under
    four kinds of file and compares both functions with the digits of
    the group and of everyone else worked out by division, with the
    modes a default umask leaves and the largest number beside them. It
    passed against the core in a scratch crate that depends on
    `kyubi-core` alone; CI is the first to run it in its own crate
    ([D72](architecture.md#decision-records)).

  The readings are in section 20 for the owner. One is a question:
  whether the check should also read the directory's owner
  ([Q159](open-questions.md#for-the-user)).

- **Upgrade breakage**: none yet.

- **Left unverified**: the startup check that is to ask, which is not
  built: reading the mode, refusing the store and showing why. Creating
  the directories with `0700` and the files with `0600`.

- **Notes**: the frozen-spec commit fails `just verify` on purpose, with
  the three items above: the gate on `kyubi-core` gave 3,099 verified
  and 3 errors (it was 3,097 and 0 before), and `kyubi-socks` verifies.
  The prover's commit makes the gate pass for the whole batch: 3,259
  verified and 0 errors. The specifier's counts in this task's entries
  most likely come from a base without CT-12, RL-20 and the timeline
  list (3,097 verified there; the timeline list's entry gives 3,168 once
  those three were proved); the prover's run at the batch's tip gave
  3,207 and 27. The batch's own share, 39 verified items, is the same on
  both (inferred from the counts; the older base was not run).

### 2026-12-07, Matrix identifier and URI parsers (the `matrix:` writer takes ruma's encoding), verified

- **Component and properties**:
  [4. Matrix identifier and URI parsers](verification.md#4-matrix-identifier-and-uri-parsers),
  in `kyubi-core::ids::uri` and `ids::percent`. This entry continues
  [the one on the `matrix.to` writer](#2026-12-05-matrix-identifier-and-uri-parsers-the-matrixto-writer-and-the-constructors-verified),
  which recorded as a reading that `format` encoded more than ruma does
  and should take the same set before anything sends a `matrix:` URI.
  Attempted: ID-15, new, and ID-11 again.
  **This changes a specification that was proved**, for
  [D23](architecture.md#decision-records): a `matrix:` URI kyubi writes
  is to be the one a plain matrix-rust-sdk client writes. No proof had
  failed and nothing was weakened to make one pass: what `format` writes
  changed.

  Spec diff:
  - `spec_format`, and the private `format_query`, `format_rest`,
    `path_of` and `event_of` it is built from, write an identifier with
    `to_encode`, the encoder of `format_matrix_to` (ID-13), where they
    wrote it with `pct_encode`; and a routing server as it stands, where
    they percent-encoded it. Nothing else of the text changed: the
    scheme, the types, the separators, the order of the query.
  - `pct_encode`, `pct_encode_byte` and `is_plain`, the encoder ID-11
    described on 2026-12-05, are gone with their exec functions
    (`pct_encode_onto`, `plain`, `push_encoded`) and their lemmas
    (`lemma_pct_round_trip`, `lemma_pct_encode_bytes`): nothing writes
    with them. `ids` exports `to_encode` where it exported `pct_encode`.
  - `MatrixUri::format`'s `ensures` is unchanged in its words,
    `encode_utf8(text@) == spec_format(self@)`, and
    `lemma_id11_uri_round_trip` is unchanged in its statement. Both now
    speak of the new text.
  - `lemma_id15_format_writes_what_ruma_writes` is new: the text for a
    value with at most one of an event, a routing server and an action,
    piece by piece, in terms of `to_encode`.

  Proved at the frozen-spec commit: `format` and ID-11's round trip,
  under the new specification. Not proved, left to the verus-prover:
  `lemma_id15_format_writes_what_ruma_writes`, which fails on its body
  alone. So ID-11 is proved, and ID-15 is proved as far as `format`
  equals `spec_format` and reads back; its statement of the text is not
  yet.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it: `lemma_id15_format_writes_what_ruma_writes`,
  so ID-15 is proved. Not proved: none.

  ID-11 has two proofs in this ledger. The first, of 2026-12-05
  ([its entry](#2026-12-05-matrix-identifier-and-uri-parsers-matrix-links-verified)),
  is of the text `pct_encode` wrote, which encoded every byte that is
  not unreserved in RFC 3986 or `:` and every byte of a routing server
  the same way; its round trip rested on `lemma_pct_round_trip` and
  `lemma_pct_encode_bytes`, which went with that encoder, so it is
  superseded with its specification. The second is of the text ID-15
  gives: the same chain of lemmas (`lemma_formatted_entities`,
  `lemma_formatted_event`, `lemma_read_formatted_query`, each through
  `lemma_piece`), with `to_encode`'s lemmas from ID-13
  (`lemma_to_round_trip`, `lemma_to_encode_bytes`) for an identifier and
  `lemma_read_via_item` for a routing server, which is read back as it
  stands. The specifier made that change and the prover trimmed it (the
  prover's line below).

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0. ruma-common 0.21.0, for what
  ruma writes.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)); harness, effort and
    advisor as in the first entry of this task, "Storage decisions (the
    Unix mode)".
  - Proof: none new was written by a prover. The round trip's proof is
    the one of 2026-12-05 with its private helper lemmas renamed by the
    specifier from the old encoder to `to_encode`: where a helper called
    `lemma_pct_round_trip` or `lemma_pct_encode_bytes` it calls
    `lemma_to_round_trip` or `lemma_to_encode_bytes`; `push_via` writes
    the name with `push_word` and takes `server_name_ok` as a
    precondition, as `push_to_query` does; `lemma_server_name_plain`
    also states that a server name holds no `#`; and the step that read
    a `via` item back calls `lemma_read_via_item`, which ID-13's proof
    already had. Verus accepted the result on its first run. That is
    proof text a specifier wrote: it changes no public statement, and
    the prover is to run the gate and trim it.
  - Proof by the verus-prover: claude-opus-5-5, in the session of the
    first entry of this task, "Storage decisions (the Unix mode)", whose
    prover line gives the harness, the effort and the advisor's part. It
    proved `lemma_id15_format_writes_what_ruma_writes` with one
    extensional assertion for each shape of the text (the head alone,
    with an event, with one routing server, with an action; the two
    actions share one, written with `separator` and `action_item`), and
    for the case with one routing server a second one, that the query
    after it is empty; the first run went through. It ran the gate over
    the renamed round trip, which verified as the specifier left it, and
    trimmed what the renaming had left: the private
    `lemma_encoded_has_no_stops`, a wrapper that called
    `lemma_to_encode_bytes` alone (its two callers call that lemma
    themselves); in `lemma_read_formatted_query`, an assertion that
    repeated `lemma_read_via_item`'s postcondition; and in
    `lemma_format_shape`, two bindings that were never read (the renamed
    encodings) and the `match` they stood in, whose two arms asserted
    the same thing.

- **Size**: `ids/percent.rs` lost 131 lines that are not comments (the
  old encoder: 3 specification functions, 2 exec functions, 2 lemmas),
  and `ids/uri.rs` changed by 89 lines added and 49 removed, of which 57
  added are the new lemma's statement. Counted from the diff, by the
  definition the first entry of 2026-11-29 gives; exec lines changed are
  those of `push_via`, `push_query`, `push_path` and `push_event` (about
  10) and the removal of `push_encoded`. The prover added 16 proof lines
  (the new lemma's body) and removed 20 (the trim), and changed no
  exec line, counted as in the first entry of this task.

- **Effort**: about 50 minutes in the session of the first entry of this
  task, reading ruma's writer included. The change was made in a copy of
  the `ids` module outside the repository and run against the release's
  `verus` binary with a root file that holds `pub mod ids;` (52 s a run
  before the change, 196 verified; 2 minutes after it on a busy machine,
  189 verified and 0 errors, seven items fewer for the encoder that
  went). With the new lemma the module gave 117 verified and 1 error,
  the lemma.

  The prover's part: a few minutes of the session of the first entry of
  this task. The lemma went through on its first run (49 s for it alone
  outside the crate), and the module after each trim (91 verified, then
  90 once the wrapper went). In the final version the lemma is the
  batch's heaviest function: 13.2 million rlimit units and 1.6 s, under
  half of the 30 million the Verus companion warns about (findings of
  2026-12-05). Calling `lemma_format_shape` first was tried and took
  16.8 million, so it was left out.

- **Human help**: none.

- **Unsupported features met**: none new. A statement that sets a text
  equal to a chain of `+` inside an implication is not proved without an
  extensional hint, which is why the new lemma is open.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - ruma's writer, read in the registry on 2026-12-07 (ruma-common
    0.21.0, `src/identifiers/matrix_uri.rs`): `to_string_with_type`
    encodes the identifier without its sigil with
    `PATH_PERCENT_ENCODE_SET`, the set `to_string_with_sigil` uses for
    `matrix.to` links, and the `Display` of `MatrixUri` writes each
    routing server with `ServerName::as_str` and no encoding, then the
    action. `src/percent_encode.rs` defines the set: the control
    characters, the space, `"`, `#`, `<`, `>`, `?`, `` ` ``, `{`, `}`,
    `/` and `\`; `percent_encode` adds every byte outside ASCII;
  - what runs: the tests `id15_` in `kyubi-matrix`'s
    `tests/matrix_to.rs` write, with `format`, links to five users,
    three aliases, three rooms and three events under three lists of
    routing servers, and compare each with the text ruma's `MatrixUri`
    writes for the same identifiers; read each back with kyubi's parser
    and with ruma's; compare a URI with an action after two routing
    servers, a chat and a join by alias; and pin `=`, `+` and `!` as
    themselves, an IPv6 routing server as it stands, and `%` as `%25`
    where ruma writes `%`. They passed, with the eight tests of
    `tests/matrix_uri.rs` unchanged, against the changed core in a
    scratch crate that depends on a copy of `kyubi-core` and on
    ruma-common 0.21.0 alone; CI is the first to run them in their own
    crate ([D72](architecture.md#decision-records));
  - that the open lemma is true: it was proved once in a copy outside
    the repository, with one extensional assertion for each case (1
    verified, 0 errors on the function), and the proof was discarded;
  - that no existing test pinned the old encoding: every text
    `tests/matrix_uri.rs` compares `format` with holds only bytes both
    encoders leave or both encode.

  The reading is ID-13's, kept: `%` is written as `%25`, the one place
  where kyubi's text is not ruma's.

- **Upgrade breakage**: none yet. A bump of ruma re-reads
  `PATH_PERCENT_ENCODE_SET` and both writers.

- **Left unverified**: that the shell writes a `matrix:` URI with
  `format`, which nothing does yet; agreement with ruma beyond the
  samples the tests compare.

- **Notes**: the gate's count falls with this commit, because seven
  proved items of the old encoder went: the frozen-spec commit's gate
  result is in its message. The prover's trim takes one more item away,
  the wrapper lemma; the gate's count with the batch's proofs is in the
  first entry of this task.

### 2026-12-07, Network decisions (detection as an input of the account policy), verified

- **Component and properties**:
  [13. Network decisions](verification.md#account-policy-and-accepted-urls),
  in `kyubi-core::network`. This entry continues
  [the one that closed the fail-open readings](#2026-11-30-network-decisions-fail-open-readings-closed-verified),
  which left `network.tor.detect_environment` as an input open.
  Attempted and proved at the frozen-spec commit: NP-9, new. **This
  changes the signature and the specification of a proved function**,
  `policy_check`, to add an input the design names; no proof had failed.

  Spec diff:
  - `policy_check` takes `detect_environment: bool` after `env`. Its
    first clause was `r == spec_policy(.., env, ..)` and is
    `r == spec_policy_check(.., env, detect_environment, ..)`, which is
    `spec_policy` for `spec_env_in_force(env, detect_environment)`; a
    second clause says so, and a third that with detection off the
    answer is `spec_policy` for `Environment::Plain`.
  - Its four clauses that named `env` (the `tor` entry of the allowed
    policies, the three on the preselection, and the Tor-over-Tor
    refusal) now say `env is Plain || !detect_environment` where they
    said `env is Plain`, and
    `detect_environment && (env is Tails || env is Whonix)` where they
    said `env is Tails || env is Whonix`. No other clause changed.
  - `spec_env_in_force` (open, since `settings::derived` unfolds it) and
    `env_in_force` are new, as are
    `lemma_np9_detection_off_is_a_plain_system` and, in
    `settings::derived`,
    `lemma_sr15_tor_is_required_on_the_system_in_force`, which ties
    SR-15's rule to the same system.
  - `spec_policy` and every lemma of NP-1 to NP-8 are unchanged: they
    speak of the system in force.

  Not proved: none.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)); harness and effort as in
    the first entry of this task, "Storage decisions (the Unix mode)".
    The harness's advisor tool, a reviewer model whose ID the session
    does not show, answered on its second call, after the first two
    specifications of the task were written. Of this one it said: to
    search the fuzz workspace and the top-level `e2e` directory for
    callers of `policy_check` too, since `just quick` builds neither
    (there is none: `kyubi_matrix::account` is the one caller).
  - Proof: none was written. The body's one changed line reads the
    system through `env_in_force`, and Verus accepted the function and
    both lemmas without a hint.
  - Gate: claude-opus-5-5, as the verus-prover, in the session of the
    first entry of this task, "Storage decisions (the Unix mode)", whose
    prover line gives the harness, the effort and the advisor's part. It
    wrote no proof here: its gate run in the crate, with the batch's
    other proofs, verified `policy_check`, `env_in_force` and both
    lemmas as committed (3,259 verified and 0 errors in all).

- **Size**: 12 exec lines and about 120 proof lines added or changed (22
  spec, the rest clauses of `policy_check` and the two lemmas'
  statements), in `network.rs` and `settings/derived.rs`. Counted by
  hand from the diff, by the definition the first entry of 2026-11-29
  gives.

- **Effort**: about 30 minutes in the session of the first entry of this
  task, with its documents. Drafted in a copy of the crate outside the
  repository against the release's `verus` binary: a root file with
  `egress`, `ids` and `network` gave 396 verified and 0 errors on the
  first run (54 s), and `network` with `settings::derived` gave 134 and
  0.

- **Human help**: none.

- **Unsupported features met**: none in Verus. Clippy's
  `too_many_arguments` refuses the eighth argument (its limit is seven),
  so `policy_check` expects the lint with its reason: each argument is
  one fact the rules read, passed as the shell holds it.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - [Tails and Whonix](privacy-and-security.md#tails-and-whonix):
    detection is "controlled by `network.tor.detect_environment`", and
    what follows detection there (`tor` refused, `tor-external`
    preselected) is NP-5's, so with the setting off neither applies;
  - [configuration.md](configuration.md#derived-policy-values): the
    derived `network.require_tor` needs "Tails or Whonix found, and
    `network.tor.detect_environment` resolves to `true`", which is
    `tor_is_required` in the core; the new lemma in `settings::derived`
    proves that it holds exactly when the system in force is not plain;
  - a rule written apart from it, in `kyubi-matrix`'s `tests/policy.rs`:
    `np9_` runs `policy_check` over every policy, default policy, value
    of `network.require_tor`, system and value of the setting, for an
    `https` and an onion homeserver, and compares the allowed policies,
    the Tor-over-Tor refusal and the preselection with NP-5 read off
    "the markers' system while detection is on, a plain one otherwise";
    with detection off it also compares the whole answer with the one
    for a plain system. It passed against a copy of the changed core in
    a scratch crate; CI is the first to run it in its own crate
    ([D72](architecture.md#decision-records)).

  The readings are in section 13 for the owner. The one with a
  consequence: with detection off a `tor` account may start on Tails.

- **Upgrade breakage**: none yet.

- **Left unverified**: the caller. `kyubi_matrix::account` passes the
  setting's default, on, so nothing changes for a running kyubi until
  the resolved setting is passed. Reading the marker files.

- **Notes**: the one caller compiles against the new signature in this
  commit; the mock-server tests that go through it (`tests/account.rs`)
  are unchanged and run in CI.

### 2026-12-07, Network decisions (isolated slots, ICE servers, previews and media), verified

- **Component and properties**:
  [13. Network decisions](verification.md#isolated-slots), in three new
  submodules of `kyubi-core::egress`: `slots`, `ice` and `media`. A
  first entry for these four decisions, which verification.md listed
  since 2026-11-29 among the decisions without a section. Attempted, all
  new: EG-21 to EG-24.
  - EG-21 is `isolated_slot` over the permit, the isolated slots the
    shell holds (`HeldSlot`: the slot's ID, its account and its host),
    the account and the host; `spec_first_serving` is the pass over the
    list. Lemmas: `lemma_eg21_the_slot_of_an_account_and_a_host`,
    `lemma_eg21_a_slot_serves_one_account_and_one_host` and
    `lemma_eg21_an_opened_slot_is_reused`.
  - EG-22 is `ice_keeps` and `ice_kept` over the scheme and the
    `transport` value of each URI as bytes;
    `lemma_eg22_only_tls_and_tcp_relays_are_kept` and
    `lemma_eg22_the_kept_uris_are_those_that_pass`.
  - EG-23 is `preview_requested` over what reading the setting gave and
    what is known of the room's encryption;
    `lemma_eg23_no_preview_in_an_encrypted_room`.
  - EG-24 is `media_loads` over a `MediaItem`;
    `lemma_eg24_what_loads_without_a_click` and
    `lemma_eg24_the_homeserver_only_holds_back`.

  No existing specification changed. `network`'s `dotless_len` and
  `key_pool`'s `AcctId::same` became visible to the crate, and
  `settings` exports `spec_effective_autoload` to specifications, so
  that the new modules reuse what is proved.

  Proved at the frozen-spec commit, without a hint: EG-23 and EG-24
  whole (`preview_requested`, `media_loads` and their three lemmas), and
  `ice_keeps` and the private `slot_serves`. Not proved, left to the
  verus-prover, each failing on body obligations alone: `isolated_slot`
  (a loop with a `decreases` and no invariant), the three lemmas of
  EG-21, `ice_kept` (the same) and the two lemmas of EG-22. So EG-23 and
  EG-24 are proved, and EG-21 and EG-22 are not yet.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it: all seven, so EG-21 and EG-22 are proved. Not
  proved: none.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)); harness and effort as in
    the first entry of this task, "Storage decisions (the Unix mode)".
    The advisor (second call, as in NP-9's entry) said of these: that
    the slot list is state the shell holds, so the rule for when the
    shell asks, adds and removes had to be written and two runs walked
    through it before the freeze (two requests for one pair arriving
    together; a registration that fails), with the rule in the module's
    documentation, in "Not proved" and in the TODO item; to give the
    question on media from other servers, which the design says "needs a
    Q-number", one of this task's numbers; to freeze the four as one
    commit; and that the tests had two defects that would have failed CI
    (a `match` clippy wants as `matches!`, and a non-`Copy` value moved
    in a loop). The agent then changed `isolated_slot`'s answer from a
    place in the list to the slot's ID, so that an answer acted on late
    fails instead of naming another slot.
  - Proof: claude-opus-5-5, as the verus-prover, in the session of the
    first entry of this task, "Storage decisions (the Unix mode)", whose
    prover line gives the harness, the effort and the advisor's part.
    EG-21: `isolated_slot`'s loop keeps the route and host facts and
    that no held slot before its place serves the pair
    (`spec_first_serving` of the place is `None`); at `Reuse` a private
    lemma, `lemma_first_serving_stays`, carries the first serving slot
    from the place after it to the whole list. Three more private
    lemmas, each by induction over the first `count` slots:
    `lemma_first_serving_among` (the first serving slot serves and none
    before it does; there is none exactly when no slot serves), which
    the first two public lemmas call; `lemma_first_serving_same_host`,
    through three calls of `lemma_np1_same_host_is_an_equivalence`,
    which the second calls; and `lemma_first_serving_of_a_prefix` (a
    slot pushed at the end changes no answer over the slots before it),
    which the third calls. The second lemma also calls the equivalence
    lemma twice for its first clause. EG-22: `ice_kept`'s loop keeps
    `kept@.map_values(|i: usize| i as int) == spec_ice_kept(uris@, at)`
    and needs nothing more; a private lemma,
    `lemma_ice_kept_among_the_first`, states the second public lemma's
    clauses for the first `count` URIs by induction, with two witnesses
    in the step that pushes (the new place, and an old place that holds
    `i`). `lemma_eg22_only_tls_and_tcp_relays_are_kept` failed twice
    before it went through: `same_folded` is closed in `network`, so
    Verus took it as uninterpreted, and the lemma now calls `network`'s
    `lemma_np1_comparison_is_ascii_case_insensitive` on `turn()` against
    `turns()` and on the scheme against each.

- **Size**: 138 exec lines and 266 proof lines (91 spec, 175 proof,
  which are the functions' clauses and the lemmas' statements), ratio
  1.9, in the three new files; the exec lines include the five type
  definitions. `fmt.rs` gained their `Debug` impls. Counted by a script
  written for this task to the definition the first entry of 2026-11-29
  gives. The proof added 144 proof lines (102 in `slots.rs`, 42 in
  `ice.rs`) and no exec line, counted as in the first entry of this
  task, so the ratio is now 3.0.

- **Effort**: about two hours in the session of the first entry of this
  task, with the documents and the tests. Drafted in a copy of the crate
  outside the repository against the release's `verus` binary, verifying
  the three modules alone (about 2 minutes a run on a busy machine): 14
  verified and 8 errors, none of them a well-formedness, trigger or
  API-safety error. One error of syntax on the way: `matches` with `&&`
  on the right of `==>` needs its own parentheses.

  The prover's part: a few minutes of the session of the first entry of
  this task. EG-21 went through on its first run (29 s for `slots`
  outside the crate); EG-22's list on its first, its scheme lemma on its
  third. The final version's proofs of the two modules take 442 ms and
  about 430,000 rlimit units together, the heaviest `ice_kept` with
  115,000.

- **Human help**: none.

- **Unsupported features met**: `e matches P(x) && q(x)` is refused on
  the right-hand side of `==>` ("matches with && is currently not
  allowed on the right-hand-side of most binary operators"); a `&&&`
  block in parentheses takes it. Clippy's `needless_pass_by_value`
  refuses a `Read<bool>` argument that is only matched on, since
  `Read<T>` is not `Copy`: `preview_requested` takes it by reference. In
  the proof: the body of a closed specification function of another
  module is not visible ("function is uninterpreted", for
  `network::same_folded`); `network`'s public lemma that states it was
  called instead.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - the design's sentences, each quoted in the section: one isolated
    slot "per (account, destination host)"; "keeping only `turns:` URIs
    and `turn:` URIs with `transport=tcp`" under "TURN over TLS or TCP
    only"; previews "never requested" in encrypted rooms "whatever the
    setting says"; and "with `joined`, media and avatars in invites,
    room previews and the room directory wait until the user joins or
    clicks", with configuration.md's meet for `m.media_preview_config`;
  - the stepping rule for the slot list, walked through the two runs the
    section records;
  - that each failing obligation is the body's: Verus reported only
    postconditions and one index bound, in the seven items listed;
  - that the open statements are true: read, not proved. The two list
    lemmas of EG-22 have the shape of CT-10's, which the prover proved
    on 2026-12-07; the EG-21 lemmas follow from the first serving slot's
    definition and from `same_host` being an equivalence
    (`lemma_np1_same_host_is_an_equivalence`);
  - rules written apart from it. In `kyubi-net`'s `tests/slots.rs`:
    every list of up to two held slots over two accounts and nine
    spellings of hosts, and some of three, under both Tor policies,
    against a search over hosts made canonical by the standard library;
    no isolated slot under six permits of another route; a run that
    opens when told and ends with one slot for each pair; and every
    scheme of nine under every transport of seven against a rule written
    with `matches!`, with lists of up to three URIs. In `kyubi-matrix`'s
    `tests/media.rs`: every reading of the preview setting under every
    encryption state, and all 4,320 combinations of the media item's
    facts against the design's sentences written as code. They passed
    against a copy of the core in a scratch crate; CI is the first to
    run them in their own crates
    ([D72](architecture.md#decision-records)).

  The readings are in section 13 for the owner. The ones with a
  consequence: a `turns` URI over UDP is dropped, a room of unknown
  encryption gets no preview, and an item of no room waits for a click
  under `joined` ([Q160](open-questions.md#for-the-user)).

- **Upgrade breakage**: none yet.

- **Left unverified**: the callers, none of which exists. `kyubi-net`
  refuses a `Tor(PerDestination)` route as not wired, no calls module
  exists, nothing requests a URL preview, and the timeline loads media
  without asking. The split of an ICE URI and of a URL into its host
  (EX-5).

- **Notes**: the frozen-spec commit fails `just verify` on purpose, with
  the seven items above beside those the earlier commits of this task
  leave open; its message gives the count. The prover's commit makes it
  pass.

### 2026-12-07, Attachment decisions (the processing step), verified

- **Component and properties**:
  [17. Attachment decisions](verification.md#17-attachment-decisions),
  in three new submodules of `kyubi-core::attachment`: `action`, `keep`
  and `orient`. This entry continues
  [the first one on attachments](#2026-12-04-attachment-decisions-verified),
  which specified four rows of privacy-and-security.md's table and left
  the rest among the decisions without a section. Attempted, all new:
  AT-9 to AT-17.
  - AT-9 and AT-10 are `attachment_action` over an `ActionFacts` (the
    sniffed type, whether the image is animated, three settings, whether
    there is an ffmpeg, the account's policy) and the inventory AT-6
    reads; `lemma_at9_what_is_processed` and
    `lemma_at10_an_unprocessed_item_gets_the_permits_answer`.
  - AT-11 to AT-14 are `jpeg_verdict`, `png_verdict`, `webp_verdict` and
    `gif_verdict`, each over raw facts of one part of a file (a marker
    code and the segment's data; a chunk's four bytes; a block's
    introducer, label and application bytes), with `webp_flags` for the
    `VP8X` flags; `lemma_at11_jpeg_keeps_only_the_coding_segments`,
    `lemma_at12_metadata_chunks_are_dropped` and
    `lemma_at13_only_the_alpha_and_animation_flags_stay`.
  - AT-15 is `kept_places` over the verdicts in the file's order;
    `lemma_at15_nothing_after_the_end_is_written`.
  - AT-16 is `orientation_transform`;
    `lemma_at16_the_eight_orientations`.
  - AT-17 is `orientation_exif`, `orientation_block` and
    `orientation_of_block`;
    `lemma_at17_a_block_holds_the_orientation_alone` and
    `lemma_at17_only_the_eight_blocks_are_recognised`.
  - AT-8, totality, extends to the new functions: none has a `requires`.

  No existing specification changed: AT-1 to AT-8 and the permit are as
  they were.

  Proved at the frozen-spec commit, without a hint: `attachment_action`
  and AT-9's lemma; the four verdict functions, `webp_flags` and the
  lemmas of AT-11 and AT-12; `orientation_transform`,
  `orientation_block` and the lemmas of AT-16 and AT-17. Not proved,
  left to the verus-prover, each failing on body obligations alone:
  `lemma_at10_an_unprocessed_item_gets_the_permits_answer` (one clause,
  which needs a witness among the findings); the private `starts_with`
  and `kept_places` (loops with a `decreases` and no invariant);
  `lemma_at15_nothing_after_the_end_is_written`;
  `lemma_at13_only_the_alpha_and_animation_flags_stay` (facts about `&`
  and `|` on a byte); and `orientation_exif` and `orientation_of_block`
  (loops that copy and compare 26 bytes). So AT-9, AT-11, AT-12, AT-14
  and AT-16 are proved; AT-10, AT-13, AT-15 and AT-17 are not yet.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it: all seven, so AT-9 to AT-17 are proved. Not
  proved: none.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0. img-parts 0.4.2 and image
  0.25.10, for how an EXIF block is framed and read.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)); harness and effort as in
    the first entry of this task, "Storage decisions (the Unix mode)".
    The advisor (second call, as in NP-9's entry) said of these: to do
    the five decisions the task lists before any extra; to state as a
    property that the action of an unprocessed item agrees with AT-6,
    which stays frozen; that the design's sentence on videos and AT-6
    pull apart for a video with an empty inventory, which is to be
    marked and given a question, with the fifth answer and with what
    `privacy.attachments.strip` off means; that the core reads the
    account's policy for ffmpeg itself; to read img-parts' `new_exif`
    and `set_exif` before fixing the block's bytes, and to test all
    eight with `image`'s `Orientation::from_exif_chunk`; and that the
    block meets the keep lists, which drop `eXIf` and `EXIF`: so the
    flags function takes "block inserted" and the recogniser matches
    exactly, or AT-6's re-parse calls kyubi's own block a finding. The
    agent had planned a boolean for ffmpeg and no recogniser.
  - Proof: claude-opus-5-5, as the verus-prover, in the session of the
    first entry of this task, "Storage decisions (the Unix mode)", whose
    prover line gives the harness, the effort and the advisor's part.
    AT-10: one assertion, that the empty list confirms the first finding
    of a nonempty inventory, the witness the specifier named. AT-13: two
    `bit_vector` assertions, one for each value of the flag, each over a
    `let` of the byte as `spec_webp_flags` makes it. AT-15:
    `kept_places`'s loop keeps that no part before its place ends the
    file and the places so far, as `starts_with`'s keeps the bytes
    compared so far; at the ending part a private lemma,
    `lemma_nothing_after_the_end`, says that the parts after it add
    nothing, and another, `lemma_kept_among_the_first`, states the
    public lemma's clauses for the first `count` parts by induction,
    with two witnesses in the step that pushes. AT-17: the loop of
    `orientation_exif` keeps the copy equal to the first `at` bytes of
    the table, and that of `orientation_of_block` the bytes compared so
    far; after it, one extensional assertion that the bytes are the
    block. Each went through on its first run that compiled but the
    AT-15 lemma, which took a second: the step's hypothesis, triggered
    on `contains`, did not fire for an `i` the proof never named, until
    a branch on `before.contains(i)` named it. (AT-10's first run did
    not compile: the module does not import `spec_confirmed`, so the
    assertion names it by its path, `super::spec_confirmed`.)

- **Size**: 348 exec lines and 532 proof lines (255 spec, 277 proof,
  which are the functions' clauses and the lemmas' statements), ratio
  1.5, in the three new files; the exec lines include the six type
  definitions. `fmt.rs` gained their `Debug` impls. Counted by the
  script of the entry before this one. The proof added 94 proof lines (3
  in `action.rs`, 78 in `keep.rs`, 13 in `orient.rs`) and no exec line,
  counted as in the first entry of this task, so the ratio is now 1.8.

- **Effort**: about three hours in the session of the first entry of
  this task, with the reading of the two libraries, the documents and
  the tests. Drafted in a copy of the crate outside the repository
  against the release's `verus` binary: the first run of the three
  modules with the saved-name module gave 27 verified and 15 errors,
  none of them a well-formedness, trigger or API-safety error.

  The prover's part: a few minutes of the session of the first entry of
  this task, in five runs outside the crate (20 to 45 s each). The final
  version's proofs of the seven items and their helpers take 521 ms and
  about 850,000 rlimit units together, the heaviest
  `lemma_kept_among_the_first` with 322,000.

- **Human help**: none.

- **Unsupported features met**: none in Verus. Clippy refuses a `match`
  arm repeated in an `if` chain (`if_same_then_else`), so two kept cases
  share one condition; the modules expect `byte_char_slices` and
  `manual_range_contains` with their reasons, as `ids` does.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - the design's sentences ([Images](privacy-and-security.md#images),
    [Video, audio, documents and archives](privacy-and-security.md#video-audio-documents-and-archives),
    [The pre-send review panel](privacy-and-security.md#the-pre-send-review-panel))
    and the research record's lists of segments and chunks, with each
    place the two differ or are silent listed as a reading in section
    17;
  - the libraries, read in the registry on 2026-12-07: img-parts 0.4.2
    writes `Exif\0\0` before the bytes `set_exif` is given in a JPEG
    (`JpegSegment::new_exif`) and nothing before them in a PNG and a
    WebP, and keeps only the ICC and EXIF flags of `VP8X` up to date
    (`WebPFlags::merge`), whose bit values (`0x20` ICC, `0x10` alpha,
    `0x08` EXIF, `0x04` XMP, `0x02` animation) are in its `flags.rs`;
    image 0.25.10's `Orientation::from_exif_chunk` reads a bare TIFF
    structure of either byte order and its `from_exif` maps 1 to 8 to
    the eight orientations the core's `Transform` is named after;
  - AT-6: the cross-check of AT-10 is run as a test against
    `attachment_permit` itself;
  - the codes themselves, added later on 2026-12-07 after the harness's
    advisor pointed out that the tests repeat the core's constants and
    so could not show a wrong one: the JPEG marker codes, the PNG chunk
    types, the WebP chunk codes and flag bits, and the GIF block and
    extension codes were compared with the constants of img-parts 0.4.2,
    png 0.18.1 and gif 0.14.2 in the registry, and all agree. Section 17
    names the files;
  - that each failing obligation is the body's: Verus reported only
    postconditions and index bounds, in the seven items listed;
  - that the open statements are true. Two were checked by proof:
    `lemma_at10_an_unprocessed_item_gets_the_permits_answer` (from
    AT-6's own lemma and the first finding as a witness) and
    `lemma_at13_only_the_alpha_and_animation_flags_stay` (two
    `bit_vector` assertions) were proved once in a copy outside the
    repository, and the proofs were discarded. The others were read; the
    exec functions they speak of are run by the tests below;
  - rules written apart from it, in `kyubi-media`'s
    `tests/processing.rs`: all 11,520 combinations of the action's
    inputs against the design's sentences written as code, with the
    unprocessed cases compared with what `attachment_permit` answers for
    no confirmation and for every finding confirmed; every JPEG marker
    code under eight kinds of data against the markers by name; PNG and
    WebP types kept, dropped and misspelt; every GIF introducer under
    six labels and six application extensions; the `VP8X` flags for
    every byte; every list of up to five verdicts against a walk that
    stops at the first end; every tag value up to 300 against `image`'s
    `Orientation::from_exif`; and each of the eight blocks read back by
    `image`'s `Orientation::from_exif_chunk`, recognised as kyubi's own,
    and no longer recognised once any byte of it is changed, cut or
    added. They passed against a copy of the core in a scratch crate
    that also depends on image 0.25.10; CI is the first to run them in
    their own crate ([D72](architecture.md#decision-records)).

  The readings are in section 17 for the owner; three of them are
  [Q161](open-questions.md#for-the-user).

- **Upgrade breakage**: none yet. A bump of img-parts re-reads
  `set_exif` and `WebPFlags`, and a bump of image re-reads
  `Orientation`.

- **Left unverified**: `kyubi-media`, which is empty: sniffing, parsing
  an item into an inventory and into its parts, splicing the kept bytes,
  applying a transform to pixels, inserting the block, and running
  ffmpeg. Two decisions the processing step still has no core function
  for are in TODO.md: the size an image is scaled to, and whether it is
  encoded as JPEG or PNG.

- **Notes**: the frozen-spec commit fails `just verify` on purpose, with
  the seven items above beside those the earlier commits of this task
  leave open; its message gives the count. The prover's commit makes it
  pass.

### 2026-12-07, Attachment decisions (the saved-file name), verified

- **Component and properties**:
  [17. Attachment decisions](verification.md#17-attachment-decisions),
  in a new submodule of `kyubi-core::attachment`, `saved`. This entry
  continues the one before it; the decision was the last of
  privacy-and-security.md's among those without a section. Attempted,
  both new: AT-18 and AT-19.
  - AT-18 and AT-19 are `saved_name` over the sniffed type and the
    offered name, with `spec_saved_name`, `spec_shell_interpreted` and
    `spec_trimmed` over the name's UTF-8 bytes;
    `lemma_at18_the_extension_is_the_sniffed_types` and
    `lemma_at19_never_a_name_the_shell_interprets`.

  No existing specification changed. `network`'s `ends_with_folded`
  became visible to the crate, so the module compares extensions with
  what NP-1 proved.

  Proved at the frozen-spec commit: the private `shell_interpreted`. Not
  proved, left to the verus-prover, each failing on body obligations
  alone: the private `trimmed_len` (a loop with a `decreases` and no
  invariant), `saved_name`, and both lemmas. So neither property is
  proved yet.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it: all four, so AT-18 and AT-19 are proved. Not
  proved: none. One addition lies outside this module: `network` gained
  a crate-private lemma, `lemma_ends_folded`, which states the body of
  `ends_folded` (a name ends in a suffix exactly when it is at least as
  long and its last bytes compare equal to it) for proofs in other
  modules, which do not see that body. It is proved by Verus from the
  definition, assumes nothing and changes no specification; the
  verus-specifier has not reviewed it.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)); harness and effort as in
    the first entry of this task, "Storage decisions (the Unix mode)".
    The advisor (second call, as in NP-9's entry) said of this one: to
    state the property on the final name, that for every input it never
    ends, after trailing dots and spaces, in a shell-interpreted
    extension; and that "and the like" needs a fixed list and a
    question. The agent had planned the property on the offered name's
    extension alone.
  - Proof: claude-opus-5-5, as the verus-prover, in the session of the
    first entry of this task, "Storage decisions (the Unix mode)", whose
    prover line gives the harness, the effort and the advisor's part.
    `trimmed_len` takes `dotless_len`'s proof (the trimmed form of the
    prefix kept equals that of the name). The two lemmas follow the
    cases the specifier read, through private lemmas over the bytes: a
    private specification function, `safe_tail`, says that a tail's last
    two bytes are lowercase ASCII letters or digits that end none of the
    six extensions (`nk`, `rl`, `ms`, `cf`, `op`);
    `lemma_tail_not_interpreted` says that a name that ends in a safe
    tail, in any ASCII case, is none the shell interprets (it ends in no
    dot or space, so it is its own trimmed form, and
    `lemma_does_not_end_in` rules out each extension by its last two
    bytes); `lemma_dot_extension_tail` and `lemma_bin_tail` show that a
    full stop with each of the seventeen extensions, and `.bin`, are
    safe tails (`reveal_strlit` and vstd's
    `is_ascii_chars_encode_utf8`); `lemma_ends_in_itself`,
    `lemma_appended_extension` (vstd's `encode_utf8_concat`) and
    `lemma_neutral_not_interpreted` give the bytes of each answer.
    `saved_name` calls the AT-19 lemma and asserts what the `.` literal,
    the suffix it builds and the whole of the offered bytes are.
    Everything went through on its first run.

- **Size**: 87 exec lines and 171 proof lines (89 spec, 82 proof, which
  are the functions' clauses and the lemmas' statements), ratio 2.0, in
  the new file. Counted by the script of the two entries before this
  one. The proof added 204 proof lines (196 in `saved.rs`, 8 in
  `network.rs` for `lemma_ends_folded`) and no exec line, counted as in
  the first entry of this task, so the ratio is now 4.3.

- **Effort**: about an hour in the session of the first entry of this
  task, with its documents and tests. Drafted with the processing step's
  modules; of the 15 errors of that first run four were this module's.

  The prover's part: about five minutes of the session of the first
  entry of this task, and one run outside the crate (86 s), which
  verified the module. The final version's proofs take 1.2 s and about
  1.7 million rlimit units together, the heaviest the AT-19 lemma with
  369,000.

- **Human help**: none.

- **Unsupported features met**: none new. In the proof, as in the entry
  on isolated slots: `ends_folded` is closed in `network`, so its body
  is not visible here, and `network` gained `lemma_ends_folded` to state
  it. A child module does see its parent's closed specification
  functions: the proof unfolds `attachment`'s `spec_neutral` and
  `spec_extension`.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - the design's sentences
    ([Saved files and data directories](privacy-and-security.md#saved-files)):
    the extension "comes from the same allow-list keyed by the sniffed
    MIME type that neutral names use", and a file whose type the shell
    interprets "is saved with `.bin` appended";
  - AT-19 by cases, read and not proved: a blank name gives a neutral
    name, which ends in an allow-list extension or `.bin`; a type with
    an entry gives a name that ends in that entry's extension; a type
    without one gives the offered name, which is not interpreted, or the
    offered name with `.bin`. No name ends in two of these at once: of
    two different extensions with their full stop, neither is the end of
    the other, for every pair of the seventeen, `.bin` and the six;
  - what the prover will need is there: vstd has `encode_utf8_concat`
    for the bytes of an appended extension, and
    `lemma_at1_bytes_are_the_characters` gives the bytes of a neutral
    name;
  - a rule written apart from it, in `kyubi-media`'s `tests/saved.rs`:
    347 offered names (plain ones, blank ones, each of the six
    extensions in three spellings behind six tails of dots and spaces
    and after another extension) under every sniffed type and none,
    compared with the rule written with the standard library's string
    functions, and each answer checked not to be a name the shell
    interprets. It passed against a copy of the core in a scratch crate;
    CI is the first to run it in its own crate
    ([D72](architecture.md#decision-records)).

  The readings are in section 17 for the owner. The list of
  shell-interpreted extensions, and whether the rest of the name is
  cleaned, are [Q162](open-questions.md#for-the-user).

- **Upgrade breakage**: none yet.

- **Left unverified**: the caller: no "Save as" exists. The sniffing;
  the `Zone.Identifier` stream; the save dialog, which shows the name
  and where the user picks the place.

- **Notes**: the frozen-spec commit fails `just verify` on purpose, with
  the four items above beside those the earlier commits of this task
  leave open; its message gives the count. The prover's commit makes it
  pass.

### 2026-12-07, The composer's draft (mention ranges and the order of `escape`), verified

- **Component and properties**:
  [32. The composer's draft](verification.md#32-the-composers-draft), in
  `kyubi-core::composer`. This entry continues
  [the one that specified and proved SL-1 to SL-5](#2026-12-05-the-composers-draft-and-a-modules-declaration-verified).
  Attempted, new: SL-6 to SL-11, two decisions ui-and-keyboard.md gives
  the core and verification.md listed as without a section: what an edit
  does to the draft's mentions, and the order in which `escape` unwinds
  the composer.
  - `edit_mentions` takes the draft's length, its mentions and one edit,
    in UTF-8 bytes. Its `ensures` gives the fault as `spec_edit_fault`
    (the first of four, in order) and, for an edit without one, the
    carried edit as `spec_carried_start` and `spec_carried_end` (each
    end moved out of the mention that holds it, by `spec_snap_start` and
    `spec_snap_end`), the length after it, and the mentions after it as
    `spec_mentions_after`: those before the carried edit, the new text
    when it is a mention, and those behind it moved with their text. It
    also states that the carried edit lies in the draft and that the
    list after it is a mention list of the draft after it.
  - Five lemmas state SL-6 to SL-9 over the specification functions:
    when an edit has no fault and that a mention list comes out; that
    every mention lies wholly before, behind or within the carried edit;
    where the carried edit lies, and that an edit around mentions is
    carried out as given; that an untouched mention keeps its text; and
    that the list afterwards holds old mentions and the new one alone.
  - `escape_step` takes three flags and answers one of four steps, with
    the order spelled out in its `ensures`.
    `lemma_sl11_four_presses_leave_the_composer` states that the fourth
    press at the latest leaves the composer, over `spec_escape_carried`,
    the model of what carrying a step out leaves.

  Proved at the frozen-spec commit, without a hint: `escape_step`,
  `lemma_sl10_escape_unwinds_in_order` and
  `lemma_sl11_four_presses_leave_the_composer`, so SL-10 and SL-11. Not
  proved, left to the verus-prover, each failing on body obligations
  alone: the private `mentions_ok`, `snap_start`, `snap_end`,
  `mentions_after` and `carry`, `edit_mentions`, and the five lemmas of
  SL-6 to SL-9. So SL-6 to SL-9 are not proved yet.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it: all eleven, so SL-6 to SL-9 are proved, and
  with SL-10 and SL-11 the whole addition. Not proved: none.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)) in a T3 Code child task
    (Claude Code harness) in a git worktree of its own. The session was
    a delegated task told to read the agent definition and follow it,
    not one started from that definition, so the definition's effort
    (xhigh) did not apply: the harness ran it with a reasoning-effort
    setting of 80. No switch of model. The harness's advisor tool, a
    reviewer model whose ID the session does not show, reviewed the plan
    for this task's five specifications (this one, components 37 and 38,
    the keymap conflict findings of component 15 and the back-fill rule
    of component 26) once, before any of them was written. Of this one
    it said to mark the split of "the pending reply or edit" into two
    steps as a reading, to state the unit of the offsets, and either to
    test against gpui-base's textarea or to list the agreement as not
    proved; all three are in section 32.
  - Proof: claude-opus-5-5, as the verus-prover
    ([D71](architecture.md#decision-records)), in a T3 Code child task
    (Claude Code harness) in a git worktree of its own, made from master
    and brought to the frozen specs by a fast-forward: milestone M6,
    task R4-B, the proofs of the whole batch. The session was a
    delegated task told to read the agent definition and follow it, not
    one started from that definition, so the definition's effort (xhigh)
    did not apply: the harness ran it with a reasoning-effort setting of
    40. No switch of model. The harness's advisor tool was called four
    times: the first call, before any proof was written, timed out
    without an answer; the second, once every proof of the batch but
    three clauses verified outside the crate and before the gate ran
    in it, agreed that the three clauses go back to the specifier,
    and asked for the gate in the crate, the rlimit figures, the
    stages `just quick` skips, the clippy log and a check that no
    frozen line changed; the third, after the commit of the proofs,
    found nothing that blocks it and asked for a trim pass in a copy
    with the amendment applied, Size lines that say whether they
    count before or after a trim, and corrections to the records
    (the count of `broadcast use`, the number of advisor calls, and
    timings taken before clippy's restructuring); the fourth, after
    the trim's commit, found nothing that blocks it and asked for
    this count to be corrected and for one figure of the Verus
    companion to be dated. None of them changed a proof. The loops
    of `mentions_ok`, `snap_start`, `snap_end` and `mentions_after`
    keep invariants that state the specification at the loop's
    place. The rest rests on private lemmas: where `spec_snap_start`
    and `spec_snap_end` land (`lemma_snap_start`, `lemma_snap_end`);
    `lemma_carried`, where the carried edit lies and that every
    mention lies wholly before, behind or within it, which gives
    SL-7 and SL-9; the kept and the moved mentions by induction over
    the list (`lemma_before_from`, `lemma_before_order`,
    `lemma_behind_from`, `lemma_behind_order`); and
    `lemma_after_shape`, the layout of the list after the edit
    through three private specification functions that name its
    parts (`spec_kept`, `spec_moved`, `spec_lead`), with one lemma
    over it for each of SL-6's list (`lemma_after_ok`) and SL-8's
    two directions (`lemma_after_keeps`, `lemma_after_from`).

- **Size**: 154 exec lines and 346 proof lines (131 spec, 215 proof, of
  which 161 are the seven lemmas' statements), ratio 2.2, all added to
  `composer.rs`. No proof body is written. The exec lines include the
  six type definitions. Counted by a script over the formatted source,
  by the definition the first entry of 2026-11-29 gives. `fmt.rs` gained
  the types' `Debug` impls. The proof added 401 proof lines and no exec
  line, counted after the trim pass of the entry of the keymap conflict
  findings (non-blank lines that are not comments, counted from the diff
  by a script, as the entries of the batch before this one count), so
  the addition's ratio is now 4.9.

- **Effort**: about 22 minutes of one session for this component, its
  documents and its tests (from 11:40 to the commit at 12:02 UTC), after
  the reading for the five specifications, which took about half an hour
  (the time the session began is not on record; the entry first said "an
  hour" for each, which the commit after it corrected from the files'
  times). The addition was drafted outside the crate, with the release's
  `verus` binary and the API-safety check on a root file that holds
  `composer` alone (about 3 s a run): one run, 19 verified and 15
  errors, all postconditions and arithmetic and none a well-formedness,
  trigger or API-safety error. In the crate, the gate in this worktree's
  own build directory gave 3,181 verified and 15 errors (3,168 and none
  before the change): 14 postconditions and 5 arithmetic obligations in
  the eleven functions above, Verus counting four loops apart. The
  proof: one session for the whole batch, from about 13:10 UTC (the
  first run of Verus at 13:16) to the commit. Its proofs were written
  outside the crate's build, with the release's `verus` binary on the
  crate's own `lib.rs` and `--verify-module` for the module (45 to 65 s
  a run), and then checked by the gate in this worktree's own build
  directory. This component's took from 13:32 to 13:46 and nine runs,
  four of them of one function: a first lemma of the list after the edit
  exceeded the rlimit and was split into a layout lemma and three more;
  a first `lemma_before` failed with each of its six clauses proved and
  was split into two; and `lemma_behind_from` needed its `assert forall`
  written over the same expression as its postcondition. Verification
  time of the module's functions after the trim, from `--time-expanded`
  in one run outside the crate with the amendment of the entry of the
  member order applied: 1.0 s; the largest, `mentions_after`, took about
  1.5 million rlimit units. The gate's figures for the batch are in the
  entry of the keymap conflict findings.

- **Human help**: none.

- **Unsupported features met**: none new. A private exec helper whose
  `requires` holds an `exists` over the draft's length
  (`mentions_after`) passes the well-formedness checks without a trigger
  annotation.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - ui-and-keyboard.md's sentences for mentions ("deleted as a unit,
    kept in place by edits around it") and for `escape` (the Composer
    table's order, and "`escape` cancels and restores the previous
    draft");
  - gpui-base 0.11.0's `normalize_token_range`, `token_boundary` and
    `InlineTokenStore::replace` (`src/input/base/inline_tokens.rs`, read
    in the cargo registry), whose rule for an end inside a token and for
    the tokens an edit overlaps the specification follows;
  - `kyubi-ui`'s handler of `composer::Leave`, which today clears a
    pending reply and otherwise leaves;
  - that each failing obligation is the body's: Verus reported
    postconditions and arithmetic in the eleven functions and nothing
    else;
  - a rule written apart, in `kyubi-ui`'s `composer_tests`: a draft as
    cells marked with their mention, where an edit is a splice of the
    cells, over every edit of up to two new bytes on every mention list
    of every draft of up to six bytes; that no mention is cut; the
    design's cases; the faults in their order, at the largest length
    too; the order of `escape` for all eight states; and the longest run
    of presses over every state a step can leave. The six tests passed
    against the module's bodies in a scratch crate that depends on
    `kyubi-core` alone, which tests the obvious bodies and the rule
    against each other, not the proofs. CI is the first to run them in
    `kyubi-ui` ([D72](architecture.md#decision-records)).

  None of the eleven open statements was proved outside the repository.
  That the five lemmas hold rests on the specifier's reading of them
  against the definitions and on the test above; a prover who finds one
  false reports it for review.

  The readings are in section 32 for the owner, and
  [Q176](open-questions.md#for-the-user) asks about two of them: an edit
  is cancelled before a reply, and an edit that reaches into a mention
  takes all of it while an insertion inside one lands behind it.

- **Upgrade breakage**: none yet.

- **Left unverified**: nothing calls either function yet (TODO.md).
  Staying in the shell: reading the edit from the text field and the
  composer's state from its views, carrying the answers out, and the
  completion menu itself.

- **Notes**: the frozen-spec commit fails `just verify` on purpose, with
  the eleven functions above. The addition is new functions and types
  beside `split_draft`: no signature, specification function or lemma of
  SL-1 to SL-5 changed. The composer's `enter` (accept a completion or
  send), which ui-and-keyboard.md also gives the core, has no section
  and is not on verification.md's list of decisions without one; it was
  not part of this task and is noted in TODO.md.

  The proof changed no specification function, `requires` or `ensures`
  of the frozen spec and no exec statement: it adds loop invariants,
  ghost bindings, proof blocks, private lemmas and private specification
  functions.

### 2026-12-07, Member order and filter, verified

- **Component and properties**:
  [38. Member order and filter](verification.md#38-member-order-and-filter),
  in the new `kyubi-core::members`. Attempted: MB-1 to MB-7, the
  decision the shell agent that built the members view left for the
  specifier (TODO.md, "The members view").
  - `member_order` takes the room's members as `MemberSeen` (creator
    flag, power level, folded display name as code points) and the
    folded filter text, and answers places into the members. Its
    `ensures` is `spec_shown`: every place answered is a member's that
    the filter matches, every such place is answered, and each place
    answered is listed before every place after it
    (`spec_stands_before`: the rule puts it first, or does not tell the
    two apart and it was given first). It also states that no place
    comes twice and that the answer without a filter is as long as the
    members.
  - The rule is `spec_ranks_before`: a creator before a member who is
    none, of two who are none the higher power level, and otherwise the
    name (`spec_named_before`: a name before none, and two names by code
    point, `spec_name_before`). A filter matches a name when its text
    stands in it (`spec_matches`, written as `ctl`'s `spec_contains`
    is).
  - Six lemmas state MB-1 to MB-6 over the specification functions: the
    filter keeps exactly its matches; the list is a permutation of what
    the filter keeps; creators, then power, then name, and stable; the
    rule orders every two members up to those it does not tell apart;
    two lists for the same members and filter are the same list; and a
    filter keeps the order the members have without it.

  Proved at the frozen-spec commit, without a hint: the private
  `ranks_before`. Not proved, left to the verus-prover, each failing on
  body obligations alone: the private `named_before`, `occurs_at`,
  `matches` and `placed`, `member_order`, and the six lemmas. So none of
  MB-1 to MB-7 is proved yet.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it: the private `named_before`, `occurs_at`,
  `matches` and `placed`, `member_order`, and the lemmas of MB-3 to
  MB-6, so MB-3 to MB-7 are proved, and MB-1 and MB-2 hold of
  `member_order`'s answer, whose `ensures` states them. Not proved: one
  clause of each of the lemmas of MB-1 and MB-2, which cannot hold as
  frozen for a list of more members than a `usize` counts (Notes):
  MB-1's
  `shown.contains(i as usize) ==> spec_matches(members[i].name@, filter)`
  and MB-2's `filter.len() == 0 ==> shown.len() == members.len()`. Both
  lemmas stay failing with their full `ensures`; every other clause of
  them is proved.

  Amended by the verus-specifier on 2026-12-07, on the prover's report
  (Spec review, at its end): the lemmas of MB-1 and MB-2 take
  `members.len() <= usize::MAX` in their `requires`. With that line the
  prover's bodies prove both lemmas as they stood, so MB-1 to MB-7 are
  proved. Nothing else of the frozen spec changed: no specification
  function, no `ensures`, and nothing of `member_order`, whose `ensures`
  states MB-1 and MB-2 of every slice without the bound.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)) in a T3 Code child task
    (Claude Code harness) in a git worktree of its own, the session of
    the entry before this one: delegated, so the definition's effort
    (xhigh) did not apply, and run by the harness with a
    reasoning-effort setting of 80. No switch of model. The harness's
    advisor tool reviewed the plan for the five specifications once,
    before any was written; of this one it said only to allot one
    question to the component's readings.
  - Proof: claude-opus-5-5, as the verus-prover
    ([D71](architecture.md#decision-records)), in a T3 Code child task
    (Claude Code harness) in a git worktree of its own, made from master
    and brought to the frozen specs by a fast-forward: milestone M6,
    task R4-B, the proofs of the whole batch. The session was a
    delegated task told to read the agent definition and follow it, not
    one started from that definition, so the definition's effort (xhigh)
    did not apply: the harness ran it with a reasoning-effort setting of
    40. No switch of model. The harness's advisor tool was called four
    times: the first call, before any proof was written, timed out
    without an answer; the second, once every proof of the batch but
    three clauses verified outside the crate and before the gate ran
    in it, agreed that the three clauses go back to the specifier,
    and asked for the gate in the crate, the rlimit figures, the
    stages `just quick` skips, the clippy log and a check that no
    frozen line changed; the third, after the commit of the proofs,
    found nothing that blocks it and asked for a trim pass in a copy
    with the amendment applied, Size lines that say whether they
    count before or after a trim, and corrections to the records
    (the count of `broadcast use`, the number of advisor calls, and
    timings taken before clippy's restructuring); the fourth, after
    the trim's commit, found nothing that blocks it and asked for
    this count to be corrected and for one figure of the Verus
    companion to be dated. None of them changed a proof. The loops
    keep invariants that state the specification at the loop's
    place: `placed` a ghost insertion point, with the places before
    it not put after the new one by the rule and the place at it put
    after; `member_order` `spec_shown` over the places so far. The
    order rests on private lemmas: that the order of names is
    irreflexive, asymmetric, transitive and tells two different
    names apart, each by induction over the place
    (`lemma_name_irreflexive`, `lemma_name_asymmetric`,
    `lemma_name_transitive`, `lemma_name_total`); the same of the
    rule, and that a member stands the same way to two the rule does
    not tell apart (`lemma_rank_order`), which `lemma_placed` needs
    to put a member before a run of equals; and MB-5 by induction,
    two lists of the same places each strictly ordered by
    `spec_stands_before` being one list (`lemma_one_list`). MB-2's
    bound maps the places to integers and compares their set with
    `set_int_range` (`lemma_places_fit`). The frozen body's
    quadratic insertion was kept.
  - Escalation: the clauses of MB-1 and MB-2 above go back to the
    verus-specifier through the parent, with the counterexample and a
    tested amendment (Notes).
  - Review of the escalation: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)), in a T3 Code child task
    (Claude Code harness) in a git worktree of its own, made from master
    and brought to the prover's commits by a fast-forward: milestone M6,
    the review of task R4-B, for this component and the keymap conflict
    findings together. The session was delegated, so the definition's
    effort (xhigh) did not apply: the harness ran it with a
    reasoning-effort setting of 80. No switch of model. The harness's
    advisor tool was called twice. The first call came before anything
    was changed, with the specifier's reading that the bound should be
    taken as proposed. It agreed, and asked that the other wordings be
    weighed in this entry, that the gate run in the crate before the
    records were written, that the headings' anchors be checked before
    the outcome changed, and that the same cast in KT-13 to KT-16 get a
    sentence. The second came after the commit of the amendment and the
    one that took out the dead test. It found nothing that blocks them
    and asked for three corrections to this entry, which a third commit
    made: this count, the number of lemmas that take `spec_shown` (five,
    where the entry said six), and the third run outside the crate.
    Neither call changed a line of the amendment.

- **Size**: 98 exec lines and 210 proof lines (61 spec, 149 proof, of
  which 108 are the six lemmas' statements), ratio 2.1, in the new
  `members.rs`. No proof body is written. Counted by a script over the
  formatted source, by the definition the first entry of 2026-11-29
  gives. `fmt.rs` gained `MemberSeen`'s `Debug` impl, which prints the
  name's length and never the name. The proof added 374 proof lines and
  no exec line, counted after the trim pass of the entry of the keymap
  conflict findings (non-blank lines that are not comments, counted from
  the diff by a script, as the entries of the batch before this one
  count), so the addition's ratio is now 6.0. The amendment adds two
  proof lines, the two `requires` lines, read from the diff.

- **Effort**: about a quarter of an hour of one session for this
  component, its documents and its tests, part of it while the gate of
  the entry before this one ran. The module was drafted outside the
  crate, with the release's `verus` binary and the API-safety check on a
  root file that holds it alone (about 3 s a run): one run, 2 verified
  and 16 errors, none a well-formedness, trigger or API-safety error. In
  the crate, the gate in this worktree's own build directory gave 3,183
  verified and 31 errors: the 15 of the entry before this one and 16
  here, which are 18 postconditions, 3 index bounds, 1 overflow and the
  2 calls of private functions with a `requires`, in the five functions
  (each with one loop, counted apart) and the six lemmas above. The
  proof: one session for the whole batch, from about 13:10 UTC (the
  first run of Verus at 13:16) to the commit. Its proofs were written
  outside the crate's build, with the release's `verus` binary on the
  crate's own `lib.rs` and `--verify-module` for the module (45 to 65 s
  a run), and then checked by the gate in this worktree's own build
  directory. This component's took from 13:46 to 13:52 and two runs, the
  second leaving the two clauses of the Notes; one more run, with the
  bound of the Notes added and then undone, verified the module.
  Verification time of the module's functions after the trim, from
  `--time-expanded` in one run outside the crate with the amendment
  applied: 0.6 s; the largest, `placed`, took about 0.5 million rlimit
  units. The gate's figures for the batch are in the entry of the keymap
  conflict findings.

  The review of the escalation: one session for this component and the
  keymap conflict findings, from about 15:02 UTC to the commit of the
  amendment. Three runs of the release's `verus` binary outside the
  crate. One, on a file of five small lemmas about the cast (not timed;
  4 verified and 1 error): `i as usize` is `i` in range, is a `usize`
  and so not `i` past it, and the one error is the lemma that the cast
  wraps, `((usize::MAX + 1) as usize) == 0`. The other two took the two
  modules alone. One, on the sources of the frozen-spec commit (67 s; 37
  verified and 31 errors, the 16 and 15 the entries give), to read what
  that run said of the casts. One, on the sources of the prover's tip
  with a lemma for each counterexample added (59 s; 91 verified and 3
  errors): the three lemmas of the counterexamples and a fourth about
  any list verified on the first run, and the 3 errors are the three
  frozen lemmas. The gate with the amendment is in the entry of the
  keymap conflict findings.

- **Human help**: none.

- **Unsupported features met**: none new. `Vec::insert` fails the
  API-safety check (the companion's gotcha 9), so the frozen body places
  a member by building the list again with `push`.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - TODO.md's statement of the inputs and the wanted property, and
    features-and-mscs.md's rule for creators under MSC4289;
  - `kyubi-ui`'s members view (`workspace/members.rs`) and the actor's
    `Member`, for what the shell holds: an interned key, a display name
    or none, and whether it is the account itself. The power level and
    the creator flag are not sent yet;
  - that each failing obligation is the body's: Verus reported
    postconditions, index bounds, an overflow and two preconditions of
    private calls inside loops, and nothing about a specification;
  - a rule written apart, in `kyubi-ui`'s `member_order_tests`: a stable
    sort by the key (creator, power level with a creator's not read,
    unnamed, name) and a search over the name's windows, against every
    list of up to two members of forty-eight kinds and a sample of the
    lists of three, under six filters; the filter's exactness and the
    permutation; the rule's cases at the smallest and largest power
    level; and that a filter keeps the order. The four tests passed
    against the module's bodies in a scratch crate that depends on
    `kyubi-core` alone. CI is the first to run them in `kyubi-ui`
    ([D72](architecture.md#decision-records)).

  None of the open statements was proved outside the repository. That
  the six lemmas hold rests on the specifier's reading:
  `spec_ranks_before` is a lexicographic order over (creator, power
  level, named, name), so it is a strict weak order whose ties are equal
  keys, and `spec_stands_before` breaks its ties by place, so it is a
  strict total order of the places, from which MB-5 and MB-6 follow.

  The readings are in section 38, and
  [Q178](open-questions.md#for-the-user) puts them to the owner: how
  power and name combine, that a creator's power level is not read, that
  a member without a name stands last, code-point order without
  collation, a substring match on the name alone, and ties in the SDK's
  order.

  The review of the prover's escalation, by the verus-specifier on
  2026-12-07 (no person reviewed it), changed the specification: the
  amendment is taken as the prover proposed it,
  `members.len() <= usize::MAX` in the `requires` of the lemmas of MB-1
  and MB-2. The reason: each clause is false of a list with more members
  than a `usize` counts, the answer names a member by its place as a
  `usize`, and no slice is such a list. What the review checked:
  - that the clauses are false and not only hard to prove. In a copy of
    the prover's tip outside the repository, Verus proved a lemma that
    states each counterexample. For MB-1: `usize::MAX + 1` copies of a
    member that matches and after them one that does not, with the
    places `0` to `usize::MAX` in order, meet `spec_shown`; that list
    holds the last member's place `as usize`; and the last member does
    not match. For MB-2: `usize::MAX + 2` copies of one member under the
    empty filter, with the same places, meet `spec_shown`, and the
    members are one more than the places. Also: whatever list meets
    `spec_shown` for more than `usize::MAX + 1` members is shorter than
    they are. The witnesses hold whatever the cast gives past the range,
    which Verus leaves open: `((usize::MAX + 1) as usize) == 0` does not
    verify;
  - that the bound takes nothing from what an exec caller is promised.
    `member_order` takes a slice, whose view is no longer than
    `usize::MAX` (vstd's `axiom_spec_len`, where `members.len()` is
    named); its `ensures` is unchanged and states MB-1 and MB-2 without
    the bound; and a proof that calls the lemmas for a slice has the
    bound from `members.len()`. So it is no `requires` that plain data
    cannot meet;
  - the wording against the crate's own. LT-37's lemma in
    `layout::props` has the same shape: a place `i: int`,
    `contains(i as usize)`, and `d.links.len() <= usize::MAX` in its
    `requires`. TL-2's lemma bounds its list the same way;
  - three other wordings, not taken. The least bound that holds
    (`i <= usize::MAX` for MB-1, `members.len() <= usize::MAX + 1` for
    MB-2) covers more lists, but only ones no slice gives, and says less
    plainly which lists the lemma is about. The bound inside
    `spec_shown`, as `settings::stack::ordered_indices` carries its own,
    would state it once for the five lemmas that take that function (all
    but MB-4's, which is about three members); but it changes the
    postcondition of `member_order`, which is right for every slice as
    it stands, puts the bound out of a reader's sight in a closed
    function, and adds it to what the lemmas of MB-3, MB-5 and MB-6
    require, which hold without it. A place of type `usize` in MB-1
    would need no bound, but MB-2 counts the places and needs the length
    whatever the place's type, and no run has tried that signature;
  - the diff of the Rust sources against the prover's tip: two
    `requires` lines here and one in `keys::conflicts`, and a paragraph
    in the documentation of each of the three lemmas. No proof body
    changed for the amendment.

  What the specifier's first review missed: the run of the frozen-spec
  commit had already printed "recommendation not met: value may be out
  of range of the target type" under both lemmas, at `i as usize`, while
  the list above says that Verus reported nothing about a specification.
  The note was read for this review in a run on that commit's sources
  outside the crate. It stood under each lemma with such a cast that
  failed and under none that verified, so it is there at the frozen-spec
  gate and gone once a lemma is proved.

- **Upgrade breakage**: none yet.

- **Left unverified**: nothing calls `member_order` yet (TODO.md).
  Staying in the shell: reading the members, their power levels and the
  creator set through the account's actor, the case folding of names and
  filter (EX-3), and drawing the places answered.

- **Notes**: the frozen-spec commit fails `just verify` on purpose, with
  the functions above and those of the entry before this one. The module
  is new and nothing else in the core changed. Section 38 comes before
  section 37 exists: the task numbered the theme contrast check 37 and
  it is frozen in the next commit.

  The verus-prover's run found that one clause each of the lemmas of
  MB-1 and MB-2 cannot hold as frozen. The lemmas take the members as a
  `Seq`, whose length is not bounded, and turn a place `i: int` into a
  `usize` with `i as usize`, which Verus reads as `clip(usize, i)` (the
  expanded error shows it): past `usize::MAX` it names some other place.
  A counterexample: `usize::MAX + 2` members whose names all match the
  filter but the last's, at place `usize::MAX + 1`. `shown` then holds
  every `usize` place, so it holds that place `as usize` while the last
  member does not match (MB-1), and under the empty filter `shown` holds
  `usize::MAX + 1` places, one fewer than the members (MB-2). With
  `members.len() <= usize::MAX` added to the `requires` concerned, the
  module verified with no error, in a run outside the crate whose change
  was then undone; the frozen spec is unchanged in the commit. The exec
  function is not affected: it takes a slice, whose length a `usize`
  counts. The prover reported it for the specifier (TODO.md, "A length
  bound for MB-1, MB-2 and KT-17"). The proof changed no specification
  function, `requires` or `ensures` of the frozen spec and no exec
  statement: it adds loop invariants, ghost bindings, proof blocks,
  private lemmas and private specification functions.

  The verus-specifier took the amendment the same day (Spec review, at
  its end), and the entry's outcome went from partly verified to
  verified. The prover's report made the review short: it gave the
  clause, the cast as Verus reads it, a counterexample and a tested
  line.

  In the commit after the amendment's the specifier took out what the
  bound makes dead, as the TODO item said to: the test `i <= usize::MAX`
  in the proof of MB-1, which the `requires` now gives, and the comments
  in the proofs of MB-1 and MB-2 that named the item. No other line of a
  proof changed, and the gate still gave 3,424 verified and 0 errors.
  `lemma_places_fit` keeps its test `n <= usize::MAX + 1`: the private
  lemma is stated for any `n`.

### 2026-12-07, Theme contrast, verified

- **Component and properties**:
  [37. Theme contrast](verification.md#37-theme-contrast), in the new
  `kyubi-core::theme`. Attempted: BC-1 to BC-5, the contrast check
  ui-and-keyboard.md gives the core and verification.md listed as
  without a section. The same list entry named "account badge shapes":
  section 37 records that the design has had no badge shape since its
  review pass, where the marker's colour and tag replaced it, and that
  the `auto` colour is MK-1; nothing was specified for it.
  - `meets` takes two colours and a need and answers whether WCAG's
    contrast ratio of the two is at least 4.5 (text) or 3 (what is not
    text), in integers over the rich-text sanitizer's luminance
    (`spec_luminance`, HS-7), whose exec function it calls.
  - `contrast_findings` takes a theme's colours and answers the pairs
    that lack their contrast. Its `ensures` is `spec_findings`: a pair
    is in the answer exactly when it fails (`spec_fails`: it is checked,
    by `spec_checked`, and its colours do not meet its need), and each
    finding is listed before every one after it (`spec_listed_before`,
    by the rank of the background and then of the foreground), which
    also keeps any from coming twice.
  - Four lemmas state BC-1 to BC-4: what a contrast is, with its
    symmetry, its tie to HS-7's check, black on white and a colour on
    itself; the pairs the design names; that the findings are exactly
    the pairs that fail; and that they come once, in one order, so that
    two lists of one theme's findings are one list.
  - `rich_text` gained two lemmas that say what HS-7's closed functions
    are, so that this module can state BC-1 against them:
    `lemma_hs7_luminance_lies_between_black_and_white` and
    `lemma_hs7_contrast_is_the_ratio_of_luminances`. Its private
    `luminance` became visible to the crate. No specification function,
    `requires` or `ensures` of HS-1 to HS-8 changed.

  Proved at the frozen-spec commit: `meets`, the private `check` and
  `surface_colour`, and `lemma_bc2_the_pairs_the_design_names`, without
  a hint; and the two lemmas in `rich_text`, the first by three calls of
  that module's `lemma_linear_is_bounded`, which the specifier wrote.
  Not proved, left to the verus-prover, each failing on postconditions
  alone: the private `check_surface`, `contrast_findings`,
  `lemma_bc1_what_a_contrast_is`,
  `lemma_bc3_the_findings_are_exactly_the_pairs_that_fail` and
  `lemma_bc4_the_findings_come_once_in_one_order`. So BC-2 is proved as
  a statement about `spec_checked`, and BC-1, BC-3 and BC-4 are not
  proved yet.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it: all five, so BC-1 to BC-5 are proved. Not
  proved: none.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)) in a T3 Code child task
    (Claude Code harness) in a git worktree of its own, the session of
    the two entries before this one: delegated, so the definition's
    effort (xhigh) did not apply, and run by the harness with a
    reasoning-effort setting of 80. No switch of model. The harness's
    advisor tool reviewed the plan for the five specifications once,
    before any was written. Of this one it said that leaving
    `text_disabled` out of the text tokens would be a reading that needs
    a question, since the design's sentence says "text tokens" (it is
    now checked, and Q177 asks whether it should be exempt); that the
    two focus indicators of the Focus rules must be among the pairs
    (they are: `focus_ring` and `accent`); and that dropping the badge
    shapes was right on the evidence and must be said in the section,
    the commit and the report.
  - Proof: the two lemmas in `rich_text` by the specifier, in the same
    session.
  - Proof: claude-opus-5-5, as the verus-prover
    ([D71](architecture.md#decision-records)), in a T3 Code child task
    (Claude Code harness) in a git worktree of its own, made from master
    and brought to the frozen specs by a fast-forward: milestone M6,
    task R4-B, the proofs of the whole batch. The session was a
    delegated task told to read the agent definition and follow it, not
    one started from that definition, so the definition's effort (xhigh)
    did not apply: the harness ran it with a reasoning-effort setting of
    40. No switch of model. The harness's advisor tool was called four
    times: the first call, before any proof was written, timed out
    without an answer; the second, once every proof of the batch but
    three clauses verified outside the crate and before the gate ran
    in it, agreed that the three clauses go back to the specifier,
    and asked for the gate in the crate, the rlimit figures, the
    stages `just quick` skips, the clippy log and a check that no
    frozen line changed; the third, after the commit of the proofs,
    found nothing that blocks it and asked for a trim pass in a copy
    with the amendment applied, Size lines that say whether they
    count before or after a trim, and corrections to the records
    (the count of `broadcast use`, the number of advisor calls, and
    timings taken before clippy's restructuring); the fourth, after
    the trim's commit, found nothing that blocks it and asked for
    this count to be corrected and for one figure of the Verus
    companion to be dated. None of them changed a proof.
    `check_surface` carries a private `spec_surface_done` (the
    findings before the surface, then its failing pairs with the
    foregrounds checked so far, in order) through its eight checks
    and its loop, with a step lemma after each check
    (`lemma_surface_step`) and, in the loop's invariant, that every
    failing pair of a surface ranks below the account colours' end;
    `lemma_hint_labels_last` adds the last pair. BC-1 calls the two
    `rich_text` lemmas; BC-4's one list is a lemma by induction that
    two lists of the same findings, each strictly ordered by
    `spec_listed_before`, are one list (`lemma_one_list`), which
    needs the order to be asymmetric and not total.

- **Size**: 125 exec lines and 247 proof lines (98 spec, 149 proof, of
  which 102 are the four lemmas' statements), ratio 2.0, in the new
  `theme.rs`. No proof body is written there. The exec lines include the
  four type definitions. `rich_text.rs` gained 23 proof lines, three of
  them the first lemma's body. Counted by a script over the formatted
  source, by the definition the first entry of 2026-11-29 gives.
  `fmt.rs` gained the types' `Debug` impls. The proof added 218 proof
  lines and no exec line, counted after the trim pass of the entry of
  the keymap conflict findings (non-blank lines that are not comments,
  counted from the diff by a script, as the entries of the batch before
  this one count), so the addition's ratio is now 3.7.

- **Effort**: about twenty minutes of one session for this component,
  its documents and its tests, part of it while the gate of the entry
  before this one ran. The module was drafted outside the crate, with
  the release's `verus` binary and the API-safety check on a root file
  that holds it beside a stand-in for the four items it imports from
  `rich_text` (about 3 s a run): one run, 13 verified and 5 errors, all
  postconditions. In the crate, the gate in this worktree's own build
  directory gave 3,193 verified and 36 errors: the 31 of the two entries
  before this one and 5 here, which are 8 postconditions in the five
  functions above. No error is in `rich_text.rs`. The proof: one session
  for the whole batch, from about 13:10 UTC (the first run of Verus at
  13:16) to the commit. Its proofs were written outside the crate's
  build, with the release's `verus` binary on the crate's own `lib.rs`
  and `--verify-module` for the module (45 to 65 s a run), and then
  checked by the gate in this worktree's own build directory. This
  component's took from 13:27 to 13:32 and three runs: the first stopped
  on an `int` given where a `nat` was, and the second left the
  uniqueness lemma, whose membership equivalence needed a trigger on
  each side. Clippy then refused a proof block at the end of
  `check_surface`, whose lemma moved before the loop (one more run) and
  which the trim then found unneeded. Verification time of the module's
  functions after the trim, from `--time-expanded` in one run outside
  the crate with the amendment of the entry of the member order applied:
  0.9 s; the largest, `check_surface`, took about 1.0 million rlimit
  units. The gate's figures for the batch are in the entry of the keymap
  conflict findings.

- **Human help**: none.

- **Unsupported features met**: none new. A closed specification
  function of another module (`rich_text`'s `spec_luminance` and
  `spec_contrast_ok`) cannot be unfolded here, so what this module needs
  to know of them is stated by lemmas of that module.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - ui-and-keyboard.md's sentence for the validator, its token table,
    and the Focus rules' "both indicators must reach 3:1 contrast
    against adjacent colours"; design-language.md's statement of the
    same pairs;
  - WCAG 2.2's definitions of relative luminance and contrast ratio, in
    `kyubi-ui`'s `contrast_tests`: `meets` for both needs against the
    formula in floating point, over every pair of 270 colours and every
    pair of greys, where a pair within a hundredth of a ratio is left
    open, and the usual examples (`#767676` and `#777777` on white for
    4.5:1, `#949494` and `#959595` for 3:1);
  - the pairs, in the same tests: the design's sentence written as a
    table, which a theme of one colour fails whole and in order for 0,
    1, 8 and 11 account colours and a theme of black on white passes;
    and one foreground, one surface or the hint labels' background
    changed, which fails exactly the table's pairs for it. The four
    tests passed against the module's bodies in a scratch crate that
    depends on `kyubi-core` alone. CI is the first to run them in
    `kyubi-ui` ([D72](architecture.md#decision-records));
  - that each failing obligation is the body's: Verus reported
    postconditions in the five functions and nothing else.

  None of the five open statements was proved outside the repository.
  That they hold rests on the specifier's reading: two different checked
  pairs differ in the rank of their background or of their foreground,
  so `spec_listed_before` is a strict total order of the checked pairs,
  from which BC-4 follows; the private `check_surface`'s contract was
  walked through `contrast_findings` by hand.

  The readings are in section 37, and
  [Q177](open-questions.md#for-the-user) puts three to the owner:
  `text_disabled` held to 4.5:1, every checked token held against all
  four surfaces, and the tokens no pair is checked for.

- **Upgrade breakage**: none yet.

- **Left unverified**: nothing calls the module yet (TODO.md). Staying
  in the shell: reading a theme file, flattening a token with alpha to
  the colour drawn, and showing the findings.

- **Notes**: the frozen-spec commit fails `just verify` on purpose, with
  the five functions above and those of the two entries before this one.
  `theme` is the second module to read HS-7's luminance table; the table
  itself stays in `rich_text`, and that it is the sRGB transfer function
  is still tested, not proved.

  The proof changed no specification function, `requires` or `ensures`
  of the frozen spec and no exec statement: it adds loop invariants,
  ghost bindings, proof blocks, private lemmas and private specification
  functions.

### 2026-12-07, Poll tally (when a failed back-fill is asked for again), verified

- **Component and properties**:
  [26. Poll tally](verification.md#26-poll-tally), in
  `kyubi-core::poll`, in a new private submodule `retry`. This entry
  continues the entry of 2026-12-06 that added PL-18 and PL-19.
  Attempted, new: PL-20 to PL-25, the rule TODO.md asked the core for:
  when the account's actor asks `/relations` again for a poll whose
  back-fill failed, and how often.
  - `BackfillWatch` is core state with private fields, as `PageWatch`
    and `ReceiptWatch` are: where the back-fill stands (the existing
    `Backfill`, so `vote_ballot` reads the same state), the failures so
    far, and the number of the back-fill asked for last. Its model is
    the ghost `BackfillModel`.
  - `ended` takes the number a back-fill was started under, whether it
    brought every page, and a seed. Its `ensures` gives the watch
    afterwards as `spec_backfill_ended` and the wait as
    `spec_backfill_wait`, and spells both out: an end counts only for
    the running back-fill; a failure gives a wait exactly while the
    failures are at most five; the wait names the failure and lies
    between the failure's least wait (`spec_backfill_base`: 30, 60, 120,
    240, 480 seconds) and twice it, by the timing module's `delay_in`.
  - `due` and `voted` answer whether a back-fill is asked for
    (`spec_backfill_due`: failed, at the failure the wait named, with a
    retry still to follow; `spec_backfill_voted`: failed) and leave the
    watch as `spec_backfill_asked` gives it or as it was.
  - Five lemmas: one back-fill at a time and none for a complete poll;
    when a failure waits and how long; that an overtaken wait asks
    nothing; that a vote asks at once; and, over `spec_backfill_run` and
    `spec_backfill_retried`, that any run of steps from a poll's first
    back-fill asks by a wait at most five times.

  Proved at the frozen-spec commit, without a hint: the watch's six
  functions (`begun`, `standing`, `run`, `ended`, `due`, `voted`), the
  private `backfill_base`, and the lemmas of PL-20, PL-22 and PL-23. So
  PL-20, PL-22, PL-23 and PL-25 hold as committed. Not proved, left to
  the verus-prover, each failing on postconditions alone:
  `lemma_pl21_a_failure_waits_longer_each_time` and
  `lemma_pl24_at_most_five_retries_by_itself`. So PL-21 holds of the
  exec function and not yet as the lemma states it, and PL-24 is not
  proved yet.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it: both, so PL-20 to PL-25 are proved. Not
  proved: none.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)) in a T3 Code child task
    (Claude Code harness) in a git worktree of its own, the session of
    the three entries before this one: delegated, so the definition's
    effort (xhigh) did not apply, and run by the harness with a
    reasoning-effort setting of 80. No switch of model. The harness's
    advisor tool reviewed the plan for the five specifications once,
    before any was written. Of this one it said to write the stepping
    rule into the section and to walk three runs through it before
    freezing (a failure whose wait a vote overtakes, a wait that finds
    the poll complete, and an answer that arrives after the room's polls
    were dropped and kept again), to say who draws each seed, and to
    make the watch yield `Backfill` so that PL-18 reads the same state.
    The third run showed what the core cannot see, a dropped watch's
    reports reaching a later watch, which section 26 lists as not
    proved; the first is why a wait carries its failure and an end its
    back-fill's number.
  - Proof: claude-opus-5-5, as the verus-prover
    ([D71](architecture.md#decision-records)), in a T3 Code child task
    (Claude Code harness) in a git worktree of its own, made from master
    and brought to the frozen specs by a fast-forward: milestone M6,
    task R4-B, the proofs of the whole batch. The session was a
    delegated task told to read the agent definition and follow it, not
    one started from that definition, so the definition's effort (xhigh)
    did not apply: the harness ran it with a reasoning-effort setting of
    40. No switch of model. The harness's advisor tool was called four
    times: the first call, before any proof was written, timed out
    without an answer; the second, once every proof of the batch but
    three clauses verified outside the crate and before the gate ran
    in it, agreed that the three clauses go back to the specifier,
    and asked for the gate in the crate, the rlimit figures, the
    stages `just quick` skips, the clippy log and a check that no
    frozen line changed; the third, after the commit of the proofs,
    found nothing that blocks it and asked for a trim pass in a copy
    with the amendment applied, Size lines that say whether they
    count before or after a trim, and corrections to the records
    (the count of `broadcast use`, the number of advisor calls, and
    timings taken before clippy's restructuring); the fourth, after
    the trim's commit, found nothing that blocks it and asked for
    this count to be corrected and for one figure of the Verus
    companion to be dated. None of them changed a proof. PL-21 calls
    `timing`'s `lemma_tm1_delay_is_within_its_bounds` and
    `lemma_tm9_delay_is_the_seed_modulo_the_span` on the failure's
    least wait. PL-24 calls a private lemma by induction over the
    run, `lemma_retries_follow_failures`: the waits that asked are
    at most the failures and at most the retries, fewer than the
    failures while the poll stands failed, and the failures at most
    one past the retries. Both verified on the first run.

- **Size**: 86 exec lines and 260 proof lines (128 spec, 132 proof, of
  which 85 are the five lemmas' statements), ratio 3.0, in the new
  `poll/retry.rs`. No proof body is written. Counted by a script over
  the formatted source, by the definition the first entry of 2026-11-29
  gives; the script first missed the clauses of functions inside an
  `impl`, which this entry's count includes. `fmt.rs` gained the types'
  `Debug` impls. The proof added 25 proof lines and no exec line,
  counted after the trim pass of the entry of the keymap conflict
  findings (non-blank lines that are not comments, counted from the diff
  by a script, as the entries of the batch before this one count), so
  the addition's ratio is now 3.3.

- **Effort**: about twenty-five minutes of one session for this
  component, its documents and its tests, part of it while the gate of
  the entry before this one ran. The module was drafted outside the
  crate, with the release's `verus` binary and the API-safety check on a
  root file that holds it beside a stand-in for `delay_in` and
  `Backfill` (about 3 s a run). Two runs: the first stopped on a
  `matches` with `&&` after `==>` that needed parentheses; the second
  gave 17 verified and 2 errors, three postconditions in the two lemmas
  above. In the crate, the gate in this worktree's own build directory
  gave 3,208 verified and 38 errors: the 36 of the three entries before
  this one and the two lemmas here. The proof: one session for the whole
  batch, from about 13:10 UTC (the first run of Verus at 13:16) to the
  commit. Its proofs were written outside the crate's build, with the
  release's `verus` binary on the crate's own `lib.rs` and
  `--verify-module` for the module (45 to 65 s a run), and then checked
  by the gate in this worktree's own build directory. This component's
  took from 13:19 to 13:27 and one run, which verified both lemmas.
  Verification time of the module's functions after the trim, from
  `--time-expanded` in one run outside the crate with the amendment of
  the entry of the member order applied: 0.1 s. The gate's figures for
  the batch are in the entry of the keymap conflict findings.

- **Human help**: none.

- **Unsupported features met**: none new. A specification function of
  another module that is closed (`timing`'s `spec_delay_in`) cannot be
  unfolded here, so the lemma of PL-21 needs that module's lemmas of
  TM-1 and TM-9; the exec function gets the same facts from `delay_in`'s
  `ensures` and verifies without them.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - TODO.md's statement of what is wanted ("the actor asks `/relations`
    again, by a rule the core gives (when, how often), and a vote goes
    through afterwards"), PL-18, and D11 with the timing table of
    accounts-and-crypto.md, for the seeded wait;
  - the actor's aggregator (`kyubi_matrix::account::polls`): one task a
    back-fill, which writes `finished` and `complete` into the poll's
    entry when it ends, and the vote path that reads them;
  - the rule for when the actor steps the watch, written into section 26
    and the module, with the three runs above walked through it by hand
    and then run as tests;
  - that each failing obligation is the body's: Verus reported three
    postconditions in the two lemmas and nothing else;
  - that the two open statements are true: both were proved once in a
    copy of the module outside the repository (21 verified, 0 errors),
    the lemma of PL-21 by one call of a lemma with the statement of TM-1
    and TM-9 against the stand-in for `delay_in`, and the lemma of PL-24
    by an induction over the run with the invariant that the retries so
    far are at most the failures, and one fewer while the back-fill
    stands failed. The proofs were discarded and the prover does not get
    them;
  - a record of the run kept apart from the watch, in `kyubi-matrix`'s
    `tests/poll_backfill.rs`: every run of up to six steps from ten, and
    4,000 runs of sixty steps from a fixed generator, each step compared
    with the record and checked for one back-fill at a time, the wait's
    bounds and at most five retries; five retries and then only a vote;
    every second of the first wait's bounds; and the three runs. The
    five tests passed against the module's bodies in a scratch crate
    that depends on `kyubi-core` alone. CI is the first to run them in
    `kyubi-matrix` ([D72](architecture.md#decision-records)).

  The design names no rule, so every part of this one is a reading:
  section 26 lists them and [Q179](open-questions.md#for-the-user) puts
  them to the owner.

- **Upgrade breakage**: none yet.

- **Left unverified**: the actor does not keep a watch yet (TODO.md).
  Staying in the shell under EX-4: running the back-fill, drawing the
  seed, waiting the seconds, and stopping a dropped watch's back-fills
  and timers so that their reports reach no later watch of the same
  poll.

- **Notes**: the frozen-spec commit fails `just verify` on purpose, with
  the two lemmas above and the functions of the three entries before
  this one. Nothing of PL-1 to PL-19 changed: `poll.rs` gained the
  submodule's declaration and its re-exports. The specifier's own stage
  script had run clippy without the recipes' `CARGO_BUILD_WARNINGS=deny`
  for the three entries before this one, so three lints went unseen
  there (a missing `# Errors` section on `edit_mentions`, a range loop
  in `member_order_tests`, and a `vec!` in this entry's test before it
  was committed); the commit before this one fixes the first two and
  says so.

  The proof changed no specification function, `requires` or `ensures`
  of the frozen spec and no exec statement: it adds loop invariants,
  ghost bindings, proof blocks, private lemmas and private specification
  functions.

### 2026-12-07, Keyboard tools (keymap conflict findings), verified

- **Component and properties**:
  [15. Keyboard tools](verification.md#15-keyboard-tools), in
  `kyubi-core::keys`, in a new private submodule `conflicts`. This entry
  continues the entries of 2026-11-29 and 2026-12-05 for this component.
  Attempted, new: KT-12 to KT-18, the classification of the keymap
  conflict checker's findings, which ui-and-keyboard.md gives the core
  and verification.md listed as without a section, with this component
  as its proposed home.
  - `finding_severity` takes a kind of finding and the keymap it is a
    finding of, and answers the design's table
    (`spec_finding_severity`).
  - `conflict_findings` takes the keymap's bindings and one `Probe` for
    each key-context stack and keystroke sequence. Its `ensures` is one
    equation, `found@ == spec_conflict_findings(bindings@, probes@)`.
    The specification is built from sites: `spec_finding_at` gives the
    finding at a kind, a probe and a place, or none, and the list is the
    findings of the sites in their order (`spec_site_findings`,
    `spec_probe_findings`, `spec_probes_findings`).
  - A site's finding is one of five functions: `spec_clash_at` (with
    `spec_clashes` and the first earlier match that clashes,
    `spec_clash_with`), `spec_override_at` (`spec_overridden`,
    `spec_override_of`), `spec_ambiguous_at` (`spec_ambiguity_owner`
    over `spec_match_owned` and `spec_longer_owned`), `spec_in_text_at`
    and `spec_unhandled_at` (`spec_handled`). `spec_owner` says whose a
    binding is: what kyubi ships, the user's, or nobody's.
  - Seven lemmas: the severity table cell by cell (KT-12); for each of
    KT-13 to KT-17 what a site's finding is and exactly when it has one,
    over the bindings and the probe and without the list; and KT-18,
    that a finding is in the answer exactly when some site has it, and
    which sites can have one.

  Proved at the frozen-spec commit, without a hint: `finding_severity`,
  the private `layer_of`, `owner_of`, `owned_by`, `clashes`,
  `owners_equal`, `ambiguous_at`, `in_text_at` and `unhandled_at`, and
  the lemmas of KT-12 and KT-16. Not proved, left to the verus-prover,
  each failing on body obligations alone: the private `first_clash`,
  `clash_at`, `override_at`, `match_owned`, `longer_owned`, `handled`
  and `probe_findings`, `conflict_findings`, and the lemmas of KT-13,
  KT-14, KT-15, KT-17 and KT-18. So KT-12 is proved, KT-16 is proved as
  a statement about a site, and KT-13 to KT-15, KT-17 and KT-18 are not
  proved yet.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it: the eight functions and the lemmas of KT-13,
  KT-14, KT-15 and KT-18, so KT-13 to KT-15 and KT-18 are proved. Not
  proved: the first clause of the lemma of KT-17, which cannot hold as
  frozen for a keymap of more bindings than a `usize` counts (Notes): a
  site's finding is read at `place as usize` and the clause's `handled`
  at `place`. The lemma stays failing with its full `ensures`; its
  second clause, what the finding is, is proved. KT-17 holds as
  `conflict_findings` answers it, which is `spec_conflict_findings`.

  Amended by the verus-specifier on 2026-12-07, on the prover's report
  (Spec review, at its end): the lemma of KT-17 takes
  `bindings.len() <= usize::MAX` in its `requires`. With that line the
  prover's body proves the lemma as it stood, so KT-12 to KT-18 are
  proved. Nothing else of the frozen spec changed: no specification
  function, no `ensures`, and nothing of `conflict_findings`.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)) in a T3 Code child task
    (Claude Code harness) in a git worktree of its own, the session of
    the four entries before this one: delegated, so the definition's
    effort (xhigh) did not apply, and run by the harness with a
    reasoning-effort setting of 80. No switch of model. The harness's
    advisor tool reviewed the plan for the five specifications once,
    before any was written. Of this one it said to walk the shipped
    keymap through the rule before freezing it: the plan had read a
    clash as any two bindings of what kyubi ships for the same keys in
    one stack, which would have made the design's own keymap an error
    where a thread panel holds a timeline and both bind `g r`, and it
    asked whether kyubi's `enter` over the component library's would be
    one too. The rule now holds at one depth only and gives the
    component library a layer of its own; both are readings in section
    15 and in Q175. It also said to keep a module's binding against a
    default's reported, which TODO.md asks for.
  - Proof: claude-opus-5-5, as the verus-prover
    ([D71](architecture.md#decision-records)), in a T3 Code child task
    (Claude Code harness) in a git worktree of its own, made from master
    and brought to the frozen specs by a fast-forward: milestone M6,
    task R4-B, the proofs of the whole batch. The session was a
    delegated task told to read the agent definition and follow it, not
    one started from that definition, so the definition's effort (xhigh)
    did not apply: the harness ran it with a reasoning-effort setting of
    40. No switch of model. The harness's advisor tool was called four
    times: the first call, before any proof was written, timed out
    without an answer; the second, once every proof of the batch but
    three clauses verified outside the crate and before the gate ran
    in it, agreed that the three clauses go back to the specifier,
    and asked for the gate in the crate, the rlimit figures, the
    stages `just quick` skips, the clippy log and a check that no
    frozen line changed; the third, after the commit of the proofs,
    found nothing that blocks it and asked for a trim pass in a copy
    with the amendment applied, Size lines that say whether they
    count before or after a trim, and corrections to the records
    (the count of `broadcast use`, the number of advisor calls, and
    timings taken before clippy's restructuring); the fourth, after
    the trim's commit, found nothing that blocks it and asked for
    this count to be corrected and for one figure of the Verus
    companion to be dated. None of them changed a proof. The loops
    keep invariants that state the specification at the loop's
    place: `first_clash` and `override_at` the first match from the
    loop's place on, `match_owned`, `longer_owned` and `handled` the
    specification over the matches so far, `probe_findings` the
    findings added so far as the findings of the sites so far, and
    `conflict_findings` the findings of the probes so far. The
    lemmas rest on private lemmas that state each recursive
    specification function as a quantifier over places
    (`lemma_clash_with`, `lemma_override_of`, `lemma_match_owned`,
    `lemma_longer_owned`, `lemma_handled_in`, `lemma_handled`), and
    for KT-18 on three that state the findings of a kind, of a probe
    and of the first probes as the findings of their sites
    (`lemma_site_findings`, `lemma_probe_has`, `lemma_probes_have`).
    A private specification function names a probe's findings before
    the sequence kind (`spec_probe_head`), so that `probe_findings`
    ends in its last loop and not in a proof block.
  - Escalation: the clause of KT-17 above goes back to the
    verus-specifier through the parent, with the counterexample and a
    tested amendment (Notes).
  - Review of the escalation: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)), in the session that
    reviewed the escalation of the member order (that entry's line gives
    the harness, the worktree and the advisor's calls): delegated, so
    the definition's effort (xhigh) did not apply, and run by the
    harness with a reasoning-effort setting of 80. No switch of model.

- **Size**: 368 exec lines and 692 proof lines (393 spec, 299 proof, of
  which 246 are the seven lemmas' statements), ratio 1.9, in the new
  `keys/conflicts.rs`. No proof body is written. The exec lines include
  the eight type definitions. Counted by a script over the formatted
  source, by the definition the first entry of 2026-11-29 gives.
  `fmt.rs` gained the types' `Debug` impls. The proof added 346 proof
  lines and no exec line, counted after the trim pass of the entry of
  the keymap conflict findings (non-blank lines that are not comments,
  counted from the diff by a script, as the entries of the batch before
  this one count), so the addition's ratio is now 2.8. The amendment
  adds one proof line, the `requires` line, read from the diff.

- **Effort**: about twenty-five minutes of one session for this
  component, its documents and its tests (from the draft at about 12:35
  to the commit at 13:02 UTC), part of it while the gate of the entry
  before this one ran; the entry first said fifty minutes and four runs,
  which the commit after the frozen spec corrected from the files'
  times. The module was drafted outside the crate, with the release's
  `verus` binary and the API-safety check on a root file that holds it
  alone (about 4 s a run). Three runs: the first gave 33 verified and 14
  errors, none a well-formedness, trigger or API-safety error; the other
  two followed two rounds of changes to the exec helpers and ended at 35
  verified and 15 errors. The first round took a `let ... else` out
  before clippy saw it; the second followed clippy's `collapsible_if`,
  which refused two `if let` with one `if` inside and an `if` with one
  `if let` inside. In the crate, the gate in this worktree's own build
  directory gave 3,243 verified and 53 errors: the 38 of the four
  entries before this one and 15 here, which are 14 postconditions and 4
  index bounds in the eight functions and five lemmas above, Verus
  counting two loops apart (`first_clash`'s and `override_at`'s, each
  with an index bound of its own). This sentence first said "seven of
  them with a loop, counted apart", which the commit after the frozen
  spec corrected from the gate's log. The proof: one session for the
  whole batch, from about 13:10 UTC (the first run of Verus at 13:16) to
  the commit. Its proofs were written outside the crate's build, with
  the release's `verus` binary on the crate's own `lib.rs` and
  `--verify-module` for the module (45 to 65 s a run), and then checked
  by the gate in this worktree's own build directory. This component's
  took from 13:52 to 13:58 and two runs: the first also failed
  `override_at`, whose loop invariant lacked the tie between the slice
  it reads and the probe its postcondition names; the second left the
  clause of the Notes. One more run, with the bound added and then
  undone, verified the module. Clippy then refused a proof block at the
  end of `probe_findings`, which a private specification function and
  the last loop's invariant replaced (one more run); the trim then found
  the lemma that joined the parts unneeded. Verification time of the
  module's functions after the trim, from `--time-expanded` in one run
  outside the crate with the amendment applied: 1.7 s; the largest,
  `probe_findings`, took about 1.8 million rlimit units.

  The gate for the batch,
  `cargo verus verify -p kyubi-core --fwd-verus-args-to roots --check-toolchain -- --no-cheating -V check-api-safety`
  in `just quick`, gave 3,426 verified and 3 errors with the proofs: the
  clauses of MB-1 and MB-2 (the entry of the member order) and of KT-17
  (Notes). At the frozen tip, the five modules gave 53 errors in runs
  outside the crate (15 and 38), as the specifier's gate had; the gate
  in the crate was not run at the tip. The gate on `kyubi-socks` gave
  124 verified and 0 errors, and the erasure builds of both crates
  passed with warnings denied.

  A trim pass followed the commit of the proofs, as its own commit. On a
  copy of the crate's sources with the length bound of the Notes added,
  so that the five modules verified with no error (174 verified), each
  statement the prover had added that is an assertion other than an
  `assert forall`, a lemma call or a `broadcast use` was a candidate:
  237. With all of them removed, a run named the functions that failed;
  rounds that removed one more candidate of each such function
  settled the rest, and a last run with every removal together
  verified. That took 22 runs of the release's `verus` binary, from
  14:22 to 14:35 UTC, and 90 went: 26 in `composer`, 35 in
  `members`, 19 in `theme`, 1 in `poll::retry` and 9 in
  `keys::conflicts`. In the tree, the branches that the removals
  left empty were taken out too, and five private lemmas that no
  call reached any more were dropped (`theme`'s
  `lemma_listed_before_is_strict`, `lemma_listed_once`,
  `lemma_surface_begun` and `lemma_surface_ranks`, and the lemma
  that joined `probe_findings`' parts). Three of those empty
  branches were case splits the proofs need: the run in the tree
  failed `lemma_before_from`, `lemma_behind_from` and BC-3's lemma,
  which got their branches back with the assertions they had
  before. With that, the five modules gave 166 verified and the 3
  errors of the Notes in the tree, and 169 verified and none with
  the bound added. The gate in the crate, in `just quick` after
  clippy passed again, gave 3,421 verified and the same 3 errors.

  The review of the escalation: the session and the two runs outside the
  crate are in the entry of the member order. The run on the prover's
  tip verified the lemma of the counterexample on the first run. With
  the amendment of both entries, the gate above, in `just quick` in the
  reviewing worktree's own build directory (seeded from the main
  checkout's registry crates, with `kyubi-core` checked at this
  worktree's path), gave 3,424 verified and 0 errors: the 3,421 and the
  three lemmas. The gate on `kyubi-socks` gave 124 verified and 0
  errors, clippy on both workspaces printed no warning, and the erasure
  builds of both crates passed.

- **Human help**: none.

- **Unsupported features met**: clippy's `collapsible_if` asks for a
  `let` chain where an `if let` holds one `if`, and where an `if` holds
  one `if let`; that Verus refuses a `let` chain is the companion's
  finding of 2026-12-05 and was not tried again. Each test went into a
  private function (`owned_by`, `unhandled_at`). A `let ... else`
  verified and passed the API-safety check in the draft; it was taken
  out before clippy ran, on the companion's gotcha 14, and is written as
  a `match` on a pair of options.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - ui-and-keyboard.md's Conflict detection: its three steps, the nine
    rows of its table and both columns; the Key contexts section's three
    facts about the matcher and its two rules; the rules under
    Multi-stroke sequences that the checker is said to report on;
  - `gpui-pre` 0.3.14's `Keymap::bindings_for_input`,
    `resolve_bindings_for_input`, `binding_enabled` and
    `possible_next_bindings_for_input` (`src/keymap.rs`) and
    `KeyBindingContextPredicate::depth_of` (`src/keymap/context.rs`),
    read in the cargo registry: the matches come sorted by depth and
    then by place in the keymap, `false` and `unbind` entries and what
    they disable are taken out, the depth is not returned and can be
    read from the predicate, and the pending flag is the matcher's own
    reckoning of longer bindings;
  - `kyubi-ui`'s default keymap (`keymap.rs`) and the threads module's
    fragment, read against the rule by hand for the cases the advisor
    named: kyubi's `Composer > Input` bindings stand over the component
    library's `Input` bindings without a finding, and the thread panel's
    `g r` over a nested timeline's would be two depths. This was not a
    check of the whole shipped keymap: that is the checker's own test
    over the defaults and every module, which the shell has yet to
    build;
  - the registry's RG-11, which this complements;
  - that each failing obligation is the body's: Verus reported
    postconditions and index bounds in the thirteen functions and
    nothing else;
  - the table's rows written apart, in `kyubi-ui`'s `conflict_tests`,
    with the standard library's searches: one probe of every keymap of
    up to two bindings from four layers and two actions, with every list
    of up to two matches at two depths, handled and not, pending or not,
    with and without a longer binding, under five facts of stack and
    sequence; samples of keymaps of three bindings with three matches,
    and of two probes together; the severities against the table's two
    columns; and the design's situations. The five tests passed against
    the module's bodies in a scratch crate that depends on `kyubi-core`
    alone. CI is the first to run them in `kyubi-ui`
    ([D72](architecture.md#decision-records)).

  None of the thirteen open statements was proved outside the
  repository. The five lemmas are statements about one site each, or
  about the list as the sites' findings; that they hold rests on the
  specifier's reading of them against the definitions and on the test
  above, which checks the exec function's list against the rows.

  The readings are in section 15, and
  [Q175](open-questions.md#for-the-user) puts three to the owner: that
  "the same layer" is the same column of the table, that a clash holds
  at one depth only, and that the component library's bindings are a
  layer of their own.

  The review of the prover's escalation, by the verus-specifier on
  2026-12-07 (no person reviewed it), changed the specification: the
  amendment is taken as the prover proposed it,
  `bindings.len() <= usize::MAX` in the `requires` of the lemma of
  KT-17. The reason: the first clause is false of a keymap with more
  bindings than a `usize` counts, a match and a finding name a binding
  by its place as a `usize`, and no slice is such a keymap. The entry of
  the member order gives the review in full; what it checked here:
  - that the clause is false and not only hard to prove. In a copy of
    the prover's tip outside the repository, Verus proved a lemma that
    states the counterexample: a keymap of `usize::MAX + 2` bindings of
    the user's, and one probe whose one match is the binding at
    `(usize::MAX + 1) as usize`, handled. The site of the place
    `usize::MAX + 1` then has no finding, while the binding at that
    place `as usize` is somebody's and the clause's `handled` is false,
    since no match's binding, a `usize`, is that place;
  - that the bound takes nothing from what an exec caller is promised:
    `conflict_findings` takes a slice, its `ensures` is unchanged, and
    every site it reads has a place below `bindings.len()`, which a
    `usize` holds;
  - the lemmas of KT-13 to KT-16, which turn a probe's place into a
    `usize` the same way (`finding.probe == Some(probe as usize)`) and
    take no bound. They need none: the specification function makes the
    same cast of the same place, so both sides of the clause are one
    term, and the lemmas verified as frozen. For more probes than a
    `usize` counts they say that a finding names its probe's place
    `as usize`, which is true and of no use, and no slice has that many;
  - the other wordings, as in the entry of the member order. The bound
    on the place alone, `place <= usize::MAX`, would also do here and
    was not taken for the reason given there. There is no specification
    function here that could carry the bound once: `spec_finding_at`
    reads a site, and sites of the other kinds have no such bound.

  What the specifier's first review missed, as in the entry of the
  member order: the run of the frozen-spec commit printed
  "recommendation not met: value may be out of range of the target type"
  at `place as usize` under this lemma, and at `probe as usize` under
  the lemmas of KT-13 to KT-15, which failed then on their bodies. The
  notes of KT-13 to KT-15 went when the prover proved them.

- **Upgrade breakage**: none yet.

- **Left unverified**: nothing calls the functions yet: `kyubi-ui` has
  no keymap loader and no checker (TODO.md). Staying in the shell:
  asking GPUI's matcher and predicates (library calls), registering the
  stacks each view produces and the actions it handles, numbering
  actions, and what the loader finds of one entry (an unknown action, a
  deprecated name). Not specified at all: which chords an operating
  system reserves, which the design gives by example.

- **Notes**: the frozen-spec commit fails `just verify` on purpose, with
  the thirteen functions above and those of the four entries before this
  one. Nothing of KT-1 to KT-11 changed: `keys.rs` gained the
  submodule's declaration and its re-exports. Writing the answer as the
  findings of its sites kept every property but one free of the list: a
  first draft that stated each property as "the list holds a finding
  such that" needed a nested existential for every kind.

  The verus-prover's run found that the first clause of the lemma of
  KT-17 cannot hold as frozen. `spec_unhandled_at` reads the binding at
  `place as usize`, which Verus reads as `clip(usize, place)`, while the
  clause's `handled` compares each match's binding with `place` itself.
  For a keymap of more than `usize::MAX + 1` bindings and a place past
  `usize::MAX`, `handled` is false, while a probe whose match handles
  the binding at `clip(usize, place)` makes the site's finding none: the
  two sides of the clause differ. With `bindings.len() <= usize::MAX`
  added to the `requires` concerned, the module verified with no error,
  in a run outside the crate whose change was then undone; the frozen
  spec is unchanged in the commit. The exec function is not affected: it
  takes a slice, whose length a `usize` counts. The prover reported it
  for the specifier (TODO.md, "A length bound for MB-1, MB-2 and
  KT-17"). The proof changed no specification function, `requires` or
  `ensures` of the frozen spec and no exec statement: it adds loop
  invariants, ghost bindings, proof blocks, private lemmas and private
  specification functions.

  The verus-specifier took the amendment the same day (Spec review, at
  its end), and the entry's outcome went from partly verified to
  verified. With it the batch of five components is proved, and the gate
  passes with no error.

  In the commit after the amendment's the specifier took out the comment
  in the proof of KT-17 that named the TODO item, with the two of the
  member order and its dead test (that entry's Notes). The proof's one
  line did not change, and the gate still gave 3,424 verified and 0
  errors.

### 2026-12-07, Account state (the user's and the actor's own edges), verified

- **Component and properties**:
  [18. Account state](verification.md#18-account-state), in a new
  submodule of `kyubi-core::account_state`, `edges`. This entry
  continues
  [the one on the actor's steps](#2026-12-05-account-state-the-actors-steps-verified).
  verification.md listed these edges since 2026-11-29 among the
  decisions without a section. Attempted, all new: AS-9 to AS-15.
  - AS-9 is `at_restore` over the registry entry's `enabled` and whether
    the keys were read; `lemma_as9_where_an_account_starts`.
  - AS-10 is `after_unlock`;
    `lemma_as10_only_a_locked_account_is_unlocked`.
  - AS-11 is `after_bridge` over the account's `NetworkPolicy` and a
    `BridgeReport`; `lemma_as11_bridge_reports`.
  - AS-12 is `after_pause` and `after_resume`;
    `lemma_as12_pause_and_resume`.
  - AS-13 is `after_server_check`; `lemma_as13_an_unsupported_server`.
  - AS-14 is `sign_in_again` and `after_sign_in`;
    `lemma_as14_the_store_is_kept_only_after_a_soft_sign_out`.
  - AS-15 is the wider machine, `spec_edge` and `spec_edges` over a
    ghost `EdgeModel` that holds the three steps of AS-8 as one of its
    edges: `lemma_as15_only_the_user_starts_an_account`,
    `lemma_as15_a_run_without_the_user_never_starts`,
    `lemma_as15_signed_out_until_a_sign_in`,
    `lemma_as15_paused_until_resumed`,
    `lemma_as15_only_a_tor_account_waits_for_tor` and
    `lemma_as15_the_three_steps_are_as_they_were`.

  No existing specification function, `requires` or `ensures` changed:
  `StepModel`, `spec_step` and the lemmas of AS-1 to AS-8 are as they
  were. The wording of three properties in verification.md changed with
  this entry: AS-4, AS-6 and AS-8 said "no step", and say "none of the
  three steps" now, since a login leaves the signed-out states and a
  pause leaves `Stopped`. Their lemmas always quantified over the three
  steps alone.

  Proved at the frozen-spec commit, without a hint: the eight functions,
  the lemmas of AS-9 to AS-14 and the four lemmas of AS-15 about one
  edge. Not proved, left to the verus-prover, each failing on its
  postcondition alone, for want of an induction over the run:
  `lemma_as15_a_run_without_the_user_never_starts` and
  `lemma_as15_only_a_tor_account_waits_for_tor`. So AS-15 is not proved
  yet, and AS-9 to AS-14 are.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it: both lemmas, each by induction over the run,
  so AS-15 is proved. Not proved: none.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)), in a T3 Code child task
    (Claude Code harness) in a git worktree of its own: milestone M6,
    task R4-C, the fourth batch of specifications (account state,
    account removal, cross-verification, profiles in the layout, the
    marker position). The session was a delegated task told to read the
    agent definition and follow it, not one started from that
    definition, so the definition's effort (xhigh) did not apply: the
    harness ran it with a reasoning-effort setting of 80. No switch of
    model. The harness's advisor tool was called twice. The second call
    came after the task's six commits and before its report: it asked
    for rustdoc on the core, which `just quick` does not run and which
    passed; it found that the effort figures of this task's five entries
    had been written without a clock and that two counts of runs were
    wrong, which a later commit corrected from the times of the commits
    and of the run's logs; and it listed what the report was to say. It
    changed no specification. The first call came after the reading and
    before any code. Of this component it said: to leave `StepModel` and
    `spec_step` alone and give the new events a model of their own,
    since a resume, an unlock and a login contradict AS-4 and AS-8 as
    they were worded; to add a start decision beside `at_start`; that
    the bridge edge runs both ways (privacy-and-security.md's Restart)
    and takes the policy as an input; to choose and list a reading where
    the diagram skips `Starting`; and to walk a late report through
    every function. The agent had planned new variants of `StepModel`.
  - Proof: claude-opus-5-5, as the verus-prover
    ([D71](architecture.md#decision-records)), in a T3 Code child task
    (Claude Code harness) in a git worktree of its own, made from master
    and brought to the frozen specs by a fast-forward: milestone M6,
    task R5-C, the proofs of the whole batch. The session was a
    delegated task told to read the agent definition and follow it, not
    one started from that definition, so the definition's effort (xhigh)
    did not apply: the harness ran it with a reasoning-effort setting of
    40. No switch of model and no escalation to the specifier. The
    harness's advisor tool was called once before this entry's
    commit, after the proofs of this entry, the removal's, the
    cross-verification's and the markers' had verified outside the
    crate and before the trim pass: it agreed with the order of the
    work, asked for the trim, a lint of the core alone and the gate
    in the crate before the commit, and said what to read of the
    layout's contracts first; it changed no proof. A second call
    came after the batch's three proof commits: it asked for the
    rlimit figures of the trimmed proofs and for rustdoc on the
    core, which passed, and found what a later commit corrected in
    these entries (a count of assertions, a private lemma left out
    of the layout's entry, and a sentence of accounts-and-crypto.md
    that still called two proofs open); it changed no proof either.
    Both lemmas recurse on the run without its last edge.
    `lemma_as15_a_run_without_the_user_never_starts` states that
    `edges + more` without its last edge is `edges` and `more`
    without its last, and applies
    `lemma_as15_only_the_user_starts_an_account` to the last edge
    when it would start the account;
    `lemma_as15_only_a_tor_account_waits_for_tor` needs nothing but
    the recursive call, since each edge's case is in the closed
    functions the module sees.

- **Size**: 149 exec lines and 280 proof lines (121 spec, 159 proof,
  which are the functions' clauses and the lemmas' statements), ratio
  1.9, in the new file. Counted by a script over the file: lines that
  are neither blank nor comments, a function's body as exec and its
  clauses as proof, by the definition the first entry of 2026-11-29
  gives. `fmt.rs` gained two `Debug` impls. The proof added 17 proof
  lines and no exec line (non-blank lines that are not comments, counted
  from the diff by a script; the batch's other entries use the same
  count), so the ratio is now 2.0.

- **Effort**: one session for the batch's specifications, about an hour
  and forty minutes from its start to its last commit, by the times of
  the commits and of the run's logs. The reading for all five parts, the
  layout's contracts included, and the design took the first twenty
  minutes or so, with the advisor's first call and a run of `just quick`
  on the untouched tree in them (3,259 verified, 0 errors). This part
  then took about a quarter of an hour with its tests and documents. One
  run of the release's `verus` binary on the crate's `lib.rs` with
  `--verify-module` for the module and its parent: 39 verified, 2
  errors, the two lemmas above, in 39 s. One run of `just quick`.

  The prover's run for the batch was one session, from 15:06 (UTC) by
  the worktree's log. The first run of `just quick`, which seeded the
  worktree's own `target/quick` from the main checkout's, gave at the
  frozen specs what the specifier's last entry gives: 3,328 verified and
  20 errors (15:07 to 15:12). A run of the release's `verus` binary on
  the crate's `lib.rs`, with `--verify-module` for this module, the
  removal's, the cross-verification's and the markers', gave 61 verified
  and 11 errors at the frozen specs (43 s). This entry's two lemmas,
  with the removal's lemma and the cross-verification's two loops, then
  verified on their first run (62 verified, 0 errors in the three
  modules, at 15:13). The trim pass over those modules and the markers
  took eight runs of about 45 s each from 15:22 to 15:29 and removed 25
  of 31 candidate hints, six of the eight in this entry's lemmas; the
  two left are the concatenation's last edge and the empty run. The gate
  in the crate then gave 3,342 verified and 9 errors (15:33 to 15:40),
  with the markers' proofs of the same run in the tree; the nine errors
  are the items of the layout's profiles. `kyubi-socks` gave 124
  verified and 0 errors, and the erasure builds passed.

  Over the whole session, from 15:06 to the last proof commit at 16:10
  by the commit times (about an hour): four runs of `just quick`, none
  refused by clippy (15:07 to 15:12 at the frozen specs, 15:33 to 15:40,
  15:46 to 15:50 and 16:01 to 16:08, the last passing whole); 20 runs of
  the release's `verus` binary on the crate's `lib.rs` or a copy of it,
  14 of them trim runs; two lints of the core alone and one rustdoc run.
  A run of the five modules with `--time-expanded --output-json` after
  the last proof commit (16:14) gave 9.2 million rlimit units and 4.9 s
  of solver time for them together. The costliest function the batch's
  proofs touched is `lemma_st14_the_order`, 3.5 million units (1.7 s);
  every other is under 0.6 million, against the 30 million near which a
  function passes one run and fails the next (Verus companion, findings
  of 2026-12-05).

- **Human help**: none.

- **Unsupported features met**: none. A `ghost enum` stays a type in the
  plain build, so its import is not under `cfg(verus_only)`, while the
  specification functions' is.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - the States diagram and the prose under it
    ([States](accounts-and-crypto.md#states)), edge by edge, and
    "Restoring at startup" for the start and the locked account's two
    actions; the registry's `enabled` field
    ([The account registry](accounts-and-crypto.md#the-account-registry-and-acct-ids));
  - privacy-and-security.md's
    [Restart](privacy-and-security.md#restart), whose first step marks
    every `tor` account "waiting for Tor" when the helper exits: the
    diagram draws that edge from `Starting` alone;
  - AS-5 as proved: a sync report moves `WaitingForTor`, so the stepping
    rule has the actor ask `after_sync` again after a bridge step, and
    the section says which run the rule leaves open;
  - the two open lemmas by cases, read and not proved: every edge but an
    unlock, a resume and a login keeps a state that does not sync or
    send (the one-edge lemma, which verifies), and no edge but a `tor`
    bridge report answers `WaitingForTor` from another state;
  - tables written apart from it, in `kyubi-matrix`'s
    `tests/account_edges.rs`: every state under every edge, and every
    run of four edges from every state (3.8 million steps) for AS-15.
    They passed against the core in a scratch crate that depends on
    `kyubi-core` alone, where they were also linted under the
    workspace's lint tables; CI is the first to run them in their own
    crate ([D72](architecture.md#decision-records)).

  The readings are in section 18 for the owner, and four of them are
  [Q192](open-questions.md#for-the-user).

- **Upgrade breakage**: none yet.

- **Left unverified**: every caller: no actor takes these edges. The
  order and the moments at which an actor asks (section 18, "When the
  actor steps"), which is async control flow (EX-4).

- **Notes**: the frozen-spec commit fails `just verify` on purpose, with
  the two lemmas above: the gate on `kyubi-core` gives 3,280 verified
  and 2 errors, where it gave 3,259 and 0 before, and `kyubi-socks`
  verifies. No `AccountState` variant was added, so the chain needs no
  shell change to build, which the milestone's plan had expected. The
  prover's commit proves both lemmas; the gate still fails on the items
  of the layout's profiles that the batch leaves open (3,342 verified
  and 9 errors, with the markers' proofs of the same run in the tree).

### 2026-12-07, Storage decisions (removing an account), verified

- **Component and properties**:
  [20. Storage decisions](verification.md#20-storage-decisions), in a
  new submodule of `kyubi-core::storage`, `removal`. This entry
  continues
  [the one on the Unix mode](#2026-12-07-storage-decisions-the-unix-mode-verified).
  Attempted, all new: ST-13 to ST-17, the removal of an account as
  accounts-and-crypto.md lists it, which had no core function and no
  section.
  - ST-13 is `Removals`, which holds at most one run, with `begin`,
    `done` and `running`, and the `RemovalTicket` its two steps issue;
    `lemma_st13_one_removal_at_a_time`.
  - ST-14 is `spec_plan`, the ordered steps of each removal, and
    `spec_done`, what a report does to a run; `lemma_st14_the_plan`,
    `lemma_st14_the_order` and `lemma_st14_one_step_at_a_time`.
  - ST-15 is `spec_done`'s failed case;
    `lemma_st15_a_failed_sign_out_deletes_nothing`.
  - ST-16 is `spec_begin_refusal` over `RemovalFacts`;
    `lemma_st16_keys_are_not_lost_unasked`.
  - ST-17 is in the two lemmas about the plan, and in the absence of a
    precondition.

  No existing specification changed.

  Proved at the frozen-spec commit, without a hint: `begin`, `done`,
  `running`, `idle`, the private `step_at`, `same_step` and
  `key_loss_at_stake`, the ticket's accessors, and every lemma but one.
  Not proved, left to the verus-prover, failing on its postcondition
  alone: `lemma_st14_the_order` (no step twice, which steps a plan
  holds, and that every plan follows one order), which needs the four
  plans written out and witnesses for `contains`. So ST-13, ST-15 and
  ST-16 are proved, and ST-14 and ST-17 are proved except for what that
  lemma states.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it: `lemma_st14_the_order`, so ST-13 to ST-17 are
  proved. Not proved: none.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)); harness and effort as in
    the first entry of this task, "Account state (the user's and the
    actor's own edges)". The advisor (the first of the two calls that
    entry describes) said of this one: that "one account per action" is
    trivially true if it is only the function's signature, and is to be
    stated over state, such as a second request while one runs; to walk
    a crash between the deletion of the secrets and of the registry
    entry, specify the design's order and raise the crash as a question;
    to cover a failed sign-out against "Forget locally"; and to keep
    this commit silent on the `order` of the accounts that stay, so that
    the marker's commit can be replaced alone. The agent had planned a
    function from one account to a list of steps.
  - Proof: claude-opus-5-5, as the verus-prover, in the session of the
    first entry of this task, "Account state (the user's and the actor's
    own edges)", with its harness and effort. The proof is a private
    specification function, `spec_rank_at`, which gives the rank of the
    step at each place of a plan as a function of the place (the place,
    one more without the sign-out, and the registry entry's rank for the
    last place of a plan that keeps the settings), and a private lemma,
    `lemma_rank_at`, which states that rank for any place from
    `lemma_st14_the_plan` alone. The lemma then calls it for both places
    of its two quantifiers over pairs; Verus found the witnesses for
    `contains`, and the steps a plan does not hold, from the written-out
    plans without a hint. The first version also asserted the step at
    each place and chose a witness for the two steps a plan may lack;
    the trim pass removed all of it.

- **Size**: 169 exec lines and 271 proof lines (108 spec, 163 proof,
  which are the functions' clauses and the lemmas' statements), ratio
  1.6, in the new file. Counted by the script of the first entry of this
  task. `fmt.rs` gained seven `Debug` impls. The proof added 34 proof
  lines and no exec line, counted as in the first entry of this task, so
  the ratio is now 1.8.

- **Effort**: about 18 minutes of the session of the first entry of this
  task, with its tests and documents, by the times of the commits. Two
  runs of the release's `verus` binary on the crate's `lib.rs` with
  `--verify-module` for the module, each 18 verified and 1 error, the
  lemma above: the second after clippy's findings. Three runs of
  `just quick`: clippy refused five lints in the module in the first
  (`manual_unwrap_or_default`, `manual_map`, `needless_pass_by_value`,
  `manual_let_else`, `single_match_else`) and a `panic!` in a helper of
  the tests in the second, and the third reached the gate. The commit
  after this entry's removed seven passages that this entry's commit
  held twice, the work of an edit script that was run again after it had
  stopped (seven more minutes).

  The proof went through on its first run, within the prover's session
  of the first entry of this task, which gives the runs; its first
  version asserted all thirteen places of the plans and chose two
  witnesses, and the trim pass removed those seven candidates. In its
  final version the lemma takes 3.5 million rlimit units (1.7 s), the
  most of the batch's proofs, by the run the first entry of this task
  gives.

- **Human help**: none.

- **Unsupported features met**: none. A struct with a private `Option`
  of a private struct, a `View` to an `Option` of a ghost struct and a
  type invariant over it verified as written, with `&mut self` steps
  that assign the field. The plan as a concatenation of three `seq!`
  literals was unfolded without a hint by the exec function that answers
  a place of it; the lemma that quantifies over two places of a plan was
  not.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - the numbered list of
    [Removing an account](accounts-and-crypto.md#removing-an-account),
    step by step, "Forget locally" under it, and the row of
    [Timing linkage](accounts-and-crypto.md#timing-linkage-d11) for
    "Sign out everywhere, remove account";
  - a process that dies at each point of a run, walked by hand against
    AS-9: with the secrets deleted first, no point leaves an account
    that can start with a store that is not its own;
  - the open lemma by reading the four plans, which
    `lemma_st14_the_plan` writes out and Verus proves;
  - runs written apart from it, in `kyubi-matrix`'s `tests/removal.rs`:
    the four removals against the design's order, a failure at every
    step of every plan, tickets of another run, account and step, a
    second removal while one runs, and all 36 combinations of the
    key-loss facts. They passed against the core in a scratch crate that
    depends on `kyubi-core` alone, where they were also linted under the
    workspace's lint tables; CI is the first to run them in their own
    crate ([D72](architecture.md#decision-records)).

  The readings are in section 20 for the owner, and
  [Q193](open-questions.md#for-the-user) asks about five of them.

- **Upgrade breakage**: none yet.

- **Left unverified**: every caller: nothing removes an account. That
  each of the shell's effect functions takes its ticket and acts on the
  ticket's account alone, which a shell integration test is to check;
  the I/O of each step.

- **Notes**: the frozen-spec commit fails `just verify` on purpose, with
  the lemma above beside the two the first commit of this task leaves
  open: the gate on `kyubi-core` gives 3,298 verified and 3 errors,
  where that commit left 3,280 and 2, and `kyubi-socks` verifies. The
  prover's commit proves the lemma.

### 2026-12-07, Verification actions (cross-verifying own accounts), verified

- **Component and properties**:
  [25. Verification actions](verification.md#25-verification-actions),
  in a new submodule of `kyubi-core::key_verification`, `cross`. This
  entry continues
  [the one on pending invites and verification actions](#2026-12-02-pending-invites-and-verification-actions-verified).
  verification.md listed the decision since 2026-11-29 among those
  without a section ("the cross-verify key comparison and its permission
  to sign"). Attempted, all new: KV-9 to KV-12.
  - KV-9 is `cross_query_permit` over `CrossFacts`, with
    `spec_query_refusal`, `spec_listed` and `spec_over_tor`;
    `lemma_kv9_a_query_needs_the_pairs_entry`.
  - KV-10 is `cross_sign_permit` over the two keys' bytes, with
    `spec_keys_refusal`; `lemma_kv10_only_equal_keys_sign`.
  - KV-11 is the two permits: `CrossSignPermit` is made only by
    `cross_sign_permit`, which takes a `CrossQueryPermit` by value, and
    its type invariant keeps the compared key at 32 bytes.
  - KV-12 is `lemma_kv12_reasons_in_order`, and the absence of a
    precondition.

  No existing specification changed.

  Proved at the frozen-spec commit, without a hint: both public
  functions, the permits' accessors, `over_tor`, and the three lemmas.
  Not proved, left to the verus-prover, each a loop with a `decreases`
  and no invariant that fails on its function's postcondition: the
  private `listed` (whether the list holds the pair) and `key_copy` (the
  copy of the compared key that the permit keeps). The two public
  functions verify against those two contracts, so KV-9 to KV-12 are
  proved up to them.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it: both loops, so KV-9 to KV-12 are proved. Not
  proved: none.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)); harness and effort as in
    the first entry of this task, "Account state (the user's and the
    actor's own edges)". The advisor (the first of the two calls that
    entry describes) said of this one: that two absent or empty keys
    compare equal, so "no key" must not be able to yield a permit; to
    read what `master_key()` returns in the locked source before fixing
    the bytes the shell hands over; and that an unread
    `accounts.cross_verify` gives no permit. The agent had planned one
    function over the keys and the entry; it became two, because the key
    query that fetches the first key is itself the request the entry is
    to guard.
  - Proof: claude-opus-5-5, as the verus-prover, in the session of the
    first entry of this task, "Account state (the user's and the actor's
    own edges)", with its harness and effort. Each loop got an invariant
    and nothing else: `listed` that no pair before the loop's place is
    the pair asked about, in either order, with the place bounded by the
    slice's `len()`; `key_copy` that the copy is the key's prefix up to
    the loop's place. Both went through on their first run, and the trim
    pass found the bound in `key_copy`'s invariant needed.

- **Size**: 119 exec lines and 159 proof lines (57 spec, 102 proof,
  which are the functions' clauses and the lemmas' statements), ratio
  1.3, in the new file. Counted by the script of the first entry of this
  task. `fmt.rs` gained five `Debug` impls, which print a user ID and a
  key as their lengths. The proof added 8 proof lines and no exec line,
  counted as in the first entry of this task, so the ratio is now 1.4.

- **Effort**: about 13 minutes of the session of the first entry of this
  task, with its tests and documents, by the times of the commits and of
  the run's logs. One run of the release's `verus` binary on the crate's
  `lib.rs` with `--verify-module` for the module: 17 verified, 2 errors,
  the two loops above. One run of `just quick`, after the core had been
  linted alone.

- **Human help**: none.

- **Unsupported features met**: none. A specification function takes a
  struct with borrowed fields and an `Option` of a slice of structs and
  matches on it; a specification function matches on a pair of
  `Option<&[u8]>`; a `let ... else` over an `Option` of a slice
  verifies. `AcctId::new` is not a `const fn` (it is declared in
  `verus!`), so a test builds its accounts at run time.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - the design's four steps and its settings sentence
    ([Cross-verifying own accounts](accounts-and-crypto.md#cross-verifying-own-accounts-optional-off)):
    step 1 is itself a request that links the accounts, so the entry is
    asked before it, and step 2's comparison comes after;
  - the locked source for what a master key is as bytes:
    `UserIdentity::master_key` gives a `MasterPubkey`, whose
    `get_first_key` gives the first Ed25519 key of the identity's key
    map or none, and `Ed25519PublicKey::as_bytes` gives 32 bytes
    (matrix-sdk 0.20.0, matrix-sdk-crypto 0.20.0, vodozemac 0.11.2, read
    in the cargo registry); and `UserIdentity::verify`, which for an
    identity of another user signs its master key with the own
    user-signing key and uploads the signature, and for the own identity
    does something else, which is why one user ID logged in twice is
    refused;
  - the two open loops, which are a linear search and a copy;
  - answers written apart from it, in `kyubi-matrix`'s
    `tests/cross_verify.rs`: the default and an unread setting, pairs
    listed in either order, all sixteen pairs of policies with and
    without the confirmation, the order of the reasons, and for the
    comparison an absent key beside every other, keys of five other
    lengths and a difference at each of the 32 bytes. They passed
    against the core in a scratch crate that depends on `kyubi-core`
    alone, where they were also linted under the workspace's lint
    tables; CI is the first to run them in their own crate
    ([D72](architecture.md#decision-records)).

  The readings are in section 25 for the owner, and four of them are
  [Q194](open-questions.md#for-the-user).

- **Upgrade breakage**: none yet.

- **Left unverified**: every caller: nothing cross-verifies. That the
  key query and the signing call take their permits; that the keys
  handed over are the two the design names; the egress review of the two
  requests ([D16](architecture.md#decision-records)), which no proof
  replaces.

- **Notes**: the frozen-spec commit fails `just verify` on purpose, with
  the two loops above beside the three items the earlier commits of this
  task leave open: the gate on `kyubi-core` gives 3,315 verified and 5
  errors, where the commit before left 3,298 and 3, and `kyubi-socks`
  verifies. The prover's commit proves both loops. The refusal of
  interactive verification between two own accounts, which the same
  section of the design asks for, is a decision of its own and stays an
  open TODO.md item.

### 2026-12-07, Workspace and layout tree (profiles hold accounts), verified

- **Component and properties**:
  [1. Workspace and layout tree](verification.md#1-workspace-and-layout-tree),
  in a new submodule of `kyubi-core::layout`, `profile`. This entry
  continues
  [the one on the side of a new group](#2026-12-05-workspace-and-layout-tree-the-side-of-a-new-group-verified).
  D37 left the property open on 2026-12-01 ("a core property stating
  this for the layout's `transfer` is open"). Attempted, all new: LT-44
  to LT-46.
  - LT-44 is `admits` over the registry's rows as `AccountHome`s, with
    `spec_at_home`, `spec_admits` and `spec_all_admitted`;
    `Layout::open_within` and `Layout::transfer_within`;
    `lemma_lt44_an_account_has_one_home`.
  - LT-45 is `spec_names` (what a workspace names: its panels, its
    closed-panel and jump lists, and what undo and redo hold) and
    `spec_confined`; `lemma_lt45_an_open_names_no_new_account`,
    `lemma_lt45_a_transfer_names_no_new_account`,
    `lemma_lt45_an_open_keeps_a_window_to_its_profile` and
    `lemma_lt45_a_transfer_keeps_both_windows_to_their_profiles`.
  - LT-46 is `lemma_lt46_a_closed_account_is_named_nowhere` and
    `lemma_lt46_moving_an_account_keeps_a_window_to_its_profile`.

  No existing specification function, `requires` or `ensures` changed.
  Three visibilities did: `Layout::transfer` went from public to private
  to the crate, since nothing outside the crate called it and
  `transfer_within` is to be the one public edit between windows; and
  the arena's `item_victims` and `facts_of`, private to their module,
  became visible to the crate for `transfer_within`. The contracts of
  `open`, `transfer` and `close_account` are written out again as
  `open_contract`, `transfer_contract` and `close_account_contract`, for
  the lemmas to be stated over.

  Proved at the frozen-spec commit, without a hint: `admits`,
  `open_within`, `ProfileRef`'s functions and
  `lemma_lt44_an_account_has_one_home`; and of `transfer_within` every
  clause but one, among them that what `transfer` promises is
  `transfer_contract`, which shows that the copy is faithful. Not
  proved, left to the verus-prover as a list of its own, nine items,
  each failing on a postcondition alone: the private `at_home` and
  `all_admitted` (loops with a `decreases` and no invariant);
  `transfer_within` (at its `OtherProfile` exit, that the facts it read
  are the item's); and the six lemmas of LT-45 and LT-46. So LT-44 is
  proved for `open_within` up to `at_home`, and LT-45 and LT-46 are not
  proved.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it: all nine items, so LT-44 to LT-46 are proved.
  Not proved: none.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)); harness and effort as in
    the first entry of this task, "Account state (the user's and the
    actor's own edges)". The advisor (the first of the two calls that
    entry describes) said of this one: that a property on a new
    `transfer_within` proves nothing about `transfer` while `transfer`
    stays public, and that the search for its callers had come back
    empty, so the checked function can be the only public one; that
    plain `open` is then to be listed as unchecked until the wiring; to
    decide what carries the profile and walk an account that changed
    profile between the shell's read and the call; to say which panels
    count and list the other entrances; to separate what each edit
    promises at its call from an invariant over runs; and to keep every
    item of this property in its own file, ledger entry and TODO block.
    The agent had planned the two checked edits beside two public
    unchecked ones.
  - Proof: claude-opus-5-5, as the verus-prover, in the session of the
    entry "Account state (the user's and the actor's own edges)", with
    its harness and effort, and last in it, as the brief asked. The
    advisor's call that entry describes said what to read first: that
    `arrived` pins the destination's panel set, what `transferred` does
    to the four lists, that `unpreviewed` keeps a panel's facts, and
    that the workspace's well-formedness bounds `jump_at`, since the
    jump list after an edit takes a prefix of the list. It changed no
    proof. `at_home` and `all_admitted` got loop invariants;
    `transfer_within` one extensional assertion that the facts it read
    are `facts_seq` of the item's panels. The six lemmas rest on five
    private lemmas: that the focused panel of a well-formed arrangement
    is one of its panels (`lemma_focused_panel_is_live`, a `reveal` of
    the trees' well-formedness); that an entry of the jump list after an
    edit is an entry before it or the focused panel's facts
    (`lemma_jumps_after_names`); that an entry of the closed list after
    `closed_all` is one before it or a recorded one
    (`lemma_closed_all_names`, by recursion); that `keep` over a prefix
    keeps no more than over the whole (`lemma_keep_prefix_len`), which
    bounds the position `account_closed` gives the jump list; and, for
    LT-46, that what `close_account(a)` leaves names an account only if
    the workspace named it before, and never `a`
    (`lemma_close_account_names`). The lemmas of LT-45 and LT-46 then
    take a witness of the list that names the account and call the lemma
    for that list; the crate's `lemma_keep_contains` gives what `keep`
    keeps. That every panel after an edit is a panel before it with its
    facts, the opened or moved one, or a start panel needed no hint: the
    first version stated it for each edit in a private lemma, and all
    five came out of the trim with empty bodies and were dropped with
    their calls.

- **Size**: 98 exec lines and 339 proof lines (112 spec, 227 proof,
  which are the functions' clauses and the lemmas' statements), ratio
  3.5, in the new file. Counted by the script of the first entry of this
  task. `fmt.rs` gained three `Debug` impls. The proof added 171 proof
  lines and no exec line (non-blank lines that are not comments, counted
  from the diff by a script, as in the batch's other entries), so the
  ratio is now 5.2.

- **Effort**: about 17 minutes of the session of the first entry of this
  task, with its tests and documents, by the times of the commits. The
  reading of `open`'s and `transfer`'s contracts and of the history
  functions they are stated with (`pushed`, `replaced`, `transferred`,
  `jumps_after`, `closed_all`, `account_closed`) was part of the
  session's first twenty minutes and of this part's design. Three runs
  of the release's `verus` binary on the crate's `lib.rs` with
  `--verify-module` for the module (about 40 s each): a syntax error,
  then 11 verified and 9 errors, the nine items above, and a run with
  `--expand-errors` on `transfer_within`. One run of `just quick`.

  The proof, in the prover's session (whose runs the entry "Account
  state (the user's and the actor's own edges)" gives), was drafted on a
  copy of the crate outside the repository while `just quick` ran on the
  other parts in the worktree. The contracts were read in stretches
  between about 15:16 and 15:37, around the other parts' trim pass and
  documents; the draft's first run of the release's `verus` binary with
  `--verify-module layout::profile` verified all nine items (30
  verified, 0 errors, at 15:40). The trim pass took six runs from 15:50
  to 15:57: it removed 26 of 31 candidate hints, then the bindings and
  branches they left, then the five lemmas above; the module's last run
  gave 25 verified and 0 errors (15:59). `just quick` then passed whole
  (16:01 to 16:08): the gate on `kyubi-core` gave 3,356 verified and 0
  errors, the one on `kyubi-socks` 124 and 0, and the erasure builds
  passed. The module's costliest function is
  `lemma_lt45_an_open_names_no_new_account`, 0.54 million rlimit units
  (0.4 s), by the run the first entry of this task gives.

- **Human help**: none.

- **Unsupported features met**: `final(self)@` cannot be broken over
  three lines with a comma after `self`, the way verusfmt breaks other
  calls: the comma is a syntax error. The clause went into a `&&&`
  block. A copy of another function's inline `ensures` as an open
  specification function was proved from that function's own
  postcondition without a hint (`transfer_contract` from `transfer`),
  quantifiers included.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - D37's sentences
    ([architecture.md](architecture.md#decision-records)): a window
    "shows only that profile's accounts", "all accounts" anywhere in a
    window means all accounts of its profile, and the edits that carry
    panels between windows "must not carry an account's panel into a
    window of another profile";
  - that the six open lemmas are true, by reading and not by proof: of
    `open`, `placed` fixes the panel set after it (the old one, less a
    replaced panel, plus the new one), `open_create_post` gives the new
    panel the facts handed in and `panels_stay` keeps every other
    panel's; `pushed` puts the arrangement before the edit on the undo
    stack and the replaced panel's own facts on the closed list;
    `jumps_after` adds the focused panel's facts, a panel of the new
    arrangement by its well-formedness, which is why the lemmas require
    it. Of `transfer`, `arrived` gives every arrived panel the facts of
    the panel it was, `closed_set_post` lets the source gain only a
    start panel, which names no account, and `transferred` empties both
    undo and redo stacks. Of `close_account`, `account_closed` keeps of
    the two lists only the entries not bound to the account and empties
    both stacks;
  - `transfer_within` with `--expand-errors`: every clause but the one
    named above is proved, `transfer_contract` among them;
  - runs written apart from it, in `kyubi-ui`'s
    `tests/layout/profiles.rs`: `admits` against the test's own table;
    both edits on panels of the profile's own account, of another
    profile's, of an account listed twice and of one not listed; a group
    with a stranger at each tab; and 40 runs of 120 random edits (opens,
    transfers, closes, undos, redos, reopens, jumps) over three windows
    of two profiles, after each of which no window holds a panel of
    another profile's account. A first version of one test expected
    three panels opened one after another to share a tab group, which
    `open`'s default target does not do; the core's answer was right and
    the test's helper was changed to `insert`. They passed against the
    core in a scratch crate that depends on `kyubi-core` alone, where
    they were also linted under the workspace's lint tables; CI is the
    first to run them in their own crate
    ([D72](architecture.md#decision-records)).

  The readings are in section 1 for the owner, and
  [Q195](open-questions.md#for-the-user) asks about four of them.

- **Upgrade breakage**: none yet.

- **Left unverified**: every caller: `kyubi-ui` calls plain `open`, and
  nothing moves a panel between windows. The edits that are not behind
  the check (`insert`, `split`, `replace_context`, `open_thread_tab`,
  the loaders), and that the other edits keep a workspace confined.

- **Notes**: the frozen-spec commit fails `just verify` on purpose, with
  the nine items above beside the five the earlier commits of this task
  leave open: the gate on `kyubi-core` gives 3,326 verified and 14
  errors, where the commit before left 3,315 and 5, and `kyubi-socks`
  verifies. The nine are used by nothing else in the crate: should the
  two hard lemmas not close, the rest of this task's specifications can
  be proved and landed without them, with this module's items left
  failing or the module held back. The prover's commit proves all nine,
  and the gate on `kyubi-core` passes with the batch's proofs: 3,356
  verified and 0 errors.

### 2026-12-07, Account markers (the position after a removal), verified

- **Component and properties**:
  [22. Account markers and selection moves](verification.md#22-account-markers-and-selection-moves),
  in `kyubi-core::markers`. This entry continues
  [the first one on markers](#2026-12-01-account-markers-and-selection-moves-verified).
  Attempted, both new: MK-2 and MK-3.
  **They specify one reading of a question the owner has not answered**
  ([Q191](open-questions.md#for-the-user), the milestone plan's U11):
  after a removal the colour follows the account's position among the
  registry's orders, and `order` is not renumbered. The commit holds
  nothing else, so the other answer replaces it alone.
  - MK-2 is `marker_position` over the orders and the account's own,
    with `spec_position` and `spec_without_gap`;
    `lemma_mk2_without_a_gap_the_position_is_the_order`,
    `lemma_mk2_positions_follow_the_orders` and
    `lemma_mk2_a_removal_moves_the_later_accounts_up`.
  - MK-3 is `auto_marker_colour`, with `spec_auto_colour`;
    `lemma_mk3_neighbours_differ_across_a_gap`.

  No existing specification changed: `marker_colour` and MK-1 are as
  they were.

  Proved at the frozen-spec commit, without a hint:
  `auto_marker_colour`. Not proved, left to the verus-prover:
  `marker_position` (a loop with a `decreases` and no invariant: its two
  postconditions and the overflow of its count) and the four lemmas,
  each on postconditions that need an induction over the list; the first
  of them, that a list without a gap gives each account its order
  whatever its arrangement, is a counting argument over a permutation
  and the hardest. So neither property is proved yet. The prover is not
  to start before the owner has answered.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it, before the owner's answer: the brief of the
  prover's task (M6 R5-C) asked for the proof as frozen, in a commit of
  its own, so that the other answer to Q191 replaces the frozen-spec
  commit and this proof's commit and nothing else. `marker_position` and
  the four lemmas, so MK-2 and MK-3 are proved under the reading
  specified. Not proved: none.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)); harness and effort as in
    the first entry of this task, "Account state (the user's and the
    actor's own edges)". The advisor (the first of the two calls that
    entry describes) said of this one: to work the orders 0, 1 and 2
    without the middle one under both readings before stating the
    property, since the reason the brief gave for the position function,
    that renumbering changes the remaining accounts' colours, holds of
    both; not to freeze "the remaining accounts keep their colour",
    which the design already contradicts; that the property which needs
    the position is "neighbours differ across a gap", with "no gap means
    the position is the order"; and to say in the question what really
    differs, the registry's writes and `next_order`. Before the call the
    agent had found that the two readings give the same colours, and had
    not settled what the property was to be.
  - Proof: claude-opus-5-5, as the verus-prover, in the session of the
    entry "Account state (the user's and the actor's own edges)", with
    its harness and effort. `marker_position`'s loop keeps the count
    equal to `spec_position` of the list's prefix up to the loop's
    place, with the step that the prefix one longer without its last
    order is the prefix, and the whole list as the prefix after the
    loop. `lemma_mk2_positions_follow_the_orders` and
    `lemma_mk2_a_removal_moves_the_later_accounts_up` recurse on the
    list without its last order; the first takes a private lemma,
    `lemma_contains_in_rest`, that a listed order which is not the last
    is in the rest, and the second two extensional equalities about
    `remove`. `lemma_mk2_without_a_gap_the_position_is_the_order` is a
    counting argument over sets of `vstd`: the list's set has as many
    orders as the list (`unique_seq_to_set`); its orders below the
    account's are a subset of `Set::<u32>::range(0, order)` and the rest
    a subset of `range(order, n)`, or for a list longer than `u32::MAX`,
    of `range(order, u32::MAX)` with `u32::MAX`; `lemma_len_subset`
    bounds each part and `lemma_set_disjoint_lens` adds them to the
    list's length, so the lower part holds exactly `order`. A private
    lemma, `lemma_position_counts_the_smaller`, shows by recursion that
    for a list without duplicates the position is the size of that lower
    part. `lemma_mk3_neighbours_differ_across_a_gap` calls the first
    MK-2 lemma; the remainders modulo 8 needed no hint.

- **Size**: 16 exec lines and 67 proof lines (20 spec, 47 proof, which
  are the functions' clauses and the lemmas' statements), ratio 4.2,
  added to `markers.rs`. Counted by the script of the first entry of
  this task, as the file's count less the count of the file before. The
  proof added 86 proof lines and no exec line (non-blank lines that are
  not comments, counted from the diff by a script, as in the batch's
  other entries), so the ratio is now 9.6: most of it is the counting
  argument of the first MK-2 lemma.

- **Effort**: about 12 minutes of the session of the first entry of this
  task, with its tests and documents, by the times of the commits. One
  run of `just quick`, and two runs of the release's `verus` binary on
  the crate's `lib.rs` with `--verify-module` for the module: 5 verified
  and 6 errors, the five items above (Verus counts the loop apart from
  its function).

  The proof, in the prover's session (whose runs the entry "Account
  state (the user's and the actor's own edges)" gives), went through on
  its first run of the release's `verus` binary on the crate's `lib.rs`
  with `--verify-module markers` (13 verified, 0 errors, at 15:15),
  about two minutes after the proofs of the account state, the removal
  and cross-verification. The shared trim pass removed 12 of its 15
  candidate hints; the three kept are the set of the list with one more
  order, the empty list's set, and the call that gives the set's size.

- **Human help**: none.

- **Unsupported features met**: none. Clippy bounds `u32 % 8` for a cast
  to a byte and does not bound `usize % 8`, so `auto_marker_colour`
  expects `cast_possible_truncation` with its reason where
  `marker_colour` needs nothing.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - the design's paragraph on the `auto` colour
    ([Account markers](accounts-and-crypto.md#account-markers)): "the
    account at position *i*, counting from 0, gets the palette colour at
    position *i* mod 8", neighbours "always differ", and the colour
    "changes when the user reorders accounts or removes one earlier in
    the order";
  - the two readings worked by hand on the orders 0, 1, 2 without 1 and
    on 0 and 8: counting and renumbering give the same colours, and
    differ in what is written to the registry;
  - the four open lemmas by reading: the count of smaller orders in a
    list that holds each number below its length once is the order; the
    count is monotone in the order and counts a listed smaller order;
    taking an entry out lowers the count exactly for the greater orders;
    and two counts fewer than eight apart differ modulo 8;
  - ranks written apart from it, in `kyubi-ui`'s
    `tests/core/markers.rs`: all 4,096 registries of orders below 12,
    each list out of order and again reversed, against the rank in a
    sorted copy; registries without a gap up to 40 accounts against
    `marker_colour`; every removal from every registry of orders below
    10. They passed against the core in a scratch crate that depends on
    `kyubi-core` alone, where they were also linted under the
    workspace's lint tables; CI is the first to run them in their
    own crate ([D72](architecture.md#decision-records)).

- **Upgrade breakage**: none yet.

- **Left unverified**: the caller: `kyubi-ui` passes `order` to
  `marker_colour`. Which orders the shell is to hand over (the
  registry's or the window's profile's) is part of Q191.

- **Notes**: awaiting the owner's answer to U11 (Q191). The frozen-spec
  commit fails `just verify` on purpose, with the five items above
  beside the fourteen the earlier commits of this task leave open: the
  gate on `kyubi-core` gives 3,328 verified and 20 errors, where the
  commit before left 3,326 and 14 (the loop counts as an error of its
  own), and `kyubi-socks` verifies. The prover's commit for this entry
  holds this proof alone; with it and the proofs of the account state,
  the removal and cross-verification in the tree, the gate gave 3,342
  verified and 9 errors, the items of the layout's profiles.

### 2026-12-07, Custom-event edits and reaction rows, verified

- **Component and properties**:
  [39. Custom-event edits and reaction rows](verification.md#39-custom-event-edits-and-reaction-rows),
  in the new `kyubi-core::custom_event`. Attempted: CE-1 to CE-13, the
  last of the decisions verification.md listed as without a section:
  which edit of a custom event applies, and how a reaction row is
  grouped
  ([features-and-mscs.md](features-and-mscs.md#limits-of-the-module-path),
  "Module-side aggregation").
  - `applied_edit` takes the item the edits name (`Parent`: room,
    sender, type, and whether it is a state event, an edit, an
    annotation, encrypted, redacted), the account's user, and the edits
    held (`EditSeen`: a `Stamp`, room, sender, type, and whether it is a
    state event, has an `m.new_content`, is encrypted, is redacted). Its
    `ensures` is `spec_applied`: the place of a valid edit
    (`spec_valid_edit`) that no other edit takes the place of
    (`spec_edit_overtakes`: a valid edit that is later, or not told
    apart and given later), or nothing where no edit is valid.
  - `reaction_row` takes the item, the account's user and the reactions
    held (`ReactionSeen`: a `Stamp`, room, sender, key, redacted, sender
    ignored). Its `ensures` is `spec_row`: every place of a group stands
    for its sender under the group's key (`spec_stands`: counted,
    `spec_counted`, and before every other counted reaction of that
    sender and key), every such place is in the row, no group is empty,
    no two share a key, the places of a group and the groups by their
    first places stand in order (`spec_reaction_before`), and each group
    names the account's own place (`spec_mine`).
  - A `Stamp` is where an event stands in time: still on its way, or its
    `origin_server_ts` and its event ID's bytes. `spec_earlier` orders
    two: arrived before pending, then the timestamp, then the ID in the
    order of its bytes (`spec_id_before`).
  - Seventeen lemmas state CE-1 to CE-12 over the specification
    functions: what a valid edit is and that only one applies (two,
    CE-1); that none applies exactly when none is valid (CE-2); that no
    valid edit is later than the one that applies (CE-3); that IDs are
    ordered by their bytes and that "earlier" is a total order up to
    events it does not tell apart (two, CE-4); one answer (CE-5); that
    the order given decides only between edits still on their way
    (CE-6); that a row holds only counted reactions, and none for an
    item that carries none (two, CE-7); one count for a user and key,
    and a place for every counted reaction (two, CE-8); the earliest
    first, and that a reaction no earlier than those counted moves
    nothing (two, CE-9); the account's own place (CE-10); one row
    (CE-11); and that the order given decides nothing once all have
    arrived (CE-12).

  Proved at the frozen-spec commit, without a hint: the private
  `earlier`, `valid_edit`, `counted` and `reaction_before`; both lemmas
  of CE-1, the lemma of CE-2 and
  `lemma_ce7_only_counted_reactions_are_in_a_row`. Not proved, left to
  the verus-prover, each failing on body obligations alone: the private
  `id_before`, `stands`, `placed`, `key_met` and `group_of`;
  `applied_edit` and `reaction_row`; and the other thirteen lemmas. So
  of the properties only CE-1 and CE-2 are stated by lemmas that verify,
  and neither holds of `applied_edit` until its body is proved: no
  property is proved yet.

  Proved by the verus-prover on 2026-12-07, on top of the frozen spec
  and without changing it (M6 R7-B): the private `id_before`, `stands`,
  `placed`, `key_met` and `group_of`, `applied_edit` and `reaction_row`,
  and the thirteen open lemmas, so CE-1 to CE-13 are proved. Not proved:
  none. The frozen bodies and the private functions' contracts were
  kept. One exec body changed in form and not in answer: `reaction_row`
  binds the group `group_of` answers before it pushes it, so that a
  proof block can record the group's first place in between.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)), in a T3 Code child task
    (Claude Code harness) in a git worktree of its own: milestone M6,
    task R6-C. The session was a delegated task told to read the agent
    definition and follow it, not one started from that definition, so
    the definition's effort (xhigh) did not apply: the harness ran it
    with a reasoning-effort setting of 80. No switch of model. The
    harness's advisor tool was called once before anything was written,
    after the reading and with the design half settled. It said: to
    write both halves as functions of the events held, as `tally` is,
    and not as a fold with a rule for when it is stepped; to take the
    specification's order of edits and not matrix-sdk-ui's, as a reading
    with a question, since the SDK applies no edit to a custom type and
    the poll tally's reason to follow ruma does not carry over; to take
    the event ID as bytes, so that the comparison is the core's; to say
    which copy wins when an event is held twice, and to state "one
    answer" so that it survives that; to mark as readings a redacted
    item, an edit that cannot be decrypted, an edit of the account's own
    on its way, the encryption condition and the same-room check; to
    decide for each rule of the row whether it is the core's or the
    service's; to walk a back-filled and a live list through the row's
    order, since `1` to `9` act on it; to stop at the row, with no
    toggle; and to run `just quick` on the untouched tree first. All of
    it was taken up. The agent had by then chosen the specification's
    order and bytes for the ID, and had been weighing a function for the
    toggle, which it dropped. The second call came after the frozen-spec
    commit. It found nothing to change in a signature, a specification
    function or a lemma, and asked for corrections to the records, which
    a second commit made: the number of lemmas (seventeen, where this
    entry and the frozen-spec commit's message said fifteen), the
    probe's runs (fourteen, one log having been written twice), the
    number of tests the mutations ran against, a claim about
    matrix-sdk-ui that what was read of its source does not establish
    (what an item shows when the edit the SDK picked is invalid), and a
    claim from recall in Q224, now marked as one. It also asked for
    rustdoc on the core, which the rounds had not run, and for a look
    for a spent rlimit among the lemmas the probe left out (Effort).
  - Proof: claude-opus-5-5, as the verus-prover
    ([D71](architecture.md#decision-records)), in a T3 Code child task
    (Claude Code harness) in a git worktree of its own: milestone M6,
    task R7-B, on master with the frozen-spec commit and the records
    commit after it brought in by fast-forward. The session was a
    delegated task told to read the agent definition and follow it, not
    one started from that definition, so the definition's effort (xhigh)
    did not apply: the harness ran it with a reasoning-effort setting of
    40. No switch of model, and no escalation to the specifier: every
    frozen statement was proved as written. The harness's advisor
    tool was called twice. The first call came before any proof was
    written, after the reading and with the plan stated (the order
    facts first, then the edit half, the row's bodies with ghost
    sequences, and the row's lemmas through one lemma that two lists
    in a strict order with the same items are one list). It said: to
    keep the frozen bodies and contracts, having walked CE-9's
    second lemma, CE-11 and CE-12 through them by hand without
    finding a counterexample; to prove that the order of places is a
    strict total order once, with the order of events' clause "`a`
    earlier than `b` gives `a` earlier than `c` or `c` earlier than
    `b`", which its transitivity and `applied_edit`'s replacing step
    both need; never to cast an `int` place to `usize` in a lemma
    over a `Seq`; to have helper lemmas return their witnesses; to
    carry two ghost sequences through `reaction_row`'s second pass;
    to chain a group's first place through the first place of its
    key for the order of groups; for CE-12, to compare the
    reactions' timestamps and IDs, since two lists' places differ
    where a list holds a reaction twice; to take `members`' count of
    distinct places below a bound; to prove the row's lemmas through
    small private lemmas, against the rlimit CE-11's empty lemma had
    spent; to run the baseline and an early gate in the crate; and
    to land the proof in one commit. All of it was taken up but the
    cast: `spec_places`, `lemma_row_built` and the first loop's
    invariant of `reaction_row` cast a place below `reactions.len()`
    to `usize`, with `reactions.len() <= usize::MAX` in the private
    lemma's `requires`, the wording the companion gives for such a
    cast. The second call came after the proof commit. It found
    nothing to change in the proof, agreed that the cast is sound as
    bounded, and asked for corrections to this entry, which a second
    commit made: this line, which had given one call; "all of it was
    taken up", which the cast contradicts; the heaviest lemma's
    rlimit, which this entry gave from the more favourable of two
    runs; three runs of the copy that Effort left out; and what the
    trim did not try.

- **Size**: 202 exec lines and 590 proof lines (150 spec, 440 proof, of
  which 344 are the seventeen lemmas' statements), ratio 2.9, in the new
  `custom_event.rs`. No proof body is written. Counted by a script over
  the formatted source, written again to the definition the first entry
  of 2026-11-29 gives; on the frozen `members.rs` it gives 99, 61 and
  148 where that entry gives 98, 61 and 149. `fmt.rs` gained the `Debug`
  impls of the five types, which print the flags a rule reads, a
  timestamp and counts, and an event ID's length and never its bytes.
  The shell tests are a file of their own in `kyubi-feature-api`.

  The proof added 1,527 proof lines and one exec line (two added, one
  taken out), non-blank lines that are not comments, counted from the
  diff against the records commit by a script, as in the batch's other
  entries, and 95 lines of comments. The proof lines are the loops'
  invariants, proof blocks and ghost sequences, the bodies of the
  thirteen lemmas, and 44 private items: 33 lemmas and 11 specification
  functions. With the specifier's figures the module is now 203 exec
  lines and about 2,117 proof lines, ratio about 10.4; the two counts
  were made by different scripts.

- **Effort**: one session, from about 16:58 UTC to the frozen-spec
  commit, whose time the history gives. Reading (the brief's documents,
  the design's passage, the specification's two sections at v1.19 and
  matrix-sdk-ui's aggregation code) until 17:05; the advisor's first
  call; the module drafted outside the crate from 17:06, with the
  release's `verus` binary and the API-safety check on a root file that
  holds it alone (4 to 20 s a run), while the baseline `just quick` ran
  on the untouched tree (3,521 verified and 0 errors in `kyubi-core`).
  Six runs of the draft: the first stopped at the API-safety check (an
  index into a `Vec`), the second at a quantifier with no trigger, the
  third was well formed (13 verified, 26 errors, with the rlimit spent
  on one lemma's empty body), the fourth and fifth, after the maps of
  CE-6 and CE-12 and a lemma added to CE-7, gave 13 and 27, and the
  sixth, after the probe and the second lemma of CE-9, 13 and 28. The
  shell tests were written next and ran against the module's bodies in a
  scratch crate at 17:23; six mutations of the bodies took until 17:27.
  The probe of the lemmas (Spec review) took fourteen runs from 17:29 to
  17:38, seven of the whole module and seven focused. The documents
  followed. In the crate, `just quick` in this worktree's own build
  directory passed md-check, skills-check, reuse, fmt-check and clippy
  on both workspaces with warnings denied, and stopped at the gate on
  `kyubi-core` as intended: 3,534 verified and 28 errors, where the
  untouched tree gave 3,521 and 0. The 28 are the seven functions and
  thirteen lemmas above with each failing loop counted apart, in 40
  diagnostics: 31 postconditions, 6 index bounds and 3 preconditions of
  private calls, every one in `custom_event.rs`. The run's notes are all
  of an index that the function's `requires` or an earlier clause of the
  same `ensures` bounds, none of a cast. The stages it did not reach
  were run after it in the same directory: the gate on `kyubi-socks`
  (124 verified, 0 errors) and the plain builds of both verified crates
  passed. It ran three times with the same result; after the last, one
  sentence of this entry changed, and the Markdown checks ran again.
  After the commit, rustdoc on `kyubi-core` with warnings denied, which
  CI's lint job runs and `just quick` does not, passed in the same
  directory. No gate run reports a spent rlimit: each of the thirteen
  open lemmas fails on postconditions. Under `--expand-errors` the empty
  lemma of CE-11 spent it, after about 50 s. The frozen-spec commit's
  message says fifteen lemmas, and counts the mutations against fifteen
  tests; this entry is right.

  The proof took one session, from about 18:44 UTC, when the brief
  arrived, to the proof commit, whose time the history gives; times
  below are of the run logs. Reading (the brief, the agent definition,
  the skill and its companion, section 39 and the frozen module) and the
  fast-forward until 18:49, when a run of the release's `verus` binary
  on a copy of the module outside the repository gave 13 verified and 28
  errors in 6 s; `just quick` on the untouched tree, from 18:55 to
  19:00, reproduced the frozen-spec gate (3,534 verified, 28 errors).
  The proofs were drafted in the copy, 6 to 15 s a run: the edit half
  verified at the second run (18:58; the first stopped at a type error),
  the row's exec bodies at the fifth (19:03; the fourth was a probe on a
  second copy, Unsupported features met), and every function and lemma
  at the twelfth (19:14, 74 verified and 0 errors; two of the twelve
  were focused on one lemma). Between them the gate on `kyubi-core` in
  the crate, from 19:04 to 19:07, gave 3,564 verified and 8 errors, the
  eight lemmas still open, as the copy did. One more run followed with
  two triggers written out. `just quick` on that version passed from
  19:18 to 19:25: 3,595 verified and 0 errors in `kyubi-core`, 124 and 0
  in `kyubi-socks`, clippy on both workspaces with warnings denied, and
  the plain builds of both verified crates. The trim ran meanwhile on
  the copy, in five scripted passes and 55 runs from 19:18 to 19:41. The
  first took out every statement that is an assertion or a lemma call,
  298 of them, and put back, one function at a time, those a run showed
  its function needed: 180 went, in 40 runs. The others took out what
  the first had emptied: `if` blocks, `else` arms and branches with
  nothing left in them, and bindings no line read any more. Of 35, then
  19, 6 and 3 candidates, 33, 12, 6 and 2 went, in 4, 5, 2 and 4 runs.
  Five kept lemma calls whose result no line read became plain calls,
  and the four bindings kept only for the terms they name got three
  comments that say what each brings in. No pass tried the
  `broadcast use` lines, the loops' invariants, the `assert forall`
  statements or the ghost sequences, so the `broadcast use` lines at the
  start of `placed` and `group_of`, which by the finding above do not
  reach the loops, were left in untested. Three more runs of the copy
  came outside the passes: after the third pass and the edits to its
  bindings, one plain (19:34, 74 verified and 0 errors) and one timed
  (19:37), and one timed after the last two passes (19:42). The trimmed
  module verifies in 5.3 s in the copy in the last of them (74 verified,
  0 errors). Its heaviest function,
  `lemma_ce9_a_later_reaction_moves_nothing`, took 2.5 million rlimit
  units in that run and 7.8 million (3.9 s) in the timed run before it,
  with its body the same in both and 21 lines of the module changed
  elsewhere; `lemma_group_values` came next, at 0.9 and 1.1 million.
  `just quick` on the trimmed version, from 19:45 to 19:49, gave 3,595
  verified and 0 errors in `kyubi-core` and passed every stage. The
  3,595 are the 3,562 items of the frozen-spec gate (3,534 verified and
  28 failing, each loop counted apart from its function) and the 33 new
  lemmas.

- **Human help**: none.

- **Unsupported features met**: none new. An index into a `Vec` fails
  the API-safety check (the companion's gotcha 9), so `reaction_row`
  reads its places through `as_slice`, and the frozen body builds each
  group whole and pushes it. `matches` followed by `&&` takes an
  implication to its right into the conjunction (Notes).

  The proof met two. A `broadcast use` at the start of an exec
  function's body did not reach a loop's body: `placed` and `group_of`
  failed on `contains` after `push` with `lemma_seq_contains_after_push`
  brought in that way. The same line at the start of a `proof` block at
  the end of the loop's body reached it, and so did a module-level one
  in a probe on a second copy, not kept because it reaches every
  function of the module. And a `map_values`'s length was not read off
  two mapped sequences said to be equal: `one.len() == other.len()`
  failed after
  `spec_first_values(held, one) == spec_first_values(again, other)`
  until each side's length was asserted against its source list.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person. What the specifier checked
  the specification against:
  - the Matrix specification at v1.19, read in its source at the `v1.19`
    tag (`content/client-server-api/modules/event_replacements.md` and
    `event_annotations.md`): the six conditions of a valid replacement,
    the order of replacements by `origin_server_ts` and then event ID,
    what a redaction does to an edit and to the original, "should" for
    an edit of an encrypted event, and the four rules for counting
    annotations;
  - matrix-sdk-ui 0.20.0 and matrix-sdk-common 0.20.0 in the cargo
    registry, for what the SDK does with the events it aggregates
    itself: `resolve_edits` and `edit_item`
    (`timeline/controller/aggregations.rs`),
    `check_validity_of_replacement_events` (`edit_validation.rs`) and
    `ReactionsByKeyBySender` (`timeline/event_item/mod.rs`). The section
    says where it departs from them and why;
  - section 31's reading of a relation-only event (RN-5), which this
    section leaves as it is: an edit is hidden as a row of its own
    whether or not it is valid here;
  - that each failing obligation is the body's: Verus reported
    postconditions, index bounds and preconditions of private calls, and
    nothing about a specification;
  - rules written apart, in `kyubi-feature-api`'s
    `tests/it/custom_event.rs` (fifteen tests): for the edit, a filter
    by validity and the greatest by a key of arrival, timestamp and ID
    bytes; for the row, a sort by that key, a map of each user's first
    reaction under a key, and a grouping. They ran against the module's
    bodies in a scratch crate that depends on `kyubi-core` alone. Six
    mutations of the bodies (a tie the other way, the encryption
    condition dropped, the key left out of a user's count, the ID order
    reversed, a pending reaction of another user counted, `mine` set for
    the wrong user) each failed two to four of the fourteen tests there
    were then; the fifteenth, of CE-9's second lemma, was written after
    them. CI is the first to run them in `kyubi-feature-api`
    ([D72](architecture.md#decision-records));
  - a probe of the lemmas, in a copy of the module outside the
    repository that was not kept and is not passed to the prover: with
    proof bodies written for them, Verus proved the lemmas of CE-1 to
    CE-8 and CE-10 and `lemma_ce9_the_earliest_first`, with one clause
    of CE-8 assumed (that a group holds no more places than there are
    reactions). The lemmas of CE-11 and CE-12 and
    `lemma_ce9_a_later_reaction_moves_nothing` were not tried, and no
    exec body was: that they hold rests on the tests above, which check
    CE-9's second lemma over every list of up to two reactions and 1,500
    longer ones with every kind of reaction added, and CE-12 over
    arrangements, reversals and doublings of the lists it speaks of, and
    on the specifier's reading: `spec_earlier` is a strict weak order,
    `spec_reaction_before` breaks its ties by place and so is a strict
    total order of the places, and a row is the standing places grouped
    by key in that order.

  The probe changed the specification once, before it was frozen: the
  draft's lemma of CE-6 stated
  `one matches Some(p) && other matches Some(q) ==> ..`, which Verus
  reads as "`one` is `Some`, and ..", false whenever no edit applies. It
  is now `one matches Some(p) ==> (other matches Some(q) ==> ..)`. Three
  more changes came from the review before the freeze: the two lemmas
  about the order given (CE-6, CE-12) take their "same items" hypothesis
  as two maps, since the pair of nested quantifiers first written
  looped; the lemma for a counted reaction's place also states which
  copy stands where the order does not tell two apart; and CE-9 gained
  its second lemma, so that "a later reaction moves no group", which the
  reading of the order rests on, is stated and not only said.

  The readings are in section 39, and two questions put them to the
  owner: [Q223](open-questions.md#for-the-user) (the specification's
  order of edits against matrix-sdk-ui's, the encryption condition, an
  edit that cannot be decrypted, an edit still on its way) and
  [Q224](open-questions.md#for-the-user) (a row ordered by its earliest
  reactions and not by count, whether the SDK's own rows take the same
  order, what a row counts).

  The proof changed nothing in the specification and needed no review of
  it: every frozen statement went through as written. The clause the
  probe had assumed, that a group holds no more places than there are
  reactions, is proved in `lemma_ce8_one_count_for_a_user_and_key` by
  the count of distinct places below a bound that `members` uses. The
  proof shows what the specifier's reading said: `spec_earlier` is a
  strict weak order (`lemma_ce4_the_order_of_events`),
  `spec_reaction_before` a strict total order of the places, and a row
  the standing places grouped by key in that order. CE-11 and CE-12 rest
  on one private lemma, that two lists strictly ordered by a relation in
  which nothing comes before what comes before it, holding the same
  items, are one list, taken over places for CE-11 and CE-9's second
  lemma and over timestamps and IDs for CE-12.

- **Upgrade breakage**: none.

- **Left unverified**: the aggregation service's keeping of events, its
  conversions and its reading of the send queue, which are I/O and
  conversion at the boundary and are not built; the parsing of a
  relation and of `m.new_content` (EX-5). Section 39's **Not proved**
  lists what the functions take on trust.

- **Notes**: The two halves are functions of everything the service
  holds, not steps of a state, as `tally` is: a fold would need a rule
  for when it is stepped, and a batch gets "a redaction before its edit"
  and "an edit before its original" for free. The answers name places,
  which are good for the list given and no longer; the section says so
  and walks a failed send and a late redaction through it. Whether
  matrix-sdk-ui fills the reactions of a custom item is still Q49; the
  source suggests it does (features-and-mscs.md), in which case
  `reaction_row` is asked only if the owner wants the core's order for
  every row (Q224).

  The proof's commit holds the proof and its records alone. With it the
  gate on `kyubi-core` gives 3,595 verified and 0 errors, where the
  frozen-spec commit gave 3,534 and 28; nothing calls the module yet, so
  the shell's part of the TODO item stays open.

### 2026-12-12, kyubi-ctl's decisions (fixture login's matches), verified

- **Component and properties**:
  [35. kyubi-ctl's decisions](verification.md#35-kyubi-ctls-decisions),
  in `kyubi-core::ctl`. This entry continues the entries "kyubi-ctl's
  decisions" and "kyubi-ctl's decisions (the panel a ref names)".
  Attempted, both new: CT-13 and CT-14, the two comparisons
  `fixture login` kept in the shell when it learnt to find a user's
  account again ([TODO.md](../TODO.md), "`kyubi-ctl fixture login`'s
  matches").
  - CT-13 is `login_known` over a snapshot's accounts as `LoginSeen`
    (`acct-id` and state) and the `acct-id` an earlier login recorded,
    with `spec_login_known`, `spec_login_among` and `spec_login_kept`;
    `lemma_ct13_the_account_an_earlier_login_made` and
    `lemma_ct13_cases`.
  - CT-14 is `login_made` over the accounts and the number of accounts
    listed before the request, with `spec_login_made`;
    `lemma_ct14_the_account_a_login_made` and `lemma_ct14_cases`.

  No existing specification changed, and `AccountSeen` is as it was.

  Proved at the frozen-spec commit, without a hint: the two lemmas of
  CT-14, whose rule has no recursion. Not proved, left to the
  verus-prover, each failing on postconditions alone: `login_known` and
  `login_made`, whose bodies are stubs that answer none
  ([D77](architecture.md#decision-records)), and the two lemmas of
  CT-13, which need an induction over the list. So neither property
  holds of its function yet.

  Proved by the verus-prover the same day, on top of the frozen spec and
  without changing it (M6 task 2A): `login_known`, `login_made` and the
  two lemmas of CT-13, so CT-13 and CT-14 are proved. Not proved: none.
  The proof adds the private `login_kept`, which compares one listed
  account with the record and states `spec_login_kept`, and the private
  `lemma_ct13_kept_among_the_first`, the induction over the first `n`
  accounts that `login_known` and the first lemma of CT-13 call. The
  lemmas of CT-14 verify as committed.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)), in a T3 Code child task
    (Claude Code harness) in a git worktree of its own: milestone M6,
    task 1B, the first of its three specifications. The session was a
    delegated task told to read the agent definition and follow it, not
    one started from that definition, so the definition's effort (xhigh)
    did not apply: the harness ran it with a reasoning-effort setting of
    80. No switch of model. The harness's advisor tool was called once
    before anything was written, after the reading. It said: to take
    the three specifications in the order of this one, the members'
    and the layout's, the layout's being the only one that can grow;
    to run `just quick` on the untouched tree first and hold every
    later run against its count; that every stub must fail the gate,
    and a contract whose stub verifies is too weak; to try the stubs
    under clippy with warnings denied, since a stub leaves its
    arguments unread; to record the harness's effort and not the
    definition's; and to open a `TODO.md` item for the independent
    test without writing it. Of this one it said: a type of its own
    beside `AccountSeen`, which has no `id`; places as answers, as
    `find_panel` gives them; the states' names written out as bytes
    in the cases; and a rule for when `fixture login` asks, walked
    through with a count that is stale. All of it was taken up.
  - Proof: claude-opus-5-5, as the verus-prover
    ([D71](architecture.md#decision-records)), in a T3 Code child task
    (Claude Code harness) in a git worktree of its own: milestone M6,
    task 2A, on top of task 1B's three frozen-spec commits, brought in
    by a rebase because the worktree's branch had moved. The session was
    a delegated task told to read the agent definition and follow it,
    not one started from that definition, so the definition's effort
    (xhigh) did not apply: the harness ran it with a reasoning-effort
    setting of 40. No switch of model, and no escalation to the
    specifier: every frozen statement was proved as written. The
    harness's advisor tool (claude-fable-5-2) was called twice before
    this entry's commit, and once more before LT-47's (that entry's
    Proof line). The first call came before any proof was written, after
    the reading. Its answer is kept only in encrypted form in the
    session's transcript, and the session's context was compacted before
    this entry was written, so what it said is not recorded here; the
    work that followed it checked the foreign commit the rebase had
    carried and the build directory of the focused runs. The second call
    came after this proof and MB-8's, with the mutants of both half run
    and LT-47's proof drafted in a copy of the tree. Of this entry it
    said: to say that the mutants were applied to the bodies as first
    written, with a `match` where `?` now stands; to take the gate's
    count for this commit from the stages on the committed tree, not
    from the mutant runs' copy; to give the advisor calls' number
    correctly; and to keep the three commits of the task (these proofs,
    the owner's answers, LT-47) apart in the files they share. All of it
    was taken up. The same session proved MB-8 (the next entry).

- **Size**: 23 exec lines and 177 proof lines (45 spec, 132 proof, which
  are the functions' clauses and the lemmas' statements), ratio 7.7: 15
  exec lines in `ctl.rs`, the type and the two stubs, and 8 in `fmt.rs`,
  the type's `Debug`. Counted by a script over the formatted source, as
  the lines the commit adds that are not blank and not comments: a line
  is spec inside a `spec fn`, proof inside a `proof fn` or inside the
  `ensures` of an exec function, and exec otherwise. The script is not
  committed; the two other entries of this task use it.

  The proof added 20 exec lines and 35 proof lines and took out 3 exec
  lines (the stubs' `let _` and one `None`), non-blank lines that are
  not comments, counted from the diff against the frozen-spec commit by
  a script that counts and a hand count that sorts: a line is proof
  inside a `proof fn`, a proof block, a loop's `invariant` and
  `decreases`, or an exec function's `ensures`, and exec otherwise. The
  exec lines are the two bodies and `login_kept`; the proof lines are
  the loop's clauses and proof blocks, `login_kept`'s `ensures`, the two
  lemma bodies and the private lemma. Six lines of comments were added.

- **Effort**: one session, begun at 07:56 UTC, for the three
  specifications of the task; this one was committed at about 09:50 UTC,
  by the commit's time. The time before it holds the reading for all
  three, and about forty minutes in which the baseline ran and nothing
  in the tree was touched. Runs:
  - the baseline, `just quick` on the untouched tree: `kyubi-core` 3,595
    verified and 0 errors, `kyubi-socks` 124 and 0, the gates of
    `kyubi-settings` and `kyubi-media` 0 errors, the scan of public
    functions 0 findings. The harness stopped the run at its time limit
    during the erasure build, which was run on the changed tree instead;
  - one focused run,
    `cargo verus focus -p kyubi-core -- --verify-only-module ctl`: 66
    verified and 4 errors, the four items above, each a postcondition,
    none a well-formedness or type error;
  - one failed run of the stages: clippy with warnings denied refused
    the two stubs for their unread arguments (four `unused_variables`),
    which the build under Verus does not report. The stubs now read
    their arguments in a `let _`;
  - the stages of `just quick` apiece on the tree as committed: the gate
    on `kyubi-core` gave 3,599 verified and 4 errors in about six
    minutes (Notes).

  The proof: one session, begun at 11:20 UTC, for the three proofs of
  task 2A, with the rebase at 11:22 and the reading until the advisor's
  call at 11:24. Times are the logs' and the commits'. Runs:
  - the baseline, focused runs on the tree as rebased: `ctl` 66 verified
    and 4 errors at 11:30, the four items above;
  - the first run with the bodies and lemmas written,
    `cargo verus focus -p kyubi-core -- --verify-only-module ctl`: 73
    verified and 0 errors at 11:40;
  - the trim: without `recorded == Some(id)` in the loop's invariant
    `login_known` failed its postconditions (72 and 1 at 11:45), since a
    loop sees nothing from before it that its invariant does not
    restate, and the clause went back; two hint asserts in
    `lemma_ct13_cases` were not needed and went. 73 and 0 at 12:01;
  - one failed run of the stages at 12:28: clippy with warnings denied
    refused `login_known`'s `match` that returned `None`
    (`clippy::question_mark`, `clippy::manual_let_else`), which the
    build under Verus does not report. It became `let id = recorded?;`,
    which vstd's specification of `Option`'s `?` lets Verus follow: 73
    and 0 at 12:38;
  - the mutants of this entry and the next, in the gate over a copy of
    the tree from 12:20 to 13:50: the copy as proved first (3,615 and 4,
    the four of LT-47's stub), then nine runs of seven to fifteen
    minutes each, the sixth of which did not build and was repeated as
    the ninth (Mutants);
  - the stages of `just quick` apiece on the tree as committed, from
    12:45 to 13:33 (Notes).

  A focused run took about five minutes on a machine shared with other
  agents' builds; Verus's own time was not taken apart from the build's.

- **Exec bugs a failed proof exposed**: none. No body is written.

  The proof: none. Each body verified at its first run.

- **Second statements**:
  - CT-13: the literal clauses of `login_known`'s `ensures` (no record
    finds nothing; the account found has the recorded `acct-id`, is not
    `removed`, and no account listed before it is such a one; none is
    answered for a record only when no listed account is), and
    `lemma_ct13_cases`, seven lists in values with the states' names as
    bytes. `lemma_ct13_the_account_an_earlier_login_made` says the same
    of the specification function, for callers that reason about it.
  - CT-14: the literal clauses of `login_made`'s `ensures` (made exactly
    when the account at the first new place syncs, and the answer is
    that place), and `lemma_ct14_cases`, six lists in values, which
    verifies as committed.

- **Mutants**: planned by the specifier, who ran none, and run by the
  verus-prover on 2026-12-12. Verus rejected all fourteen (results after
  the plan).
  - CT-13, slips in the body: the test of the state without its
    negation, so that a removed account is found; the last match where
    the first is asked; the state not read; `Some(0)` where nothing is
    recorded.
  - CT-13, misreadings, each applied to the body and to
    `spec_login_kept` or `spec_login_among` together:
    - "a removed account still counts" (no test of the state): the
      clause on the state of the account found and the second and third
      case reject it;
    - "the first account of the `acct-id` decides, as the first panel of
      a number does in CT-12", so that a removed entry hides a live one:
      the clause on none and the third case (`removed`, then `syncing`,
      gives place 1) reject it;
    - "found means that it syncs" (only `syncing` counts): the clause on
      none and the first case reject it;
    - "`removed` in any letter case": the clause on the state rejects
      it, the bytes being written out.
  - CT-14, slips in the body: `starting` compared where `syncing` is
    asked; the last place answered; `<=` for `<` in the bound.
  - CT-14, misreadings, each applied to the body and `spec_login_made`
    together:
    - "the new account is the last one listed": the clause that the
      answer is `before` and the fifth case reject it;
    - "the login is made when any account syncs": the first case rejects
      it;
    - "the login is made once the account is listed": the equivalence
      and the second case reject it.

  Run by the verus-prover in the gate on `kyubi-core`, with
  `--no-cheating`, over a copy of the tree. A run held at most one
  mutant per function, so this entry's fourteen and the next entry's
  seven took eight runs, each with the four errors of LT-47's stub
  beside the mutants' own. The mutants were applied to the bodies' first
  form, which tested `recorded` with a `match` where the committed body
  has `?`: the same logic, which clippy refused (Effort). One run did
  not build: the second misreading makes `spec_login_among` a function
  that is not recursive, and the prover's hint in `lemma_ct13_cases`,
  `reveal_with_fuel(spec_login_among, 4)`, needs a recursive one. The
  hint was adapted for that mutant (a `reveal`, and fuel on the misread
  search) and the run repeated. Verus reports at most a few errors in a
  function (`--multiple-errors`, 2 by default), so the places named
  below are those a run reported, and a clause not named may fail too.
  Where each was rejected:
  - CT-13's slips: the state test without its negation, and the state
    not read, at the `ensures` of `login_kept`, the prover's helper,
    which states `spec_login_kept`; the frozen clause on the state of
    the account found excludes both. The last match, at the clause that
    names the specification and the clause on the account found.
    `Some(0)` with nothing recorded, at the clause that names the
    specification and the clause that nothing recorded finds nothing;
  - CT-13's misreadings: "a removed account still counts" at the clause
    on the account found, `lemma_ct13_the_account_an_earlier_login_made`
    and the second and third case; "the first account of the `acct-id`
    decides" at the clause on none, that lemma and the third case;
    "found means that it syncs" at the clauses on the account found and
    on none, that lemma and the first and sixth case; "`removed` in any
    letter case" at the clauses on the account found and on none and
    that lemma;
  - CT-14's slips: `starting` for `syncing` at both clauses that name
    the specification; the last place at the clause that names it and
    the clause that the answer is `before`; `<=` for `<` at the index
    `accounts[before]`, which Verus refuses as possibly out of bounds;
  - CT-14's misreadings: "the last one listed" at the equivalence, the
    clause on `before`, `lemma_ct14_the_account_a_login_made` and the
    fifth case; "any account syncs" at the equivalence, that lemma and
    the first and second case; "listed is made" at the equivalence, that
    lemma and the second and fifth case.

  No mutant survived, so none goes back to the specifier.

- **Second check**: the row "kyubi-ctl's decisions" of
  [Property tests in the shell](verification.md#property-tests-in-the-shell),
  `kyubi-ctl`'s `tests/decisions.rs`, does not cover CT-13 and CT-14. It
  is an open item of [TODO.md](../TODO.md), to be written with
  `fixture login`'s call (plan task 3C) and by neither Verus role. Until
  it exists the two properties are verified against an unchecked
  specification.

- **Human help**: none.

- **Unsupported features met**: none.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person; the component is not on the
  high-stakes list. What the specifier checked the specification
  against:
  - the design's sentence on a second login, "finds it by the snapshot's
    account `id` (protocol 17) and only waits until it syncs"
    ([testing-and-automation.md](testing-and-automation.md#test-account-control)),
    and TODO.md's item, which adds "in a state other than `removed`";
  - `fixture_login` in `kyubi-ctl`, the code these functions replace.
    **It was read before the properties were written**, against the
    specifier's rule: TODO.md's item restates its two comparisons, and
    the agent read the function while finding out what the item meant.
    The properties are therefore not independent of the code. They do
    not differ from it in any answer: it takes the first listed account
    whose `id` is the recorded one and whose state is not `removed`, and
    the account at the old count when its state is `syncing`. They
    differ in form: a place is answered and not the account, and the
    accounts are passed as `LoginSeen`;
  - how the app lists accounts, for CT-14's place: `kyubi-ui`'s snapshot
    numbers the accounts by their place in the order added and writes
    `removed` for a removed one without taking it out, and its removal
    test expects the list `(1, removed), (2, syncing)`;
  - the cases by hand, and for CT-14 by Verus, which proves its six
    cases from `spec_login_made` as committed. CT-13's seven do not
    verify without the induction, so nothing but reading has checked
    `spec_login_among` yet.

- **Upgrade breakage**: none yet.

- **Left unverified**: the caller. `fixture_login` reads the record's
  file, polls the snapshot and keeps its timeouts, which are I/O and
  orchestration; until it asks these functions (plan task 3C) its own
  comparisons decide.

- **Notes**: the frozen-spec commit fails `just verify` on purpose. The
  gate on `kyubi-core` gives 3,599 verified and 4 errors, where the tree
  before gave 3,595 and 0: the four items above and nothing else. The
  other stages passed on the committed tree: `md-check`, `skills-check`,
  `reuse`, `fmt-check`, clippy on both workspaces with warnings denied,
  the gates of `kyubi-socks` (124 verified), `kyubi-settings` and
  `kyubi-media`, the scan of public functions and the erasure build. A
  refused or failed login never puts an account in `syncing` at the new
  place, so `login_made` cannot tell a login that failed from one under
  way; `fixture login`'s timeout does.

  The proof's commit holds the proofs of this entry and the next, with
  their records. With it the gate on `kyubi-core` gives 3,615 verified
  and 4 errors, where the three frozen-spec commits gave 3,601 and 12;
  none is in `ctl` or `members`: the four are the items of LT-47's
  frozen stub (the third entry below), which a later commit of the same
  task proves. The other stages passed on the tree committed:
  `md-check`, `skills-check`, `reuse`, `fmt-check`, clippy on both
  workspaces with warnings denied, the gates of `kyubi-socks` (124
  verified), `kyubi-settings` and `kyubi-media`, the scan of public
  functions and the erasure build.

### 2026-12-12, Member order and filter (the selection after a list change), verified

- **Component and properties**:
  [38. Member order and filter](verification.md#38-member-order-and-filter),
  in `kyubi-core::members`. This entry continues the entry "Member order
  and filter". Attempted, new: MB-8, where the members view's selection
  is once its list has changed, which the section had left to the shell
  ([TODO.md](../TODO.md), "The members view's selection when its list
  changes"). It is `selection_after` over the keys listed now and the
  selected key, with `spec_selection_after` and `spec_key_place`;
  `lemma_mb8_the_selection_stays_on_its_member`,
  `lemma_mb8_the_selection_follows_its_member` and `lemma_mb8_cases`.
  **It specifies the reading the design states and the view built**,
  that the selection is dropped when its member is no longer listed;
  whether a neighbour or the first member is wanted instead is
  [Q250](open-questions.md#for-the-user).

  No existing specification changed: `member_order` and MB-1 to MB-7 are
  as they were.

  Nothing of it is proved at the frozen-spec commit. Left to the
  verus-prover, each failing on postconditions alone: `selection_after`,
  whose body is a stub that answers none
  ([D77](architecture.md#decision-records)), and the three lemmas, which
  need an induction over the list. So the property does not hold of its
  function yet.

  Proved by the verus-prover the same day, on top of the frozen spec and
  without changing it (M6 task 2A): `selection_after` and the three
  lemmas, so MB-8 is proved. Not proved: none. The proof adds two
  private lemmas: `lemma_mb8_key_place_among_the_first`, the induction
  over the first `n` members, and `lemma_mb8_the_only_place`, that a key
  one place holds and no other is found there, which the relational
  lemma applies to the list before the change and to the list without
  the other member.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)); harness, effort and
    advisor call as in this task's first entry, "kyubi-ctl's decisions
    (fixture login's matches)". The advisor said of this one: to freeze
    "nothing is selected" unless a document outranks the sentence in
    ui-and-keyboard.md, and none was found; to leave the list drawn
    before the change out of the arguments and say so, as the section
    did for the member's key; to ask one question for the timeline
    list's rule; and to rewrite the sentence of the section's "Not
    proved" that left the selection to the view. All of it was taken up.
  - Proof: claude-opus-5-5, as the verus-prover
    ([D71](architecture.md#decision-records)); harness, effort and
    advisor calls as in the proof of the entry before, "kyubi-ctl's
    decisions (fixture login's matches)", whose second call's points on
    the mutants and the gate's count hold for this entry too. No switch
    of model, and no escalation to the specifier.

- **Size**: 5 exec lines and 71 proof lines (22 spec, 49 proof), ratio
  14.2, all in `members.rs`; the exec lines are the function's signature
  and its stub. Counted by the script of this task's first entry.

  The proof added 9 exec lines and 74 proof lines and took out 1 exec
  line (the stub's `let _`), counted as in the proof of the entry
  before. The exec lines are the body; the proof lines are the loop's
  clauses and proof blocks, the three lemma bodies (31 of them the
  relational lemma's) and the two private lemmas. Eight lines of
  comments were added.

- **Effort**: the session of this task's first entry; this specification
  was committed at about 10:20 UTC, about 30 minutes after the first, by
  the commits' times, most of them the stages' running time: the code
  and the section were drafted while the first entry's stages ran. Runs:
  one focused run,
  `cargo verus focus -p kyubi-core -- --verify-only-module members`: 31
  verified and 4 errors, the four items above, each on postconditions,
  none a well-formedness or type error; and the stages of `just quick`
  apiece on the tree as committed (Notes).

  The proof: the session of the entry before, whose times these are.
  Runs,
  `cargo verus focus -p kyubi-core -- --verify-only-module members`:
  - the baseline on the tree as rebased: 31 verified and 4 errors at
    11:33, the four items above;
  - the first run with the body and lemmas written: 38 verified and 0
    errors at 11:36;
  - the trim: without `selected == Some(key)` in the loop's invariant
    `selection_after` failed its postconditions (37 and 1 at 11:53), as
    `login_known` did, and the clause went back; three hint asserts in
    the relational lemma were not needed and went. A run at 12:02 was
    answered from the build cache without verifying, since the sources
    were those of a run that had passed; the file was touched and the
    next run gave 38 and 0 at 12:08;
  - the clippy refusal of the entry before, for the same `match`, which
    became `let key = selected?;`: 38 and 0 at 12:44;
  - the mutants, in the runs of the entry before (Mutants);
  - the stages of `just quick` apiece on the tree as committed (Notes).

- **Exec bugs a failed proof exposed**: none. No body is written.

  The proof: none. The body verified at its first run.

- **Second statements**: MB-8: the literal clauses of
  `selection_after`'s `ensures` (nothing selected stays nothing
  selected; the place answered holds the selected key and no place
  before it does; none is answered only when no place holds it);
  `lemma_mb8_the_selection_follows_its_member`, relational, over a list
  without a key twice (taking out a member before the selected one moves
  the selection up one place, one after it leaves it, the selected one
  drops it, and putting a member back gives the place it had); and
  `lemma_mb8_cases`, seven lists in values.
  `lemma_mb8_the_selection_stays_on_its_member` says the literal clauses
  of the specification function.

- **Mutants**: planned by the specifier, who ran none, and run by the
  verus-prover on 2026-12-12. Verus rejected all seven (results after
  the plan).
  - Slips in the body: the last place of the key where the first is
    asked; the place after the one found; the last member left out of
    the search; `Some(0)` for an empty selection.
  - Misreadings, each applied to the body and `spec_selection_after` or
    `spec_key_place` together:
    - "dropped means the first member is selected", as NV-4 brings a
      missing selection into the list: the clause that the place
      answered holds the selected key and the fourth case reject it;
    - "nothing selected selects the first member once the list has one":
      the clause on an empty selection and the fifth case reject it;
    - "the selection keeps its place, not its member" (the old index,
      brought into range): the clause that the place holds the selected
      key and the second and third case reject it;
    - "the neighbour by the old order is selected", the timeline list's
      rule: it cannot be written without the list drawn before, so it is
      a change of the signature and not a mutant; Q250 asks.

  Run by the verus-prover in the runs of the entry before, applied to
  the body's first form, with a `match` where the committed body has
  `?`. Where each was rejected:
  - the slips: the last place, and the place after the one found, at the
    clause that names the specification and the clause that the place
    holds the selected key; the last member left out, at the clause that
    names the specification for none, and at the loop's `at + 1`, which
    Verus refuses as a possible overflow; `Some(0)` for an empty
    selection, at the clause that names the specification and the clause
    that nothing selected selects nothing;
  - the misreadings: "dropped means the first member is selected" at the
    clause that the place holds the selected key, both clauses of
    `lemma_mb8_the_selection_stays_on_its_member`,
    `lemma_mb8_the_selection_follows_its_member` and the fourth case;
    "nothing selected selects the first member" at the clauses on an
    empty selection and on the place, the first lemma's clauses on an
    empty selection and on the place, and the fifth case; "the selection
    keeps its place" (written with the key read as the old index, which
    the signature does not pass) at the clause on the place, both
    clauses of the first lemma, the second lemma and the first and
    second case, and also at the `ensures` of
    `lemma_mb8_the_only_place`, the prover's helper.

  No mutant survived, so none goes back to the specifier.

- **Second check**: the row "Member order and filter" of
  [Property tests in the shell](verification.md#property-tests-in-the-shell),
  `kyubi-ui`'s `member_order_tests`, does not cover MB-8. It is an open
  item of [TODO.md](../TODO.md), to be written with the view's call
  (plan task 3C) and by neither Verus role. Until it exists the property
  is verified against an unchecked specification.

- **Human help**: none.

- **Unsupported features met**: none.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person; the component is not on the
  high-stakes list. What the specifier checked the specification
  against:
  - the design's sentence, "the selection stays on its member while the
    list changes and is dropped when the member is no longer listed"
    ([ui-and-keyboard.md](ui-and-keyboard.md#views)), and TODO.md's
    item, which left the choice among none, a neighbour and the first to
    the specifier;
  - NV-1 to NV-5 of `move_selection`: the place answered is its
    `current`, and after a drop NV-5 gives the first member for a step
    down and the last for a step up;
  - TL-8 to TL-10 of the timeline list, whose `selection_after` moves a
    selection off a row that is gone; the members view's sentence says
    "dropped", so the rule was not carried over;
  - the members view in `kyubi-ui`, read while orienting and before the
    property was written: it holds the selected member's key, drops it
    after a new list when the key is not among the members shown, and
    looks the key's place up before each step. The property does not
    differ from it in any answer;
  - the cases and the relational lemma by hand: each of the seven lists
    unfolds to the answer written, and the relational lemma holds
    because a list without a key twice holds the selected key at one
    place only. Verus has checked none of it yet, so nothing but reading
    has checked `spec_key_place`.

- **Upgrade breakage**: none yet.

- **Left unverified**: the caller. The members view passes the keys the
  account's actor interned, draws the selection and steps it; until it
  asks (plan task 3C) its own search decides.

- **Notes**: the frozen-spec commit fails `just verify` on purpose. The
  gate on `kyubi-core` gives 3,600 verified and 8 errors, where the
  commit before gave 3,599 and 4: the four items above and the four that
  commit leaves open, and nothing else. The other stages passed on the
  committed tree, as in this task's first entry.

  The proof is in the commit of the entry before, whose Notes give the
  gate and the stages. The owner confirmed the reading the same day
  ([Q250](open-questions.md#for-the-user)): nothing is selected when the
  selected member is no longer listed, and a selection a filter dropped
  does not come back.

### 2026-12-12, Workspace and layout tree (an open that leaves focus), verified

- **Component and properties**:
  [1. Workspace and layout tree](verification.md#1-workspace-and-layout-tree),
  in `kyubi-core::layout`, the new submodule `layout::background`. This
  entry continues the component's earlier entries, the last of them
  "Workspace and layout tree (profiles hold accounts)" (LT-44 to LT-46).
  Attempted, new: LT-47, an open that leaves focus where it is, for a
  panel the app opens without the user's action ([TODO.md](../TODO.md),
  "An open that leaves focus where it is"). It is
  `Layout::open_background` over the facts, the registry's rows and the
  window's profile, with `background_plan` (the decision),
  `background_tab`, `background_replaced` and `background_contract`, the
  type `BackgroundError`, and three lemmas:
  `lemma_lt47_a_background_panel_lands_in_the_centre`,
  `lemma_lt47_a_repeated_background_open_makes_nothing` and
  `lemma_lt47_a_background_open_keeps_a_window_to_its_profile`. The
  readings it rests on are [Q251](open-questions.md#for-the-user).

  No existing specification changed: `open`, `open_within` and every
  other edit are as they were, and LT-47 is a separate edit, not an
  `OpenKind`.

  Nothing of it is proved at the frozen-spec commit. Left to the
  verus-prover, each failing on postconditions alone: `open_background`,
  whose body is a stub that refuses with `OtherProfile` and changes
  nothing ([D77](architecture.md#decision-records)), and the three
  lemmas. So the property does not hold of its function yet.

  Proved by the verus-prover the same day, on top of the frozen spec and
  without changing it (M6 task 2A), after the owner confirmed the
  readings: `open_background` and the three lemmas, so LT-47 is proved.
  Not proved: none. The body adds a tab with the arena's `add_panel`,
  after the tab the group shows and without activating it, or takes the
  start panel's place with `replace_panel` and repairs the links with
  `fix_links`, and commits an edit that makes one panel; it does not use
  LT-3's `insert` (Notes). The proof adds the private specification
  function `background_made`, the arrangement the plan makes, and nine
  private lemmas: `lemma_edge_leaf_is_a_group`,
  `lemma_least_showing_exists`, `lemma_found_none`, `lemma_found_alone`,
  `lemma_background_records`, `lemma_background_made_wf`,
  `lemma_background_keeps_focus`, `lemma_background_made_post` and
  `lemma_one_undo_step`. One change outside the module: in `profile.rs`
  the private `lemma_jumps_after_names` became `pub(crate)`, so that the
  third lemma can call it; its statement and proof are as they were.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)); harness and effort as in
    this task's first entry, "kyubi-ctl's decisions (fixture login's
    matches)". The advisor was called twice. The first call is that
    entry's; of this specification it said that it is the only one of
    the three that can grow, and so comes last. The second call was made
    with this specification in the tree and not yet committed, after the
    task's two other commits. It said:
    - that the landing group was stated once only when focus is in a
      dock: the literal clauses fixed "a group of the centre" and "the
      focused group when focus is in the centre", so a reading that took
      the centre's first group, made in the plan and the body together,
      would have passed. The clauses now name the group, by
      `default_group` and by the focus history;
    - that the links' frame was one-sided: "no link is made" alone lets
      a reading that clears links pass. The clauses now say that none is
      dropped where no start panel left, and where one left only a link
      that is no longer sound;
    - to let clippy report on the first stub that takes `&mut self`
      before the gate ran: it refused the stub (Effort);
    - to mark the property as awaiting the owner, since Q251's readings
      are the specifier's and the shell's call would turn them into
      behaviour, and to lead the question with the refusal of a focused
      start panel;
    - to record this call here.

    All of it was taken up, with one correction. The call took a new
    window to begin with its start panel focused, so that the refusal
    would be the first thing a user meets. `Workspace::new` and
    `move_post` say otherwise: the default layout moves the room list to
    the left dock, a move focuses its destination, and the centre's
    fresh start panel is not focused. So in a new window the open
    replaces the start panel, and the refusal is met only once the user
    has moved focus onto the start panel. The texts were first written
    with the call's claim and corrected before the commit.

    The specifier had itself added the clause on the new tab's place a
    little earlier, on reading its own planned mutants: "the new tab
    goes last" would have passed too.

  - Proof: claude-opus-5-5, as the verus-prover
    ([D71](architecture.md#decision-records)), in the session of this
    task's first entry, whose Proof line gives the harness, the
    reasoning-effort setting of 40 and the advisor's calls; begun once
    the owner's answer to Q251 had reached the session. No switch of
    model, and no escalation to the specifier: every frozen statement
    was proved as written. The advisor's second call came with this
    proof drafted in a copy of the tree, and gave for it the rule by
    which the misreadings below were judged: an error in one of the
    prover's helper lemmas counts as a rejection only where the failing
    conjunct, shown with `--expand-errors`, is a copy of a frozen
    clause; an error at the body's assertion of the arrangement made, or
    in the lemma of its well-formedness, means that the mutant was not
    carried into the proof, and it is repaired and run again. It was
    taken up. A third call came with this entry's files written and
    checked, before the commit. It said:
    - that the misreading "the centre's first group" was not shown
      rejected: its runs failed the equivalences on `NoPlace` and
      `Exhausted` in the direction that needs the first lemma, which the
      mutant's body did not call before its refusals, and the helpers'
      hints failed before the copy of `g == default_group(m)` was
      reached. The hints were carried into the mutant and the run
      repeated (Mutants);
    - that Verus reports at most a few errors in a function, so a clause
      of such a function is not shown to pass by its absence. Two such
      claims, here and in MB-8's entry, were taken out;
    - to scope the first entry's count of advisor calls, to say in the
      commit message how the formatting was run, and, after the commit,
      to check with `git range-diff` that the rebase leaves the
      frozen-spec commits as they are, and to run every stage again.

    All of it was taken up.

- **Size**: 57 exec lines and 262 proof lines (94 spec, 168 proof),
  ratio 4.6: 40 exec lines in `background.rs` (the imports, the error
  type, the signature and the stub), 2 in `layout.rs` and 15 in
  `fmt.rs`, the `Debug` of the error and of the plan. Counted by the
  script of this task's first entry.

  The proof added 40 exec lines and 309 proof lines and took out 3 lines
  (the stub's `let _` and its refusal, and the old import line),
  non-blank lines that are not comments, counted from the diff against
  the frozen-spec commit by a script that sorts: a line is proof inside
  a `proof fn` or `spec fn`, a proof block, a `let ghost`, a loop's
  `invariant` or `decreases`, and exec otherwise. The exec lines are the
  body of `open_background` (33) and seven import lines, three for the
  body and four that bring in, under `cfg(verus_only)`, what the proof
  calls. The proof lines are the body's proof blocks, `background_made`,
  the nine private lemmas and the bodies of the three frozen ones; the
  largest is `lemma_background_made_post` (70 lines with its statement,
  which restates the frozen clauses on a panel made for the body's
  proof). Nineteen lines of comments were added. In `profile.rs` one
  line changed, a visibility.

- **Effort**: the session of this task's first entry; this specification
  was committed at about 11:05 UTC, about 45 minutes after the second,
  by the commits' times: the stages ran twice, before and after the
  changes the second advisor call brought. The module and the section
  had been drafted while the first entry's stages ran. Runs:
  - two focused runs,
    `cargo verus focus -p kyubi-core -- --verify-only-module layout::background`,
    one before and one after the second advisor call: each 1 verified
    and 4 errors, the four items above, each on postconditions, none a
    well-formedness or type error;
  - one failed run of the stages, on the tree before that call: clippy
    with warnings denied refused the stub for its unread `self`
    (`clippy::unused_self`), which the build under Verus does not
    report. The stub now reads the panel counter in its `let _`;
  - the stages of `just quick` apiece on the tree as committed (Notes):
    the stages that read Rust before the correction of the start panel's
    sentence in the Markdown (Model and effort), the three that read
    Markdown after it. The Rust files were the same, by their hashes.

  The proof: the session of this task's first entry, after its other two
  proofs; times are the logs'. The work ran in a copy of the tree with a
  build directory of its own, made at 12:39 UTC, so that the stages of
  the first commit could run in the worktree meanwhile. Runs,
  `cargo verus focus -p kyubi-core -- --verify-only-module layout::background`:
  - the first run with the body and lemmas written: 13 verified and 1
    error at 12:59, in `lemma_background_keeps_focus`, which asked for a
    tab of the landing group before calling the lemma that makes it a
    group. Reordered: 13 and 1 at 13:05, the same lemma, whose tab
    needed the group's well-formedness (`lemma_node`) first; 14 and 0 at
    13:14;
  - the trim, in three rounds of at most one removed hint per function,
    so that each error names its hint: round A at 13:20 (10 and 4: four
    hints were needed and went back, five went), round B at 13:26 (11
    and 3: three went back, three went), round C at 13:32 (13 and 1: its
    two removals verified, but `lemma_background_made_post`, which the
    round did not touch, failed). That lemma alone with
    `--expand-errors` at 13:38 showed the failing conjunct, that the
    group holds the panel, without a witness: round A's removal of
    `assert(m2.tabs(g)[0] == p)` there had verified by chance, and the
    assert went back. 14 and 0 at 13:44;
  - the mutants, one focused run each with `--expand-errors`, from 13:44
    to 15:10, the last five of them the reruns of adapted ones
    (Mutants);
  - the stages of `just quick` apiece on the tree as committed, from
    14:14 to 14:40 (Notes).

- **Exec bugs a failed proof exposed**: none. No body is written.

  The proof: none. The body verified at its first run; the failures were
  in the prover's helper lemmas.

- **Second statements**: LT-47:
  - the literal clauses of `open_background`'s `ensures`, which do not
    go through `background_plan`: the focused group, the focused panel
    and its record, the zoom and the focus history are what they were; a
    refusal changes nothing, and neither does an answer that names a
    panel that was there; the panel answered shows the context; a panel
    that was made has the next ID, the facts given and no mark, stands
    in a tab group of the centre that was there and is not the focused
    panel; that group is `default_group`'s, and, without that function,
    the focused group when focus is in the centre, with no group of the
    centre before it in the focus history, and in the history when the
    history holds a group of the centre; only that group's node differs,
    and only in its tabs; every panel that is no start panel stays with
    its record, and no other panel joins; in a group that did not hold
    the start panel it is the tab after the one the group shows, the
    group shows the tab it showed and its other tabs stand as they
    stood, and in the start panel's group it is the single tab; no link
    is made, none is dropped where no start panel left, and where one
    left only a link that is no longer sound; the undo stack ends with
    the arrangement replaced, the redo stack is empty and the closed
    list is the same; and each of the four refusals and the open context
    are given exactly when their conditions hold;
  - `lemma_lt47_a_background_panel_lands_in_the_centre`, which says of
    `default_group`, in a well-formed arrangement, what the property's
    words "the centre's most recently focused group" mean: a tab group
    of the centre, the focused one when focus is there, and no group of
    the centre earlier in the focus history;
  - `lemma_lt47_a_repeated_background_open_makes_nothing`, relational:
    the same open after one that answered a panel answers that panel and
    changes nothing;
  - `lemma_lt47_a_background_open_keeps_a_window_to_its_profile`,
    relational, LT-45 for this edit.

  There are no cases in values: a workspace in values is a tree of nodes
  with its records, long to write out as a specification's term. The
  independent test (Second check) is to hold drawn workspaces.

- **Mutants**: planned by the specifier, who ran none, and run by the
  verus-prover on 2026-12-12. Verus rejected all sixteen (results after
  the plan).
  - Slips in the body: the new tab made the active one; the tab inserted
    at the active index, so that the group shows it; the profile check
    left out; the edit recorded as an edit that keeps the panel set (no
    push onto the undo stack); the start panel recorded as closed; the
    mark of the focused panel given to the new one.
  - Misreadings, each applied to the body and to `background_plan`,
    `background_tab` or `background_replaced` together:
    - "focus stays" read as the focused group only, so that the new tab
      is activated in it: the clause on the focused panel rejects it;
    - "a focused start panel is replaced like any other": the clauses on
      the focused panel and on `NoPlace` reject it;
    - "an open context is revealed, as LT-29 does": the clause that an
      answer naming a panel that was there changes nothing rejects it;
    - "the panel lands in the most recently focused group of any
      region": the clause that the group is in the centre and the first
      lemma reject it;
    - "the panel lands in the centre's first group", with focus in a
      dock: the clauses that name the group, by `default_group` and by
      the focus history, reject it;
    - "the open clears the links of the group it lands in": the clauses
      that no link is dropped reject it;
    - "the profile is asked after the open context is looked up", so
      that a panel of another profile is answered: the equivalence on
      `OtherProfile` and the third lemma reject it;
    - "the new tab goes last in the group", or first: the clause on the
      tab's place, the one after the tab the group shows, rejects it;
    - "a counter that is spent is asked before the place": the
      equivalences on `NoPlace` and `Exhausted` reject it.

  Run by the verus-prover, each in a focused run of `layout::background`
  with `--expand-errors` over the copy of the tree, on the body as
  committed; "the new tab goes last" and "first" were run as two
  mutants. Verus rejected all sixteen. A misreading that changed where
  the panel lands or its place also had to be carried into the prover's
  helper lemmas that restate the arrangement made (`background_made` in
  `lemma_background_records`, the place in the hints of
  `lemma_background_keeps_focus` and `lemma_background_made_post`).
  Without that, three of them failed only in those helpers or at a hint
  and proved nothing. Those three, and the fourth that moves the landing
  group, were run again adapted (the fourth twice), and the adapted runs
  are the ones counted. As in the first entry, the places named are
  those a run reported (`--multiple-errors`). Where each was rejected:
  - the slips: the new tab made the active one, and the tab inserted at
    the active index, at the body's assertion that the arrangement made
    is `background_made`, which the contract's
    `pushed(w, background_tab(..), ..)` and its clauses on the tab's
    place and on the tab the group shows exclude; the profile check left
    out, at the contract's arm for `OtherProfile`; no undo step, at the
    contract and at the clauses on the undo and redo stacks; the start
    panel recorded as closed, at the contract, and at `commit`'s
    precondition that no closed panel is a start panel; the focused
    panel's mark (an ordinary open's `Preview`, written behind a guard
    for `set_mark`'s precondition), at the contract, and at that
    precondition, which the guard did not let Verus show;
  - "focus stays" read as the focused group: at the copies, in the
    helpers, of the frozen clauses on the focused panel and on the tab
    the group shows;
  - "a focused start panel is replaced": at the equivalence on
    `NoPlace`. The call of `lemma_background_keeps_focus` also fails its
    precondition, which is the helper's. The run reports no failure of
    the clause on the focused panel, which the plan named; with the
    helper's statement assumed, the run does not test it;
  - "an open context is revealed": at the clauses on the focused panel
    and its record, on the zoom, and that an answer naming a panel that
    was there changes nothing, and at the second lemma. The third lemma
    fails too, because the misread arm for an open context, written as
    `w2 == w || w2 == replaced(w, w2.now)`, leaves the new arrangement
    free; that failure is not counted;
  - "the most recently focused group of any region" (written as the
    focused group): at the copy of the clause that the group is in the
    centre;
  - "the centre's first group": at the copy of `g == default_group(m)`,
    the only conjunct of `lemma_background_made_post` that failed, in a
    third run whose hints hold for the mutant's group (the body calls
    the first lemma before its refusals, and the helpers show the
    centre's first group to be a tab group). The equivalences on
    `NoPlace` and `Exhausted` failed in all three runs, also with the
    first lemma called; whether the direction that fails is a genuine
    one the runs do not show, so they are not counted;
  - "the open clears the links of its group": at the copy of the clause
    that no link is dropped where no start panel left;
  - "the profile is asked after the lookup": at the equivalences on
    `OtherProfile` and on an answer naming a panel that was there. The
    third lemma, which the plan named, does not reject it: an answer
    that changes nothing names no account;
  - "the new tab goes last": at the copy of the clause on the tab's
    place; "first", with the active index moved so that the group shows
    the tab it showed: at the copy of the clause that the active index
    is as it was;
  - "a counter that is spent is asked before the place": at the
    equivalences on `NoPlace` and `Exhausted`.

  No mutant survived, so none goes back to the specifier.

- **Second check**: none yet. The row "A background open (LT-47)" of
  [Property tests in the shell](verification.md#property-tests-in-the-shell)
  is an open item of [TODO.md](../TODO.md), to be written with the
  shell's call (plan task 12B) and by neither Verus role. Until it
  exists the property is verified against an unchecked specification.

- **Human help**: none.

- **Unsupported features met**: none.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person; the component is not on the
  high-stakes list. What the specifier checked the specification
  against:
  - the design's sentences: focus moves only on the user's action
    ([ui-and-keyboard.md](ui-and-keyboard.md#focus-rules)); the
    verification panel "may be in the background when the request
    arrives"
    ([accounts-and-crypto.md](accounts-and-crypto.md#verification));
    rule 5 of
    [Where an open lands](ui-and-keyboard.md#where-an-open-lands) and
    the layout's invariant on the start panel, by which a panel that
    joins the start panel's group replaces it; and TODO.md's item, "the
    focused panel and group unchanged and the new panel in a group of
    the centre";
  - the component's own definitions, read as specification and not as
    code to mirror: `default_group` (where a reopened panel lands,
    LT-34), `found` (LT-19), `replaces_start`, `pushed` (LT-36),
    `repaired_links` (LT-18), `spec_admits`, `spec_names` and
    `spec_confined` (LT-44, LT-45);
  - by hand, that each arrangement `background_tab` and
    `background_replaced` give is well formed when the one before was:
    the tab lists stay without a panel twice, the active index stays in
    range and names the same panel, each record names the group that
    holds its panel, the start panel stays the single panel of a centre
    group or leaves, and every link names panels that are there;
  - the planned caller. Nothing in `kyubi-ui` passes the registry's rows
    and the window's profile to the layout yet: it calls plain `open`
    and holds one default profile. The contract was written for a caller
    that has both, as LT-44's is.

- **Upgrade breakage**: none yet.

- **Left unverified**: the caller, and everything the section's "Not
  proved" lists for LT-47: that the shell asks only for events the user
  did not make, that its views follow without moving the keyboard, and
  that a tab made out of sight is shown to the user in some way.

- **Notes**: the frozen-spec commit awaited the owner's answer to
  [Q251](open-questions.md#for-the-user), and the owner confirmed the
  readings the same day, after it. Where the panel lands, that a focused
  start panel refuses the open and that the edit is an undo step are the
  specifier's readings, and they stand. A request that arrives while the
  user is on the start panel is refused and still leaves its notice; in
  a new window, where the room list in the left dock is focused, the
  start panel is replaced.

  The frozen-spec commit fails `just verify` on purpose. The gate on
  `kyubi-core` gives 3,601 verified and 12 errors, where the commit
  before gave 3,600 and 8: the four items above and the eight the task's
  two earlier commits leave open, and nothing else. The other stages
  passed on the committed tree, as in this task's first entry.

  With the errors of the stub Verus prints two notes, "recommendation
  not met", on the clause that the focused panel's record is the same:
  it indexes the panel records by the focused panel, which the stub
  cannot show to be recorded. The workspace's invariant says it is, so a
  body that calls on the invariant meets the recommendation. The proved
  body does: the gate on the proof's commit prints no such note.

  `BackgroundPlan` is a specification's type. It is exported from
  `layout` and has a `Debug` that prints its name alone, as
  `BackfillEvent` and `BackfillModel` of `poll` are and do. The
  workspace warns of a public type that nothing exports
  (`unreachable_pub`); the build without the export was not tried.

  For the prover: LT-3's `insert` makes the new tab the active one, ends
  a preview on the focused panel when focus is in another group, and
  clears a zoom on another group (`insert_post`, `insert_frame`). LT-47
  allows none of the three, so the body needs a step of its own that
  adds a tab and leaves them alone.

  The prover's answer: the body adds the tab with the arena's
  `add_panel`, after the tab the group shows and with the group's active
  index as it was, or in the start panel's group replaces the panel with
  `replace_panel` and repairs the links with `fix_links`; then it
  commits as an edit that pushes. None of `insert`'s three effects
  happens.

  The proof's commit holds the proof and its records. With it the gate
  on `kyubi-core` gives 3,628 verified and 0 errors, where the commit of
  the owner's answers before it gave 3,615 and 4, the four items above.
  The other stages passed on the tree committed: `md-check`,
  `skills-check`, `reuse`, `fmt-check`, clippy on both workspaces with
  warnings denied, the gates of `kyubi-socks` (124 verified),
  `kyubi-settings` and `kyubi-media`, the scan of public functions and
  the erasure build.

### 2026-12-12, Verification actions (no flow between own accounts), not verified

- **Component and properties**:
  [25. Verification actions](verification.md#25-verification-actions),
  in `kyubi-core::key_verification`, the new submodule `own`. This entry
  continues the component's earlier entries. Attempted, new: KV-13 to
  KV-16, that no interactive verification runs between two of the user's
  own accounts, which the section listed under "Not proved" as having
  "no decision yet" ([TODO.md](../TODO.md), "Refuse interactive
  verification between own accounts").
  - KV-13, who the other user is: `party`, over the account's user ID,
    the other user's and the user IDs of the user's own accounts as the
    shell read them, with `spec_party`, `spec_own`, `spec_users` and
    `spec_holds`; `lemma_kv13_cases` and
    `lemma_kv13_what_the_list_changes`.
  - KV-14, no request between own accounts: `request_permit` and its
    token `RequestPermit`, with `spec_refused`;
    `lemma_kv14_who_is_refused`.
  - KV-15, only `Cancel` in a flow with an own account: `allowed_with`
    and `permits_with`, with `spec_allowed_with` and `spec_allows_with`;
    `lemma_kv15_only_cancel`.
  - KV-16, agreement and totality: `lemma_kv16_agreement`.

  **It specifies readings the owner has not confirmed.** Which accounts
  the list holds, and that a locked account makes it count as not read,
  is [Q258](open-questions.md#for-the-user); that `Cancel` stays in a
  flow with an own account, and that a request from one is shown, is
  [Q259](open-questions.md#for-the-user). The section lists every
  reading.

  No existing specification changed: `permits`, `allowed`, `flow_step`,
  the two cross-verification permits and KV-1 to KV-12 are as they were.

  Nothing of it is proved at the frozen-spec commit. Left to the
  verus-prover, each failing on postconditions alone: `party`,
  `request_permit`, `allowed_with` and `permits_with`, whose bodies are
  stubs ([D77](architecture.md#decision-records)) that answer `Unread`,
  no permit, the empty set and `false`; and
  `lemma_kv13_what_the_list_changes` and `lemma_kv14_who_is_refused`,
  which need a witness in the list. `lemma_kv13_cases`,
  `lemma_kv15_only_cancel` and `lemma_kv16_agreement` are accepted as
  committed, with empty bodies: they are statements over the
  specification functions in values, and say nothing of the four
  functions until those are proved. So none of the four properties holds
  of its function yet.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)), in a T3 Code child task
    (Claude Code harness) in a git worktree of its own: milestone M6,
    task 2B, the first of its three specifications. The session was a
    delegated task told to read the agent definition and follow it, not
    one started from that definition, so the definition's effort (xhigh)
    did not apply: the harness ran it with a reasoning-effort setting of
    80. No switch of model. The harness's advisor tool was called once
    before anything was written in the tree, after the reading and
    with the three contracts drafted. It said: to run `just quick`
    on the untouched tree first and edit nothing until it had ended;
    to show for every contract that it can be met and that it names
    one answer, with the stub refused; to name a value that could
    not be read in the contract, not leave it to the caller; and to
    check each contract against the caller the plan names. Of this
    one it said: to look at what the actor can hand over before
    choosing between user IDs as bytes and the interned numbers of
    the notification path; to say in the section that the list holds
    accounts that are not running; and to ask one question for the
    request that arrives from an own account. All of it was taken
    up.
  - Proof: not started.

- **Size**: 61 exec lines and 258 proof lines (48 spec, 210 proof, which
  are the functions' clauses and the lemmas' statements), ratio 4.2: 46
  exec lines in `key_verification/own.rs`, the two types, the permit's
  accessor and the four stubs with their signatures, 2 in
  `key_verification.rs` and 13 in `fmt.rs`, the two types' `Debug`.
  Counted by a script over the formatted source, as the lines the commit
  adds that are not blank and not comments: a line is spec inside a
  `spec fn`, proof inside a `proof fn` or inside the `ensures` of an
  exec function, and exec otherwise. The script is not committed; the
  two other entries of this task use it.

- **Effort**: one session, begun at 11:21 UTC, for the three
  specifications of the task; this one was committed at about 13:30 UTC,
  by the commit's time. The time before it holds the reading for all
  three, the drafts of all three contracts, and about forty minutes in
  which the baseline ran and nothing in the tree was touched. Runs:
  - the baseline, `just quick` on the untouched tree, 11:34 to 12:14
    UTC: it passed, with `kyubi-core` 3,595 verified and 0 errors,
    `kyubi-socks` 124 and 0, the gates of `kyubi-settings` and
    `kyubi-media` 0 errors, and the scan of public functions and the
    erasure build passing;
  - six commands that ran the pinned `verus` binary on copies in a
    scratch directory outside the repository, while the baseline ran: a
    first draft, refused twice for a loop invariant its throwaway body
    lacked and not for its contract; the module as committed beside a
    copy of its parent, 10 verified and 6 errors, the six items above;
    and the same with throwaway bodies and proofs, 19 verified and 0
    errors (Spec review);
  - one focused run in the repository,
    `cargo verus focus -p kyubi-core -- --verify-only-module key_verification::own`:
    5 verified and 6 errors, the six items above, each on
    postconditions, none a well-formedness or type error;
  - the stages of `just quick` apiece on the tree as committed (Notes).

- **Exec bugs a failed proof exposed**: none. No body is written.

- **Second statements**:
  - KV-13: the four `<==>` clauses of `party`'s `ensures`, written over
    the list itself with `exists` and `forall` and not through
    `spec_party`; `lemma_kv13_cases`, ten answers in values (`@a`, `@b`,
    `@c` and `@B` as bytes, a list of two, an empty list and a list that
    was not read); and `lemma_kv13_what_the_list_changes`, relational:
    the list says nothing about the account's own user, a user on it
    stays an own account when the list grows at either end, two lists
    that hold the same user IDs answer alike, two different users on it
    are each the other's own account, and an empty list holds nobody.
  - KV-14: the clauses of `request_permit`'s `ensures` over the list
    itself, one of them that a list which was not read gives no permit
    for another user; and `lemma_kv14_who_is_refused`, which also says
    that a list that grows never turns a refusal into a permit.
  - KV-15: the clause of `allowed_with` that gives the set as
    `only(false, false, false, false, ..)` with `Cancel` exactly at a
    step that does not end the flow; the clause of `permits_with` that
    an own account's flow takes an action exactly when it is `Cancel` at
    such a step; and `lemma_kv15_only_cancel`, the twelve steps row by
    row.
  - KV-16: `lemma_kv16_agreement`, and the clause of `permits_with` that
    it never answers yes where `permits` answers no.

- **Mutants**: planned, for the verus-prover to apply once the bodies
  are written; the specifier ran none.
  - Slips in the bodies:
    - `party`: the list searched before the other user is compared with
      the account's own, so that an account's own user is an own
      account; the last entry of the list left out of the search; two
      user IDs taken as equal when one begins with the other; `Other`
      for a list that was not read;
    - `request_permit`: a permit for `Unread`; no permit for the
      account's own user;
    - `allowed_with`: the empty set for an own account, so that `Cancel`
      is gone; `allowed(step)` whatever the party; `Cancel` at a step
      that ended the flow;
    - `permits_with`: `permits(step, action)` whatever the party;
      `Cancel` taken at every step.
  - Misreadings, each applied to the body and the specification function
    together:
    - "whoever is on the list is refused, the account's own user too":
      the `SameUser` clause of `party`, the first case and the first
      clause of `lemma_kv14_who_is_refused` reject it;
    - "a list that could not be read lists nobody", which lets every
      request through: the `Unread` clause of `party`, the clause of
      `request_permit` on a list that was not read and the ninth and
      tenth case reject it;
    - "a list that could not be read refuses everybody, the account's
      own user too": the `SameUser` clause and the eighth case reject
      it;
    - "user IDs are compared without regard to case": the `exists` and
      `forall` clauses over the list and the fifth case reject it;
    - "a flow with an own account is refused `Accept` and nothing else":
      the `only(..)` clause of `allowed_with` and the rows of
      `lemma_kv15_only_cancel` reject it;
    - "a flow with an own account takes nothing, `Cancel` included": the
      same clause, the last clause of `lemma_kv15_only_cancel` and the
      third of `lemma_kv16_agreement` reject it;
    - "a user kyubi cannot place is treated as anyone else in a flow":
      the clauses of `allowed_with` and `permits_with` on `Unread` and
      `lemma_kv14_who_is_refused` reject it;
    - "the refusal holds within a profile", or "not for a pair listed in
      `accounts.cross_verify`": neither can be written without another
      argument, so each is a change of the signature and not a mutant;
      Q258 asks the first.

- **Second check**: the row "Verification actions" of
  [Property tests in the shell](verification.md#property-tests-in-the-shell)
  does not cover KV-13 to KV-16. Their test is an open item of
  [TODO.md](../TODO.md), to be written with the actor's calls (plan task
  4C) and by neither Verus role. Until it exists the properties, once
  proved, are verified against an unchecked specification. The
  properties are on the high-stakes list, so the owner's reading of the
  top-level `ensures` is the other check (Spec review).

- **Human help**: none.

- **Unsupported features met**: none. A slice of byte slices,
  `Option<&[&[u8]]>`, is taken as an exec argument and viewed in the
  contract without trouble at this release.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person yet. The properties joined
  the high-stakes list with this commit
  ([implementation/verus.md](implementation/verus.md#specifications-that-catch-a-wrong-rule)),
  since they decide what reaches a homeserver; the specifier's report
  quotes the four functions' top-level `ensures` for the owner. What the
  specifier checked the specification against:
  - the design's sentences, "kyubi never uses it between its own
    accounts" and "the actor cannot tell whether the other user is
    another local account"
    ([accounts-and-crypto.md](accounts-and-crypto.md#cross-verifying-own-accounts-optional-off)),
    and TODO.md's item;
  - KV-1 to KV-12: `Cancel` as KV-4 has it, an unread value refusing as
    in KV-9, user IDs compared byte for byte as in KV-9, and the same
    user ID on two accounts being one user, as KV-9's readings have it;
  - the account actor, read before the contract was frozen: its
    `request_verification` asks for the other user's identity and then
    calls `UserIdentity::request_verification`, and its five flow
    commands ask `permits` in one place, where `permits_with` goes. The
    notification path's interned user IDs were not taken as the
    arguments: they are interned per profile, and their set of own users
    holds only the accounts whose notification watch has started, where
    this list must hold an account that is not running;
  - matrix-sdk 0.20.0 in the cargo registry, read 2026-12-12:
    `UserIdentity::request_verification`
    (`encryption/identities/users.rs`) sends to-device for the account's
    own identity, and for another user finds or creates the direct room
    and sends the request into it; `VerificationRequest` gives
    `other_user_id` and `is_self_verification`
    (`encryption/verification/requests.rs` L119, L124);
  - a throwaway implementation, in a scratch copy outside the
    repository: bodies for the four functions and proofs of the five
    lemmas, which Verus accepted whole (19 verified, 0 errors). So the
    contracts can be met, and the stubs' refusals show that a function
    which always refuses does not meet them. The four clauses of `party`
    exclude one another and cover every input, so the contract names one
    answer. The throwaway bodies and proofs are not committed and were
    not handed on: the prover writes its own.

- **Upgrade breakage**: none yet.

- **Left unverified**: the callers, which do not exist yet (plan task
  4C): that the list is what the section says, that every outgoing call
  takes a permit asked just before it, and that every command of a flow
  asks `party` first. The section's "Not proved" lists the rest.

- **Notes**: the frozen-spec commit fails `just verify` on purpose. The
  gate on `kyubi-core` gives 3,600 verified and 6 errors, where the tree
  before gave 3,595 and 0: the six items above, and nothing else. The
  other stages passed on the committed tree: `just md-check`,
  `just skills-check`, `just reuse`, `just fmt-check`, clippy on both
  workspaces with warnings denied, the gates of `kyubi-socks` (124
  verified), `kyubi-settings` and `kyubi-media`, the scan of public
  functions and the erasure build. They were run apiece, since the
  recipe stops at the first gate.

### 2026-12-12, Attachment decisions (the size and the format of a re-encoded image), not verified

- **Component and properties**:
  [17. Attachment decisions](verification.md#17-attachment-decisions),
  in `kyubi-core::attachment`, the new submodule `encode`. This entry
  continues the component's earlier entries. Attempted, new: AT-20 to
  AT-23, the two decisions of the image pipeline that the section listed
  under "Not proved" as having "no core function yet"
  ([TODO.md](../TODO.md), "The size and format of a re-encoded image,
  for the verus-specifier").
  - AT-20, the bound, and AT-21, the scale: `scaled_size`, over the
    width, the height, `privacy.attachments.max_dimension` as it was
    read and whether original quality was asked for, with
    `spec_scaled_size` and `spec_scaled_short`, and `nearest_short`, the
    rounding in literal terms; `lemma_at21_the_rounding`,
    `lemma_at20_never_larger_never_above_the_bound`,
    `lemma_at21_turned`, `lemma_at20_a_greater_bound_gives_no_less` and
    `lemma_at21_cases`.
  - AT-22, the format and the type the output is sent as:
    `image_encoding` and `encoded_as`, with `spec_image_encoding` and
    `spec_encoded_as`; `lemma_at22_formats`.
  - AT-23, the refusals, their order and totality: the refusal clauses
    of `scaled_size`.

  **It specifies readings the owner has not confirmed**
  ([Q260](open-questions.md#for-the-user)): the rounding to the nearest
  pixel with a half upwards and never to nothing, a bound that could not
  be read or is 0 refusing the image, and "has alpha" as the decoded
  image having an alpha channel, which makes a lossy WebP image with one
  a PNG where the design's sentence says JPEG. The section lists every
  reading.

  No existing specification changed: `attachment_action`, the permit and
  AT-1 to AT-19 are as they were.

  Nothing of it is proved at the frozen-spec commit. Left to the
  verus-prover, each failing on postconditions alone: `scaled_size`,
  `image_encoding` and `encoded_as`, whose bodies are stubs
  ([D77](architecture.md#decision-records)) that answer `Empty`, JPEG
  and a file without a type; and the six lemmas, of which the rounding
  needs nonlinear arithmetic and the cases a computation. So none of the
  four properties holds of its function yet.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)); harness, effort and
    advisor call as in this task's first entry, "Verification actions
    (no flow between own accounts)". The advisor said of this one: to
    record the design's sentence on lossy WebP as a reading and ask,
    since the alpha rule decides against it for a WebP image with an
    alpha channel; to put the bound that could not be read into the
    contract, as an `Option` and a refusal, and not leave it to the
    caller; to make the refusals exclude one another; to state the
    rounding so that it holds of the image that keeps one row; and to
    say which side stays the long one for a square. All of it was taken
    up.
  - Proof: not started.

- **Size**: 58 exec lines and 242 proof lines (66 spec, 176 proof, which
  are the functions' clauses and the lemmas' statements), ratio 4.2: 42
  exec lines in `attachment/encode.rs`, the three types and the three
  stubs with their signatures, 2 in `attachment.rs` and 14 in `fmt.rs`,
  the three types' `Debug`. Counted by the script of this task's first
  entry.

- **Effort**: the session of this task's first entry; this specification
  was committed at 14:49 UTC, by the commit's time. The contract was
  drafted and checked in scratch copies before the first entry's commit,
  while the baseline and that entry's stages ran. Runs:
  - six commands that ran the pinned `verus` binary on copies in a
    scratch directory outside the repository: a first draft with a
    throwaway body, whose lemmas on the rounding were refused until they
    took a case analysis and a helper for the square; the module as
    committed beside the parts of its parent that it uses, 6 verified
    and 9 errors, the nine items above; the same with throwaway bodies
    and proofs, 31 verified and 0 errors (Spec review); and both again
    after one case was added (Mutants);
  - no focused run in the repository: the gate's own report names the
    failing items (Notes);
  - the stages of `just quick` apiece on the tree as committed (Notes).

- **Exec bugs a failed proof exposed**: none. No body is written.

- **Second statements**:
  - AT-20: the clause of `scaled_size`'s `ensures` that, without
    original quality, there is a bound and neither side of the answer is
    above it; `lemma_at20_never_larger_never_above_the_bound`, which
    also says that no answer is larger than the image, has an empty side
    or turns a wide image into a tall one, and that with original
    quality the bound is not looked at; and
    `lemma_at20_a_greater_bound_gives_no_less`, relational.
  - AT-21: the clause that the size is kept exactly when original
    quality was asked for or the image is within the bound; the clauses
    for a scaled image, the long edge the bound and the short edge
    through `nearest_short`, which says "nearest, a half upwards, at
    least 1" as two inequalities multiplied through, without a division;
    `lemma_at21_the_rounding`, that the number the rule computes meets
    that statement and no other number does, so the contract names one
    answer; `lemma_at21_turned`, relational; and `lemma_at21_cases`,
    seventeen answers in values, the examples of the section among them.
  - AT-22: the two `<==>` clauses of `image_encoding`; the clauses of
    `encoded_as`; and `lemma_at22_formats`, with the two neutral names
    as text.
  - AT-23: the three `<==>` clauses of `scaled_size`, one for each
    refusal, and the last four cases.

- **Mutants**: planned, for the verus-prover to apply once the bodies
  are written; the specifier ran none.
  - Slips in the bodies:
    - `scaled_size`: the short edge rounded down; the edge of an image
      that keeps one row left at 0; width and height exchanged in the
      answer for a tall image; the product of the short edge and the
      bound taken in 32 bits, where it wraps; `Unread` answered before
      `Empty`; a bound of 0 taken as no limit; original quality not
      looked at;
    - `image_encoding`: the two answers exchanged; JPEG always;
    - `encoded_as`: a PNG sent as `image/jpeg`.
  - Misreadings, each applied to the body and the specification function
    together:
    - "the short edge is rounded down": `nearest_short` and the cases of
      4096 by 2731, 4 by 3 and 8 by 4 reject it;
    - "a half is rounded to the even number": `nearest_short` and the
      case of 8 by 4 under 5 reject it. That case was added for this
      mutant: the two other cases with a half land on an even number;
    - "the width is the edge that is bound": the clause for a tall image
      and the second case reject it;
    - "the long edge may fall a pixel short, so that the ratio is kept
      better": the clause that the long edge is the bound rejects it;
    - "a bound that could not be read is the default, 2048", and "is no
      limit": the `Unread` clause and its case reject both;
    - "a bound of 0 is no limit": the `Zero` clause and its case reject
      it;
    - "original quality still obeys the bound": the clause on when the
      size is kept, and the two cases with original quality, reject it;
    - "an image within the bound is enlarged to it": the same clause,
      `lemma_at20_never_larger_never_above_the_bound` and the case of
      1920 by 1080 reject it;
    - "JPEG unless a pixel is transparent", and "a lossy WebP image is
      always a JPEG": neither can be written without another argument,
      so each is a change of the signature and not a mutant; Q260 asks
      both.

- **Second check**: the row "Attachment decisions" of
  [Property tests in the shell](verification.md#property-tests-in-the-shell)
  does not cover AT-20 to AT-23. Their test is an open item of
  [TODO.md](../TODO.md), to be written with `kyubi-media`'s call (plan
  task 5C) and by neither Verus role. Until it exists the properties,
  once proved, are verified against an unchecked specification. The
  component is on the high-stakes list, so the owner's reading of the
  top-level `ensures` is the other check (Spec review).

- **Human help**: none.

- **Unsupported features met**: none.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person yet. The component is on the
  high-stakes list; the specifier's report quotes the three functions'
  top-level `ensures` for the owner. What the specifier checked the
  specification against:
  - the design's steps 5 and 6
    ([privacy-and-security.md](privacy-and-security.md#images)), the
    setting's row in configuration.md, and TODO.md's item, which asks
    for a long edge no greater than the setting, the aspect ratio kept
    up to a stated rounding, and an image within the bound left at its
    size;
  - AT-9: an animated image is stripped and never re-encoded, and
    `original_quality` is the value the action was asked with;
  - `kyubi-media`'s `decode` module, read before the contract was
    frozen: its `encode` takes a target of a width, a height and a
    format and resizes with `resize_exact`, so the two answers are what
    it lacks; its JPEG target also takes a quality, which no design
    document gives (Q260);
  - `image` 0.25.10 in the cargo registry, read 2026-12-12:
    `DynamicImage::resize` computes its own size in floating point
    (`resize_dimensions`, `math/utils.rs`: nearest, at least 1), and
    `resize_exact` takes the size given; `DynamicImage::color()` gives a
    colour type with `has_alpha`;
  - a throwaway implementation, in a scratch copy outside the
    repository: bodies for the three functions, the product taken in 128
    bits, and proofs of the six lemmas, which Verus accepted whole (31
    verified, 0 errors). So the contracts can be met, the stubs'
    refusals show that a function which always refuses does not meet
    them, and `lemma_at21_the_rounding` shows that the contract names
    one answer. The throwaway bodies and proofs are not committed and
    were not handed on: the prover writes its own;
  - the cases by hand, each quotient worked out before it was written.

- **Upgrade breakage**: none yet.

- **Left unverified**: the caller, which does not ask yet (plan task
  5C): that the width and height are the upright image's, that the bound
  is the setting as read and `original_quality` the value the action was
  asked with, that the image is resized to exactly the size answered and
  written in the format answered, and the JPEG quality. The section's
  "Not proved" lists the rest.

- **Notes**: the frozen-spec commit fails `just verify` on purpose. The
  gate on `kyubi-core` gives 3,603 verified and 15 errors, every one a
  postcondition: the nine items above and the six that this task's first
  entry left. The other stages passed on the committed tree, as in this
  task's first entry. A first run of the stages failed clippy and the
  erasure build on an unused import: only the specifications name
  `MimeKey`, the stub of `encoded_as` does not, so its import is under
  `cfg(verus_only)` until the prover's body needs it. The gate's count
  was the same in both runs.

### 2026-12-12, Device-name generator (whether a typed name is sent), not verified

- **Component and properties**:
  [5. Device-name generator](verification.md#5-device-name-generator),
  in `kyubi-core::device_name`, the new submodule `typed`. This entry
  continues the entry "Device-name generator". Attempted, new: DN-9 to
  DN-13, whether a device name the user typed is sent, which
  `kyubi_matrix::account::device::rename_step` decided itself
  ([TODO.md](../TODO.md), "The device rename: what is left", for the
  verus-specifier). It is `typed_permit` and its token `NamePermit`,
  over the name as typed, `check_typed`'s avoid list and the name the
  user confirmed, with `spec_sent`, `spec_blank`, `spec_space`,
  `spec_too_long`, `spec_flagged` and `spec_confirms`.
  - DN-9, the empty name is never sent.
  - DN-10, a name of white space alone is never sent;
    `lemma_dn10_white_space`.
  - DN-11, a name of more than 64 bytes is never sent;
    `lemma_dn11_the_bound`.
  - DN-12, a flagged name needs the confirmation of that very name;
    `lemma_dn12_what_a_confirmation_changes` and
    `lemma_dn12_which_confirmation`.
  - DN-13, the permit holds the name as typed, the order of the
    refusals, totality; `lemma_dn13_cases`.

  **DN-10 and DN-11 are the specifier's proposals**, which TODO.md's
  item asked for, and the owner has not confirmed them or the other
  readings ([Q261](open-questions.md#for-the-user)). DN-9 is
  [D23](architecture.md#decision-records)'s. The section lists every
  reading.

  No existing specification changed: `generate`, `check_typed` and DN-1
  to DN-8 are as they were.

  Nothing of it is proved at the frozen-spec commit. Left to the
  verus-prover, each failing on postconditions alone: `typed_permit`,
  whose body is a stub ([D77](architecture.md#decision-records)) that
  answers `Empty`; `lemma_dn11_the_bound`, which needs vstd's lemmas on
  the UTF-8 encoding; and `lemma_dn13_cases`. `lemma_dn10_white_space`,
  `lemma_dn12_what_a_confirmation_changes` and
  `lemma_dn12_which_confirmation` are accepted as committed, with empty
  bodies: they are statements over the specification functions, and say
  nothing of the function until it is proved. So none of the five
  properties holds of its function yet.

- **Kind**: core (`kyubi-core`).

- **Versions**: Verus `release/0.2026.11.22.1ce6a59`, `vstd`
  `=0.0.0-2026-11-22-0344`, Rust 1.100.0.

- **Model and effort**:
  - Specification: claude-fable-5-2, as the verus-specifier
    ([D71](architecture.md#decision-records)); harness, effort and
    advisor call as in this task's first entry, "Verification actions
    (no flow between own accounts)". The advisor said of this one: to
    number "the empty name is never sent", which D23 decides, apart from
    the two proposals, so that the owner can take the one without the
    others; to say under "Not proved" that an invisible character
    outside `White_Space` passes; to say that the confirmation is bound
    to the name and not to the entry that flagged it; and to date the
    claim about Synapse's limit and mark what of it is inferred. All of
    it was taken up.
  - Proof: not started.

- **Size**: 47 exec lines and 116 proof lines (34 spec, 82 proof, which
  are the function's clauses and the lemmas' statements), ratio 2.5: 28
  exec lines in `device_name/typed.rs`, the constant, the two types, the
  permit's accessor and the stub with its signature, 2 in
  `device_name.rs` and 17 in `fmt.rs`, the two types' `Debug`. Counted
  by the script of this task's first entry.

- **Effort**: the session of this task's first entry; this specification
  was committed at 15:15 UTC, by the commit's time. The contract was
  drafted and checked in scratch copies before the first entry's commit.
  Runs:
  - three commands that ran the pinned `verus` binary on copies in a
    scratch directory outside the repository: a first draft with a
    throwaway body, 14 verified and 1 error, the stub; the module beside
    the parts of its parent that it uses, 9 verified and 3 errors, the
    three items above, and the same with a throwaway body and proofs,
    accepted whole; and both again after a clause was added to
    `lemma_dn11_the_bound` (Mutants), 9 verified and 3 errors, and 15
    verified and 0 errors (Spec review);
  - no focused run in the repository: the gate's own report names the
    failing items (Notes);
  - the stages of `just quick` apiece on the tree as committed (Notes).

- **Exec bugs a failed proof exposed**: none. No body is written.

- **Second statements**:
  - DN-9: the clause that `Empty` is answered exactly for a name of no
    characters, and the first case.
  - DN-10: the clause for `Blank`, written with vstd's `is_white_space`,
    its specification of `char::is_whitespace`, and not with the rule's
    own `spec_space`; `lemma_dn10_white_space`, that the two agree on
    every character, with eleven characters in values, a zero-width
    space and a byte-order mark among those that are not white space;
    and two cases.
  - DN-11: the clause for `TooLong`, written over the name's UTF-8
    encoding with the number 64; `lemma_dn11_the_bound`, that a name
    within the bound has at most 64 characters, that for ASCII the bound
    is 64 characters, and that 33 characters outside ASCII are too long;
    and the cases of 64 letters, 65 letters and 65 spaces.
  - DN-12: the clauses for `Flagged` and for a permit, written over
    `spec_flags` and the confirmation itself;
    `lemma_dn12_what_a_confirmation_changes`, relational; and
    `lemma_dn12_which_confirmation`.
  - DN-13: the clause that the permit's name is the name asked about,
    and `lemma_dn13_cases`, with a name between two spaces that is sent
    as typed.

- **Mutants**: planned, for the verus-prover to apply once the body is
  written; the specifier ran none.
  - Slips in the body: the length counted in characters; the bound taken
    as `>= 64`; a name blank when its first character is white space;
    the ASCII space the only white space; `Blank` answered before
    `TooLong`; the last entry that flags answered in place of the first;
    the confirmation taken as given whatever name it is for; a confirmed
    name that no entry flags refused.
  - Misreadings, each applied to the body and the specification function
    together:
    - "a confirmed name is sent, empty or not": the clause for `Empty`,
      the first clause of `lemma_dn12_what_a_confirmation_changes` and
      the first case reject it;
    - "white space is the ASCII space", or "ASCII white space": the
      clause for `Blank`, `lemma_dn10_white_space` and the case with an
      ideographic space reject both;
    - "a name is trimmed before it is judged and sent": the clause that
      the permit's name is the name asked about and the case of a name
      between two spaces reject it;
    - "the bound is 64 characters": the clause for `TooLong` and the
      last clause of `lemma_dn11_the_bound`, on 33 characters outside
      ASCII, reject it. That clause was added for this mutant: every
      case is ASCII, where bytes and characters count the same;
    - "any confirmation sends a flagged name": the clause for `Flagged`
      and `lemma_dn12_which_confirmation` reject it;
    - "a confirmation is needed for every name": the last clause of
      `lemma_dn12_what_a_confirmation_changes` and the cases with an
      empty avoid list reject it;
    - "invisible characters count as white space": the cases of a
      zero-width space reject it, on purpose; Q261 asks whether that is
      wanted.

- **Second check**: the row "Device names" of
  [Property tests in the shell](verification.md#property-tests-in-the-shell)
  does not cover DN-9 to DN-13. Their test is an open item of
  [TODO.md](../TODO.md), to be written with `rename_step`'s call (plan
  task 4C) and by neither Verus role. Until it exists the properties,
  once proved, are verified against an unchecked specification. The
  properties are on the high-stakes list, so the owner's reading of the
  top-level `ensures` is the other check (Spec review).

- **Human help**: none.

- **Unsupported features met**: none. vstd specifies what the body
  needs: `char::is_whitespace`, a string's characters by index, and
  `str::as_bytes` with the UTF-8 encoding.

- **Trusted assumptions added**: none.

- **Spec review**: not reviewed by a person yet. The properties joined
  the high-stakes list with this commit
  ([implementation/verus.md](implementation/verus.md#specifications-that-catch-a-wrong-rule)),
  since they decide what is published as the device's name; the
  specifier's report quotes the function's top-level `ensures` for the
  owner. What the specifier checked the specification against:
  - D23's sentence on an empty name, the design's section
    ([privacy-and-security.md](privacy-and-security.md#user-agent-and-device-display-names))
    and TODO.md's item;
  - DN-3, DN-6 and DN-7: the bound, the first entry that flags, and that
    nothing alters the name;
  - `rename_step` and the rename dialog, read before the contract was
    frozen: the step refuses the empty name and takes the confirmation
    as a yes or no, and the dialog compares the name it warned about
    with the field's text. The contract takes the confirmed name, so
    that comparison is the core's;
  - vstd at the pinned release, in the cargo registry: `is_white_space`
    lists the 25 characters of `White_Space`, the same as `PropList.txt`
    of Unicode 18.0.0 (dated 2026-08-07, read 2026-12-12);
  - Synapse's limit on a device name, 100 (`MAX_DEVICE_DISPLAY_NAME_LEN`
    in `synapse/handlers/device.py` at commit `d61bdff7a445`, of March
    2025, read 2026-12-12; the current branch was not read again, and
    that it counts characters is inferred);
  - a throwaway implementation, in a scratch copy outside the
    repository: a body that calls `check_typed`, and proofs of the five
    lemmas, which Verus accepted whole (15 verified, 0 errors) with
    vstd's specifications alone. So the contract can be met without a
    trusted assumption, and the stub's refusal shows that a function
    which always refuses does not meet it. The refusals' conditions
    exclude one another in the order given, so the contract names one
    answer. The throwaway body and proofs are not committed and were not
    handed on: the prover writes its own.

- **Upgrade breakage**: none yet.

- **Left unverified**: the caller, which does not ask yet (plan task
  4C): that `rename_step` asks for every name and `rename_device` sends
  the permit's name, and that the confirmation is the text the dialog
  warned about. The section's "Not proved" lists the rest.

- **Notes**: the frozen-spec commit fails `just verify` on purpose. The
  gate on `kyubi-core` gives 3,609 verified and 18 errors, every one a
  postcondition: the three items above and the fifteen that this task's
  two earlier entries left. The other stages passed on the committed
  tree, as in this task's first entry.
