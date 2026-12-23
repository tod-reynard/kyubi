# TODO

Planned work, by topic. Format and rules are in
[AGENTS.md](AGENTS.md#todos). Design detail lives in
[docs/](docs/README.md); entries link to it rather than repeating it.
The order in which this work is done, grouped into milestones M0 to M6
with exit conditions, is in [docs/milestones.md](docs/milestones.md).

## Decisions waiting on the user

- [ ] Answer the user-owned questions still open in
      [open-questions.md](docs/open-questions.md#for-the-user). Those
      listed on 2026-12-03, after Q19, Q20, Q68, Q102, Q106 and Q112
      were answered for M6, and still open: Q85 (live keystroke sessions
      in a separate Windows session) and Q120 (Tor gate delays). Q84
      (Kani on Linux) was answered on 2026-12-18 (D105). Q114, Q115 and
      Q119 were answered on 2026-12-12 (D78), Q138 on 2026-12-12 (D80),
      and Q116 and Q117 (typeface and design language/marks) on
      2026-12-16 (D91) and 2026-12-17 (D97, D98). Q121 (the key request
      a pooled decryption can still queue), listed here then, had been
      answered on 2026-12-02 (corrected 2026-12-12). Later questions are
      listed in the file alone. Done when each has a recorded answer and
      the documents that link to it are updated.

- [ ] Review what the M6 F4c run wrote where the design was silent
      (2026-12-04). Each is in the code and proposed in its document:
  - the device-name word lists, 512 words the agent wrote; section 5 of
    verification.md requires a review by hand that they are inoffensive
    and non-identifying. The copy to read is
    `crates/kyubi-matrix/tests/golden/device-name-words.txt`;
  - the allow-list of sniffed types and their extensions, 17 entries
    ([privacy-and-security.md](docs/privacy-and-security.md#file-names-bodies-and-generated-text));
  - two readings of
    [verification.md §17](docs/verification.md#17-attachment-decisions):
    a kept original name that is empty counts as not kept (AT-4), and a
    finding of kind `Unknown` counts like any other (AT-6);
  - what section 16 of verification.md fixed for the rich-text sanitizer
    where the design left room: flat token lists for the input and the
    model, and the smaller readings its ledger entry lists. The contrast
    rule of HS-7 and the dropping of background colours are
    [Q142](docs/open-questions.md#for-the-user);
  - the two questions the run left in
    [open-questions.md](docs/open-questions.md#for-the-user), Q140 (a
    poll end's text) and Q141 (a failed re-parse), were answered on
    2026-12-12 (D80); the item for D80's answers carries the changes.

  Done when each is confirmed or changed, with the change recorded in
  its document.

- [ ] Review what the M6 R2-B specifications read where the design was
  silent (2026-12-07). Each reading is listed in its section of
  [verification.md](docs/verification.md) "for the owner to confirm",
  and nothing calls the functions yet, so a change costs a specification
  and no behaviour:
  - [Q159](docs/open-questions.md#for-the-user) (whether the Unix
    directory check also reads the owner). The other three questions
    listed here were answered on 2026-12-12: Q160 (D78), Q161 and Q162
    (D80);
  - [§20](docs/verification.md#20-storage-decisions), ST-11: any
    permission bit of the group or of everyone else refuses a mode, and
    the owner's bits are not judged;
  - [§13](docs/verification.md#account-policy-and-accepted-urls), NP-9:
    with `network.tor.detect_environment` off a `tor` account may start
    on Tails;
  - [§13](docs/verification.md#isolated-slots), EG-21 to EG-24: an
    isolated slot is for an account and a host, whatever the port; a
    `turns` URI over UDP is dropped; a room whose encryption is not
    known gets no URL preview; a click loads media under `never` too;
  - [§4](docs/verification.md#4-matrix-identifier-and-uri-parsers),
    ID-15: a `%` in an identifier is written as `%25` in a `matrix:`
    URI, where ruma leaves it;
  - [§17](docs/verification.md#17-attachment-decisions), AT-9 to AT-19:
    which JPEG markers count as coding segments, that a PNG and a GIF
    end at their end marker as a JPEG does, that an upright image gets
    no orientation block, that the block is big-endian, and that the
    saved name appends the sniffed type's extension and never replaces
    the offered one.

  Done when each is confirmed or changed, with the change recorded in
  its document and, where a specification changes, in a ledger entry.

- [ ] Review what `kyubi-media`'s first code chose where the design was
  silent (M6 R4-A, 2026-12-07). Each is in the crate's module docs:
  - Q186 and Q187 were answered on 2026-12-12 (D80): a type with no
    parser is a finding the user may confirm, and benign parts of a keep
    list are not findings; the item for D80's answers carries the
    changes;
  - Q255, which the `attachment` fuzz target found on 2026-12-12: an MP3
    with bytes between its ID3 tag and its first frame no longer sniffs
    as MP3 once `lofty` has stripped the tag, which keeps those bytes.
    The target asserts that a strip keeps the type for images only until
    Q255 is answered (`fuzz/fuzz_targets/attachment.rs`);
  - the signatures `sniff` reads, the ISO media brands among them
    (`src/sniff.rs`), and what counts as plain text (UTF-8 with no
    control character but tab, line feed, form feed and carriage
    return);
  - the decoding limits, 16,384 pixels a side and 512 MiB, `image`'s own
    default (`src/decode.rs`);
  - which EXIF fields, track entries, audio items, PDF Info keys and ZIP
    entry facts count as which finding kind (`src/metadata.rs`,
    `src/inventory.rs`); a video's duration and frame size are not
    findings, and a HEIC or AVIF image is judged by its EXIF block
    alone, so one with XMP and no EXIF is sent without a question while
    the strip setting is off or ffmpeg cannot run.

  Done when each is confirmed or changed in the code and its document.

- [ ] Review what the M6 R4-C specifications read where the design was
  silent (2026-12-07). Each reading is listed in its section of
  [verification.md](docs/verification.md) "for the owner to confirm".
  Since 2026-12-07 (M6 R6-A) the shell calls the removal (ST-13 to
  ST-17), so an answer to Q193 that changes it now changes behaviour
  too: the run's steps or a registry field change. (The marker position,
  MK-2 and MK-3, and with it Q191, went with D140 on 2026-12-21: no
  colour comes from an account's place.) The other functions are not
  called yet, and a change to them costs a specification and no
  behaviour:
  - three more questions in
    [open-questions.md](docs/open-questions.md#for-the-user): Q192 (the
    account state's other edges: a soft sign-out answered with another
    device, a restart by pause and resume, `Starting` before `Syncing`,
    and what a waiting Tor account shows), Q193 (removal: the secrets
    before the directories, one removal at a time, and what a start
    makes of a removal the process died in), Q194 (cross-verification:
    an unordered pair, `tor-external` as a Tor account, one user ID
    logged in twice, a pair of two profiles). Q195 (profiles in the
    layout) was answered on 2026-12-12 (D79);
  - [§18](docs/verification.md#18-account-state), AS-9 to AS-15: an
    entry that is not enabled starts `Paused` without its keys being
    read; only the `tor` policy waits for the bridge; a pause is taken
    from every state but the signed-out two; a hard sign-out and a
    locked account always replace the store;
  - [§20](docs/verification.md#20-storage-decisions), ST-13 to ST-17:
    the question about the settings is asked in the dialog; a failed
    step ends the run and keeps the registry entry; "Forget locally" is
    not held back by the key-loss check;
  - [§25](docs/verification.md#25-verification-actions), KV-9 to KV-12:
    a master key is the first Ed25519 key of the identity, 32 bytes; a
    refused comparison spends the query permit;
  - [§1](docs/verification.md#1-workspace-and-layout-tree), LT-44 to
    LT-46: an account listed under two profiles, or not at all, is at
    home nowhere; the profile is asked before `open`'s own refusals.

  Done when each is confirmed or changed, with the change recorded in
  its document and, where a specification changes, in a ledger entry.

- [ ] Keep the trial `gui-windows` job or drop it (from "CI as the gate
      before master", now under Done). ci.yml's `gui-windows` job builds
      the Windows automation build, uploads it as an artifact and runs
      the gui tier with it. It has passed on every run read since
      2026-12-07, ci.yml run 48952110096 (`ci/stack3` at `321f51c`,
      whose tree master `3391457` carries; every job passed, 2026-12-12)
      among them, but it is a trial outside `gate`'s `needs`
      ([testing-and-automation.md](docs/testing-and-automation.md#ci-as-the-gate)).
      Keeping it adds it to `gate`'s `needs`; dropping it removes the
      tier and keeps the build, which `just ctl-fetch` downloads. The
      owner decides; it has no Q-number. Done when the choice is
      recorded in testing-and-automation.md and ci.yml matches it.

- [ ] Whether master gets a ruleset (from "CI as the gate before
      master", now under Done). Master has no ruleset and no branch
      protection (`gh api` read 2026-12-07). Since
      [D93](docs/architecture.md#decision-records) the commit pushed to
      master is the one `gate` passed on, so a ruleset that requires
      `gate` should admit it; under D76 it would not have. The four-push
      probe in
      [testing-and-automation.md](docs/testing-and-automation.md#ci-as-the-gate)
      also pushes a branch that is not `ci/*`, which needs the owner's
      go-ahead. The owner decides; it has no Q-number. Done when
      testing-and-automation.md records why master stays without a
      ruleset, or the ruleset is probed and turned on, with its
      evidence.

- [ ] Review what the specifications for the owner's answers of 2026-12-12
  read where the answers were silent (M6 task 2D). Each reading is
  listed in its section of [verification.md](docs/verification.md) "for
  the owner to confirm", and no reading is in behaviour until its
  property is proved:
  - [Q263](docs/open-questions.md#for-the-user), hint rows
    ([§15](docs/verification.md#15-keyboard-tools), KT-19): a chain of
    overlapping targets is one row, edges that touch do not overlap, a
    target of no height, and the order of targets with one left edge.
  - [Q264](docs/open-questions.md#for-the-user), redirect hops and media
    ([§13](docs/verification.md#redirect-hops), EG-25 to EG-27): a plain
    hop from one onion host to another is refused, the trailing dot
    counts on every isolated slot and not for the slot's own key, a
    setting that cannot be read holds another server's media back, and
    the account's own server is its user ID's server name, byte for
    byte.
  - [Q265](docs/open-questions.md#for-the-user), notifications
    ([§10](docs/verification.md#10-notification-decision), NT-21 to
    NT-24): a merged notification takes the stricter of each setting,
    the room is named at every content level and in the title, and a
    room of unknown encryption follows the setting as an encrypted one
    does.
  - [Q266](docs/open-questions.md#for-the-user), the log redactor
    ([§6](docs/verification.md#6-log-redactor), LR-9): a room ID with a
    domain still spans a localpart with spaces, bytes from `0x80` up
    belong to a span, and punctuation does not end one.
  - [Q267](docs/open-questions.md#for-the-user), the layout
    ([§1](docs/verification.md#1-workspace-and-layout-tree), LT-48 to
    LT-51): a loader refuses a whole session for one panel of an account
    not at home and drops nothing, the rows stay an argument, and the
    plain edits and loaders stay public beside the checked ones.
    Answered 2026-12-18 (D110): the loaders drop such panels and restore
    the rest; specified, audited and proved the same day (LT-50).

  Done when each is confirmed or changed, with the change recorded in
  its document and, where a specification changes, in a ledger entry.

## Workspace

- [ ] What the mouse cannot do yet
      ([D200](docs/architecture.md#decision-records), the table in
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#for-newcomers-and-power-users-alike);
      gaps read in the code on 2026-12-22). *Problem:* each of these is
      expected of any chat app and missing. *Intended outcome:* a filter
      that matches nothing offers a button that clears it (the start
      panel's buttons are built, D205); verification, which the account
      manager starts, opens in the one place and not in a split beside
      it, without a click elsewhere ending it unseen; and the
      description in `crates/kyubi/Cargo.toml` no longer calls kyubi
      keyboard-driven. *Done when* each has a view test that uses the
      mouse alone, and the table says built.

- [ ] Finish the move to `gpui` 0.3.0 (D137, landed 2026-12-21). The move
  type-checked, passed clippy and the GPUI-facing tests on Linux; what
  it left:
      - **Citations.** Code comments that cite GPUI were re-read against
      0.3.0 and updated, except `workspace/window_geometry.rs` (line
      numbers in `gpui-pre-windows` and `gpui-pre-macos` `window.rs`)
      and `walk_tests.rs`'s hover note (B69). About 270 lines across
      `docs/` still cite `gpui-pre` 0.3.14 as read on their dates;
      each claim a design or code path depends on is re-read in 0.3.0
      and its citation updated. - **gpui-component 1.1.0**
      (2026-12-21) resolves under the seven-day cooldown from
      2026-12-28; bump `gpui-component` and `gpui-base` then, with the
      GPUI it pins. - **On screen.** A bundled COLRv0 face drawn in
      colour on macOS and Linux (D133's condition) is read in the
      sources, not seen; an automation screenshot on each settles it.
      Done when the citations name 0.3.0 or a dated earlier read, the
      1.1.0 bump has landed, and the screenshots are recorded.

- [ ] What the login form still lacks
      ([accounts-and-crypto.md](docs/accounts-and-crypto.md#adding-an-account),
      [D310, D311](docs/architecture.md#decision-records)). The form
      takes every policy, a password, single sign-on and OAuth since
      2026-12-22 (Done, below). Left: QR login (MSC4108), which is under
      D311's rule because it registers a client; a QR code of the login
      page's address, for Tor Browser on another device; a device name
      the user types or generates; clearing the device name an OAuth
      server makes from the browser, which waits on
      [Q12](docs/open-questions.md#settled-by-a-test-or-prototype); and
      three limits of matrix-sdk 0.20.1's OAuth, for a running account
      (found by the shell-reviewer, 2026-12-22): a refresh of the tokens
      that the server never answers holds up every request of the
      account, since the SDK gives it no time limit; the endpoints are
      read again for each refresh and for the sign-out without the core
      judging them; and after a restart the log's redactor is not told
      the OAuth server's name, which reqwest's `debug` records then show
      if the user has turned those on. OAuth was tested against a mock
      server and a stand-in, not against MAS or another real server.
      Done when each is built with a view test or refused by a decision,
      and one OAuth login has run against Synapse with MAS.

- [ ] GitHub's Dependabot security update for `rsa` fails on every push
      to `master` (runs 47499688773, 47544222174 and 47627560085, from
      2026-12-05). Alert 1 (GHSA-c38w-74pg-36hr, RUSTSEC-2023-0071) is
      `rsa` 0.9.10 in `tor/Cargo.lock`, through arti; the job reports
      `security_update_not_possible` because arti's requirements allow
      nothing newer, and the fix is 0.10.0. There is no
      `.github/dependabot.yml`: the job comes from the repository's
      Dependabot security updates setting, so no configuration of ours
      is wrong. `deny.toml` already ignores the advisory with its reason
      and an expiry of 2027-03-01
      ([dependencies.md](docs/dependencies.md#the-first-lockfiles)). The
      owner may dismiss the alert as a tolerable risk with the same
      reason, which stops the failing job, or leave it. Done when arti
      takes `rsa` 0.10 and the alert closes, or the alert is dismissed.

- [ ] A `deny.toml` skip list for duplicate crate versions, one entry
      per duplicate with its reason. The first lockfiles have about 110
      ([dependencies.md](docs/dependencies.md#the-first-lockfiles));
      `just deny` shows errors only until then, and `just deny-dups`
      lists them. Done when `cargo deny check bans` prints no
      `duplicate` warning that the skip list does not explain.

- [ ] HEIC and AVIF through the user's ffmpeg, and `kamadak-exif` as the
      image re-parser ([D51](docs/architecture.md#decision-records) and
      D52, from Q106, Q112 and Q126, 2026-12-03). `kamadak-exif` is
      declared and reads the EXIF of every image `kyubi-media` parses
      and writes (2026-12-07, M6 R4-A); the ffmpeg route is not built,
      and the step returns `MediaError::FfmpegNotBuilt` where the action
      needs it. Done when an attached HEIC or AVIF file, written to a
      private temporary file that is deleted afterwards, is converted by
      the configured ffmpeg, or by one found on `PATH` after the user
      approves its path once (the answer saved to
      `privacy.attachments.ffmpeg_path`), its PNG output goes through
      the image pipeline and the `kamadak-exif` re-parse, ffmpeg has its
      egress inventory row, a `tor` account is offered only the
      plain-file route while
      [Q107](docs/open-questions.md#settled-by-a-test-or-prototype) is
      open, and tests cover each route.

      Built 2026-12-12 (M6 plan task 5C), in `kyubi-media` only:
      `kyubi_media::ffmpeg` runs a given ffmpeg with D52's arguments for
      HEIC and AVIF (a private input file, deleted afterwards whatever the
      outcome, one PNG frame on standard output) and with the documented
      ones for MP4 and `QuickTime` video (standard input, plus the
      `-movflags frag_keyframe+empty_moov` a pipe needs), each with an
      empty environment (D20), standard error discarded, a 60-second
      timeout and a 512 MiB output bound, and refuses a `tor` or
      `tor-external` account itself. The processing step runs it where
      `attachment_action` answers an ffmpeg action: a converted HEIC or
      AVIF frame is decoded and re-encoded like any still image (since
      2026-12-22, D290); a video is stripped
      and parsed again. `privacy.attachments.ffmpeg_path` is registered
      (application, restricted), `FfmpegPath` reads it and
      `find_on_path` finds an `ffmpeg` in `PATH`'s absolute directories.
      Egress inventory row 48 and its D16 review are in
      privacy-and-security.md. Tests in `kyubi-media`'s `ffmpeg` module:
      no ffmpeg, Tor accounts (`Tor` and `TorExternal`, nothing run or
      written), an ffmpeg that cannot start, the setting's readings, the
      `PATH` search, and, with a real ffmpeg found on `PATH` (skipped with
      a message where there is none, as in CI): an approved `PATH` ffmpeg
      stripping the corpus's MP4 and `QuickTime` clips, the configured
      one converting an AVIF it wrote, and a failed conversion leaving no
      input file. Run locally on Windows with ffmpeg 9.1 on 2026-12-13.

      Left, and why: the account actor gives the step no ffmpeg
      (`kyubi_matrix::account::attachments::settings`), because a
      video whose
      `moov` box follows its media cannot be read from a pipe
      ([Q300](docs/open-questions.md#for-the-user)). When
      Q300 is answered: the actor reads `privacy.attachments.ffmpeg_path`,
      makes the owner-only directory under the data root
      (`kyubi_platform::set_owner_only`) and builds the `Ffmpeg`; the
      review panel asks the user once to approve the full path of an
      `ffmpeg` on `PATH` and writes the answer (a path, or `none`) to the
      setting, as a named action with its key binding, palette entry and
      a11y id (D25); and a test drives that approval through the actor.
      Whether the whitelists hold against crafted input stays Q107.
      Before the actor turns ffmpeg on, the decisions over plain data
      that `kyubi_media::ffmpeg` makes in the shell move to `kyubi-core`
      under [D15](docs/architecture.md#decision-records), through the
      verus-specifier and the verus-prover: how
      `privacy.attachments.ffmpeg_path` is read (`FfmpegPath::from_setting`:
      a path, `none` or unset), which ffmpeg is offered and when it
      counts as approved. `refuse_tor` may stay as a second guard beside
      the core's answer. The owner's evaluation of a keep-list container
      stripper without ffmpeg (2026-12-13) may replace the video route
      and part of the HEIC and AVIF route; wait for its research record
      before building more here.

- [ ] The chord-only `standard` keymap preset
      ([D28](docs/architecture.md#decision-records),
      [D50](docs/architecture.md#decision-records)). Built 2026-12-07
      (M6 R6-B): `kyubi-ui`'s `keymap.rs` holds both presets in one
      table, each row marked with the presets that have it. `standard`
      leaves out every row whose first keystroke is a bare printable key
      or `space`, and `ctrl-,`, and adds D50's `secondary-shift-h`, `-l`
      and `-j` (`workspace::FocusDock`), `secondary-shift-e`
      (`OpenNavigator`) and `secondary-,` (`OpenSettings`), bound in
      `Workspace` so that they work in text. `kyubi` reads
      `keymap.preset` once at startup and binds that preset. Tests:
      `kyubi-ui`'s `keymap::tests` (every row of each preset loads,
      binding a preset adds exactly its rows, no `standard` binding
      starts with a bare printable key or `space` as GPUI parses it,
      D50's chords are in `standard` alone) and
      `workspace::preset_tests` (each chord, typed in the composer, runs
      its action; the palette lists every action the vim-like preset
      binds and `standard` leaves unbound, except six that take
      arguments, which the test names). Compiled under `just check`;
      CI's test job is their first run.

      Built 2026-12-12 (M6 4B): `secondary-shift-o` runs
      `workspace::OpenLayout` (*Done*, "Named layouts"), and the palette's
      preset entries (below) reach `ToggleDock`, `ToggleDockAutoHide`,
      `MoveToRegion`, `MoveGroupToRegion` and
      `navigator::BrowseAccount` in `standard`; `preset_tests` checks
      both (its list of unreachable actions is empty) and
      `keymap::tests` the new chord. Compiled under `just check`; CI's
      test job is their first run.

      Left: module fragments are bound
      whatever the preset, `space` and bare keys included
      ([Q202](docs/open-questions.md#for-the-user)); the `ctrl-w`
      sequences stay in both presets
      ([Q203](docs/open-questions.md#for-the-user)); and a preset changed
      in a running session takes effect at the next start. Done when
      `standard` loads the chords of
      [The standard preset](docs/ui-and-keyboard.md#the-standard-preset)
      with no bare-key or `space` binding, and a test shows each listed
      chord dispatching its action and the palette reaching the rest.

- [ ] Saved layouts, what D480 leaves
      ([Layout presets and saved layouts](docs/ui-and-keyboard.md#layout-presets-and-saved-layouts)).
      Saving, opening, renaming, replacing and deleting them is built
      (*Done*, "Named layouts"). Four things are left, each its own
      piece of work.

      First, the mutation pass of component 116 and of its second check
      by someone who wrote neither
      ([D84](docs/architecture.md#decision-records)). *Done when* the
      ledger records it.

      Second, drafts that outlive the previous layout: a second layout
      opened loses the unsent drafts of the first, since they live in
      their composers until drafts are stored with the account. *Done
      when* a draft is there again after two other layouts were open.

      Third, an arrangement as a plain file, to share or to keep beside
      one's configuration. It names no room, but its navigation panels
      name `acct-id`s, which an export has to leave out. *Done when* one
      is exported from one profile and opened in another.

      Fourth, late answers in the workspace walk (B433, B434): sends,
      links, direct chats and room names. *Done when* its actor holds
      such answers over other steps, and it judges that a waiting send
      or question is in a panel of the account and room it came from.

- [ ] A workspace as its description, for saving (a spec for the
      verus-specifier; D8, D15, D17, D71, D77). Saving a named layout
      (above) and the session (`session/windows.enc`,
      [Persistence](docs/ui-and-keyboard.md#persistence)) need the
      workspace as the plain data the loaders read, and `kyubi-core` has
      none (2026-12-12: no function returns a `LayoutDesc` but
      `restore.rs`'s private `merge`). Input: a `Layout`. Wanted: a
      `LayoutDesc` that is well formed (`desc_wf`) and that
      `from_nested` loads to the workspace's arrangement up to a
      renumbering of nodes and panels: the same trees, weights, dock
      sizes and visibility, panel facts, links, thread marks, focus and
      focus history, with every preview panel and its mark left out and
      no zoom, as Persistence says a save keeps; and composed with
      `shape_only` for the shape-only form. Done when the function and
      its property are specified and proved with their ledger entries,
      and the shell's save calls it.

      Specified 2026-12-13 by the verus-specifier as LT-53 to LT-55
      ([verification.md](docs/verification.md#1-workspace-and-layout-tree),
      "A workspace as its description"): `Layout::describe` in
      `kyubi-core`'s `layout/describe.rs`, a frozen spec.

      Proved 2026-12-13 by the verus-prover, without a change to the
      frozen spec (ledger entry "Workspace and layout tree (a workspace
      as its description), verified"). The body closes the previews on
      a copy of the arena with `close_op`, lowest `PanelId` first,
      pinning the focus history after each close through `set_mru` and
      `focus_set`, since `close_op`'s contract leaves it open when a
      group goes; then writes the marks and docks a save keeps, numbers
      each region's nodes and panels by their place in its tables, and
      writes the description from those tables. Two lemmas in
      `layout/arena.rs` give the docks' domains and that live nodes are
      at most `u32::MAX`. Evidence: the gate on `kyubi-core`
      (`--no-cheating`, in `just check`) passes with 3978 verified and 0
      errors, and `just lint`'s Verus API scan passes.

      Specified again 2026-12-14 by the verus-specifier, for the second
      independent mutation pass's findings (the item "Take the second
      independent mutation pass's findings" below): six lemmas in
      `layout/describe_props.rs` say three rules of LT-53 a second
      time and read a clause of LT-54 that nothing read
      (verification.md, "Three rules said again, and a reader for a
      fourth"; ledger
      entry "Workspace and layout tree (what a save keeps, said
      again)"). It is a frozen spec: the lemmas have empty bodies, and
      no spec function, contract or earlier lemma changed. Open for the
      verus-prover: the bodies of
      `lemma_lt53_previews_leave_and_start_panels_stay`,
      `lemma_lt53_every_kept_panel_is_described`,
      `lemma_lt53_the_docks_a_save_keeps`,
      `lemma_lt53_an_emptied_dock_is_described_hidden` and
      `lemma_lt53_the_start_panel_stands_where_the_highest_preview_stood`,
      without a change to a statement; one that proves false of `close`
      or of the loaders goes back to the specifier. The sixth,
      `lemma_lt54_no_link_is_described_twice`, verifies with its empty
      body. Until then the gate on `kyubi-core` fails on exactly these
      five (3988 verified, 5 errors, 2026-12-14). Also
      for the prover, from the pass: five private proofs of
      `layout/describe.rs` (`lemma_ex_history`,
      `lemma_ex_swapped_facts`, `lemma_ex_tabs`, `lemma_ex_weights`,
      `lemma_renumber_acyclic`) exceed the resource limit in 23 of the
      29 runs of the pass that change that file, even when only a
      function is added, and the first four prove the negative cases of
      `lemma_lt54_renumbering_in_values`. The new lemmas are in a file
      of their own so that `describe.rs` is as it was, but their proofs
      will want its private lemmas (`lemma_kept_trace` and `kept_upto`,
      `lemma_saved_from_wf`, `lemma_written` and the tables'), and
      opening those changes the file: make the five proofs hold under a
      change first (smaller steps, an opaque definition, or a file of
      their own), and say in the ledger what was done. Done when the
      gate passes with the five proved and those five proofs pass in a run
      that changes `describe.rs` elsewhere.

      Proved 2026-12-14 by the verus-prover, without a change to a
      statement (ledger entry "Workspace and layout tree (what a save
      keeps, said again), verified"): the five lemmas of
      `describe_props.rs`, with four private helpers there (a node's
      region holds a panel, a kept panel keeps its region, no close
      before the centre's highest preview makes a start panel, and the
      closes after it leave the centre alone); `describe.rs` opens
      `kept_upto`, `lemma_kept_trace` and `lemma_centre_root_holds` to
      its sibling modules. The five fragile proofs now read `renumber`
      through one small lemma each and hide it otherwise, which cut
      their resource use four to seven times for the four `lemma_ex_*`
      and by a third for `lemma_renumber_acyclic`. The gate on
      `kyubi-core` passed in three consecutive runs, each with another
      unrelated function added to `describe.rs` (a lemma at its top,
      clones of the five proofs, a spec function and a lemma at its
      end), and on the committed bytes in `just check`. The pass's
      failures themselves were not reproduced: clones beside the
      original bodies passed too, so that the five no longer tip is
      tested against these three changes, not shown in general.

      The session save below was built 2026-12-19 on D110, which
      answered Q307 and replaced these readings (a save keeps every
      preview as a preview); what follows is kept as it was written.

      Open for the shell (both done: the session on 2026-12-19,
      `workspace::SaveLayout` on 2026-12-23): `kyubi-ui`'s session save and
      `workspace::SaveLayout` call `describe` (after `shape_only` for
      the shape-only form), write the tables as the nested file form and
      keep the file they have on `Exhausted`. What a call would build
      into behaviour, and so waits on
      [Q307](docs/open-questions.md#for-the-user): that a preview is
      left out as `close` closes it, lowest `PanelId` first, the weight
      of a removed group going to its sibling; that a centre of previews
      alone is saved as a start panel; that a start panel with a preview
      mark stays and a thread mark whose timeline was a preview goes;
      that an emptied dock is saved hidden and a hidden dock focus fell
      into shown; that the focus history is always written; that a
      spent panel counter refuses the save; and that the shape-only
      form blanks before it leaves previews out. That a workspace
      without a preview is saved as it is, less its zoom, and that what
      `from_nested` makes of the description is that arrangement under
      new IDs, is the design's and rests on none of them.

      Open, by neither Verus role
      ([D77](docs/architecture.md#decision-records)): the independent
      test in `kyubi-ui`, its expected values written from
      [Persistence](docs/ui-and-keyboard.md#persistence) and this item
      and not from the specification functions: hand-drawn workspaces
      (the design's nested example; two centre groups with unequal
      weights; a dock with a collapsed group; a thread panel and its
      timeline; target and filter links; a focus history in an order
      that is not reading order; a zoomed group) described and loaded
      back, compared tree by tree by walking both from their roots, with
      tab order, active tabs, weights, dock sizes and visibility, facts,
      links, thread marks, focus and the focus history's order; the
      same with a preview as a second tab, as a group's only tab, as a
      dock's only panel and as the centre's only panel; random edit
      sequences followed by describe, load and describe again, whose two
      descriptions load to the same walk; and the shape-only form of
      each, in which no entry shows a room, thread or space. Added
      2026-12-14, inputs for the rules the second mutation pass found
      stated once: a shown dock whose every panel is a preview, and a
      hidden dock without one; a centre of two tab groups with one
      preview each; a start panel that carries a preview mark (what
      `shape_only` leaves of a preview) beside another centre group;
      and a workspace with several links. What each is saved as is for
      the test's author to write from Persistence and from the readings
      of [Q307](docs/open-questions.md#for-the-user) as the owner
      confirms them, not from this item or the lemmas: whether the
      dock is hidden, which group the start panel stands in, and
      whether the marked start panel stays are those readings.

- [ ] The feature-unification audits as a recipe and a CI job
      ([dependencies.md](docs/dependencies.md#feature-unification-audits)).
      M0 ran them by hand on 2026-11-29 (Q52). Done when `just audit`
      fails on an unexpected answer for each check in that table.

- [ ] The timeline's hover background lags: the live check and a measure
      (the owner, 2026-12-18). Fixed and tested on 2026-12-18 (bug B3 in
      [bug-ledger.md](docs/bug-ledger.md)): the row's inner frame in
      `row_frame` (`crates/kyubi-ui/src/workspace/timeline_view.rs`),
      which carries the hover style, has an ID, so gpui-pre 0.3.14 keeps
      its hover state and notifies the view as the pointer reaches it;
      own and mention rows have a hover too. View test
      `timeline_look::a_row_s_hover_is_drawn_as_the_pointer_reaches_it`
      passes (`on-ci.yml` run 50395031791) and fails without the ID (run
      50395134439, a probe branch since deleted), which confirms the
      cause. What remains: seeing it at once in the live app, and, since
      every notify re-renders the whole `Workspace` entity, measuring a
      hover in a long timeline beside a second panel
      ([plans/performance-and-responsiveness.md](docs/plans/performance-and-responsiveness.md)).
      Done when both are recorded here.

- [ ] The n-th room's test (NV-6, NV-7,
      [verification.md, 22](docs/verification.md#22-account-markers-and-selection-moves),
      [D77](docs/architecture.md#decision-records)). The independent
      check of `kyubi_core::navigator::nth_room`, for neither Verus
      role: every list of up to eight rows, each a space or a room,
      under every `nth` from 0 to 10, against the rule written apart
      with the standard library (the `nth - 1`-th of the indices whose
      row is a room); and, through `nav_rows`, a tree with folded and
      open subspaces and a room under two of them, and the filter's
      matches, where `alt-n` previews the room the user counts. Done
      when the test is in `kyubi-ui` and passes on CI, and the row "The
      n-th room" of verification.md's *Property tests in the shell*
      names it.

- [ ] What the quick switcher does not list yet
      ([D370](docs/architecture.md#decision-records),
      [ui-and-keyboard.md, Quick switcher](docs/ui-and-keyboard.md#quick-switcher)).
      Built 2026-12-22 (Done, "A quick switcher behind `secondary-k`").
      Left: threads that no panel shows, once the window has a list of a
      room's threads to offer; and a room open in another window, marked
      "open in window N", whose `enter` focuses that window. Done when a
      view test goes to a thread and to a room of a second window by
      name.

- [ ] What the new-tab panel does not list yet
      ([D112](docs/architecture.md#decision-records)). Built 2026-12-18
      (Done, "The new-tab panel"): rooms and the views no panel shows.
      Since 2026-12-22 (D370) its entries and their order are the quick
      switcher's, the places focused last first. Left: threads, once the
      threads work gives the window a list of a room's threads to offer;
      and the start panel's recent contexts, once the start panel draws
      them. Done when a view test opens a thread from a new-tab panel
      and the start panel lists what the new-tab panel lists.

- [ ] Deleting a profile ([D134](docs/architecture.md#decision-records),
      [plan](docs/plans/profile-switcher.md)). *Problem:* a profile can
      be made and renamed but not deleted, so one made by mistake stays
      in the switcher. *Intended outcome:* `profile::Delete`, in the
      chip's menu and the palette, deletes the settings directory and
      the saved layout of a profile without accounts, after a question;
      it refuses while an account belongs to it and offers to move them
      (`profile::MoveAccount`), and never deletes `default`. *Done when*
      a view test does each and a new profile of the same name starts
      empty.

- [ ] The first wait of a profile's accounts on Kyubi's own Tor
      ([D134, D312](docs/architecture.md#decision-records)). *Problem:*
      the accounts of a profile start at once when it is activated,
      unless `privacy.timing.within_profile` is on, but one that uses
      `tor` also waits a random time, up to
      `privacy.timing.startup_delay_max_secs`, at its gate once Tor is
      ready. *Intended outcome:* that wait goes for the accounts without
      the setting when the user's own act started them, and stays when
      Tor's coming up would open the gates of two profiles at once, and
      after every outage. *Done when* a test with the stand-in for
      `kyubi-tor` shows each of the three.

- [ ] A second window on another profile
      ([D240](docs/architecture.md#decision-records), Q424). *Problem:*
      one window shows one profile at a time, so two profiles cannot be
      watched side by side. *Intended outcome:* `workspace::NewWindow`
      opens the list of profiles in a second window, and choosing one
      there activates it in that window. *Done when* a view test holds
      two windows of two profiles, each saved to its own entry, and
      closing one leaves the other running.

- [ ] The source panel's encrypted event in its snapshot
      ([D136](docs/architecture.md#decision-records)). *Problem:* the
      panel asks the homeserver for an encrypted row's
      `m.room.encrypted` event, but its snapshot does not say whether it
      is being asked for, shown or missing. *Intended outcome:* a
      `sent_event` field (`asking`, `shown`, `none`, `failed`) in the
      source panel's view model, with the automation protocol bumped.
      *Done when* a view test reads each state from the snapshot.

- [ ] The v1.20 additions to the rich-text allowlist
      ([spec v1.20](https://spec.matrix.org/v1.20/client-server-api/#mroommessage-msgtypes),
      read 2026-12-21). *Problem:* the sanitizer follows the v1.19 list;
      v1.20 lists `target` on `a` and `width` and `height` on `img`, and
      the deprecated `font` with `data-mx-color` still arrives in old
      messages. (`data-mx-emoticon` and `title` are read since
      2026-12-23, [D510](docs/architecture.md#decision-records).)
      *Intended outcome:* the verus-specifier decides which of them the
      model keeps (`font` read as a coloured `span`), and HS-2 says so.
      *Done when* the spec is frozen, audited and proved.

- [ ] What custom emoji and stickers leave out
      ([D510 to D512](docs/architecture.md#decision-records), built
      2026-12-23). Proposed, each on its own:
  - making and editing a room's image pack, and the account's own, with
    the pictures going through the metadata step of an attachment;
  - enabling a room's pack for every room
    (`Account::set_image_pack_enabled_globally`);
  - moving pictures, which now stand still;
  - a message of custom emoji alone drawn larger, as D266 draws one of
    Unicode's;
  - custom emoji among the picker's recent ones;
  - loading by hand a custom emoji the media settings hold back;
  - the name of a custom reaction
    ([MSC4027](https://github.com/matrix-org/matrix-spec-proposals/pull/4027)'s
    `shortcode`), which matrix-sdk 0.20.1 can send
    (`toggle_reaction_with_extra_content`) but whose timeline does not
    give it out.

  Done when each is built with its view test or turned down.

- [ ] Late answers that move the focus (B301 in
      [docs/bug-ledger.md](docs/bug-ledger.md)). Going to a pinned
      message (`go_to_pinned`) and following a link to a message ask the
      account where it is and go there when the answer comes, wherever
      the user is by then. Done when both give up once the panel they
      were asked from has lost the focus, as `search::Open` and
      `timeline::GoToUnread` do, each with a view test whose account
      answers late.

- [ ] What the message search and the room info view leave out
      ([D360 to D362](docs/architecture.md#decision-records), built
      2026-12-22). Proposed, each on its own:
  - a search of every account of the profile at once, whose requests and
    results keep the accounts apart (D11);
  - messages only the key pool can decrypt (D46), which a search counts
    as not decrypted, and stable polls (`m.poll.start`), which it does
    not read;
  - `before:`, `after:` and `in:` filters;
  - an index of kyubi's own if a search of a large account is slow. The
    time was not measured on one: measure first, on an account with at
    least 100,000 stored messages;
  - the paging keys in the list of messages found, and in the source
    panel;
  - a session on real accounts, which the automation endpoint refuses to
    start on (AG-1, AG-2; D156): its snapshot and its accessibility tree
    would give how many messages a search found with the words redacted,
    so guesses typed one letter after another would tell what they say.
    The same holds for the member list's filter;
  - the place where reading stopped in a thread panel, and the line
    above the first unread message
    ([Q470](docs/open-questions.md#for-the-user));
  - changing a room's avatar, where the account may. Its name and topic
    are in the Manage view (D471), which room info has a button to.

- [ ] A mute waits behind what its account is doing. The account's actor
      takes one command at a time, and opening a room, joining one or
      preparing an attachment waits for the homeserver, so a mute set
      meanwhile is kept only afterwards (found by reading the code,
      2026-12-22; the wait was not measured). Intended: commands that
      only touch what is stored do not wait for the network. Done when a
      test with a slow homeserver sees a mute kept while a room opens.

## Design language

- [ ] Draw the bundled emoji faces in colour on macOS and Linux
      ([D133](docs/architecture.md#decision-records)). D133 was built on
      gpui-pre 0.3.14, which took colour on macOS only from Apple Color
      Emoji and on Linux only from a face named `NotoColorEmoji`, so
      `kyubi_ui::emoji::platform` says bundled faces are drawn in colour
      on Windows only, and `appearance.emoji`'s `twemoji` and `openmoji`
      (and `noto` and `blobmoji`, D212) draw as `system` elsewhere. gpui
      0.3.0 (D137) reads colour from the font's tables:
      `has_color_glyphs` in `gpui_renderer_wgpu` 0.3.0's
      `cosmic_text_system.rs` and `COLR`/`sbix` in `gpui_platform_apple`
      0.3.0's `text_system.rs` (read in the registry source, 2026-12-21;
      untried). On Linux neither face can be asked for by name:
      `load_family` in the same file skips a face without a glyph for
      `m`, which Noto Color Emoji and all four bundled faces lack, so an
      emoji that another installed face such as DejaVu Sans has is drawn
      from that one, as a black outline (seen in messages and in the
      emoji picker, 2026-12-22, B350). An empty `m` added by
      `scripts/fit-emoji-font.py` would let the bundled faces through.
      Done when `platform()` says the bundled faces are drawn in colour
      on every system and a screenshot on each shows the four bundled
      faces in colour.

- [ ] Drop `kyubi_ui::emoji::NEWER`
      ([D212](docs/architecture.md#decision-records)). It lists the
      characters of Emoji 17.0 and 18.0, which `unicode-properties`
      0.1.3 does not know; 0.1.5 does, but `gpui_platform_web` 0.3.0
      requires `=0.1.3`. Done when the crate is at 0.1.5 or later and
      `emoji::tests::the_newest_emoji_are_emoji` passes without the
      list.

- [ ] Decide on switchable icon themes
      ([D210](docs/architecture.md#decision-records)). The owner raised
      them on 2026-12-21 and chose Lucide as the default on 2026-12-22.
      `appearance.emoji` switches the emoji face; icons have one set,
      whose thickness `appearance.icon_stroke` sets
      ([D600](docs/architecture.md#decision-records)).
      [The research](docs/research/2026-12-21-emoji-and-icon-sets.md)
      names the sets with a free licence, Phosphor (six weights) and
      Tabler among them. Done when the owner has said whether kyubi gets
      a second set and which, and either a setting chooses between them,
      with every `Icon` drawn from each set in a test, or this item is
      closed with that answer.

- [ ] Every emoji sequence drawn as Unicode presents it (bug-ledger
      family U, [B89](docs/bug-ledger.md#entries),
      [D133](docs/architecture.md#decision-records)). A view test that
      draws every sequence of Unicode's emoji test list, and every
      character a bundled text face has a glyph for, through each kind
      of text site and each `appearance.emoji` value, and reads from the
      shaped glyphs that a sequence with emoji presentation comes from a
      colour face and one with text presentation from the text face.
      Done when it runs in every `kyubi-ui` run on each OS.

- [ ] View tests of emoji in every kind of site
      ([D133, D640](docs/architecture.md#decision-records)). Every site
      found draws emoji in the chosen face, the input fields and the
      measured width of a sender's name included since 2026-12-23. View
      tests cover a room's timeline, header and replies, the composer
      and the command palette. Done when one shows an emoji run in each
      other kind of site: tabs, the member list, the thread list, the
      pickers and invites.

- [ ] The rest of Suzuri's window
  ([design-language.md](docs/design-language.md#what-the-spec-shows-and-the-app-does-not),
  [design/README.md](docs/design/README.md),
  [D91, D98](docs/architecture.md#decision-records)), left out of the
  pass of 2026-12-16, which put looks and navigation first. Each part is
  done with its action, binding, palette entry and view test (the member
  sidebar lies over the messages of a narrow panel since 2026-12-23,
  `the_members_stand_over_the_messages_of_a_narrow_panel`):
  - the space rail's buttons for threads and invites, and its wide form
    with names (direct messages have theirs in the item
    *The navigator's orders, rows, direct messages and create or join*);
  - how the account trusts a member's identity, in the member list's
    rows;
  - the navigator's filter kept between runs (its folds and browsed
    space are kept per account since 2026-12-20, D118, 5db513b8f; a
    removed account's entry goes with it);
  - an account's own avatar and name read again when they change, not
    only when it starts.

- [ ] The navigator's orders, rows, direct messages and create or join
      ([D175, D176, D177](docs/architecture.md#decision-records),
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#navigator)), asked
      for by the owner on 2026-12-21. *Problem:* the navigator sorts by
      latest activity only, draws one kind of row, mixes direct messages
      with the rooms outside spaces, and offers no way to create or join
      a room or a space. *Done when:* the three records are built, with
      their settings, actions, keys, palette entries, buttons, snapshot
      fields and view tests, RO-1 to RO-8 and RL-23 are proved, and a
      live fixture session shows each. *Built 2026-12-22* but for the
      proofs, which the lists wait for, and the live session.
      *Left for later:*

      - the sender's name before another person's latest message, which
        also ends that a message beginning with "You:" reads as one's own;
      - a room created while a space is browsed put in that space, under
        the core's `space_add_permit`;
      - the homeserver's public directory in the create or join dialog;
      - a public room, with an address, from the same dialog.

- [ ] A link's late answer leaves the focus alone, and no dialog takes a
      character macOS types. *Problem:* the review of the navigator's
      dialog ([B125, B126](docs/bug-ledger.md)) found two older
      siblings: a link that joins a room opens it and takes the focus
      whenever the answer comes (`workspace/rich_rows.rs`), and `alt-n`
      in the attachment review and `alt-h` in the account form are bound
      where option types a character on macOS. *Done when:* a late
      answer opens the room only while the panel the link was in still
      has the keys, those two chords are ones option does not type, and
      the keymap's `AltGr` test walks macOS too.

- [ ] The account's own avatar as an input of the core's `media_loads`.
      Since 2026-12-16 the shell passes it as an item of a private room
      the account has joined (`own_rules` in
      `crates/kyubi-matrix/src/account/avatars.rs`), because the rule
      has no input for it and the owner asked for the accounts' avatars
      in the navigator; the review under D90 found that the shell makes
      up a room's facts there. Waits on the owner's answer to
      [Q160](docs/open-questions.md#for-the-user). Done when `MediaItem`
      says that an item is the account's own avatar, its property is
      specified and proved, and `own_rules` passes no room's facts.

- [ ] Ship the chosen marks with the app: the window and taskbar icon
      from
      [docs/design/brand/kyubi-icon.png](docs/design/brand/kyubi-icon.png)
      (rasterised per platform: `.ico` on Windows, `.icns` on macOS, PNG
      sizes for Linux desktop files), the nine-tails monochrome vector
      [docs/design/brand/kyubi-icon-mono.svg](docs/design/brand/kyubi-icon-mono.svg)
      in `crates/kyubi-ui/assets/icons/kamon.svg`, and the mascots
      ([docs/design/brand/](docs/design/brand/)) on the start panel.
      Done when a release build shows the icon in the title bar and
      taskbar on Windows and the start panel draws the mascot as a
      bundled resource, never fetched
      ([D23, D98](docs/architecture.md#decision-records)).
      *Done 2026-12-20 for Windows and the window bar:* `kamon.svg` is
      the nine-tails mark and the window bar reads `Kyubi`; the `kyubi`
      binary's build script embeds `crates/kyubi/resources/kyubi.ico` (9
      sizes, 16 to 256 px, made by `scripts/make-windows-icon.py`) as
      icon resource 1, which `gpui-pre-windows` loads for the window and
      the taskbar. Left: the `.icns` and the Linux desktop file's PNGs,
      and the mascots on the start panel. *2026-12-21:* the mark is now
      the nine-stroke mark, and the `.ico` takes its sizes up to 48 px
      from `kyubi-icon-small.png`
      ([D129](docs/architecture.md#decision-records)); the `.icns` and
      the Linux PNGs should do the same.

- [ ] Identity colours: follow-ups
      ([D116, D117, D120](docs/architecture.md#decision-records),
      [verification.md §47](docs/verification.md#47-palette-expansion)).
      (1) Time the palette's growth at theme load on CI, in a release
      and a debug build (`kyubi_ui::theme::Tokens::with_expansion`, once
      per process for each theme and switch; the `kyubi-ui` lib tests
      that grow both built-in themes ran in 1.75 s on CI, 2026-12-20).
      (2) A second statement of PX-4 with anchors at uneven hues: the
      mutation pass found that `lemma_px4_band_cases` cannot tell the
      anchors' curve by hue from one by place in the list, since its
      anchors are 180 degrees apart, alone, or at one hue (anchors at 0
      and 9,000 would tell them apart at 4,500); a verus-prover lemma
      closes it. (3) `lemma_expansion_says` in `palette.rs` exceeded the
      default rlimit beside the mutation pass's clones (check ledger,
      2026-12-20) and verifies on master, so it sits near its limit: the
      next proof edit to `palette.rs` gives it room (`spinoff_prover` or
      an rlimit). Done when the time is recorded in
      [verification.md §47](docs/verification.md#47-palette-expansion),
      the lemma is proved and the margin is restored.

- [ ] Property tests of identity colours (UC-7 to UC-13, PX-1 to PX-8;
      [verification.md](docs/verification.md#property-tests-in-the-shell)),
      for neither Verus role (D77), in `kyubi-ui`, written from D116,
      D117, the mockup and the prose of the properties without reading
      the specification functions. Done when tests exist and pass
      against the proved core for: the fixed-point OKLab against the
      floating-point formula over the step-5 grid (within 0.001); the
      expansion of the built-in themes' anchors against a floating-point
      reimplementation of the mockup's `derivedPalette` with the
      readings of §47 (HSV hue for the curve, the four surfaces, the
      cap), the same count and every added colour within the gap of the
      reference's; a seed's colour over every seed of a turn, for
      palettes of one lightness (the nearest hue, as `user_colour`) and
      of several, unexpanded (the nearest hue, as `user_colour`, for
      `kyubi-light`'s anchors, whose chroma spans more than 0.03) and
      grown (the mockup's `userColorFor` in floating point, allowing a
      different answer only where two scores are within rounding);
      `focus_frame` and `element_paint` exhaustively over their inputs,
      built through a `match` with no wildcard. Built 2026-12-20, in
      `tests/core/identity_colours.rs`: `focus_frame` and
      `element_paint` over every input; an unexpanded palette as
      `user_colour` over every seventh seed; PX-2's cases; and the
      growth of `kyubi-light` and of 12 random themes held, in floating
      point OKLab and WCAG's ratio written there, to PX-3 to PX-6 (the
      anchors first, the grid, the least chroma, each surface's floor,
      the gap within 0.002). Left: the fixed-point OKLab against the
      formula over the grid (the core's `oklab` is private: a test needs
      it public or a test-only export), the reference `derivedPalette`,
      and a grown palette's choice against `userColorFor`.

- [ ] Identifiers in the monospace face: what D123 leaves open
      ([D123](docs/architecture.md#decision-records), bug B81 in
      [bug-ledger.md](docs/bug-ledger.md)). Built 2026-12-20: user IDs,
      room addresses and account IDs in `MONO` in the member list, a
      sender's line (with the user ID after the name), the composer's
      hint, tooltips, tab titles, the account manager, the verification
      and Features views, the space browser's prompts and the send
      confirmations; the font check on the bundled Source Code Pro; the
      colour-separation property test; labels that name a sender without
      a display name without their ID. Built 2026-12-22: the thread
      list's root and latest senders (D260, B211). Left: (1) a reply
      preview's sender, and a thread chip's latest sender
      (`RootSummary::latest_sender`), still stand for a sender without a
      display name by their user ID (B81): they need what
      `TimelineRow::sender_id` gives rows, and the reply quote and
      pinned list then draw such an ID in `MONO`; (2) the status line's
      last message and OS notifications draw text the window cannot set
      a face in, and a status message that names an ID stays in the text
      face; (3) once a theme or a setting can change the monospace face,
      the face is checked when it is loaded, as
      `assets::tests::the_monospace_face_tells_look_alike_characters_apart`
      checks the bundled one, and one that fails is refused with a
      message rather than used; (4) a room alias may hold characters
      outside ASCII, whose look-alikes in other scripts no face tells
      apart ([Q397](docs/open-questions.md#for-the-user)); (5) see the
      sender line drawn in a screenshot on CI at a narrow width, where
      the view tests' text system gives every glyph one width. Done when
      (1) carries no ID into a label or snapshot and draws it in `MONO`,
      (3) is built or its setting does not exist, Q397 is answered and
      built (answered 2026-12-20 as D124; built with the item
      "Identifier escapes, component 48"), and (5) is recorded with its
      date.

- [ ] Text geometry over every drawn row: the bug ledger's family G
      ([bug-ledger.md](docs/bug-ledger.md#checks-the-entries-call-for),
      B82 and B83, [D125, D126](docs/architecture.md#decision-records)).
      Two view tests check a timeline row's head: one painted baseline
      row, compared exactly at four scale factors and four text sizes; a
      user ID cut only where the row has no room. Left: the same two
      judgements over every row and header the workspace walk draws
      (thread list entries, the member list, the pinned list, tab
      titles), from the device rows GPUI paints on, so a text on a line
      off the others' baseline or cut with room to spare is found
      without being named; and an ink-profile check of CI screenshots in
      a workflow rather than a script run by hand. Done when the walk
      applies both after every step.

- [ ] Image sampling over every drawn frame: the bug ledger's family M
      ([bug-ledger.md](docs/bug-ledger.md#checks-the-entries-call-for),
      B92, [D143](docs/architecture.md#decision-records)). Every raster
      image is drawn through `kyubi-ui`'s `picture` at its device size,
      and `kyubi-media`'s `sized` tests judge the resize, but nothing
      reads what a frame paints. Wanted: after every step of the
      workspace walk and in the avatar view tests, at scale factors 1,
      1.25, 1.5 and 2, each image sprite's texture covers its device
      bounds one to one, give or take a pixel; GPUI's scene is
      crate-private, so this needs a hook in `paint::checks` or a
      recorded `paint_image` call. Done when the walk applies it after
      every step.

- [ ] A row head narrower than its least width (bug B85,
      [bug-ledger.md](docs/bug-ledger.md), D125): the sender line's left
      padding, the time and the marks do not shrink, so a head narrower
      than them draws the marks past its edge. Proposed: below that
      width, the time and the marks take a second line, or the name's
      least width gives way too; either is a change to D125's rule and
      needs a decision record. Done when the text-geometry test holds
      every text of a head within the head's box down to the least width
      a panel may have.

- [ ] The end-to-end test of a burst (bug B376,
      [D432](docs/architecture.md#decision-records)): send three
      messages at once, the middle one a mention, to a room that is not
      open, and find the mention notified of and in the inbox. The mock
      homeserver's tests cover it; a real server's `limited` was tried
      by hand alone. Done when the test runs in the end-to-end tier.

- [ ] The inbox: what is left
  ([D430, D431](docs/architecture.md#decision-records), built
  2026-12-22). Each of these is missing, not broken; done when each is
  built or refused with its reason in the design documents.
  - The counts of a room's threads. matrix-sdk 0.20.1 lists a room's
    threads only after a request, so a room unread only in a thread is
    not listed after a restart.
  - A message edited after it arrived keeps its first text in the inbox,
    and one whose key comes later goes on saying that it is encrypted,
    unless another account of the window could read it.
  - A mention from before the start counts in its room's line, but the
    message itself is not listed
    ([Q730](docs/open-questions.md#for-the-user)).
  - A reply in a thread opens the thread, but not at the reply.
  - A desktop notification opens the room, not the message in it, though
    the inbox can now do that.
  - People who ask to join a room the user moderates are not listed.
  - "Did this notify?" (D342) does not answer for a message selected in
    the inbox.
  - `kyubi_core::inbox::room_done` has no caller since a room marked
    read is taken out by what its receipts covered. Take it and IB-3's
    clause for it out, or give it a use.
  - The test of `kyubi_core::inbox` that does not come from its
    specification, by neither Verus role
    ([D77](docs/architecture.md#decision-records)); what it covers is in
    [verification.md](docs/verification.md#property-tests-in-the-shell),
    the row "The inbox".

## Accessibility

What M6 built is under Done. What is left of the rules in
[ui-and-keyboard.md](docs/ui-and-keyboard.md#accessibility):

- [ ] Split dividers as `Splitter`s with `aria_numeric_value` (the
      weight as a percentage) and Increment and Decrement. Done when the
      contract test sees a labelled `Splitter` per divider and
      `kyubi-ctl a11y` can change a weight through it. Built 2026-12-07
      (M6 R11-C), not yet run: `tab_group::ResizeSplit { split, child,
      delta }` names the split (`index.generation`) and the child before
      the divider and makes one core `resize` edit; each divider is a
      `Splitter` (`kyubi.split.<i>.<g>.divider.<c>`, `kyubi-ui`
      `workspace/dividers.rs`) whose Increment, Decrement and SetValue
      dispatch it; `kyubi-ctl a11y increment` and `decrement` step a
      numeric control. Tests: the view test
      `resize_split_moves_the_divider_it_names` (`select_tests.rs`), and
      the `a11y` tier's contract test, which checks every drawn divider in
      GPUI's tree and moves the centre's divider through the OS tree (on
      Linux by name, through AT-SPI). Tested 2026-12-14 (M6 task 18C):
      the view test passed in `just test` and the 50-seed
      `just test-ui` on Linux and Windows in CI run 49297622598, and the
      contract test, the divider move included, passed on Linux in
      a11y-linux run 49219695859 (master 4c642926). On Windows UIA
      refused `kyubi-ctl a11y increment` on the centre's divider
      (`UIA_E_INVALIDOPERATION`, CI run 49297622598), because AccessKit
      reports a `Splitter`'s RangeValue read-only (AccessKit issue 866,
      [Q314](docs/open-questions.md#waiting-on-upstream)). Since
      2026-12-14 the contract test expects that refusal on Windows (both
      steps refused with that HRESULT, the weights unchanged) and fails
      once a step goes through; Linux still asserts the move. In CI run
      49316517539 the whole contract test passed in `gui-windows`'s
      `a11y` tier (`RAN tier=a11y`), dividers in GPUI's tree included,
      and on Linux in a11y-linux run 49316517518. Left: changing a weight
      through UIA on Windows, which waits on Q314 (drop the test's
      Windows branch when it is settled). The mouse drags a divider since
      2026-12-21
      ([ui-and-keyboard.md](docs/ui-and-keyboard.md#reconcile-into-gpui-entities)).

- [ ] `privacy.clipboard.mark_messages` read when message text is copied
      ([privacy-and-security.md, Clipboard](docs/privacy-and-security.md#clipboard)).
      The setting is registered (room scope, safe end `true`,
      2026-12-12) and read by nothing: `row_actions.rs`'s copy of a
      message's source copies it unmarked, and the setting's description
      says it is not applied yet. Done when a copy of message text
      resolves the setting in its room's context and, when it is `true`,
      places the platform marking of the Clipboard table (on every
      platform where "Secret copies on macOS and Linux" has built it), a
      view test shows both values, and the description's "not applied
      yet" sentence is gone. Held 2026-12-15 (M6 task 25B): a marked
      copy is refused where marking is not possible (a Wayland
      compositor without a data-control protocol, which GNOME's is
      inferred to be, or no display), and no document says whether a
      message's copy is then refused too or made unmarked; nor which of
      the three plain copies (source, permalink, link) are message text.
      Both are the owner's to say
      ([Q328](docs/open-questions.md#for-the-user)).

- [ ] The name typed at login stays in clear in the log. matrix-sdk
      0.20.0's `info` record "Logging in" (`login_builder.rs`) holds it
      in the field `identifier`; the redactor replaces a whole user ID
      and leaves a localpart typed alone (found 2026-12-15, M6 task
      25B). The default `log.filter` does not keep the record. Held on
      [Q329](docs/open-questions.md#for-the-user), which proposes that
      the logging layer drops the field as it drops the SDK's device ID
      and key fields. Done when the answer is recorded and, if the field
      is dropped, the test that pins the dropped names holds it and
      feeds the layer the SDK's shape.

- [ ] What a `do` answers: the two readings only the owner can confirm
      ([Q331](docs/open-questions.md#for-the-user)). Found 2026-12-15
      (M6 task 25B) as one of two choices over plain data that the shell
      made (D15). The other, that the log layer learns a server name
      from a record's `homeserver_url` field, stays in the shell with a
      recorded reason
      ([verification.md §6](docs/verification.md#6-log-redactor), "What
      the logging layer does by a field's name";
      [D88](docs/architecture.md#decision-records), proposed). Done so
      far, all on 2026-12-15: whether the text in the status line is the
      dispatched action's, and what the `do` then answers, specified and
      proved as `kyubi_core::action_answer` (M6 tasks 26S and 26P, AG-9
      to AG-12 in
      [verification.md §19](docs/verification.md#19-data-root-and-the-automation-gate));
      the shell calls it (M6 task 26W): `StatusLine` keeps a
      `StatusMark` made with `StatusMark::new` in every constructor,
      `Workspace::before_action` asks `before_do`,
      `Workspace::action_answer` asks `do_answer`, and the endpoint's
      handler asks `after_edits`, with no answer changed; a test of each
      run walked there (`kyubi-ui`'s `view_tests/action_answers.rs` and
      `kyubi-automation`'s `do_tests`); and the test apart from the
      specification, by neither Verus role, partly independent as the
      row "What a `do` answers" of verification.md's "Property tests in
      the shell" says (`kyubi-ui`'s `tests/core/do_answers.rs`). Open,
      and kept as the endpoint does it today: when an action makes an
      edit that succeeds, or moves the focus, and also leaves a refusal
      or a failure in the status line, does `do` answer `dispatched`, as
      now (AG-11, `after_edits`), or the refusal or failure; and is a
      status text a refusal because it starts with `Refused`, as now, or
      because the place that puts it says so, and is a text that says an
      action did nothing, or failed, without that word ("Join failed",
      "The file could not be read") an error for a `do`? Built in as
      well, since the line holds one text: of two texts one action puts,
      the last decides. Done when the two answers are recorded and the
      code and the tests that pin today's readings
      (`an_action_that_moved_the_revision_answers_dispatched`,
      `an_answer_stands_only_while_the_edit_revision_does` and
      `a_text_is_a_refusal_by_its_first_word`) follow them.

- [ ] Whether a plain copy the clipboard refused is tried again before
      it is reported. `kyubi_ui::clipboard` tries once and says "not
      copied"
      ([privacy-and-security.md, Clipboard](docs/privacy-and-security.md#clipboard);
      [Q330](docs/open-questions.md#for-the-user)). On Windows a program
      that holds the clipboard open is expected to do so for a moment
      only (inferred, not measured), and then a second try some
      milliseconds later would succeed where the user now copies again
      by hand. No document says either way. Intended outcome: the owner
      or a design document says whether a refused copy is tried again,
      how often and for how long without holding up the window. Done
      when that is recorded and, if it is yes, built with a view test
      whose clipboard refuses once and then takes the text.

- [ ] Masked inputs for login and the account manager. Password,
      passphrase and recovery-key fields are masked and publish no value
      ([ui-and-keyboard.md, Accessibility](docs/ui-and-keyboard.md#accessibility),
      "Masked inputs publish no value"). The one such field that exists,
      the verification panel's recovery-key field, is masked and read in
      a live window (under Done, "Masked inputs: the verification
      panel's recovery-key field"), and so is the password field of the
      account manager's form (2026-12-17; the a11y tier's
      `the_password_field_is_masked`). `account_manager::Recover` still
      takes its key as an argument alone, and cites this item in the
      drift test's exceptions (`workspace/drift_tests.rs`). Intended
      outcome: each such field, once built, masked and unexposed as the
      recovery-key field is. Done when each is masked and unexposed and
      the contract test has read each one in a live window.

- [ ] The live-region announcer: a `Status` element with `live` written
      from `write_a11y_info`. Which events are announced, how they are
      coalesced and rate-limited, and at which politeness is the core's
      decision, built and verified on 2026-12-05:
      `kyubi_core::announce::Announcer::step` takes the focused panel's
      context, an event (a new message with its sender, a failed send, a
      lost Tor connection, a typing notice) and the time, and answers
      what to say and in how many milliseconds to step again
      ([verification.md §34](docs/verification.md#34-announcements),
      AN-1 to AN-8). Built in `kyubi-ui` on 2026-12-05
      (`workspace/announcer.rs`): `LiveRegion`, an element on GPUI's
      `a11y_role` and `write_a11y_info` (role `Status`, `live` polite or
      assertive, the text as label and value, `accessibility_id`
      `kyubi.announcer`), drawn in the status line; the workspace steps
      the core's announcer with the focused timeline panel's (account,
      room) and a monotonic clock on each message someone else adds at a
      loaded timeline's end, whenever the focus moves, and when the wake
      time passes; the fixed-language text names the sender as the row
      does (its display name, or what the row shows without one); the
      snapshot has `announcement`; the T1b test `announcer` in
      `kyubi-e2e/tests/gui.rs` reads a peer's message's announcement.
      Which rows of a batch are new messages is the core's since
      2026-12-05 too: `kyubi_core::announce::new_messages` (AN-9), which
      `announcer::added_rows` asks with the kinds of the batch's diffs,
      each row it carries and the number of rows the mirror held before.
      Since 2026-12-13 (M6 task 8A) a focused thread panel gives the
      core its account and room, as a timeline panel of the room does
      (view test `thread_rows_and_entries_are_selected_by_key`, not yet
      run). Since 2026-12-22 the window feeds it failed sends (AN-10,
      from a room's timeline and an open thread's, on both readings of
      [Q317](docs/open-questions.md#for-the-user)) and a lost Tor
      connection (AN-11, on a reading of
      [Q315](docs/open-questions.md#for-the-user)), and the same words
      said twice are spoken twice (B340). A running `tor` account hears
      of its bridge from its connect gate (D312, 2026-12-22). Left: the
      text names a sender without a display name by what the row shows,
      the user ID, which the owner should confirm; the test runs in the
      T1b tier, which has a peer, not the `a11y` tier; and the owner's
      word on the readings section 34 lists (messages that waited for a
      room the focus left are dropped; assertive announcements are not
      rate-limited; typing is never announced).

- [ ] Orca's flat review reaches nothing in kyubi's window
      ([Q131](docs/open-questions.md#settled-by-a-test-or-prototype),
      2026-12-14, seen under Xvfb with openbox). The window's frame,
      GPUI's root `Window` node, reports extents of (-1, -1, -1, -1),
      and Orca 50.3 clips every child against that rectangle and finds
      nothing below the frame. From the sources: GPUI gives the root
      node no bounds (gpui-pre 0.3.14, `window/a11y.rs`), and
      AccessKit's fallback, the root window bounds, stays empty because
      nothing in the gpui-pre crates calls `a11y_update_window_bounds`,
      which would call `set_root_window_bounds`. gpui 0.3.0, the pin, is
      the same (read 2026-12-22). GPUI's main branch now gives the root
      node the window's content area as its bounds
      ([`begin_frame`](https://github.com/zed-industries/gpui/blob/main/crates/gpui/src/window/a11y.rs),
      read 2026-12-22, still versioned 0.3.0), so there is nothing to
      report to GPUI and this waits for its next release. That Orca
      clips by an unhelpful rectangle could still be reported to Orca;
      that is the owner's to send. Done when the `orca-linux` workflow's
      flat review speaks timeline rows, with a pin that carries the fix.

## Verified core

- [ ] The test of what a cut sync left out (NT-27 to NT-29, component
      10;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell),
      the row "Notification decision"), by neither Verus role and by
      somebody who has not read the specification functions of
      `kyubi-core::notify` (D77), in `kyubi-matrix`, written from
      [D432](docs/architecture.md#decision-records). What it covers is
      in the row. Done when it fails on the frozen spec's stub bodies
      and passes on the proved ones.

- [ ] The wrong-account guards' independent test (WA-1 to WA-7,
      component 102;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by somebody who has not read
      `kyubi-core::wrong_account`'s specification functions (D77),
      written from
      [D350 and D351](docs/architecture.md#decision-records) and
      exhaustive: every act under every read of `composer.read_only` in
      `kyubi-matrix`, and every paste between three accounts of two
      profiles under every read of `composer.paste_check` in `kyubi-ui`.
      Done when it passes on the proved bodies, fails on the frozen
      spec's stubs, and the row "Wrong-account guards" of that table
      says so.

- [ ] The status bar's independent test (BA-1 to BA-8, BA-10 and BA-11,
      component 109;
      [verification.md](docs/verification.md#property-tests-in-the-shell),
      D77). `kyubi-core::status_bar` is proved (2026-12-22, and
      `view_press` 2026-12-23), and has no test that does not come from
      its specification. Written by neither Verus role, from
      [D420 and D436](docs/architecture.md#decision-records) and
      [The status bar](docs/ui-and-keyboard.md#the-status-bar), without
      reading the module's specification functions. Done when a test in
      `kyubi-ui` holds the six functions to the cases in the row "The
      status bar" of that table, and the row says so.

- [ ] The independent test of quiet and its reasons (QT-1 to QT-9, QT-11
      and QT-12, component 101;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by somebody who has not read
      `kyubi-core::quiet`'s specification functions (D77), in `kyubi-ui`
      and, for the push rules, `kyubi-matrix`, written from
      [D340, D341 and D342](docs/architecture.md#decision-records). What
      it compares with what is in the row "Quiet and its reasons" of
      that table. Done when it passes on the proved bodies, fails on the
      frozen spec's stubs, and the row says so.

- [ ] The mutation pass of component 96 (verification.md section 96,
      [D84](docs/architecture.md#decision-records)): mutants 14 to 22
      have not been run. Done when each is killed or explained.

- [ ] The independent test of sealed settings (SD-1 to SD-7, component
      129;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by somebody who has not read
      `kyubi-core::sealed_settings`'s specification functions (D77),
      written from
      [D620 and D622](docs/architecture.md#decision-records) and the
      prose of [section 129](docs/verification.md#129-sealed-settings):
      the account's files in `kyubi-settings`, the editing session in
      `kyubi-ui`. What it compares is in the row "Sealed settings" of
      that table. Done when it passes on the proved bodies, fails on the
      frozen spec's stubs, and the row says so.

- [ ] Message text, component 112 (MT-1 to MT-8;
      [verification.md §112](docs/verification.md#112-message-text),
      [D266](docs/architecture.md#decision-records)): where the web
      addresses stand in a message's text, which text of a formatted
      body is looked through for them, and whether a text is only emoji.
      The spec was frozen on 2026-12-22 (ledger entry "Message text")
      and audited the same day (D89), with no change. The verus-prover
      wrote the three bodies and proved every lemma and every clause but
      one the same day (ledger entry "Message text, all but one clause
      proved"): that a link leaves out no character that belongs to it.
      Verus could not prove it as a postcondition in the form the spec
      had, so it was frozen again the same day in another form that says
      the same (ledger entry "Message text, one clause frozen in another
      form"), and passes the gate since. The shell calls it since
      2026-12-22 (`rich_rows.rs`). *Left:* the independent mutation pass
      ([D84](docs/architecture.md#decision-records)) over the
      specifier's planned mutants, and the independent test in
      `kyubi-ui`, by neither Verus role and by somebody who has not read
      `kyubi-core::message_text`'s specification functions (D77), as the
      row "Message text" of
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      describes it. Done when the mutation pass has run with each
      survivor fixed or explained, and the test passes on the proved
      bodies, fails on the frozen spec's stubs, and that row says so.

- [ ] Matrix names typed as text, component 112 (MT-9 to MT-16;
      [verification.md §112](docs/verification.md#112-message-text),
      [D269](docs/architecture.md#decision-records)): where the
      `matrix:` URIs, user IDs and room aliases stand that somebody
      typed in a text, and where each leads. The spec was frozen on
      2026-12-23, audited ([D89](docs/architecture.md#decision-records))
      and frozen again the same day, and `matrix_names` and
      `name_target` are written and proved against it since (ledger
      entries "Message text, typed Matrix names"). The timeline draws
      them since 2026-12-23 (`kyubi_matrix::typed_links`), and the
      composers colour them while they are written
      (`composer_marks.rs`). *Left:* the independent mutation pass
      ([D84](docs/architecture.md#decision-records)) over the
      specifier's planned mutants; and the independent test in
      `kyubi-ui`, by neither Verus role and by somebody who has not read
      `kyubi-core::message_text`'s specification functions (D77), as the
      row "Message text, typed Matrix names" of
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      describes it. Done when a typed name is a link in the timeline and
      in the composer by the core's answer, the mutation pass has run
      with each survivor fixed or explained, and the test passes on the
      proved bodies, fails on the frozen spec's stubs, and that row says
      so.

- [ ] Message heads, component 94 (MH-1 to MH-6;
      [verification.md §94](docs/verification.md#94-message-heads),
      [D264](docs/architecture.md#decision-records)): which rows of a
      timeline are drawn without their sender's name and avatar. The
      spec was audited (D89) and frozen on 2026-12-22 (ledger entry
      "Message heads"), and the verus-prover proved `row_heads` and the
      four lemmas against it the same day (ledger entry "Message heads,
      verified"). The shell draws by the answer in a timeline, a thread
      panel and an event panel (`kyubi-ui`'s `workspace/runs.rs`,
      2026-12-22), and the independent test is built there
      ([Property tests in the shell](docs/verification.md#property-tests-in-the-shell)).
      *Left:* the independent mutation pass
      ([D84](docs/architecture.md#decision-records)) over the
      specifier's planned mutants. Done when it has run with each
      survivor fixed or explained.

- [ ] The room's sidebar, component 128 (RB-1 to RB-7;
      [verification.md §128](docs/verification.md#128-the-rooms-sidebar),
      [D610, D611, D613](docs/architecture.md#decision-records)):
      whether a timeline panel's list of members or threads is drawn,
      what its buttons and keys leave of it, and how wide a thread's new
      split is. Specified by the verus-specifier and frozen on
      2026-12-23, audited by the verus-auditor
      ([D89](docs/architecture.md#decision-records)) and proved by the
      verus-prover the same day (ledger entry "The room's sidebar,
      verified"); RB-7 came and was audited the same day (ledger entry
      "The width of a thread's split, verified"). *Left:* the
      independent property test
      ([Property tests in the shell](docs/verification.md#property-tests-in-the-shell),
      D77) and the independent mutation pass
      ([D84](docs/architecture.md#decision-records)). Done when the test
      passes on the proved bodies, fails on the frozen spec's stubs and
      that row says so, and each surviving mutant is fixed or explained.

- [ ] Identifier escapes, component 48 (IE-1 to IE-7;
      [verification.md §48](docs/verification.md#48-identifier-escapes),
      [D123, D124, D130](docs/architecture.md#decision-records)): the
      spec was frozen on 2026-12-20 (ledger entry "Identifier escapes"),
      audited by the verus-auditor
      ([D89](docs/architecture.md#decision-records)) and revised the
      same day (ledger entry "Identifier escapes, revised after the
      audit"). The shell's call is built in `kyubi-ui`'s
      `workspace::id_draw`: the sender line, the member list, the
      composer's hint, the reply quote, the pinned list, the own
      account's name and every `id_text` and `id_tip` draw through it,
      an escape on a tint, and a tooltip names each escaped character by
      its Unicode name or alias (D130, Q399). The verus-prover proved
      the body and the six lemmas on 2026-12-21 (ledger entry
      "Identifier escapes, verified"; check-verus run 50700950037, 5,161
      verified, 0 errors). D130 (Q398 answered 2026-12-21) escapes the
      ASCII controls and DEL too: the verus-specifier restated IE-1 and
      IE-3 to IE-6 over printable ASCII, `0x20` to `0x7E`, and froze the
      spec again on 2026-12-21 (ledger entry "Identifier escapes,
      controls escaped"; check-verus run 50760745682, 5,153 verified, 4
      errors: the stub of `escape_identifier`,
      `lemma_ie3_controls_read_back`, `lemma_ie5_pieces_in_values` and
      `lemma_ie3_styled_text_in_values`). The verus-prover proved the
      restated body, its exec helpers and the three lemmas the same day
      (ledger entry "Identifier escapes, controls escaped, verified";
      check-verus run 50764578883, 5,164 verified, 0 errors). The
      verus-auditor audited the restated spec before the proof (ledger
      entry "Identifier escapes, controls escaped, audited"): prove as
      is. Left: the independent mutation pass
      ([D84](docs/architecture.md#decision-records)) over the
      misreadings and slips the ledger entries plan. Done when the
      mutation pass has run with each survivor fixed or explained.

- [ ] Say that a deletion is being repeated (B208, D251). matrix-sdk
      0.20.1 repeats a redaction for up to 15 minutes while the
      homeserver answers 5xx or 429, with the room's queue on and
      nothing reported, so what is written after it stays "sending"
      without a word. The key claims before an encrypted message do the
      same. The same reading applies to a request taken back while it is
      on its way, which the SDK redacts afterwards under the room's
      lock: until that ends, a command for the room waits, and the
      account's actor with it. Ways out: an upstream change that gives
      `Room::redact` a request setting; a limit for all of the client's
      requests, which would change how soon sync gives up (D107); or a
      bar once the first request has waited for some seconds, which
      needs a case in ME-10. Done when a room held back this way says so
      within half a minute, with a test whose `/redact/` answers 503.

- [ ] The log table's order, component 58 (LO-1 to LO-8), and whether a
      log value holds a secret (LR-13 of component 6)
      ([verification.md §58](docs/verification.md#58-the-log-tables-order)
      and [§6](docs/verification.md#6-log-redactor),
      [D155](docs/architecture.md#decision-records)): both specs were
      frozen on 2026-12-21, audited by the verus-auditor
      ([D89](docs/architecture.md#decision-records)) with nothing found
      wrong, and proved by the verus-prover the same day (ledger entries
      "The log table's order" and "Log redactor (whether a value holds a
      secret)", outcome "verified"). Left: the independent mutation pass
      ([D84](docs/architecture.md#decision-records)). Done when it has
      run and what survives has gone to the verus-specifier.

- [ ] The second check of the log table's selection
      ([D77](docs/architecture.md#decision-records),
      [verification.md, 59](docs/verification.md#59-the-log-tables-selection)).
      *Problem:* the view tests of `view_tests/log_view.rs` were written
      by the specification's author, so nobody else has checked LS-1 to
      LS-11 against D157; and the mutation pass (D84) has not run over
      them. *Intended outcome:* a property test in `kyubi-ui`, written
      from D157 by an agent that has not read the specification
      functions: random runs of clicks, keys and listings against sets
      of record numbers kept with the standard library; and the pass's
      kills written down. *Done when:* the test is in CI and the pass is
      in the verification ledger.

- [ ] The second checks of the log table's order and of LR-13
      ([verification.md](docs/verification.md#property-tests-in-the-shell)),
      for neither Verus role (D77), in
      `crates/kyubi-ui/src/log_order_tests.rs`, written from D155 and
      ui-and-keyboard.md's table of columns without reading the
      specification functions: `log_order` against the standard
      library's stable sort for every column both ways (no account, an
      empty account, prefixes, equal texts, text outside ASCII, equal
      sequence numbers) and the presses and steps from every sort; and
      `Found::holds_secret` over values where a credential stands alone,
      starts inside an alias, an opaque ID and a user ID, or is only a
      name with no value, against a search with the standard library.
      Done when the tests exist, fail on the frozen specs' stubs and
      pass on the proved bodies.

- [ ] Copied text, component 86 (PC-1 to PC-9;
      [verification.md §86](docs/verification.md#86-copied-text),
      [D207](docs/architecture.md#decision-records)): the spec of
      `kyubi-core::copied::copied_pieces` was frozen on 2026-12-22
      (ledger entry "Copied text"), and audited by the verus-auditor
      ([D89](docs/architecture.md#decision-records)). The verus-prover
      proved the body and the six lemmas the same day (ledger entry
      "Copied text, verified"; `check-verus.yml` run 51036789650, 5,353
      verified, 0 errors). Left: the owner's reading of its top-level
      statements (it is on the high-stakes list) and the independent
      mutation pass ([D84](docs/architecture.md#decision-records)). Both
      callers use it since the same day (`Block::push_shown`). Done when
      the mutation pass has run with each survivor fixed or explained.

- [ ] Emoji presentation, component 50 (EP-1 to EP-8;
      [verification.md §50](docs/verification.md#50-emoji-presentation),
      [D133](docs/architecture.md#decision-records)): the spec of
      `kyubi-core::emoji::emoji_runs` was frozen on 2026-12-21 (ledger
      entry "Emoji presentation"), audited twice by the verus-auditor
      ([D89](docs/architecture.md#decision-records)) and frozen again
      with EP-8, reaction keys. The shell's call is `kyubi-ui`'s
      `emoji::overrides_with`. The verus-prover proved the body and the
      five lemmas the stub left failing on 2026-12-21 (ledger entry
      "Emoji presentation, verified"; on-ci run 50822143331,
      `just verus kyubi-core`, 5,218 verified, 0 errors, and the API
      scan clean). Left: the independent mutation pass
      ([D84](docs/architecture.md#decision-records)) over the
      misreadings and slips the ledger entry plans. Done when the
      mutation pass has run with each survivor fixed or explained.

- [ ] Image previews, component 82 (PI-1 to PI-9;
      [verification.md §82](docs/verification.md#82-image-previews)).
      `kyubi-core::egress`'s `preview_fetch`, `preview_limit` and
      `preview_over` were specified on 2026-12-21, audited twice by the
      verus-auditor ([D89](docs/architecture.md#decision-records)), and
      proved on 2026-12-22 (ledger entry "Image previews, verified").
      The rule for a sender's thumbnail over 8 MiB was changed and
      frozen again, audited and proved the same day (ledger entry "Image
      previews, a large thumbnail comes first on a click, verified").
      The actor asks the three functions beside `media_loads` since
      2026-12-22 (`kyubi-matrix`'s `account/previews.rs`,
      [D190](docs/architecture.md#decision-records)). Left: the
      independent mutation pass
      ([D84](docs/architecture.md#decision-records)). The limits wait
      for [Q355](docs/open-questions.md#for-the-user). Done when the
      mutation pass has run with each survivor fixed or explained.

- [ ] What the review of the image previews left (`shell-reviewer`,
      2026-12-22; [D190](docs/architecture.md#decision-records)). The
      tile of an image that was fetched and found too large still says
      the size its sender declared, not the measured one: hand the
      measured one to the window with the answer. And `kyubi-ui`'s
      `workspace/previews.rs` decides over plain data which answer
      replaces which, what a new sync asks again and what a click may
      ask for (`answered`, `ask_again`, `insist`), as `avatars.rs` does:
      D15 puts such rules in `kyubi-core`. Done when the tile says the
      measured size, and both windows' rules are a verified step or an
      exception class covers them.

- [ ] Identity reset, component 106 (IR-1 to IR-19;
      [verification.md §106](docs/verification.md#106-identity-reset),
      [D390](docs/architecture.md#decision-records)).
      `kyubi-core::identity_reset`'s nine functions are specified and
      frozen (2026-12-22, amended the same day after the audit,
      [D89](docs/architecture.md#decision-records)), and proved that day
      without a stub (ledger entry "Identity reset, verified"). The
      actor and the panel ask them (2026-12-22), and
      `e2ee::a_reset_that_stops_goes_on_where_it_stopped` drives the
      actor through a new backup whose answer was lost and the retries
      after it. Left: the owner's reading of the top-level clauses
      (high-stakes); and the independent mutation pass
      ([D84](docs/architecture.md#decision-records)). After a restart in
      the middle of a reset nothing tells the user when recovery counts
      as enabled while secret storage holds the old identity's secrets
      ([accounts-and-crypto.md](docs/accounts-and-crypto.md#resetting-the-identity),
      After a restart): say so, or record that it stays as it is. Done
      when the owner has read the clauses, the restart is settled and
      each surviving mutant is fixed or explained.

- [ ] A reset against a server that wants an approval on its own page
      (`m.oauth`; [D390](docs/architecture.md#decision-records)). The
      wait, its cancelling and the step after the approval are tested
      against matrix-sdk's mock server
      (`e2ee_mock::a_reset_waits_for_the_approval_and_can_be_cancelled`);
      no real server has given the page, since T1a's tuwunel asks a
      password account for its password. Done when a T2 test approves a
      reset on the server's page and it finishes, and another cancels
      while it waits.

- [ ] The identity reset's property test (IR-1 to IR-11, IR-13 to IR-19;
      [verification.md](docs/verification.md#property-tests-in-the-shell)),
      for neither Verus role (D77), in `kyubi-matrix`, written from
      [accounts-and-crypto.md](docs/accounts-and-crypto.md#resetting-the-identity)
      and D390 without reading `identity_reset`'s specification
      functions: every stage under every input, built through a `match`
      with no wildcard, against the design's table; every run of up to
      four inputs from `Idle` and random longer ones, against a history
      the test keeps itself: no deletion before the server took the keys
      in the same reset, none in a reset that ended unchanged, the three
      steps in order before the finished end, a backup in the way
      deleted before another try, one request at a time; every pair of
      reads behind the safer ways; every end of a call with every pair
      of reads of the master key, stopped and not, with the private keys
      held, missing and unread; flows of up to three stages, and several
      of them; and the gate, the moves and the button over every stage
      and state. Done when the test exists, fails on the frozen spec's
      stubs and passes on the proved bodies.

- [ ] Two more property tests for neither Verus role (D77), each written
      from the design without reading the specification functions, in
      `kyubi-matrix`
      ([verification.md](docs/verification.md#property-tests-in-the-shell)).
      The passphrase (ST-4, ST-9 and ST-18 to ST-22, from
      [privacy-and-security.md](docs/privacy-and-security.md#passphrase-fallback)
      and D392): every store under every setting, keyring and file;
      every start; numbers around each bound; lengths around 8. Asking
      for the own keys again (IR-20 to IR-26, from D393 and D396): every
      input under every reading and state, and random runs against a
      history the test keeps itself, with at most two requests that the
      account may sign after between two readings as verified or returns
      of the connection, one request after each return whatever the
      device reads as, each after its wait, and none beside a reset; and
      an actor test in which the server is out of reach for both
      requests and the device heals once it is back. Done when all
      exist, fail on the frozen specs' stubs and pass on the proved
      bodies.

- [ ] What cannot be read of the settings, component 2 (SR-23 and SR-24;
      [verification.md §2](docs/verification.md#2-settings-resolver),
      [D147](docs/architecture.md#decision-records)): the spec of
      `unread_value` (`settings/unread.rs`) and `base_unread`
      (`settings/profile.rs`) was frozen on 2026-12-22 (ledger entry
      "Settings resolver (what could not be read)"), audited
      ([D89](docs/architecture.md#decision-records)), and proved the
      same day by the verus-prover (the ledger entry of the same name,
      "verified"). The caller, `kyubi-settings`' store, adds the
      stand-ins since the same day (`tests/unread.rs`, and `kyubi`'s
      `a_settings_file_that_cannot_be_read_requires_tor`). Left: the
      independent mutation pass
      ([D84](docs/architecture.md#decision-records)). Done when it has
      run with each survivor fixed or explained.

- [ ] Settings search, component 55 (SE-1 to SE-8;
      [verification.md §55](docs/verification.md#55-settings-search),
      [D150](docs/architecture.md#decision-records)): the spec of
      `kyubi-core::settings_search` (`settings_listed` and
      `nearest_scope`) was frozen on 2026-12-21 (ledger entry "Settings
      search"), audited by the verus-auditor
      ([D89](docs/architecture.md#decision-records)) and left as it was.
      The verus-prover proved the two bodies and the six lemmas the same
      day (ledger entry "Settings search, verified"). The shell's caller
      is `kyubi-ui`'s `settings_editor`. Left: the independent mutation
      pass ([D84](docs/architecture.md#decision-records)) over the
      misreadings and slips the ledger entry plans. Done when the
      mutation pass has run with each survivor fixed or explained.

- [ ] Message search, component 103 (MS-1 to MS-11;
      [verification.md §103](docs/verification.md#103-message-search),
      [D360, D361](docs/architecture.md#decision-records)): the spec of
      `kyubi-core::message_search` (`message_found`, `hit_put`,
      `text_spans`, `excerpt`, `standing_edit` and `loads_on`) was
      frozen on 2026-12-22 (ledger entry "Message search"). The
      verus-auditor audited it that day
      ([D89](docs/architecture.md#decision-records)), and MS-10 was
      amended: a search loads on by what a page brought, by no time a
      sender states, and stops at a page that failed. The shell's caller
      is `kyubi-matrix`'s `account/search.rs`. The six bodies and every
      lemma are proved, the gate at 5,611 verified and 0 errors, after
      the verus-specifier restated one literal clause of `text_spans`
      with its meaning kept (2026-12-22, ledger entry "Message search,
      verified"); the `Debug` impls are in `fmt.rs`. A verus-specifier
      ran the 39 planned mutants the same day, and Verus rejected each.
      Left: the independent mutation pass
      ([D84](docs/architecture.md#decision-records)), by an agent that
      is neither specifier nor prover, with misreadings of its own; and
      the proof of `hit_put`, which takes from 4 to over 30 million
      rlimit units, the default's limit, as unrelated lines of the
      module change, so that an edit elsewhere can fail the gate: for
      the verus-prover to split. Done when the mutation pass has run
      with each survivor fixed or explained, and `hit_put` stays well
      under the limit when unrelated functions are added to the module.

- [ ] Person panel, component 111 (PV-1 to PV-17;
      [verification.md §111](docs/verification.md#111-person-panel),
      [D440, D441](docs/architecture.md#decision-records)): the spec of
      `kyubi-core::person` (`person_asks`, `mutual_rooms`,
      `device_reads`, `text_cut` and `field_cut`) was frozen on
      2026-12-22, audited by the verus-auditor
      ([D89](docs/architecture.md#decision-records)) and frozen again
      the same day with the audit's five findings answered (ledger entry
      "Person panel, not verified"); the verus-prover proved the five
      bodies and every lemma that day (ledger entry "Person panel,
      verified"; 5,721 verified, 0 errors on `kyubi-core` whole, and the
      API scan clean). The shell's callers are `kyubi-matrix`'s
      `account/person.rs` and `kyubi-ui`'s `workspace/person.rs`. Left:
      the owner's reading of the top-level statements (the component is
      on the high-stakes list), and the independent mutation pass
      ([D84](docs/architecture.md#decision-records)). Done when the
      ledger says whether the owner has read the statements, and the
      mutation pass has run with each survivor fixed or explained.

- [ ] What the profile view leaves out
      ([D440, D441](docs/architecture.md#decision-records), built
      2026-12-22). Proposed, each on its own:
  - blocking one device ([Q740](docs/open-questions.md#for-the-user));
  - the person's permalink, and moderation (kick, ban, change of role)
    where the account may;
  - the profile from a mention in a message, a reader's avatar, a
    reaction's sender and a search result;
  - a biography's formatting, once its HTML can be drawn without the
    images it may name;
  - reading whether the account still follows a person it shares no
    encrypted room with any more: matrix-sdk 0.20.1 never drops anybody
    from its tracked users, so their devices are listed as followed;
  - whether the view is dense enough beside a timeline, on real
    profiles.

- [ ] The person panel's property test (PV-1 to PV-14, PV-16 and PV-17;
      [verification.md](docs/verification.md#property-tests-in-the-shell)),
      for neither Verus role (D77), in `kyubi-matrix`, written from
      D440, D441 and matrix-sdk-crypto's source without reading
      `person`'s specification functions, as the row "Person panel" of
      verification.md's *Property tests in the shell* describes it;
      `device_reads` is compared with whom the library itself gives a
      room key, with a message and on request, through the shell's own
      conversion. Done when the test exists, fails on the frozen spec's
      stubs and passes on the proved bodies.

- [ ] Docks and the centre's edits, component 61 (DK-1 to DK-5;
      [verification.md §61](docs/verification.md#61-docks-and-the-centres-edits),
      [D160](docs/architecture.md#decision-records)): the independent
      mutation pass. The spec of `Layout::centre_answer` was frozen on
      2026-12-21 and audited the same day, with nothing that must
      change; the verus-prover proved the body and DK-4's lemma that day
      (ledger entry "Docks and the centre's edits, verified"; 5,224
      verified, 0 errors on `kyubi-core` whole, and the API scan clean).
      The caller is `kyubi-ui`'s `workspace.rs`, before each edit D160
      lists. Left: the independent mutation pass
      ([D84](docs/architecture.md#decision-records)) over the
      misreadings and slips the ledger entry "Docks and the centre's
      edits, not verified" plans. Done when it has run with each
      survivor fixed or explained.

- [ ] The room order's property test, and the tab of direct messages'
      (RO-1 to RO-8, RL-10, RL-11, RL-14, RL-23 and RT-8;
      [verification.md](docs/verification.md#property-tests-in-the-shell)),
      for neither Verus role (D77), written from
      [D175 and D176](docs/architecture.md#decision-records) without
      reading the specification functions of `room_order`, `room_list`
      or `room_tree`. In `kyubi-ui`: random space graphs, loops, shared
      subspaces and rooms no list holds included, with random names
      (empty, equal and one the beginning of another among them), drawn
      in each of the three orders by a reference written with the
      standard library from D175's sentences, row for row; the action's
      round of the orders; the four cases of the file an order is
      written to; and `tests/core/room_tree.rs` with direct rooms and
      the tab of direct messages. In `kyubi-matrix`: the rooms each tab
      lists, over every membership, space or not, direct or not, held by
      no, one or two spaces, against D176's sentences, with `m.direct`
      served by the mock server and an invitation that says it is
      direct. Done when the tests exist, fail on the frozen spec's stubs
      and pass on the proved bodies. *Written 2026-12-22* by the shell's
      author, who had read the audits' reports on the spec, in
      `crates/kyubi-ui/tests/core/room_tree.rs` and
      `crates/kyubi-matrix/tests/room_list.rs`; they fail on the stubs.
      What remains is to pass on the proved bodies.

- [ ] The navigator's selection follows its room (B221). It is a place
      in the list, so a new message or a new room puts another room
      under it, and `enter` opens that one. Wanted: after the list, the
      folds or the order change, the selection is on the room it was on,
      under the same subspace where that still lists it, or else on a
      row the design names. Which row that is, is a decision over plain
      data and belongs in `kyubi_core::navigator` (D15), and
      `nav_style.rs` already makes it in the shell after a change of
      order. Done when the core decides it, every path uses it, and
      `Workspace::note_strayed` with its refusal is gone.

- [ ] Report to matrix-rust-sdk that `Room::leave` follows a room's
      `predecessor` without checking it
      ([D281](docs/architecture.md#decision-records), B220). The report
      is the owner's to send, to the project's security contact first.
      Done when it is reported and the answer is recorded; once the SDK
      checks, `ThisRoomOnly` is needed only where the client holds no
      create event.

- [ ] The tests of joining and leaving a room, and of an invitation to a
      space (JL-1 to JL-5, JL-7, RL-24;
      [verification.md](docs/verification.md#property-tests-in-the-shell)),
      for neither Verus role (D77), written from
      [D280 and D281](docs/architecture.md#decision-records) without
      reading the specification functions of `membership` or
      `room_list`. In `kyubi-matrix`: each ask for a room of each
      membership and for an unknown one, confirmed or not, with and
      without a possible predecessor, against the expected step, and the
      room and the way its permit names, as a `match` with no wildcard
      arm; the offers for each membership; what the leave question warns
      of for each join rule, with members unknown, none, one and
      several, managing or not; the actor against the mock homeserver,
      where a leave or a decline sends one `/leave` and names no other
      room, also when the room names a joined room or itself as its
      predecessor or its create event is not held, and an ask that is
      refused or waits for the user sends nothing; against the test
      homeserver, that the next sync brings the new membership after a
      leave the actor sent itself; and in `tests/room_list.rs` the tab
      that lists a space of each membership, in a joined space's list or
      in none, direct or not. The test of RL-17 there expects only
      `room_facts`' own answer for such a space, since the proof
      (2026-12-22). Done when the tests exist, fail on the frozen spec's
      stubs and pass on the proved bodies.

- [ ] The tests of moderation (MO-1 to MO-23;
      [verification.md](docs/verification.md#property-tests-in-the-shell)),
      for neither Verus role (D77), written from
      [D470 to D473](docs/architecture.md#decision-records) and the
      authorization rules of room version 12 without reading the
      specification functions of `moderation`. In `kyubi-matrix`: each
      act by an account in the room or not, at a level below, at and
      above what is asked and as a creator, on itself and on a person of
      each membership and of none, below, at and above it, with and
      without an entry of their own, against ruma-events'
      `RoomPowerLevels::user_can_do_to_user` and the memberships the
      rules name, as a `match` with no wildcard arm; the reason given
      when several hold; which acts ask, with every mix of a pattern,
      many, `--yes` and an agreement, and with agreements given for
      another room, person, act or membership; each setting and its
      warning; changed levels, `users_default` absent, added, taken out
      and changed among them, against the rules, the permissions
      everyone newly gets and the fall of the account's own level, with
      agreements that name all, some and none of them, and one for
      another room, as for the servers shut out; `admits` against ruma's
      `RoomServerAclEventContent::is_allowed` over random lists and
      names, and in bounded time for an entry of a thousand `*` on the
      longest name; `entry_fault` against the names ruma's `ServerName`
      accepts; an edited list against the design's words; and the actor
      against the mock homeserver, where a list that shuts the account's
      own server out, a refused act and an act that waits for the user
      send nothing. Done when the tests exist, fail on the frozen spec's
      stubs and pass on the proved bodies.

- [ ] What the Manage view does not set yet
      ([D471](docs/architecture.md#decision-records)): a room's picture
      (its bytes go through the attachment pipeline first, D290), its
      addresses, an upgrade to a newer room version, and the policy
      lists and policy servers (MSC2313, MSC4284) many rooms moderate
      with. Each is another client's work today. Outcome: each is a line
      or a section of the view, through `kyubi_core::moderation` where
      it can lock somebody out. Done when each is built with its tests
      and checked live against the local homeserver.

- [ ] A member list that misses a burst of others' changes (B410,
      [bug-ledger.md](docs/bug-ledger.md)). Sliding sync brings a room
      that no timeline shows one event at a time, so of several members
      removed at once by somebody else an open list may keep some until
      `members::Refresh`. Outcome: the rooms of open member lists are
      subscribed to like those of open timelines, or a skipped stretch
      marks the members as missing, without a `/members` request for
      every message of a busy room. Done when an end-to-end test in
      which a peer removes four members at once sees the list without
      them.

- [ ] A row's head in a very narrow timeline (B121,
      [bug-ledger.md](docs/bug-ledger.md)). At about 150 text units a
      sender's server name is drawn over the time. Outcome: the time
      stays readable, and what gives way last is settled in
      [design-language.md](docs/design-language.md#timeline). Done when
      the row head's text geometry tests draw panels down to the
      narrowest a split allows and no two texts overlap.

- [ ] Every drawn element follows the zoom (B123, family X of
      [bug-ledger.md](docs/bug-ledger.md)). The zoom's tests measure
      parts chosen by hand, and a widget of gpui-component's with a size
      in pixels went unseen. Outcome: a test that draws the workspace at
      two zooms, in windows with the same ratio, and finds each element
      that kept its size, one-pixel lines aside. Done when it runs over
      the fixture workspace's panels and fails on the window buttons as
      they were before B123.

- [ ] Named actions for the window's own buttons
      ([D25](docs/architecture.md#decision-records)). Minimize and
      maximize or restore have no action, so no key of kyubi's, palette
      entry or `kyubi-ctl do` reaches them, and on Windows no hint does:
      the system carries out their presses, and GPUI's
      `Window::zoom_window` there maximizes and never restores
      (gpui_platform_windows 0.3.0). The system's own keys work. Done
      when both are actions that work on Windows and Linux, bound and in
      the palette.

- [ ] Layout contracts that a wrong body meets, for the verus-specifier
  ([audit batch L1](docs/audits/2026-12-16-core-specs/L1.md), L1-1 to
  L1-12, and [L2](docs/audits/2026-12-16-core-specs/L2.md), L2-1 to
  L2-3, L2-7 and L2-10, 2026-12-16; they take in the layout audit of
  [D89](docs/architecture.md#decision-records)). The bodies were not
  found wrong; the contracts do not hold them to the rule. Wrong bodies
  put into the tree were accepted by Verus, as the
  [record](docs/audits/2026-12-16-core-specs.md#the-wrong-bodies) says.
  - *An edit may refuse any call.* `swap`, `swap_next`, `resize`,
    `activate`, `collapse`, `flip_axis`, `rotate`, `toggle_dock_focus`
    (L1-6), `close_account`, which leaves a removed account's panels
    open (L1-1; the app calls it), `move_panel` (L1-2), `close_group`,
    `close_other_tabs` and `close_others` (L1-5), `open`,
    `open_thread_tab` and `split_out` for a new group (L1-7), and
    `prune` and `shape_only` (L2-2, L2-3).
  - *An edit may land in the wrong place, or leave the rest changed.*
    `move_panel` (L1-3), `open` beside a group, whose axis and side are
    not (L1-8), the weights round a new group (L1-9), `merge` (L1-12),
    and `shape_only`, which need not keep the shape (L2-1).
  - *Something kept is not said to be kept.* Preview and thread marks
    through most edits (L1-10), and zoom, focus history and docks when a
    group's last panel closes (L1-11) and after `prune` (L2-10).
  - The reasons in a load's rejection list are free (L2-7).

  Also in those batches, and known before: link repair takes the tree's
  last leaf, not the last in reading order (L1-13); the first thread
  opened from a timeline may cover another conversation (L1-14); and an
  edit that changes nothing pushes an undo entry (L1-17). Done when each
  contract above refuses an always-refusing and a wrong-place body, and
  each of the last three is fixed, shown to hold, or put to the owner.
  Since 2026-12-17 (D99) the contract of `move_panel` says which calls
  it may refuse (L1-2), and the edits changed that day fix the other
  panels' marks (part of L1-10). Since D102, the same day, the contract
  of `move_group` states its place, its frame and every refusal but
  `Full` (L1-4), and is proved; the weights round the group it makes
  were stated on 2026-12-23. Since 2026-12-19 the refusals (the first
  bullet, L2-7 and L1-17) are frozen (ledger entry "Workspace and layout
  tree (the edits' refusals, pass A of the audit's layout item)"), and
  since 2026-12-22 audited and proved. An always-refusing body that
  answers `Full` still meets `split_out`, `open` and `move_panel` (L1-2,
  L1-7): only the tests in `tests/layout/refusals.rs` refuse it, until
  the contracts name the node table's free places. The second and third
  bullets are proved since 2026-12-23
  ([verification.md](docs/verification.md#1-workspace-and-layout-tree),
  "What an edit leaves alone"). What stays open is the refusal `Full`.
  On 2026-12-22 L1-13 was put right in the design
  ([D330](docs/architecture.md#decision-records): the code was right and
  the design's bracket wrong), with two lemmas, and L1-14 was specified
  and proved (LT-30).

- [ ] The rule for held keys, in the core. Which repeats run and which
      are dropped ([Held keys](docs/ui-and-keyboard.md#held-keys)) is
      decided in `kyubi-ui`'s `workspace/held_keys.rs` since 2026-12-17,
      over a key and the name of its action. D15 puts a decision over
      plain data in `kyubi-core`. Done when a verified step there takes
      the presses and releases and answers, and the shell only maps
      keystrokes and action names to its input.

- [ ] The mutation pass over drops and previews since D99 and over the
      group drops of D102 (D84): the mutants the specifier lists in the
      [ledger](docs/verification-ledger.md), run by neither Verus role.
      The specification of D99 and D100 was proved on 2026-12-17 and its
      second freeze audited the same day with that of D102; the freeze
      of D102 after its audit was not audited again
      ([D89](docs/architecture.md#decision-records)). Done when the
      mutants have run and each survivor is fixed or explained.

- [ ] The mutation pass over the D110 loaders and save (D84): the
      mutants the specifier lists in the
      [ledger](docs/verification-ledger.md) for the freeze of 2026-12-18
      and its amendments ((28) to (33) among them), run by neither Verus
      role. The spec was audited by a fresh Opus auditor, Fable's quota
      being spent ([D89](docs/architecture.md#decision-records)), and
      proved the same day. Done when the mutants have run and each
      survivor is fixed or explained.

- [ ] Property tests for saved window layouts, in `kyubi-ui`, written by
      neither Verus role (D77): random workspaces with previews, thread
      marks and links, saved through `describe` and the file form and
      restored, compared by walking both trees; and random homes and
      unavailable lists, where exactly the named panels and those of
      accounts not at home go and everything else stays. Expected values
      come from [Persistence](docs/ui-and-keyboard.md#persistence) and
      D110, not from the specification functions. Done when the tests
      run in CI's test job.

- [ ] Saved window layouts: the shell's decisions into `kyubi-core`
      ([D15](docs/architecture.md#decision-records), D110). The shell
      holds them as pure, unit-tested functions, landed that way on
      2026-12-19 after two D90 reviews: `kyubi-ui`'s
      `workspace::session_plan` (`classify`, `revive_plan`,
      `saving_step`, `as_written`, `view_role`), the answer rules and
      shared keys of `workspace::session`, `roles_by_use` in
      `workspace::session_file`, and `kyubi-matrix`'s `storage::windows`
      (`read_plan`, `aside_plan`, `superseded`, `writer_step`,
      `writer_after`). Done when each is a `verus!` function with
      meaningful `ensures`, the shell calls it, and the ledger records
      it. D118 added more shell decisions over plain data in
      `session.rs` and `session_file.rs`: which entry is a profile's
      (`OtherWindows::split`), which navigator answer folds and browses
      (`navigator_found`), when a restored browsing is still the user's,
      where the window's entry goes among the others
      (`OtherWindows::joined`) and which entry names a profile
      (`names_profile`). D121 added two more, landed as pure functions
      with unit tests: `workspace::window_place::place`, which keeps a
      saved window's bounds when a display shows enough of its title bar
      and otherwise centres it on the main display, shrunk to fit (with
      Kani harnesses that it lies within one display and is no larger
      than it), and `session_plan::window_seen`, which keeps the earlier
      geometry while the window is minimized or does not track its
      geometry. Move both into `kyubi-core` under `verus!` with
      `ensures` stating what the harnesses check. D480 added more in
      `saved_layouts.rs` and `session_file.rs`: what is left of a layout
      when an account goes (`SavedLayouts::drop_accounts`), whether the
      kept layouts may change while saving is off (`may_change`), which
      layout a row's name and place mean (`layout_at`), and in
      `layouts.rs` which of two drafts of one room a panel keeps
      (`TimelineState::carry`).

- [ ] Saved window layouts: a core edit that drops panels by LT-50's
      rules from a live workspace without recording them. A room its
      account answers gone is closed through `close` today, which
      records a closed-list entry and an undo step, so reopening brings
      back a "no longer here" placeholder; the reading of LT-50 for the
      owner to confirm is that a dropped panel is not in the
      closed-panel list. Done when the specifier's edit is proved, the
      shell drops such panels through it, and a test shows neither the
      closed list nor undo changes.

- [ ] Saved window layouts: what still restores less than it was (D110,
  built 2026-12-19). Each item is done when it restores as it was, with
  a test.
      - Event and source panels are saved by view and account only and
      do not come back (D268), nor does the browser of a space the
      account is not in (D490). - A panel opened in this run whose
      room was never named before quit is saved without its room. - A
      room the user opened while its placeholder waited shows in two
      panels once the account answers: the core has no edit that gives
      a panel another context, so the two cannot merge. - Fields above
      panel level (window, region, tabs, split, child) that this build
      does not read are not written back. - With saving off for a run
      (a transient read error at start), a removed account's panels
      stay in `windows.enc` until a later run saves. - An offline
      start holds every account's restore question, and its panels
      wait, until a sync completes the room list. - "Complete" is the
      room list service running and the store holding the server's
      count of rooms, since matrix-sdk-ui 0.20.0 keeps the list's own
      loading state private; replace it when that state is public.

- [ ] Moving a group to a centre that shows only the start panel.
      `workspace::MoveGroupToRegion` puts it beside the start panel,
      where a drag of the same group onto it, or a panel moved to the
      centre, takes the start panel's place (D102; the audit of
      2026-12-17, F4, in the [ledger](docs/verification-ledger.md)).
      Done when the shell runs `join_group` for it, or the owner keeps
      the start panel.

- [ ] Property tests for drops and for previews since D99, in
      `kyubi-ui`, written by neither Verus role (D77), as
      [verification.md](docs/verification.md#property-tests-in-the-shell)
      describes. Whole groups (D102) are among the drops: after random
      group drops, a group's tabs stand together in their order. Done
      when both exist, with expected values written from
      [D99, D100 and D102](docs/architecture.md#decision-records).

- [ ] Bring the settings back where they were left. *Problem:* the
      settings are a preview
      ([D205](docs/architecture.md#decision-records)), so opening a room
      or the accounts takes their place, and their search, selected row
      and place in the list are kept by panel and go with it. The
      account manager's selection was lost the same way (B163) and is
      now kept for the window. *Intended outcome:* settings opened again
      for the same account or profile begin at the row last selected,
      with an empty search. *Done when* a view test goes from a selected
      setting to a room and back and finds it selected.

- [ ] Specifications that say the wrong thing, from the one-time audit
  ([core specs, 2026-12-16](docs/audits/2026-12-16-core-specs.md), where
  each finding has its input and the sentence of the design it misses).
  The code does what is proved; the proved statement is wrong, so each
  needs the verus-specifier, then the verus-auditor and the verus-prover
  (D89). In use today:
  - R-1: the redactor stops an encoded alias at `&` or `'`, so the rest
    of it stays in the log line (LR-1's grammar for encoded forms).
  - R-2: a match that ends inside a secret or another ID leaves the rest
    of that secret in clear.
  - RT-1: a spoiler at the nesting limit loses its spoiler and is shown.
    Text inside a spoiler must never be kept without it.
  - RT-2: a formatted body that leaves only empty nodes counts as
    content, so the row is blank instead of showing `body`.
  - S-3: the profile `default` may extend another profile.
  - S-5 and S-11: `inspect` names a layer that did not give the value (a
    layer that tightened it is never the winner), and the same set in
    another order counts as limited and as a sync conflict.
  - C-1: ten undrawn rows before the oldest selectable row stop `g g`
    and `k` from ever loading older history. C-2: with no row selected,
    the step after a loaded page (D82) asks nothing.
  - P-2: a new message is not announced while one of the account's own
    messages is unsent or failed, because matrix-sdk-ui then inserts the
    row instead of pushing it.
  - KT-2: a short binding added after a longer one makes the longer one
    unreachable, and `conflict_findings` reports nothing; the design's
    account of GPUI's pending flag has the same mistake.
  - K-2: a row first seen in an event panel is never asked for again in
    the run. K-3: a pooled result stays shown after the account itself
    refuses the sender.
  - L2-5: after a damaged region is replaced, a focus history that leads
    to a hidden dock costs the session every link. L2-6: `dock_extents`
    draws docks that a zoom hides.

  Not reached today: G-1 (a `Hidden` declaration cancels another
  module's aggregation or item), V-1 (a sync report takes a `tor`
  account out of "waiting for Tor" while its bridge is down), V-3
  (stopping a paused account's actor loses the pause), R-3 (an
  `Authorization` header as Rust's `Debug` prints one), RT-6, KT-5. Done
  when each is corrected and proved, or the design is changed to match
  it with the owner's word.

  Specified again and frozen on 2026-12-19, audit and proof owed (ledger
  entries of that day): R-1, R-2 and R-3 as LR-11, LR-10 and LR-12 of
  the redactor; RT-1, RT-2 and RT-6 as HS-9 and the amended HS-4, HS-8
  and HS-2; S-3, S-5 and S-11 as the amended SR-16, SR-8 and SR-17, with
  `profile_chain_cut` for the `extends-chain` diagnostic and the
  `clamped_by` half of S-5 put to the owner as
  [Q368](docs/open-questions.md#for-the-user); KT-2 as the amended KT-15
  and the design's account of GPUI's pending flag corrected, KT-5 kept
  as a reading until [Q366](docs/open-questions.md#for-the-user); and
  G-1 as the amended EF-1 to EF-3. Owner questions raised with them:
  [Q366, Q367, Q368 and Q369](docs/open-questions.md#for-the-user).
  Frozen the same day, in a second commit: C-1 and C-2 as the amended
  TL-11, TL-19 and TL-20 of the timeline list (a page is asked while
  fewer than ten rows the selection may rest on stand before the first
  row on screen or the selected row, read from the list at each step;
  [Q370](docs/open-questions.md#for-the-user)); P-2 as the restated AN-9
  of the announcer (the core decides the anchors from what each held row
  is, replays the batch over the rows held, and hears a message of
  another user, of a key not seen before, that lands after a held anchor
  and before none; the shell converts its rows, diffs and key moves; the
  corner of a view with no event is
  [Q376](docs/open-questions.md#for-the-user)); K-2 and K-3 as the
  amended KS-30, KS-32, KS-33 and KS-37 and the new KS-43 to KS-45 of
  the key pool (a sight takes the own client's answer and an unknown one
  spends nothing; the row functions take `OwnDecryption`;
  `reread_targets` over `TakenRow`s; the `OwnRecord` of each row taken;
  the own read under an `OwnReadPermit`), amended the same day after the
  verus-auditor's audit, re-audit and delta audit, with the SDK
  assumption put as
  [Q371](docs/open-questions.md#settled-by-a-test-or-prototype), the
  unknown-index case as [Q377](docs/open-questions.md#for-the-user) and
  the own read as [Q379](docs/open-questions.md#for-the-user)
  ([D114](docs/architecture.md#decision-records)); V-1 and V-3 as the
  amended AS-11 and AS-6 of the account state
  ([Q372](docs/open-questions.md#for-the-user)); and L2-5 and L2-6 as
  the amended LT-37 and LT-23 of the layout, with L2-5's second trigger
  put to the owner as [Q373](docs/open-questions.md#for-the-user). The
  timeline list, the announcer and the key pool change what their shell
  callers pass; those calls land with the proofs.

  Proved on 2026-12-19, each after the verus-auditor's audits of its
  frozen spec (the ledger's entries of that day): R-1 to R-3, RT-1, RT-2
  and RT-6, S-3, S-5 and S-11, G-1, KT-2 (KT-15 amended a fifth time in
  `101b10477` and proved in `efe7fda6b`; KT-5 kept as a reading until
  Q366), C-1 and C-2, P-2 (`5772afd0f`), K-2 and K-3 (`5866d2038`, run
  50462973888), V-1 and V-3, and L2-5 and L2-6. The shell callers that
  change: the timeline list's in `513c8cd3f`, `6366dec00` and
  `65ae7ea50`, the announcer's in `8d80c4c4a`, and the key pool's in
  `aef47cc92` and `858cc4363`, whose open parts are its own item. Left
  before this item is done: the second checks that are missing or
  partial, each an item of its own (LR-10 to LR-12's landed on
  2026-12-23, and most of the others the same day); the owner's answers
  to the questions raised with them (Q366 to Q381); and the landing on
  `origin/master`.

- [ ] Specifications that Fable's second look found weak
  ([second look, 2026-12-19](docs/audits/2026-12-19-fable-second-look.md),
  where each finding has its input). No proved statement of the
  high-stakes components departs from the design; each finding below is
  a rule stated once, an input the contract lacks, or a decision over
  plain data that the design gives the core and the shell holds (D15).
  Each needs the verus-specifier, then the verus-auditor and the
  verus-prover (D89). Done 2026-12-22: the five that were live (HS2-1,
  HS10-1, HS19-1, HS19-3 and HS20-1; bugs B58, B61, B63, B64 and B65)
  and with them HS10-2, HS10-3 and HS10-9; the entries "Five
  specifications that hid live bugs" of the verification ledger.

  Done the same day, none of them reached by the shell as it was (the
  ledger's "The second look's repairs, verified"): HS2-2 (SR-25, SR-26),
  HS5-2 (DN-14 to DN-17; its wiring waits on
  [Q261](docs/open-questions.md#for-the-user)), HS5-5, HS7-1 and HS7-3
  (SX-12), HS9-2 (SA-16, SA-17), HS13-1 (RS-10), HS17-1, HS20-6, HS20-7
  and HS25-2 (KV-14, KV-17).

  Left:
  - HS25-3: which accounts count, and when the list counts as not read,
    are folded in the shell (`own_users.rs`, `actor.rs`), since `party`
    and `request_permit` take a list; whatever
    [Q258](docs/open-questions.md#for-the-user) (1) and (2) answer
    cannot be proved with this signature.

  Done when each is corrected and proved, or the design is changed to
  match it with the owner's word, and for HS2-1, HS19-1 and HS20-1 when
  the shell's item is done too.

- [ ] A benchmark of the log redactor's running time
      ([verification.md §6](docs/verification.md#6-log-redactor),
      *Not proved*). Verus proves that `find` and `apply` end, not how
      long they take, and the logging layer calls them on every value of
      every record, at sizes the SDK chooses. LR-10 (2026-12-19) grows a
      span over every match that starts inside it; a body that looks
      again for the longest match at each byte inside a span is
      quadratic. No benchmark exists (checked 2026-12-19). Wanted: a
      benchmark of `find` and `apply` together, run on CI on demand,
      over values of 1 KiB, 64 KiB and 1 MiB in these shapes: `%40`
      repeated and then `/x`; `$` or `!` every few bytes with no space;
      chains of opaque IDs each starting inside the last; one long
      `Authorization` line; ordinary log text with a few IDs; and a
      value with no match at all. Done when it exists, its results are
      recorded with their date and machine class, and the worst case at
      1 MiB stays within a stated bound (proposed: linear in the value,
      under 50 ms on CI's Linux runner), or a TODO item names the body
      that misses it. The body proved on 2026-12-19 keeps each byte
      class's last run and was timed once by its prover on CI's Linux
      runner (release build, runs 50449944906 and 50450169533, not
      kept): linear on the measured worst cases (3 MB of `%40` and then
      `/x` about 57 ms, `$` repeated about 262 ms), where the earlier
      body took 847 ms on 100 kB of `%40`. Nothing guards it until the
      benchmark exists.

- [ ] The settings resolver's second check after S-3, S-5 and S-11
      ([verification.md, Property tests in the shell](docs/verification.md#property-tests-in-the-shell),
      row "Settings resolver"). Written from configuration.md, by an
      agent that has not read the spec functions: example 1's winner is
      the profile and example 3's (public room) the `[public]` block; a
      `subset` setting whose narrower layer holds the same members in
      another order is not "limited"; a sync merge of such a set is no
      conflict (when settings sync has a caller); a `default` profile
      file with `extends` resolves as if it had none, and a profile
      extending `default` sits on it; a `default` that no file declares
      still exists; and, for
      [Q368](docs/open-questions.md#for-the-user), the inspection of
      configuration.md's example 1 marks the profile as the winner that
      limits the value and the account as limited, and a looser value
      stays limited when a later layer tightens further
      (`encryption.receive_from`: application `cross-signed-or-legacy`,
      profile `any-device`, account `cross-signed`). The random
      comparison against a reference resolver written from
      configuration.md's prose runs since 2026-12-23
      (`tests/random_stacks.rs`). Done when the examples pass against
      the proved core and Q368's parts below follow its answer.

      Partly done on 2026-12-19: `fb51d0588` rewrote
      `crates/kyubi-settings/tests/resolve.rs` to configuration.md's
      worked examples and the spec's readings (the store maps the core's
      `Role::Winner { .. }` to its own `Winner`), and its 25 `resolve::`
      tests pass on the proved core (CI run 50459144714). Left, once
      Q368 is answered: the winner's flag in
      the store's `Role`, what the settings editor lists under "Limited
      by", and the doc "Layers that made the value safer or clamped it"
      of `limited_by` in `kyubi-automation-proto` (`src/lib.rs`) and in
      `kyubi-ui`'s `snapshot.rs`, which still describes the old rule.
      Changing the protocol's doc moves its pinned schema snapshot and
      `PROTOCOL_VERSION`, so it waits for Q368's answer rather than
      changing twice.

      Done 2026-12-23, by an agent that read neither the specification nor its proofs (`tests/examples.rs`): the examples of a `default` profile with `extends`, one that no file declares, a profile that extends it, a set in another order in a narrower layer, and a sync merge of such a set, asked of the core since sync has no caller. Only Q368's parts are left.

- [ ] A malformed media preview setting never reaches kyubi (bug B270).
      matrix-sdk 0.20.1 drops an account-data event it cannot
      deserialize, so `{"media_previews": false}` reads as absent and
      media loads. A raw event handler may see the event at sync (not
      checked), but the event is not sent again after a restart, so what
      it saw would have to be kept. Done when a value of a wrong type
      holds media back, also after a restart, or upstream stores the raw
      event; with the test
      `a_media_setting_is_read_from_the_room_then_the_account` covering
      `false`.

- [ ] A set setting declared `replace` without a set order compares by
      order in `inspect` and the sync merge
      ([verification.md §2](docs/verification.md#2-settings-resolver),
      readings of 2026-12-19; the audit of the frozen spec, finding 4).
      configuration.md lets a set that narrower scopes must shrink be
      declared `replace`, but `SettingMeta` does not say that a value
      type is a set, so `same_value` treats it as an ordered list: the
      same members in another order count as limiting and as a sync
      conflict. No such setting is registered (2026-12-19). Done when
      `SettingMeta` carries whether the type is a set, the registry's
      derive and `convert::meta` fill it, and `set_valued` reads it, or
      when the registry forbids such a setting.

- [ ] The keymap conflict findings' fourth audit, left open. The
  verus-auditor (`claude-fable-5-2`, `high`) audited the delta of
  `c7ae3ea61` (KT-15's flag-only gate on longer bindings bound after the
  match) beside the proof; the coordinator had the spec proved as frozen
  there and kept these findings for a later round of the verus-specifier
  ([verification.md §15](docs/verification.md#15-keyboard-tools)). Their
  reach today is nil: no multi-keystroke binding in gpui-component
  0.11.0 or gpui-base 0.11.0, and the checker's shell is not built.
      1. WRONG (narrow): a longer binding bound after the match, whose
      flag a later `false` entry cleared, still hides the binding
      that set the flag. Keymap: 0 the component library's `g`; 1 its
      `g g`, deeper; 2 the user's `"g x": false`, deeper; 3 the
      user's `g x`, shallower; 4 the user's `"g g": false`,
      shallower. Probe: `matched [0]`, pending, `longer [1]`,
      `extending [1, 3]`. The spec gives no finding; the design wants
      the user's ambiguity, naming place 3. The probe cannot tell
      this from probe 11's case (the same bindings and probe, with
      places 2 and 4 other `false` entries): it lacks which places of
      `extending` still hold the flag. Needs a new probe fact, or a
      reading: open as [Q381](docs/open-questions.md#for-the-user).
      The fifth audit (of `101b10477`, 2026-12-19) found its other
      side, its finding 1 (WRONG, narrow, older than that change): a
      binding of `extending` bound after the match, whose flag a
      later `false` cleared, still takes the owner and `other`.
      Keymap, stack `A > B`: 0 the component library's `g` in `A`; 1
      the user's `g x` in `A`; 2 the user's `"g x": false` in `B`; 3
      a module's `g x` in `A`. Probe: `matched [0]`, pending,
      `longer []`, `extending [1, 3]`. The spec gives the user's
      ambiguity naming 1; the design wants kyubi's, naming 3. Also
      Q381's: the fifth audit's finding 2, probe 18's reading (a
      flag-only finding of the user's names nothing when no binding
      of the user's is bound after the first match; the other reading
      names the first of the owner's in `longer`). 2. Taken (2 and 3:
      amended and frozen on 2026-12-19 in `101b10477`, KT-15's
      flag-only owner and `other` from the places of `extending`
      bound after the first match; probes 15 to 18 of the value
      lemma; proved in `efe7fda6b`). WEAK: in the flag-only case
      `other` can name a binding bound before the first match: probe
      12 with all four bindings the user's gives `Some(0)`, where
      place 3 set the flag. Proposed: the owner's first place in
      `extending` bound after `matched[0].binding`. 3. Taken. WEAK:
      no value probe has two matches, so a body that takes the last
      match passes all fifteen probes (a keymap that tells them
      apart: the component library's `g` shallow at 0, `g g` at 1,
      `g` deep at 2, the user's `"g x": false` deep at 3 and `g x`
      shallow at 4; `matched [2, 0]`, pending, `longer [1]`,
      `extending [1, 4]`: the first match gives the user's finding
      naming 4, the last none); and none has two places of one owner
      in `extending`, so "the last place" passes too (a module's
      `q y` and `q z` pairs over the component library's `q`,
      `extending [2, 4]`, expected `Some(2)`). 4. The shell paragraph
      of "The keymap's conflict findings": the metas must not
      increase along the binding order (the snapshot, the defaults,
      the modules, the user's), not only "the user's 0 or none"; then
      a deeper shipped `false` cannot take out a shallower binding of
      the user's, which the design does not state. Mapping invariants
      to add: no place twice in a list; `matched` and `longer` in
      depth-descending, then place-descending order (`gpui-pre`
      0.3.14 `src/keymap.rs` 216-218 and 329-331). 5. The test item
      "The conflict findings' test after the amendment of 2026-12-19"
      (done since): require the oracle from real keymaps for KT-15
      (not "preferably"); list the spec's known approximations as
      expected divergences; bound the size (five entries at two
      depths, or four at three); add planned mutants (17), (18) and
      (19) to the done condition, and a situation with two complete
      matches and two places of one owner; make the two situations
      that end "a finding" concrete; and say that the test lands with
      the proof while the metas come from the loader. 6. Q375's
      answer (c) was vacuous as worded ("every stack in which a view
      handles it is one the user disabled it in"). Reworded on
      2026-12-19, with its meaning kept: a view handles the binding's
      action in at least one stack where the binding is disabled; and
      the core sees where a binding is disabled, not who disabled it.
      Done. Notes on the planned mutants: slip (i) fails probes 11
      and 12, not probe 1; mutant (17) with `>=` is equivalent on
      real inputs. Waits for the owner's answers to
      [Q375](docs/open-questions.md#for-the-user) and
      [Q175](docs/open-questions.md#for-the-user) and
      [Q381](docs/open-questions.md#for-the-user), or a later
      specifier round. Done when findings 1, 4 and 5, and the fifth
      audit's finding 1, are each answered by an amended and proved
      spec, a recorded reading with its Q-number, or the owner's
      word.

- [ ] **The paging shell's other decisions go to the core.** From the D90
  review of the back-pagination shell (2026-12-19), beside the queue of
  turns, which is built (B55, D332): `waits` (§36, reading
      44) and when `laid_out` and `focused_laid_out` step (reading 41)
      are decided in `kyubi-ui`'s `workspace/timeline_list.rs` and
      `focused.rs` over plain data (D15). And a panel that is not
      drawn (a collapsed group) keeps answering with the screen of
      its last layout, so an answer can ask for a page nobody sees
      (the review's finding 5). Done when both rules are specified,
      audited, proved and called, and a hidden panel asks for
      nothing.

- [ ] **Requests of a workspace that pass no queue of turns.** The first
      screen of a timeline is loaded by its actor as the timeline opens,
      so a layout opened with rooms of two accounts asks both
      homeservers in one instant where the cache holds no rows (B472).
      More threads in a thread list and the context of an event loaded
      again go at once too. D332 names the pages after the first alone.
      The catch: the SDK reads the cache and asks the homeserver in one
      call, so an open that waits for its turn also holds back rows that
      are here already, up to five seconds for each account ahead.
      Outcome: what one user action makes several accounts of a
      workspace ask for takes turns in `kyubi-ui`'s `page_turns.rs`, the
      opening of timelines first. Done when a view test opens a saved
      layout of two accounts and their opens go a gap apart, the one the
      user looks at first, and B472 names the fix.

- [ ] **The event panel passes its rows to `NewerWatch::step` (TL-20).**
      When the event panel calls the newer watch (nothing does yet), it
      passes its rows with the kinds `workspace/focused.rs` draws them
      by, and no longer a length. The place after its last row on screen
      comes from its list's latest layout, as for its older rows
      (verification.md §36, reading 38; `NewerSeen`'s doc since
      2026-12-19), and it steps as reading 41 says, but not after an
      answer. No caller is planned in this milestone.

- [ ] The key pool passes the account's own answer (K-2, K-3; KS-30, KS-32,
  KS-33, KS-37 and KS-43 to KS-45 as specified 2026-12-19, amended after
  the verus-auditor's audit, re-audit and delta audit). Problem: the
  asker spends a row at a sight whose reason it could not read (an
  event-focused timeline's row is never asked for in the run), and a
  pooled result stays shown after the account's own client refuses the
  sender. Outcome, in `kyubi-matrix` (`key_pool.rs`, `account/actor.rs`,
  `account/rows.rs`, `account/threads.rs`, `account/focused.rs`,
  `pins.rs`, `reporting.rs`) and `kyubi-ui`
  (`workspace/row_actions.rs`), as
  [verification.md](docs/verification.md#3-key-pool-policy) states in
  "For KS-30, KS-32, KS-33, KS-37 and KS-43 to KS-45 as specified on
  2026-12-19":
  - each seat subscribes `room_keys_received_stream` before it spawns
    the asker; `keys_live` is true from a call that gave a stream until
    that stream ends;
  - every decryption in the account's own client is one function, taking
    an `OwnReadPermit` from `own_read(facts, room, keys_live)` by value,
    that runs `decrypt_event` on the row's timeline item's
    `original_json()` ([D114](docs/architecture.md#decision-records), if
    the owner accepts it: [Q379](docs/open-questions.md#for-the-user));
    `clippy.toml`'s reason and implementation/rust.md's sanctioned site
    change as D114 says;
  - at a sight the asker asks `SeenRows::holds`; for a row it does not
    hold it passes `sight`, under a permit, the read's answer
    (`Decrypted`, `Failed(reason)` by `utd_reason`, `Failed(Other)` for
    a non-Megolm row, `Unknown` for a read that failed); with no permit,
    what the client already holds: `Failed` of the event cache's stored
    reason for a row it holds undecryptable, `Decrypted` for one it
    holds decrypted, and for a row the cache does not hold
    `Failed(MissingSession)` when
    `Room::get_encryption_info(session_id, sender)` gives `None`,
    `Unknown` when it gives `Some`; KS-42's `row_seen` gets the same
    answer's reason and `sight`'s answer;
  - on `true` the pool keeps the row with `OwnRecord::taken()`, then
    reads the answer again under a permit from the record's `epoch()`
    and gives it to `answered`, beginning the ask on `true`; with no
    permit it reads nothing;
  - `Row` keeps the `OwnRecord` in place of `own_undecryptable` and
    passes its `own()` to `row_pending`, `RowAsk::next` and
    `keeps_result`; `Ask::Decrypted` calls `shown()`; after every record
    change, and before recording a result that comes back, the pool asks
    `keeps_result` and drops the plaintext on `false`;
  - item-based callers of `row_standing`, `row_pending` and
    `row_provenance` pass `Decrypted` for an item that is not
    undecryptable, the record's `own()` for a taken row and `Unknown`
    otherwise; `rows.rs` shows an undecryptable item standing as `Own`
    as `RowContent::Undecryptable` with no mark;
  - on every batch of the stream the pool, under its lock, asks
    `reread_targets` with `lagged = false` over its `TakenRow`s, and
    with `lagged = true` on a lag of the stream and whenever
    `own_read`'s answer for the account changes between none and a
    permit (the stream subscribed or ended, `key_pool.enabled` turned on
    or off for the profile, the account's only other account of the
    profile registered or the last removed; a third account joining is
    no lag); in the same step it calls `key_came` and `keeps_result` on
    each row named; then, under a permit, it reads each named row from
    the new epoch and gives the answer to `answered` (`Unknown` for a
    failed read); when a permit can be had again after none, the
    account's forwarders report every undecryptable item of its open
    timelines again;
  - the reads that one change starts for several accounts go out one
    account at a time, in `fan_out_schedule`'s order with a fresh seed
    per account, each account's after its own gap (D11; gap bounds
    [Q378](docs/open-questions.md#for-the-user)); a lag of one account
    and a batch of keys read at once.

  Must land as the second commit of `just land --first <frozen spec>`,
  since the spec commit alone does not compile the shell. Done when: the
  shell does this, the verus-prover has proved the frozen spec, and
  integration tests show (a) a row first reported from an event-focused
  panel (an old event opened by permalink) taken up at that sight and
  asked for; (b) a pooled result dropped and the row not asked again
  once the requester's own client refuses the sender after receiving the
  key; (c) a key that arrives between the first read and the take still
  drops the result; (d) a redacted pooled row keeps no plaintext and is
  not asked again; (e) with `key_pool.enabled` off, or the account alone
  in its profile, no `decrypt_event` runs in the requester's client, a
  row of a session the account lacks, an event-focused panel's included,
  is still fetched from the backup at its first sight, and turning the
  pool on reads and asks for the rows shown before; (f) with the key
  stream ended, no row keeps a result and nothing is asked; (g) with the
  pool turned on for a profile of two accounts with taken rows, the two
  accounts' own reads do not start in the same instant, and a third
  account joining drops no result. (b) and (c) need Q371's answer or the
  test that settles it.

  Partly done on 2026-12-19: `aef47cc92` wired the shell as above, with
  `edeca350a` (a well-formed Megolm event for its live tests), and the
  verus-prover proved the frozen spec (`5866d2038`, run 50462973888).
  The D90 `shell-reviewer` review found four bugs (B51 to B54), which
  `858cc4363` fixes: each forwarder subscribes to the pool's changes and
  its report-again signal before it reports its first items; both
  fan-outs pass `FAN_OUT_MIN_GAP_MS = 1_000` and
  `FAN_OUT_MAX_GAP_MS = 5_000`; `KeyPool::set_enabled_all` opens every
  profile one settings change opens on one schedule; `Ask::Read` carries
  its due instant; a read's start is one synchronous step; and nine
  tests are new. `a778e2eca` names the requester's own key request in
  privacy-and-security.md and accounts-and-crypto.md, `3b2d4dd6c` clears
  the new tests' clippy warnings, and `525197234` holds the paging test
  to a gap of at least one second. Run 50468350860: `kyubi-matrix` lib
  65 of 65, `it` 353 of 353; run 50469903689: clippy clean, lib 65 of
  65, the inventory test 5 of 5, and mutations M1 to M10 each caught by
  its test. Left: (c) through the real SDK; KS-42's `row_seen` given the
  read's answer; a deterministic test of the review's finding 4 (the
  forwarders subscribe before their first report), which needs a seam in
  `run`; and a two-profile test that catches a call per profile every
  time, not only when the two schedules come within a second.

- [ ] **Move the key pool's lag decision, its probe and the no-permit
      mapping into the core (D15).** Problem: four decisions over plain
      data stay in `kyubi-matrix/src/key_pool.rs` (the D90 review of
      2026-12-19, finding 6): `KeyPool::change_facts` compares every
      account's answer before and after a change to find the lags
      (KS-45) and picks the accounts to read; `held_answer` maps what
      the event cache stored, or whether `Room::get_encryption_info`
      finds the session, to an `OwnDecryption`, inside an `async fn`
      (D18); `item_own` maps an item's undecryptability and the pool's
      record to the `own` that `row_standing`, `row_pending` and
      `row_provenance` take; and `Inner::reads_own` asks `own_read`
      about a made-up room (`PROBE_ROOM`), minting a real
      `OwnReadPermit` it drops at once, to learn whether an account may
      be read at all. Outcome: core functions for each (a
      `lagged_accounts(before, after)` over the facts, a no-permit
      answer mapping, the item mapping, and an `own_read_open` that
      answers for the account with no room and mints no permit), with
      `ensures` tying them to `own_read`, and the shell calling them.
      Done when the four live in `verus!` with meaningful `ensures`, the
      shell holds no comparison or mapping of its own, and `PROBE_ROOM`
      is gone. No non-deciding alternative to the probe exists without a
      core change: `own_read` takes a room, and every other answer would
      restate its rule in the shell. Links: D15, D18, D114, KS-45, Q379.

- [ ] **Report the key query of a first sync to matrix-rust-sdk** (B457,
      [bug-ledger.md](docs/bug-ledger.md)). matrix-sdk 0.20.1 asks for
      the tracked users' keys beside a connection's first sync request,
      whose answer names no changes, so a device added between the two
      answers is missed. Sent after that answer, the query would miss
      none. Kyubi asks for its own user's keys once more (D396); another
      user's new device stays missed until that user's devices change
      again. The owner sends reports. Done when the report is out, or
      the locked SDK asks after the answer.

- [ ] The backup fetch for an event-focused panel's row whose session
      the account holds from a later index, with the pool off (KS-42,
      KS-45 reading 14 in
      [verification.md](docs/verification.md#3-key-pool-policy)).
      Problem: with no `OwnReadPermit` (the pool off, the account alone
      in its profile, or its key stream not live), a row the event cache
      does not hold is decided by `Room::get_encryption_info`; where the
      account holds the session only from a later index, that cannot
      tell the row lacks its index, so its sight is `Unknown`, the row
      is not seen, and the account's own per-row backup fetch waits for
      the room timeline's report of the row or for a permit. Outcome:
      either a permit-free read that tells a missing index (none found
      in matrix-sdk 0.20.0: `Caches::all_events_of_type`, which sees
      event-focused caches, is `pub(super)`; the timeline item's
      `UtdCause` folds the reasons together), an upstream request for a
      public lookup across event-focused caches, or the owner's
      acceptance of the gap. Done when one of these is in place and
      reading 14 says so.

- [ ] The account state's test for AS-6 as changed and for the audit's runs
  V-1 and V-3, for neither Verus role (D77). What `kyubi-matrix`'s tests
  should assert, from accounts-and-crypto.md's States and
  verification.md §18's AS-6 prose:

  - for each of the eleven states (listed through a `match` with no
    wildcard): `after_stop` of `Starting`, `WaitingForTor`, `Syncing`,
    `Offline` and `Error` is `Stopped`; of `Locked`, `Paused`,
    `Unsupported`, `SoftLoggedOut`, `SignedOut` and `Stopped` it is the
    state itself;
  - unchanged: every sync report leaves `Stopped` as it is, and
    `after_stop(Stopped)` is `Stopped`;
  - runs (in `tests/account_edges.rs`): `Syncing`, pause, stop, resume
    with keys is `Starting` and without keys `Locked`; stop then pause
    is `Paused`, as is pause then stop; `Syncing`, a server check
    answering unsupported, stop is `Unsupported`; `Locked`, stop, unlock
    is `Starting`; `Syncing`, pause, resume without keys, unlock with
    the stop stepped before the unlock ends `Starting`; the Tor outage
    run (`Syncing`, `Down`, the service's `Error`, `Ready`, `Ready`
    asked again, `Running`) ends `Syncing`;
  - and the shell's order, once pause, the run-time bridge and the port
    rebuild exist: the resume, an unlock and a restart are stepped only
    after the old actor's stop was answered; the rebuild steps no stop,
    and no report of the old service is stepped after its new start; a
    just-added `tor` account with its gate closed reads `WaitingForTor`
    and starts nothing.

  Done when the tests pass on the proved body and fail on the frozen
  spec's stub. Partly done on 2026-12-19: the coordinator, neither Verus
  role, rewrote `tests/account_state.rs` in `27271d39c`
  (`a_stop_ends_what_runs_and_keeps_why_nothing_runs`, every state
  through a `match` with no wildcard, and
  `a_stop_keeps_the_pause_it_caused`: pause, stop and resume with and
  without keys; a stop and a pause in both orders; unsupported; locked,
  stop, unlock), and
  `cargo test -p kyubi-matrix --test it -- account_state:: account_edges::`
  passed, 27 tests, on the proved body in CI run 50457439177. Left: the
  Tor outage run and the resume-without-keys-then-unlock run in
  `tests/account_edges.rs`, and the shell's order once it exists.

- [ ] `kyubi-ctl fixture reset` deletes whatever directory
      `KYUBI_DATA_ROOT` names (audit batch
      [KT](docs/audits/2026-12-16-core-specs/KT.md), KT-1). The refusal
      covers `--data-root` only, and a missing `launched.json` does not
      stop it, although the tool says that it deletes only roots
      `launch` created. `root_source` (CT-1) is not told that the call
      is a reset, so the rule belongs there. KT-6: a bare reset starts
      the fixture `empty` again instead of the one it deleted. Done when
      a reset refuses a root without `launch`'s own record, whichever
      way the root was named, and starts the recorded fixture and
      instance.

- [ ] Storage and removal, the shell's part (audit batch
      [D](docs/audits/2026-12-16-core-specs/D.md)). D-2 is done (below,
      "The known privacy bugs of the audits"). D-3: on Windows `<data>`
      is in the roaming profile, against the design; the fix must move
      an existing installation's data. D-1: the "portable data root"
      indicator is never shown. D-4: a harness file that does not parse
      counts as none, so a development build uses the real keyring. D-5:
      a registry that was set aside is told on stderr only. (D-11:
      `session_place` has a caller since 2026-12-23.) D-12: the SOCKS5
      table's reply codes disagree with the proved ones, which fit RFC
      1928 better. Done when each is fixed with a test or the document
      is corrected.

- [ ] The Tor gates close late when the helper dies (audit batch
      [N](docs/audits/2026-12-16-core-specs/N.md), N-5). The supervisor
      reports an exit only once the helper's standard output has ended
      and the process has been waited for, so a helper that closes its
      output but lives on, or exits while a child holds the pipe open,
      leaves the gates open. Nothing leaves around Tor, since the
      clients still point at the helper. Done when either event alone
      closes the gates and a supervisor test shows both. The app does
      not start the supervisor yet.

- [ ] Attachment review, what the audit found and is left (audit batch
      [AT](docs/audits/2026-12-16-core-specs/AT.md); AT-2 and AT-4 are
      Done, "Pictures are sent by default"). AT-3: lofty both strips an
      audio file and says that it is clean, so a chunk it does not know
      passes. AT-6: the contract has the shell report kyubi's own
      orientation block as a finding; the present code filters it out.
      Done when an audio file is parsed again by something other than
      what stripped it, and the contract and the code agree on the
      orientation block.

- [ ] The platform's wake hooks beyond Windows
  ([D111](docs/architecture.md#decision-records), proposed; bug B2's
  remainder, bug B11). Windows reports a resume and a network change and
  every account is woken (2026-12-19); what is left:
      - Linux and macOS report nothing (`kyubi-platform`'s `wake.rs`). A
      netlink socket on the link and address groups woke accounts on
      every address-lifetime refresh (B11), so a Linux hook needs a
      source that reports connectivity (NetworkManager's or
      systemd-networkd's, over D-Bus, a new dependency) or a rule in
      the core that bounds how often a wake may cut a failure's delay.
      A Linux resume needs logind's `PrepareForSleep` over D-Bus.
      macOS needs IOKit's power notifications and
      `SCNetworkReachability` or `nw_path_monitor`. - A failure
      reported after a wake replaces the wake's 0–5 s delay with the
      failure's longer one (the shell-reviewer's F3, 2026-12-19), and
      a network change is when attempts in flight die. Whether the
      sooner of the two should hold is the core's (verification.md
      §45, a change to SY-4's frozen spec through the specifier,
      D89). - A wake does nothing to a service still `Running` on a
      long poll the network took with it (verification.md §45, the
      audit's reading); ending such a poll on a wake is the core's
      choice too. - Not tested: that Windows calls the power callback
      (a resume on a real machine, which no CI runner can do), the
      app's task in `kyubi`'s `wakes.rs` that reads the window's
      handles, and the actor's handling of a wake for a healthy,
      paused, signed-out or `WaitingForTor` account and of two wakes
      in a row. Done when Linux and macOS report a resume and a
      connectivity change without waking on anything else, the order
      above is settled, and a resume was seen to wake the accounts on
      a real Windows machine.

- [ ] Two layout edits run as one in the shell. A closure given to
      `edited` in `workspace.rs` that makes two core edits keeps the
      first when the second is refused, while the status line says
      "Refused", no revision is counted and nothing is saved, though the
      core's refusal changes nothing (LT-2). Found 2026-12-23 by the
      audit (D89) of what an edit leaves alone. Read the same day: in
      the navigator's preview, the switcher and a chosen tab the second
      edit names a group or a tab the first has just given, which the
      core does not refuse. `open_log` (`log_view.rs`: open, move to the
      bottom dock, resize) can be refused in the middle, with `Full`,
      once the arena holds no other node; the log is then a tab in the
      centre. Outcome: a refused chain leaves the layout as it was, by
      running the closure on a copy, which needs a public verified copy
      of `Layout`, or by one core edit that opens a panel in a dock.
      Done when a view test shows a chain whose second edit is refused.

- [ ] A poll's back-fill that held events it could not decrypt counts as
      complete (audit batch [P](docs/audits/2026-12-16-core-specs/P.md),
      P-7). Whether it should is
      [Q620](docs/open-questions.md#for-the-user). Read in the source,
      not reproduced. Done when Q620 is answered and a test holds the
      answer.

- [ ] Smaller findings of Fable's second look
  ([2026-12-19](docs/audits/2026-12-19-fable-second-look.md)):
  - HS7-2: `kyubi-tor`'s `target_host` refuses a domain the core granted
    and pinned (bytes that are no host name), a decision over plain data
    in the shell with no exception class named; the slot stays pinned to
    a host nothing reaches. Name its class at the code, or move the
    check into `kyubi-socks`.
  - HS7-4: the frozen `kyubi-socks` sources (`creds.rs`, `handshake.rs`)
    still call SX-9 to SX-11 "proposed" and "not yet in
    verification.md", a comment change for the verus-specifier (D71);
    and privacy-and-security.md marks "The SOCKS5 subset" **Proposed**,
    though the helper is built on it, which takes the owner's word to
    become decided. HS7-5: `Debug` of `Slot`, `Authorized` and
    `Step::Connect` prints a slot's ID and a token's port; no log line
    formats one today, and the helper's messages "name no host,
    credential or slot".
  - HS9-6: every send-as caller builds the relation's context from the
    command's own account and room, and `confirmed_for` from the
    command's own account, so SA-5's `CrossContext` and SA-6's "names
    the account" never refuse; the actor's row lookup in the permit's
    own room holds the rule. Pass the target row's context, or document
    `SendFacts.relation` as what it is given.
  - HS17-4: `kyubi-matrix`'s `account/attachments.rs` says Q141 "asks
    the owner", and `kyubi-media`'s `inventory.rs` calls Q186 open; both
    were answered on 2026-12-12. HS17-5: `kyubi-media`'s
    `sniff::stem_of`, which decides what an item is sent as, is a
    decision over plain data in the shell (D15), the one Q335 (f) turns
    on.
  - HS19-6: D26's record in architecture.md lacks the subject of "They"
    ("... is a `kyubi-core` decision. the file-backed fixture credential
    store ..."), as written on 2026-11-29. An accepted record is
    corrected only with the owner's word or by a record that supersedes
    it; testing-and-automation.md's Gating has the rule whole.
  - HS20-6: `kyubi`'s `main.rs` cites `choose_secret_store` as "ST-1 to
    ST-3"; it is ST-3 to ST-5.
  - HS23-4: the capture setting is read for the profile `default` only,
    and a window restored with another profile (D110) does not apply it
    again. Unreachable until windows choose profiles
    ([Q347](docs/open-questions.md#for-the-user)), when the shell's
    "each window's profile" should name capture.

  Done when each is fixed or dropped with a reason.

- [ ] Smaller findings of the one-time audit
      ([core specs, 2026-12-16](docs/audits/2026-12-16-core-specs.md)):
  - S-4, fixed 2026-12-16: `appearance.mode` had no effect. S-8:
    `pick_profile` cannot be told which window a new one was opened
    from.
  - R-4: nothing warns of a non-compliant user ID; `compliant()` has no
    caller (R-9, in Q334, first).
  - C-4: an event panel does not move its selection when the selected
    row goes. C-5: GPUI's scroll event gives the range before the
    scroll, so paging can come one event late.
  - KT-4: the palette does not rank recently run actions first. KT-10:
    which-key ignores `keyboard.which_key_delay`.
  - P-5: on Windows, two equal announcements in a row are spoken once.
    P-8: a polite announcement can replace a failure before it is read.
  - G-3: `on_ready` can run before the first sync response. G-4 and
    G-10: the declaration check accepts a default, a merge kind or a
    switch that the design rules out.
  - RT-8, fixed 2026-12-23 (B276): the text of a `style` or `script`
    inside an SVG was shown.
  - M-6: a merged notification takes the room's encryption from the last
    event alone.

  Done when each is fixed or dropped with a reason.

- [ ] Every other verified component, in
  [verification.md](docs/verification.md#order-of-work)'s order. Left:
  - the smaller decisions.

  Verified so far, each with its ledger entry: the log redactor (LR-1 to
  LR-8, 2026-11-30, under D36), the settings resolver (SR-0 to SR-22,
  2026-12-01), `kyubi-socks` (component 7, SX-1 to SX-11, 2026-12-01),
  the network decisions (component 13: EG-1 to EG-20, LA-1 to LA-7, NP-1
  to NP-8 and RS-1 to RS-9, 2026-12-01 and 2026-12-02), the
  screen-capture fallback (component 23, SC-1 to SC-4, 2026-12-01) and
  the key-pool policy (component 3, KS-17 to KS-29, 2026-12-02; KS-0 to
  KS-16 were D12's copy, superseded by D46, and KS-20's move clause was
  corrected to what holds). Also verified, each with its ledger entry of
  2026-12-04: the sending-account checks (component 9, SA-1 to SA-8),
  the notification decision (component 10, NT-1 to NT-9) and the
  navigator's lists and space edits (component 14: RL-7, RL-8 and RL-10
  to RL-15; RL-2, RL-4, RL-5 and RL-9 are withdrawn, and RL-1, RL-3 and
  RL-6 wait for the all-accounts view). Verified on 2026-12-05, each
  with its ledger entry: Matrix links (component 4: ID-9, ID-11 and the
  new ID-12 for `matrix.to` links, which complete ID-1 to ID-12) and,
  with them, HS-3 of the rich-text sanitizer (component 16, now HS-1 to
  HS-8). The timing schedule (component 11) is complete since 2026-12-05
  too: `phase_in`, `startup_schedule` and `fan_out_schedule` with TM-2,
  TM-3, TM-7 and what TM-1, TM-4, TM-5, TM-6 and TM-9 say of a schedule
  (one delay, TM-9 and TM-10 on 2026-12-02; TM-8 was withdrawn by D46).
  Hint mode (component 15: KT-4 to KT-8) was verified on 2026-12-05 as
  well, which completes KT-1 to KT-11. The account actor's steps
  (component 18: AS-4 to AS-8) were verified on 2026-12-05 too, and the
  actor takes its state from them. So was the kept tab over the batches
  an account's spaces change in (component 14: RL-16), which the
  navigator asks. And the decisions the M6 shell task had written around
  the sending-account checks and the room list (component 9: SA-9 to
  SA-12; component 14: RL-17 and RL-18), which the actor asks. The
  writer of `matrix.to` links and the constructors of a Matrix link from
  typed identifiers (component 4: ID-13 and ID-14) were verified on
  2026-12-05 as well; nothing calls them yet. When the window asks for a
  receipt or a typing permit (component 9: SA-13 and SA-14) is verified
  and asked since 2026-12-05 too. Run F7 of 2026-12-05 moved more of the
  shell's decisions, each asked by its caller: how a module's flag is
  read (component 29: RG-12), where a space child's preview comes from
  (component 28: SH-8), which offered account a space edit shows
  (component 14: RL-19) and which rows the announcer hears as new
  messages (component 34: AN-9); what the notification path decides
  around the notification decision (component 10: NT-10 to NT-15); and
  what a Matrix link opens, with the action of a link in a panel whose
  policy is not known (component 13: LA-8 to LA-11).

- [ ] Matrix links in the shell, for an Opus shell task. The decisions are
  built and verified (2026-12-05): `kyubi_core::ids::MatrixUri` reads a
  `matrix:` URI or an `https://matrix.to/#/` link
  ([verification.md §4](docs/verification.md#4-matrix-identifier-and-uri-parsers),
  ID-9, ID-11, ID-12), and the sanitizer makes an `a` whose target it
  accepts a `Kind::MatrixLink` (HS-3). Built in the shell on 2026-12-05:
  a timeline row draws its `formatted_body` through the sanitizer
  (`kyubi-ui`'s `workspace/rich_rows.rs`), a `MatrixLink` node is drawn
  as a mention and a click on it, or `o` on the selected row, runs
  `timeline::OpenLink`, which asks `link_action` with
  `LinkFacts::matrix` set to `MatrixUri::parse_link(href).is_some()`
  (LA-1). On `OpenInApp` the panel's account
  (`kyubi_matrix::account::links`) reads the link with the same parser,
  turns its identifier into ruma's types through `from_utf8`
  ([Q144](docs/open-questions.md#for-the-user)) and finds the joined
  room, the room of an event, or the direct room with a user, without
  asking the server; the T1b test `matrix_link` in
  `kyubi-e2e/tests/gui.rs` opens a linked room with `o`. Left:
  - the workspace does not know a panel's network policy, so the shell
    asks the core's `link_action_for` with `PanelPolicy::Unknown`
    ([verification.md §13](docs/verification.md#link-actions), LA-11,
    2026-12-05), which opens Matrix links in the app and nothing else.
    Ordinary links are drawn but open nothing until the link opener
    exists, with its confirmation, "Copy link" and the panel's real
    policy, passed as `PanelPolicy::Known`. Built 2026-12-07 (M6 R11-B,
    `kyubi-ui`'s `workspace/link_opener.rs`; view tests in
    `workspace/view_tests/links.rs`, compiled here and first run in CI):
    the workspace keeps each account's policy and reads the resolved
    `network.require_tor`, a confirmed link waits in a dialog with the
    full link, `link::Confirm`, `link::Copy` and `link::Cancel` answer
    it, and `open_in_browser` is the one call of `open_url`, made only
    on the core's `Confirm` (inventory row 9). Left: a link refused
    because a question already waits in its panel is the shell's rule
    (one question a panel, as D70 says of sends). For the
    verus-specifier: a decision over (the panel's waiting pooled-row
    confirmation, send and link question, the arriving question) that
    says which waits and which is refused, as `hold_send` does for sends
    (SA-15);
  - what a Matrix link opens is the core's since 2026-12-05:
    `kyubi_matrix::account::links` collects the rooms the client holds
    for the link and asks `kyubi_core::egress::link_opens` (LA-8 to
    LA-10). The scheme `timeline::OpenLink` splits off is EX-5, named at
    the code. Left: the core answers `AskJoin` for a room the account
    has not joined and `AskChat` for a user it has no joined direct room
    with, and the shell shows each as a refusal. It should ask, and pass
    the user's confirmation to `link_opens`, whose `Join` and `Chat` it
    then carries out with the link's `via`. A link to an event opens its
    room and should select the event (`LinkOpens::Room` says so in
    `event`). Built 2026-12-07 (M6 R11-B, `kyubi_matrix::account::links`
    and `kyubi-ui`'s `link_opener.rs`, compiled here and first run in
    CI): `AskJoin` and `AskChat` are the panel's questions,
    `link::Confirm` sends the link again confirmed, and the actor asks
    `link_opens` again over what the client holds then and carries out
    `Join` (`join_room_by_id_or_alias` over the link's `via`, inventory
    row 29) or `Chat` (`create_dm`, inventory row 47, reviewed in
    privacy-and-security.md). A link to an event selects its row where
    the room's live timeline has loaded it, and otherwise opens it in an
    event panel (D68, `FocusTarget::Link`, a number the actor gives so
    no event ID leaves it). The members view's `AskChat` asks the same
    question since 2026-12-13 (M6 13A; the item "The members view").
    Left: whether a link, or the members view, may start a chat with
    another local account ([Q239](docs/open-questions.md#for-the-user);
    both ask once and then create the room, as built before Q239 was
    filed, and 13A added no rule); a T1b step (R17-A);
  - a `matrix:` URI that the operating system hands over is read with
    `MatrixUri::parse`, and its `action` asks the user before a join or
    a new chat. Built 2026-12-13 for the in-app half (M6 13A):
    `link::OpenUri { uri }` reads the text with `MatrixUri::parse` and
    sends it to the focused timeline's account unconfirmed, through the
    link path (`LinkCommand::Open`), so a joined room opens and a join
    or a new chat asks first whatever the URI's `action` says (LA-10);
    without a focused timeline, or for text the parser refuses, it is
    refused. It has no binding, since it takes its URI as an argument
    (`drift_tests.rs` lists it); `kyubi-ctl do` reaches it. Test:
    `kyubi-ui`'s
    `workspace::view_tests::links::a_matrix_uri_given_as_text_asks_before_it_joins`,
    first run in CI. Left: the hand-over itself. The operating system
    starts a new process for each URI, and two processes must never sync
    one account, so the URI needs a running instance to go to (the item
    "kyubi's single-instance lock on `<data>`", neither designed nor
    built). Which account opens a URI that arrives while no timeline is
    focused, or before any panel has focus at startup, is an unconfirmed
    reading, recorded here and not built. No handler is registered:
    per-platform registration (a Windows `URL Protocol` key, a Linux
    `x-scheme-handler/matrix` desktop entry, a macOS `CFBundleURLTypes`
    entry) belongs in packaging, which the repository does not have yet,
    and would start the second process the lock is to refuse;
  - the composer's mentions and the permalinks `shift-y` copies are
    written with `MatrixUri::format_matrix_to`, from a value that
    `of_user`, `of_alias`, `of_room` or `of_event` makes of the core's
    typed identifiers (ID-13 and ID-14, verified 2026-12-05, compared
    with ruma's `MatrixToUri` in `kyubi-matrix`'s `matrix_to::` tests).
    The shell parses the text of its ruma identifiers with the core's
    parsers first, and a refusal there is an error it reports. Built
    2026-12-13 for permalinks (M6 13A): `timeline::CopyPermalink`
    (`shift-y` in `Timeline && !Input`, the palette in `standard`) asks
    the panel's account (`LinkCommand::Permalink`), whose
    `kyubi_matrix::account::links::permalink` finds the row's event in
    the live timeline, reads the routing servers from the store
    (`Room::route`), parses the room ID, the event ID and each server
    with the core's parsers and writes
    `of_event(..).format_matrix_to()`; the UI puts it on the clipboard
    and says "Permalink copied" (log events `account.permalink_written`
    and `account.permalink_refused`; inventory row 10). Tests:
    `kyubi-matrix`'s
    `permalink::a_rows_permalink_is_the_one_ruma_writes` (equal to
    ruma's `matrix_to_event_permalink` for the same event, and no
    request),
    `permalink::a_permalink_needs_an_open_timeline_and_its_row` and
    `permalink::an_identifier_the_core_refuses_is_an_error` (ruma takes
    `$` alone as an event ID, the core does not), and `kyubi-ui`'s
    `workspace::view_tests::links::the_selected_rows_permalink_is_copied`;
    compiled under `just check`, first run in CI. A permalink from a
    thread panel or an event panel is not built (`shift-y` is bound in
    the timeline only). Mentions are built since 2026-12-22
    ([D410](docs/architecture.md#decision-records)): the account's actor
    writes the link from the member's `UserKey`, as the permalink is;
  - `MatrixUri::format` encoded more bytes of an identifier than ruma's
    `MatrixUri` does (`=`, `+`, `!` and the like). Specified 2026-12-07
    as ID-15
    ([verification.md §4](docs/verification.md#4-matrix-identifier-and-uri-parsers)),
    in the frozen-spec commit "Freeze the spec of ID-15": `format` takes
    the encoding of `format_matrix_to` and writes a routing server as it
    stands, so the URI is the one a plain matrix-rust-sdk client writes
    (D23), and ID-11's round trip holds of the new text. The
    verus-prover proved it the same day (the item "The
    privacy-and-security batch", under Done); nothing sends a `matrix:`
    URI yet;
  - the differential test against ruma's `MatrixUri` and `MatrixToUri`
    that section 4's row of the test table asks for. Built 2026-12-07
    (M6 R11-B, `kyubi-matrix`'s `tests/uri_differential.rs`, compiled
    here and first run in CI): the specification's examples, a recorded
    example of each disagreement found in both parsers' source
    ([verification.md §4](docs/verification.md#4-matrix-identifier-and-uri-parsers)),
    4,000 links generated with a fixed seed and four mutants of each.
    Left: report upstream that ruma-common 0.21.0's
    `MatrixId::parse_with_sigil` panics on an empty piece of a
    `matrix.to` path (`https://matrix.to/#///$event`), which the test
    records.

  Done when a click on a Matrix link in a timeline row opens what it
  names, a T1b test shows it, and no shell code decides whether a link
  is a Matrix link.

- [ ] Timed delays in the shell, for an Opus shell task. The decisions are
  built and verified (2026-12-05) in `kyubi_core::timing`
  ([verification.md §11](docs/verification.md#11-timing-schedule)), and
  the shell calls none of them but the gate delay and, since 2026-12-07,
  the start delay at application start. Left:
  - the start delay (D11): at application start, built 2026-12-07 (M6
    R7-A, [D73](docs/architecture.md#decision-records)):
    `kyubi_matrix::account::manager::Manager::restore` draws one seed
    for each account the core puts in `Starting` from the operating
    system, calls `startup_schedule` once with all of them and the
    resolved `privacy.timing.startup_delay_max_secs` (registered then in
    `kyubi-settings`), and starts each actor after its step's `wait`,
    counted from the schedule's start. Tested by `kyubi-matrix`'s
    `restore::two_accounts_of_one_start_wait_as_one_schedule_call_says`
    (two accounts' waits against one call's answer, and each account's
    first step after its wait), which only CI runs. Left: several paused
    accounts resumed at once, which waits on pause and resume;
  - **for the verus-specifier**: when an account starts again after its
    restore failed for another reason than an unsupported server
    ([Q227](docs/open-questions.md#for-the-user)). A sync that stopped
    on an error or went offline starts again since 2026-12-18
    ([D107](docs/architecture.md#decision-records),
    `kyubi_core::sync_restart`), each account after a delay of its own
    rather than from one schedule. Inputs: the accounts `Stopped` by a
    failed start, what failed, and a seed for each; wanted property:
    each tries again only after its own delay, and an account that does
    not sync or send for another reason (signed out, paused, locked)
    never does. Until then a failed restore ends `Stopped`
    (`after_stop`);
  - explicit multi-account actions ("leave with all my accounts", the
    two halves of a mutual cross-verification) and several accounts'
    pending settings-sync uploads go through one `fan_out_schedule` call
    each, with one seed an account, and run its steps one at a time.
    accounts-and-crypto.md has to name the bounds of the gap first
    (`MIN_GAP` and its maximum, and their unit);
  - each account's weekly rotation of a dehydrated device and its
    periodic refresh of the server's facts take their offset from
    `phase_in`, with a seed drawn for that account and that timer. The
    refresh is built since 2026-12-07 (M6 R10-B; see Done, "The periodic
    server-facts refresh"), with a suggested period of a day
    ([Q235](docs/open-questions.md#for-the-user)). Left: the dehydrated
    device's rotation, which waits on dehydrated devices themselves.

  Done when no shell code computes a delay, an order or a phase itself,
  and a test shows two accounts of one start or one fan-out getting
  their waits from one call.

  Read on 2026-12-05 (M6 S-wire3): none of the three has a caller site
  yet. No shell code starts several accounts at once: an account starts
  by its own login (the T1b test logs in each fixture account
  explicitly), nothing restores the registry's accounts at application
  start (`kyubi_matrix::account::restore` has no caller), and there is
  no pause and resume. No dehydrated device and no server-facts refresh
  timer exist, and the fan-out's gap bounds are unnamed. The shell
  decides no delay of its own (a search for timers and sleeps in
  `kyubi-matrix` and `kyubi-ui` finds the which-key overlay's display
  delay and the announcer's wake, which the core names). So the start
  delay waits on the restore-at-start path, and the rest on the items
  above.

- [ ] Hint mode in the shell, for an Opus shell task. The decisions are
  built and verified (2026-12-05): `kyubi_core::keys::hint_labels` and
  `hint_narrow`
  ([verification.md §15](docs/verification.md#15-keyboard-tools), KT-4
  to KT-8). Built in `kyubi-ui` on 2026-12-05
  ([ui-and-keyboard.md](docs/ui-and-keyboard.md#hint-mode)):
  `workspace/hints.rs` records each drawn tab group and timeline row
  during prepaint (`Workspace::hint_target`), `hint::Start` (`f`),
  `hint::StartSplit`, `link::SetTarget` (`space l t`) and
  `link::ToggleFilter` (`space l f`) label the last frame's targets
  through `hint_labels`, and the overlay with the key context `HintMode`
  hands every key-down event to `hint_narrow`. `keyboard.hint_alphabet`
  is a registered setting, read as code points. The snapshot lists the
  labels (`hints`), and the T1b test `hint_mode` in
  `kyubi-e2e/tests/gui.rs` selects a row by its label.

  *Built 2026-12-20 ([D122](docs/architecture.md#decision-records)):*
  `secondary-j` starts hint mode in every preset, text included; the
  bare `f` and `shift-f` are the vim-like preset's alone, and
  `keyboard.hint_alphabet` defaults to `asdfghjklqwertyuiop`. Every
  element made pressable through `a11y::Pressable` (`a11y.rs`) is a
  target: it sets the element's `accessibility_id` and click handler and
  records its bounds and press in `a11y::Pressables` during prepaint, so
  the space rail, the navigator's accounts, space tabs, rooms, subspace
  folds and *On screen* rows, tabs and their close buttons, the title
  bar's and panels' buttons, timeline and thread rows, reactions, links
  and spoilers (the bounds of their first run of text), members, the
  entries and buttons of the account manager, log, palette, room picker,
  new-tab panel, space browser, verification panel, settings editor and
  every dialog are labelled, as are the timeline and thread composers
  and the navigator's and member list's filters. A completed label does
  what a click does, focusing the target's panel first; a last letter
  typed with `shift` runs the target's split variant, which a navigator
  room has (`navigator::OpenRight`). The snapshot names targets by
  `accessibility_id` (automation protocol 31). Tested by the view tests
  in `workspace/hint_tests.rs` and `add_account_tests.rs`
  (`a_forms_button_is_pressed_by_its_hint`), the keymap test
  `secondary_j_starts_hint_mode_in_every_preset` and T1b `hint_mode`,
  run on CI. Left:
  - the other text fields: the palette's query, the room picker's and
    new-tab panel's filters, the dialogs' and the account form's fields,
    the settings editor's value and the log's filter are not targets
    yet, since each needs its focus handle passed to
    `a11y::field_target`;
  - what an overlay covers (a dialog over a panel, the palette over the
    centre) is still labelled, as GPUI offers no public way to ask
    whether a hitbox is occluded;
  - split variants beyond navigator rooms: a link or a mention that
    opens a room could open it in a split, and *On screen* rows and tabs
    could split their panel out;
  - which view pairs support a filter link: no pair of the views built
    yet. Read 2026-12-13 (M6 task 14B): the design's pairs have an
    account list drive a room list, a thread list or the notifications
    ([ui-and-keyboard.md](docs/ui-and-keyboard.md#navigation-panels-and-links)).
    No account list, room list or notifications view is built (the
    navigator took the room list's place and needs no filter link, D38,
    D59), the thread list is bound to one account, which the core
    refuses under `ByAccount`, and no view reads a filter link. So
    `link::ToggleFilter` still asks with `FilterPair::Unsupported` and
    only removes a link, until such a pair exists.

  *Built, 2026-12-13 (M6 task 14B), tested by a view test CI runs and
  not yet run locally:* `keyboard.hint_alphabet` is read in the profile
  of the account the focused panel is bound to (D37), or in the window's
  for a panel bound to none (`view_tests/rebuild.rs`,
  `hint_labels_use_the_focused_panel_s_profile`). The T1b test
  `hint_mode` ran green in CI on 2026-12-13: master b3b22853, run
  49169513615, jobs gui-linux and gui-windows, inside
  `two_accounts_send_read_and_pool_keys_in_their_own_panels`.

  Done when the text fields above are targets, covered elements are not
  labelled, and a filter-link pair exists or is dropped from the design.

- [ ] Review what the M6 F5a run wrote where the design was silent
      (2026-12-05). Each is in the code and proposed in its document:
  - the readings of `matrix:` URIs and `matrix.to` links that section 4
    of verification.md lists under "Readings fixed by proof
    (2026-12-05)": the authority and the fragment are dropped, `join` is
    kept for a room with an event, a path with anything extra is
    refused, raw bytes stand for themselves, group links are no Matrix
    links, and query keys are compared as written;
  - [Q144](docs/open-questions.md#for-the-user), answered 2026-12-12:
    the core does not trust `from_utf8`, and the shell keeps converting.
  - the readings of the schedules that section 11 of verification.md
    lists under "Readings fixed by proof (2026-12-05)": a schedule takes
    one seed for each account and not one for all, an account listed
    twice counts once, the gap of a fan-out is never less than one unit,
    the first account of a fan-out waits its gap too, and a fan-out
    stands in the order of its accounts' seeds.
  - the readings of hint mode that section 15 of verification.md lists
    under "Readings fixed by proof (2026-12-05)": a label is the number
    of the target's place written in the alphabet's distinct letters,
    `backspace` with nothing typed changes nothing, and the first of two
    equal labels wins;
  - [Q145](docs/open-questions.md#for-the-user): the reading order of
    hint targets, which the design defines for tab groups only.

- [ ] Review what the M6 F6 run wrote where the design was silent
      (2026-12-05). Each is in the code and proposed in its document:
  - the readings of the account's state that section 18 of
    verification.md lists under "Readings fixed by proof (2026-12-05)":
    `Error` and `Stopped` are states of the core and of the States
    diagram, an idle sync service changes nothing, a sync that ended by
    itself stops the account, no sync report starts a stopped account,
    and a stop keeps a signed-out account signed out.
  - RL-16 of section 14: the navigator waits after a batch that ends in
    a clear, or that holds nothing, and decides by RL-14 after every
    other batch. It rests on the SDK following each clear of the spaces
    with an append; if a clear ever came alone, the navigator would stay
    on a tab that lists nothing until the next batch.
  - the readings of section 9 of verification.md under "Readings fixed
    by proof (2026-12-05)": an unread privacy setting gives the private
    receipt and no typing notice, also for an actor without settings; an
    actor without settings sends without a confirmation while a failed
    read of `composer.confirm_send` refuses the send; the session counts
    as confirmed when the permit is issued, before the send succeeds; a
    command refused anyway keeps its reason over the unread setting; a
    typing notice in the same room is turned on again without being
    ended first; a read permit the actor did not take leaves nothing
    noted; and whether the draft changed is one flag `kyubi-ui` reports.
    With them, the readings made on 2026-12-07 with D70's change of
    SA-15: the refused send is handed back and not dropped, who sent
    which send is not read, and a send that arrives after the waiting
    one was answered is held.
  - RL-17 and RL-18 of section 14: a banned room counts as left, and a
    space without a level for `m.space.child` is edited by its creators
    only.
  - the readings of section 4 under "Readings fixed by proof
    (2026-12-05, ... the `matrix.to` writer and the constructors)": a
    `matrix.to` link is written with ruma's encoding while `format`
    keeps its own, a `%` in an identifier is written as `%25` where ruma
    leaves it, and an action is dropped.

- [ ] Review what the M6 F7 run wrote where the design was silent
      (2026-12-05). Each is in the code and proposed in its document:
  - SH-8 of section 28 of verification.md: a room the account is banned
    from is previewed from the account's own store, as matrix-sdk's own
    preview does; the shell chose this before.
  - RL-19 of section 14: a place outside the offered list is followed by
    the first offered account.
  - AN-9 of section 34: only a row the timeline draws as a message is a
    new message, so an undecryptable event, a poll and any row a module
    or the fallback draws are not announced; and a timeline of which no
    row is held counts as loading, so the first message ever to arrive
    in an empty room is not announced.
  - RG-12 of section 29: a flag registered `deep-merge` or `union` is
    read as `replace`, and a default that is no boolean as on.
  - the readings section 10 lists under "Where the design did not speak"
    (NT-10 to NT-15): a completed sync is read off the room list's
    state; an absent `threads.notify` is `subscribed`; the account's
    answer stands in for the room's where the threads module's activity
    for a room is not known; an invite shows nothing; the title joins
    labels with a comma and the body is "sender: text".
  - [Q147](docs/open-questions.md#for-the-user): which events of an
    account's backlog may notify. Answered 2026-12-06: an event older
    than the session's start is held back too
    ([D65](docs/architecture.md#decision-records)), and built, so
    nothing of it is left to review here (corrected 2026-12-12).
  - the readings section 13 lists under "Link actions" (LA-8 to LA-11):
    the first joined room wins where several are held for one link; a
    link to an event in a room not joined asks about the join; a link's
    `action` never saves the question; a panel whose policy is not known
    is the strictest panel.

- [ ] Shell-side decisions of the M6 wiring (2026-12-05). The verus-prover
  moves each into `kyubi-core` or confirms it as conversion (D15, D18).
  Moved on 2026-12-05, with the actor asking the core for each
  ([verification.md §9](docs/verification.md#9-sending-account-checks),
  SA-9 to SA-12, and [§14](docs/verification.md#14-room-list), RL-17 and
  RL-18): what an unread `privacy.receipts.public`,
  `privacy.typing.send` and `composer.confirm_send` do, and the typing
  notice the actor ends and turns on; when the session counts as having
  confirmed a send; that a banned room counts as left; and what a space
  without a level for `m.space.child` asks of an editor. Moved the same
  day (SA-13 and SA-14): when `kyubi-ui` asks for a receipt permit,
  which is the core's `ReceiptWatch::step` now. Recorded 2026-12-07 as
  no decision, so nothing is left of it: every typing permit costs a
  room-settings lookup even while `privacy.typing.send` is off, because
  the lookup is the input `typing_step` reads. That is a cost. Keeping
  the last answer would be a decision, with its own rule for when the
  answer is stale, and nothing asks for it. Left:
  - the gate's answer for the threads module in an event's room did not
    reach the notification task, which passed none to
    `thread_rules_apply`, so the account's answer stood in (NT-13).
    Built 2026-12-13 (M6 task 8B; both tests passed in CI run
    49100167937, `ci/t8b-notify`, landed as `fe094e72`): the threads
    module's hook sends each room resolution to the actor
    (`ThreadCommand::RoomActive`), and its drop through the new
    `AccountHooks::on_room_dropped`, which `FeatureState::keep_rooms`
    calls when no panel shows the room any more; `notify::ThreadsActive`
    keeps the answer per room, and the task passes it to
    `thread_rules_apply` beside the account's. Tests:
    `facts::the_rooms_answer_decides_where_it_is_known`
    (`kyubi-matrix/tests/notify.rs`) and
    `the_timeline_is_opened_again_when_the_gate_changes` (`kyubi-ui`'s
    features tests, the hook heard once). Which rooms `keep_rooms`
    drops, and so when the hook fires (a room no open timeline panel
    shows), is decided in the shell, where GT-11 decides
    `on_gate_changed` in the core. Specified 2026-12-14 by the
    verus-specifier and frozen, not proved (M6 task 18B):
    `kyubi_core::gate::rooms_dropped`
    ([verification.md §8](docs/verification.md#8-gate-evaluation),
    GT-14; ledger entry "Gate evaluation (the rooms no panel shows)").
    Asked for one account with the shown (account, room) pairs and the
    account's watched, opened and resolved rooms, it names exactly the
    rooms one of the three lists names and no shown pair of the account
    names, each once in ascending order, and says of each whether its
    watch ends, whether the hooks hear and whether its timeline is
    closed. The rule is the design's
    ([Account lifecycle hooks](docs/features-and-mscs.md#account-lifecycle-hooks),
    [Pinned events](docs/features-and-mscs.md#pinned-events)) and rests
    on no open question. Done once it is proved, asked and tested.

    Proved 2026-12-14 by the verus-prover, without a change to a
    statement (ledger entry "Gate evaluation (the rooms no panel shows),
    verified"): `rooms_dropped`'s body and the three lemmas; the gate on
    `kyubi-core` gave 4056 verified and 0 errors. The entry's note for
    the specifier, that the contract's three per-list clauses name their
    place only inside `exists`, so that their proof depended on the
    order the solver tries things in, is answered: restated 2026-12-14
    (M6 task 19B) over the rooms each list names, shown equivalent by
    two lemmas, and proved again without the three row-0 cases (ledger
    entry "Gate evaluation (three clauses of GT-14's contract restated),
    verified"; verification.md §8).

    Wired 2026-12-14 (M6 task 20A): `FeatureState::keep_rooms` asks
    `rooms_dropped` once for each account, with the (account index,
    room) pair of every timeline, thread and thread-list panel and the
    keys of `watched`, `claims` and `room`, and carries the answer out:
    `UnwatchRoomFacts` where `unwatch`, every module's `on_room_dropped`
    where `tell_hooks`, `CloseTimeline` where `close`, and the room's
    facts, room-scope settings, resolutions and claim set forgotten,
    also for an account whose handle is gone. A call builds in no
    unconfirmed reading. What changed: a room that has resolutions alone
    is dropped now too, with the hooks alone; the view test
    `a_slash_command_runs_from_either_composer` sets its room's
    resolutions after the panel opens, since the gate drops those of a
    room no panel shows. The workspace calls `keep_rooms` from
    `reconcile_composers`, which runs on every frame, not only when the
    open panels change. Left open then, a shell decision with no core
    function, for the verus-specifier: whether to keep an actor's answer
    for a room the account does not watch. Inputs: the room of an
    arriving `RoomFacts` or `RoomSettings`, and the account's watched
    rooms. Wanted: nothing is kept for an unwatched room, as GT-14's
    "Not proved" asks of the shell. Until 2026-12-15
    `FeatureState::before_event` took both for any room, so an answer
    that arrived after a room's drop made a resolution, the hooks heard
    of a gate change for a room no panel showed, and the next frame
    dropped it again with the hooks; facts or settings that arrived
    alone were in none of the three lists, so `rooms_dropped` never
    dropped them. Specified 2026-12-15 by the verus-specifier and
    frozen, not proved (M6 task 21C): `kyubi_core::gate::answer_kept`
    ([verification.md §8](docs/verification.md#8-gate-evaluation),
    GT-17; ledger entry "Gate evaluation (the answers kept for a
    room)"). Asked when a `RoomFacts` or a `RoomSettings` arrives,
    before anything of it is stored, with the answer's room and the
    account's watched rooms, it keeps the answer exactly when the room
    is watched; an answer that is not kept is dropped whole, and its
    room is not evaluated. A call builds in no unconfirmed reading. A
    room that is dropped and shown again keeps a late answer of its
    first watch until the second watch's own answer replaces it, since
    an answer names no watch. Proved 2026-12-15 by the verus-prover (M6
    task 22B), without a change to a statement (ledger entry "Gate
    evaluation (the answers kept for a room), verified"): the body of
    `answer_kept` and the proof of
    `lemma_gt17_nothing_is_kept_for_an_unwatched_room`; the gate on
    `kyubi-core` gave 4,152 verified and 0 errors. Wired 2026-12-15 (M6
    task 23A): `FeatureState::before_event` asks `answer_kept` for each
    `RoomFacts` and each `RoomSettings`, before anything of it is
    stored, with the rooms of `watched`, and on a refusal stores nothing
    and evaluates nothing. What changed: an answer that arrives after
    its room's drop, or for a room never watched, gives the room no
    resolution, tells the hooks nothing and leaves no facts or settings
    behind (so `timeline.unsupported_events` goes on taking the
    account's value there), and the next frame has nothing to drop. The
    tests `new_server_facts_reach_watched_rooms` and
    `unsupported_events_follow_the_rooms_value` sent answers for rooms
    nothing watched; they open the room's timeline first now. A late
    answer of a room's first watch is still kept once the room is shown
    again, until the second watch's own answer replaces it: the watch
    number a room answer lacks would be `kyubi-matrix`'s to add. Built
    the same day, by neither Verus role
    ([D77](docs/architecture.md#decision-records)), the expected values
    written from features-and-mscs.md and this item: `features::tests`'
    `answers_are_kept_while_the_room_is_watched` (every run of seven
    steps of showing a room, closing its last panel, its facts and its
    settings arriving, 16,384 runs checked after each step against a
    model kept apart: the facts and settings held, the resolution, the
    changes and drops the hooks heard; with another room of the account
    and the same room of another account shown throughout),
    `a_late_answer_of_a_dropped_room_is_dropped` (the run of this item,
    with new server facts and a settings write after the late answer, no
    command sent, and the room shown again), and `view_tests::features`'
    `a_room_s_answers_count_while_a_panel_shows_it` (the same in a
    window, the panel closed by its action). All three, and the changed
    `unsupported_events_follow_the_rooms_value`, failed before the call
    and passed after it, locally on Windows on 2026-12-15
    (`cargo test -p kyubi-ui --lib`); CI's test job has not run them
    yet. Their independence is partial: the agent that wrote them also
    wired the call, and had read `answer_kept`'s contract, body and
    specification function before.

    Built 2026-12-14 (M6 task 20A), by neither Verus role
    ([D77](docs/architecture.md#decision-records)): `kyubi-ui`'s
    `features::tests::the_rooms_no_panel_shows_are_dropped`, its
    expected values written from the two design passages and this item
    as a rule over sets, not from the specification functions or the
    proofs: every choice of shown pairs over two accounts and three
    rooms (64), given in reverse with one pair twice, against every
    choice of the three things the first account holds for those rooms
    (512, the second account holding another choice each time),
    comparing the commands sent, the rooms each account's hooks heard
    and what each account keeps; a room shown by the other account alone
    is among the cases; the answer carried out and asked again sends and
    hears nothing; and an account whose handle is gone forgets its rooms
    and sends nothing. The shell holds the three lists as a set and two
    hash maps, so a list out of order reaches the call and a room twice
    in one cannot. Passed locally on Windows on 2026-12-14
    (`cargo test -p kyubi-ui --lib`: all 230 of the crate's unit and
    view tests, among them this one and
    `a_slash_command_runs_from_either_composer`); CI's test job has not
    run it yet.

  Moved on 2026-12-05 by run F7, each asked by its caller: where a space
  child's preview comes from
  ([verification.md §28](docs/verification.md#28-space-hierarchy-paging),
  SH-8: `kyubi_core::space::preview_source`, which
  `kyubi_matrix::account::spaces` asks with the membership the SDK
  holds), and which offered account a space edit shows first and next
  ([§14](docs/verification.md#14-room-list), RL-19: `first_editor` and
  `next_editor`, which `workspace/space_edit.rs` asks).
  `threads::MarkRead` reports a `PrivacyRead` and asks SA-9's
  `receipt_public` (`workspace/threads.rs`, `mark_read`). What the
  desktop notification path decided is the core's too
  ([§10](docs/verification.md#10-notification-decision), NT-10 to
  NT-15): `kyubi_matrix::account::notify` asks `NotifySession::step`
  which flagged events it reports (none before the session's first
  completed sync, and no invite), `counts_as_encrypted` for a room whose
  encryption state is unknown, `settings_as_read` with what reading each
  setting gave, and `thread_rules_apply` with what it knows of the
  threads module's activity; and the window's notifier asks
  `posted_text` for the title and the body.

  Moved on 2026-12-06 by run F8: what the M6 S-wire4 shell work decided
  on the way. The space browser asks the core about the rows it shows
  ([§28](docs/verification.md#28-space-hierarchy-paging), SH-9 to
  SH-13): `may_ask_page` before it asks a list for a page,
  `list_holding` for the list a join goes through, `collapse_target` and
  `dropped_with` for what `spaces::Collapse` drops, `may_remove` for
  `spaces::RemoveChild`, and `expand_answer` for `spaces::Expand`
  (`workspace/space_browser.rs`, `workspace/space_edit.rs`). An
  account's highlight sum, the session's delivery and the mute as read
  are the core's too
  ([§10](docs/verification.md#10-notification-decision), NT-18 to NT-20;
  the notifications item below). That the window reads the client's own
  highlight count and not the server's is where the number comes from
  and no decision over it: it is listed under section 10's "Not proved".
  Done since, each with its tests passed in CI on Linux and Windows
  (master `d6af243`'s CI run 47752327392, 2026-12-07):
  - which send waits behind a panel's confirmation is the core's
    `hold_send` ([§9](docs/verification.md#9-sending-account-checks),
    SA-15). Specified 2026-12-07
    ([D70](docs/architecture.md#decision-records), the answer to
    [Q154](docs/open-questions.md#for-the-user)): while a send waits it
    stays, and the send that arrives is handed back as `refused`, in the
    frozen-spec commit "Freeze the spec of SA-15 for D70". `kyubi-ui`
    asks it since 2026-12-07 in the four places that hold a send
    (`workspace/send_as.rs`: `sent` and `hold_module_send`;
    `workspace/threads.rs`: `thread_sent` and `hold_thread_send`).
    - Proved 2026-12-07 by the verus-prover:
      `lemma_sa15_the_first_send_waits_through_any_run`, by a private
      helper lemma over the run, with `hold_send` and
      `lemma_sa15_the_send_that_waits_stays` confirmed as committed
      (ledger entry "Sending-account checks (a send that arrives while
      one waits is refused)", verified; the gate gave 3,097 verified, 0
      errors).
    - Wired 2026-12-07: each of the four places passes the panel's
      `send_confirm` as `waiting` with the arriving send to `hold_send`
      and puts `waits` back (`send_as::hold_in`). A `refused` send gets
      the reason in the status line ("Refused: another send waits for
      confirmation in this panel") and is treated as one that failed:
      its draft stays in the composer, a reply's target is set again,
      and a module's `HeldSend` is answered with the new
      `HostError::SendWaits`, so the module knows it is not held. View
      tests
      `workspace::view_tests::a_send_while_a_reply_waits_is_refused_and_the_reply_stays`
      and `a_send_while_a_thread_reply_waits_is_refused` show, for a
      timeline panel and a thread panel, that a second send while a
      reply waits leaves the dialog and the reply's target as they were
      and puts the reason in the status line, that a module's send is
      refused the same way, and that `send_as::Confirm` then sends the
      reply. Both passed in CI;
  - a browser asks its own list for the next page when the selection
    reaches the last row shown (`browser_select`, since 2026-12-03),
    also when that row stands in a subspace's list. Specified 2026-12-07
    as the core's `select_asks_page`
    ([§28](docs/verification.md#28-space-hierarchy-paging), SH-14), in
    the frozen-spec commit "Freeze the spec of SH-14 and SH-15";
    `browser_select` asks it since 2026-12-07.
    - Confirmed 2026-12-07 by the verus-prover's gate run (3,097
      verified, 0 errors): `select_asks_page` and
      `lemma_sh14_the_last_row_asks_for_a_page` verify as committed.
    - Wired 2026-12-07: `browser_select` passes the selection after the
      move and `ui.shown().len()` to `select_asks_page` and calls `page`
      when it answers yes; the shell holds no comparison of the two
      numbers. The browser's tests, unchanged, passed in CI;
  - `spaces::Open` and `spaces::Join` read a child's membership
    themselves (a subspace opens a browser, a joined room its timeline,
    any other room asks to join; a joined room is not joined again), in
    `browser_open` and `browser_join` since 2026-12-03. Specified
    2026-12-07 as the core's `open_answer` and `join_answer` (SH-15), in
    the same commit; `browser_open` and `browser_join` ask them since
    2026-12-07.
    - Confirmed 2026-12-07 by the verus-prover's gate run: both
      functions and `lemma_sh15_what_open_and_join_do` verify as
      committed, with its line in the ledger entry "Space hierarchy
      paging (the page a selection asks for, and what Open and Join
      do)".
    - Wired 2026-12-07: `browser_open` and `browser_join` pass the
      selected row as a `SelectedChild` (`child.is_space`, and the
      child's membership converted variant by variant to the core's by
      `core_membership`, with the shell's `None` as none), or none
      without a selection, and do what the answer says: `Browser` is
      `open_browser`, `Timeline` is `open_room`, `AskJoin` is
      `ask_join`, `AlreadyJoined` and `NothingSelected` are the two
      refusals they showed before. Neither compares a membership. The
      view test
      `workspace::view_tests::open_and_join_do_what_the_core_answers`
      covers each answer (`Browser` as `open_browser`'s refusal in a
      test build without the spaces module), and passed in CI.

  Both things this item also asked of the core are written since
  2026-12-05: the actor's state is the core's (the item "The account
  actor's next steps"), and `kept_tab_after` decides over a change that
  arrives as a `clear` and an `append` (the item "The navigator's lists
  from the core").

- [ ] Attachments: what is left (M6 R5-A, 2026-12-07). Built: the upload
  path, the review dialog and the corpus test (Done, "Attachment names
  and the permit"). Left:
  - **Q141** ([open-questions.md](docs/open-questions.md#for-the-user)):
    a failed re-parse is read fail closed. The core refuses it
    (`NotClean::ParseFailed`), the review dialog offers no confirmation
    and says nothing will be sent, and the actor sends nothing. If the
    owner answers that a failed re-parse may be confirmed, AT-6 changes
    in `kyubi-core` (verus-specifier), and in the shell only
    `attachment_review.rs`'s `review_status` and `send_review` (which
    stop at `parse_ok`) and the corpus test's `ParseFailed` assertions
    change. **Q186**: a WebM clip or a file without an allow-list entry
    is reported as unparsable, so it cannot be sent at all; the other
    answer changes `kyubi-media`'s `inventory` (one `Unknown` finding)
    and the corpus test's `Parse::Fails` rows. **Q187**: every part a
    keep list drops is a finding, so ffmpeg's plain JPEG and PNG
    (`photo-encoder.jpg`, `plain.png` in the corpus) need a confirmation
    when sent as they are; the other answer changes `kyubi-media`'s
    `inventory::image` and those corpus rows.
  - The settings `privacy.attachments.strip`, `.original_quality`,
    `.keep_filenames` and `.review`: registered 2026-12-12 (M6 plan task
    5C) and read for the room with `.unstrippable`, in one lookup
    (`kyubi_matrix::account::attachments::room_attachments`), when an
    item is prepared and when it is sent. The step runs under the room's
    `strip`; `PrepareAttachment` takes original quality as the dialog's
    toggle once the user set it, and the room's value before; the
    dialog's two toggles start from the room's values (`Review` carries
    them). Tests: `kyubi-settings`' registry tests
    (`attachment_settings_have_their_documented_scopes_and_orders` and
    the defaults) and schema snapshots; `kyubi-ui`'s
    `view_tests::the_review_dialog_starts_from_the_rooms_attachment_settings`,
    which only CI runs. Left:
    `privacy.attachments.review = when-unclean` is read but not applied,
    since the dialog always opens; applying it is the dialog's work
    (plan task 10A). The actor's reading through room lookups has no
    test against a mock server yet.
  - Several files dropped or pasted at once are refused with a sentence:
    one is attached at a time. Wanted: a queue the dialog walks through,
    or one dialog over all of them.
  - On Linux, GPUI 0.3.0 gives a copied file as its path in text, so a
    paste writes the path into the composer, and a spreadsheet's cells
    as a picture, though it offers their text. Both need the clipboard's
    list of types, which GPUI keeps to itself.
  - A picture copied on macOS may arrive as TIFF alone, which kyubi does
    not decode, so pasting it says so. Not tried on macOS or Windows.
  - The dialog says that a picture is an animation and shows one still
    of it. Wanted: it plays, or every frame can be looked at, since a
    later frame may show what the first does not, and an APNG's still
    may be no frame of it at all.
  - The dialog does not show whether the room is encrypted, a duration,
    or what was removed beside what remains; `alt-c` confirms every
    finding at once, not one by one. No blurhash or thumbnail is sent.
  - Live checks: a picture attached by its path, reviewed and sent on a
    seeded harness in a cloud container on 2026-12-22 (Done, "Pictures
    are sent by default"). Left: whether the platform's file dialog
    records the file in the OS's recent-files list (row 46's review,
    item 15), and a GUI-tier test of the dialog.

- [ ] Callers for the components verified without one (M6 F4c, 2026-12-04).
  Each is verified in `kyubi-core` and tested against tables, and no
  shell code calls it:
  - device names
    ([verification.md §5](docs/verification.md#5-device-name-generator)):
    built 2026-12-07 (M6 R5-B). The account manager selects an account
    (`account_manager::SelectNext`, `SelectPrev`; `j`, `k`) and opens
    the rename dialog for it (`account_manager::RenameDevice`, `r`),
    which shows the warning that device names are public and takes no
    name until `device_rename::Continue` (`enter`). `Generate` (`alt-g`
    in the field) puts `kyubi_core::device_name::generate` of two
    indices from the OS generator (a v4 UUID's low bits) in the field
    (`kyubi_matrix::account::device::offered_name`); `Submit` (`enter`)
    sends the name through the selected account's actor
    (`Command::RenameDevice`), whose `rename` runs it through
    `check_typed` with the MXID's localpart, the server name and the
    host and OS user names (`local_names`) before
    `Client::rename_device`. A flagged name comes back as
    `RenameError::Flagged` with its class only, and goes only by
    `SendAnyway` (`ctrl-enter`) on that same name. The dialog has its
    a11y ids (`kyubi.panel.account_manager.<p>.rename`, `.warning`,
    `.name`, `.flagged`) and the account manager's snapshot gives the
    selection and the dialog's stage, length and flag (protocol 12).
    Tests, first run by CI: `kyubi-ui`'s
    `view_tests::a_flagged_device_name_is_not_sent_without_the_users_say`
    and `a_generated_device_name_is_sent_and_cancel_sends_nothing`, and
    `kyubi-matrix`'s `device_rename::` against a mock server (no request
    for a flagged or an empty name, one for a confirmed one). What is
    left is the item "The device rename: what is left" below;
  - attachment names and the permit: built (M6 R5-A, 2026-12-07); see
    "Attachment names and the permit" under Done and the item
    "Attachments: what is left";
  - the rich-text sanitizer
    ([verification.md §16](docs/verification.md#16-rich-text-sanitizer)):
    built on 2026-12-05: html5ever 0.39.0 parses a row's HTML
    `formatted_body` into a flat arena (`kyubi_ui::html`), its writer
    emits a `Close` for every element, void ones included (tested, with
    `br` inside `mx-reply` and a message nested 10,000 deep), and
    `workspace/rich_rows.rs` draws the sanitizer's tokens, falling back
    to `body` when it keeps nothing. The fuzz target `formatted_body`
    exists since 2026-12-06 (testing-and-automation.md, Fuzzing). Built
    2026-12-13 (M6 task 11B), compiled under `just check` and first run
    by CI: the corpus test (`kyubi_ui::html::corpus`: 28 real-shaped and
    hostile synthetic bodies and the fuzzer's 12 seeds through the real
    parser and the sanitizer, checked against HS-1 to HS-8 restated over
    the output and against what the design keeps of each, plus
    `rich_rows`' `the_corpus_prepares_within_its_text`); the parse off
    the UI thread (a row's body is parsed on GPUI's background executor
    the first time the row is drawn, `body` shows meanwhile, and the
    row's list item is measured again when the answer is in, except for
    a message whose formatted body names `data-mx-spoiler`, whose text
    and label hold "Message with a spoiler" until it is read and its
    spoilers masked after, as do the event panel's, a thread panel's and
    the pinned list's rows for it, tested by
    `view_tests::rich::a_spoiler_stays_hidden_while_its_body_is_read`
    and `rich_rows`' `a_spoiler_s_text_is_masked_or_left_out`; an action
    on a row whose answer is not in parses it on the spot), with the
    view test `view_tests::rich::a_body_is_parsed_off_the_ui_thread`;
    the spoiler's reveal, `timeline::ToggleSpoilers` (`g h`, the
    palette, a click on the masked text), kept per row by the panel and
    shown in the snapshot's `rich.spoilers`, tested by
    `spoilers_are_revealed_and_masked_again`; and the "Message
    shortened" notice as a button
    (`kyubi.panel.timeline.<p>.row.<k>.shortened`) that selects the row
    and shows its source as `g s` does, with the snapshot's
    `rich.shortened`. The same rule keeps a spoiler out of what reads a
    message's plain `body` outside the panels: a desktop notification
    shows "Message with a spoiler" for the text at every content level
    that would show it (the actor's notification facts carry the
    formatted body, a media message's formatted caption included;
    `rich_rows::spoiler_free`, tested by `notifier`'s
    `a_spoiler_never_reaches_a_notification` and `notify`'s
    `a_caption_s_formatted_body_is_read_as_a_message_s`), and the quote
    `>` puts in the composer takes the parsed text with each spoiler as
    "(spoiler)", even one the panel revealed, or "Message with a
    spoiler" while the body is not parsed (`masked_body`, tested by
    `rich_rows`' `a_quote_masks_a_spoiler_or_leaves_it_out`). The rule
    is the one substring test, `rich_rows::may_hold_spoiler`; it decides
    nothing beyond it, so there is nothing for the specifier. Not done:
    A media message's row (audio, file, image, video), whose `body` is
    its caption, carries its formatted caption as
    `RowSource::caption_html`, read only for the same test: where it may
    hold a spoiler, the panels, the label, the snapshot and the quote
    show "Message with a spoiler" in place of the caption, as for a text
    message before its parse (`rich_rows`'
    `a_caption_with_a_spoiler_shows_the_placeholder`); the caption is
    not parsed or drawn as rich text, and `g h` does not reveal it (its
    source shows it, `g s`). Not done: no test clicks the button or a
    spoiler (only a live session does);
  - the voice-message and location texts of
    `kyubi_core::attachment::generated_text` (`VoiceMessage`,
    `Location`, `LocationAttachment`) wait for their features.

- [ ] The device rename: what is left (M6 R5-B, 2026-12-07; the device names
  of the item above):
  - **For the verus-specifier.**
    `kyubi_matrix::account::device::rename_step` refuses an empty name
    itself, a shell decision over plain data (D15): Synapse stores `""`
    and shows it to key queries (privacy-and-security.md, the
    checklist). Inputs: the name as typed and the user's confirmation;
    wanted property: an empty name is never sent, confirmed or not, and
    a name `check_typed` flags is sent only with the confirmation. A
    name of only white space still goes today. Whether the core also
    refuses that, and bounds the length (the generator's DN-3 says 64
    bytes; a typed name has no bound), is the specifier's to propose.

    Specified on 2026-12-12 by the verus-specifier (M6 task 2B) and
    proved the same day by the verus-prover (M6 task 3A), not yet
    called: DN-9 to DN-13
    ([verification.md §5](docs/verification.md#5-device-name-generator)),
    in the frozen-spec commit "Freeze the spec of the typed device name
    (DN-9 to DN-13)". `typed_permit` answers a permit that holds the
    name, or why the name is not sent, from the name as typed,
    `check_typed`'s avoid list and the name the user confirmed: never an
    empty name, a name of white space alone or one of more than 64 bytes
    of UTF-8, and a flagged name only when the user confirmed that very
    name. The white-space set and the bound are the specifier's
    proposals, and the readings are
    [Q261](docs/open-questions.md#for-the-user).

    Done by the verus-prover (plan task 3A), 2026-12-12: the body of
    `typed_permit`, which walks the name's characters with
    `char::is_whitespace` and asks `check_typed`, and the proofs of
    `lemma_dn11_the_bound` and `lemma_dn13_cases`, against the frozen
    spec (ledger entry "Device-name generator (whether a typed name is
    sent)"). The planned mutants were not run by the prover, under D84,
    the owner's amendment of D77 of 2026-12-12
    ([decision records](docs/architecture.md#decision-records)); they
    are left for the independent mutation pass.

    Open for the shell (plan task 4C): `rename_step` asks `typed_permit`
    for every rename command and refuses nothing itself,
    `Client::rename_device` is called only with the permit and sends
    `permit.name()`, and the rename command carries the name the user
    confirmed in place of a yes or no, as "When the shell asks" says
    there. What waits on Q261: the call itself, since `typed_permit`
    refuses by the two proposals too, and a call would build them into
    what kyubi sends. Until the owner answers its parts (1) and (2),
    `rename_step` keeps its own refusal of the empty name.

    Done (plan task 4C, 2026-12-12), by neither Verus role
    ([D77](docs/architecture.md#decision-records)): the independent test
    `kyubi-matrix`'s `typed_name::`, its expected values written from
    [privacy-and-security.md](docs/privacy-and-security.md#user-agent-and-device-display-names),
    D23 and this item and not from the specification functions: the
    empty name; each of the 25 `White_Space` characters (written out)
    alone, three times and all mixed, and a zero-width space and a
    byte-order mark alone; names of 64 and 65 bytes, in ASCII and in
    characters of two, three and four bytes, and 65 spaces; a flagged
    name with no confirmation, with its own and with another name's; a
    name no entry flags; and that the name sent is the name typed, byte
    for byte. It checks the core alone: `rename_step` does not ask
    `typed_permit` yet, which waits on Q261 as said above;

  - done (M6 plan task 4C, 2026-12-12): `local_names` asks the operating
    system through `kyubi-platform`'s `host_name` and `user_name`
    (`GetComputerNameExW` with the physical DNS host name and
    `GetUserNameW` on Windows, `gethostname` and the effective user's
    `getpwuid_r` entry on Unix) and reads no environment variable. One
    it cannot read is still empty and flags nothing (fail-open). Tests:
    `kyubi-platform`'s `names::` (each name reads and is one plain line,
    never printed) and `kyubi-matrix`'s
    `device_rename::the_local_names_are_the_operating_systems`, run on
    Windows; the Unix half (`kyubi_platform::unix`) is compiled and run
    only by CI's Linux and macOS jobs;

  - the chosen name is not kept as the account's `privacy.device_name`
    ([configuration.md](docs/configuration.md)), and an onboarding login
    cannot take a name. The setting is registered (M6 plan task 4C,
    2026-12-12: group `privacy`, account scope, replace, a string whose
    empty default is no name, no length bound while
    [Q261](docs/open-questions.md#for-the-user) (2) is open; tested in
    `kyubi-settings`' `registry::` tests and the schema snapshots), but
    nothing reads or writes it yet;

  - a live check of the dialog through `kyubi-ctl` against the harness,
    and the E2EE scenario's device-names steps
    ([testing-and-automation.md](docs/testing-and-automation.md#e2ee-scenarios)):
    that a rename reaches tuwunel, and that `GET /devices` shows it.
    Built 2026-12-13 (M6 task 11C), passed in CI runs 49146223911 and
    49149509979 (`3f2f6d16`, `79030732`) on Linux, the gui test also on
    Windows: the T1a test
    `e2ee::a_password_login_names_no_device_and_a_sent_name_reaches_the_server`
    (no display name after the password login; an empty name and an
    unconfirmed one holding the localpart change nothing on the server;
    a neutral name and the confirmed flagged one show as typed) and the
    T1b test
    `gui::with_the_account_manager_a_renamed_device_shows_on_the_server_and_removal_signs_it_out`
    (the dialog's warning takes no submit; a flagged name is not sent; a
    typed name is what `GET /devices` lists). Neither pins a white-space
    name or the 64-byte bound, which wait on Q261;

  - [Q12](docs/open-questions.md#settled-by-a-test-or-prototype) waits
    for an OAuth login.

  Done when each is built and tested, or recorded as declined.

- [ ] Desktop notifications, what the closed item left (2026-12-07; its
  history is the Done item "Desktop notifications: what is left"):
  - a check of the two clocks before the gui tier: where the WSL
    distribution's clock runs more than five minutes behind Windows',
    NT-16 holds a peer's fresh message back and the T1b step
    `notifications_withheld` fails, and the check would say why. Built
    2026-12-14 (M6 task 16C): `clock_behind` in `e2e/harness/e2e.sh`
    reads `START_ALLOWANCE_MS` from `kyubi-core`'s `notify/report.rs`,
    compares `date +%s` on Windows with the distribution's, read second,
    and before the `gui` and `gui-order` tiers records the tier failed
    with the reason `wsl-clock-behind` and says by how much; natively it
    checks nothing. Run by hand 2026-12-14: the allowance read as
    300000, and the distribution read 6 s after Windows (no lag). CI's
    Windows gui job passed with it (run 49183682214, 2026-12-14);
    - dropping a record when its notification is dismissed or expires.
    Waits on upstream (read again 2026-12-13 in `gpui-pre-windows`
    0.3.14, the version in `Cargo.lock`: `system_notifications.rs`
    registers only an `Activated` handler on the toast, no `Dismissed`
    or `Failed`, and `gpui-pre`'s platform trait has
    `dismiss_system_notification` but reports no dismissal or expiry);
    nothing has been posted upstream;
  - the timed do-not-disturb. Built 2026-12-13 (M6 task 8B; the test
    passed in CI run 49100167937, landed as `fe094e72`): an event after
    its end was silenced until the timer's next tick (up to 10 s),
    because the actors read the session toggle. Now the window's
    notifier passes the core's `dnd_holds` as `do_not_disturb`, the loop
    serving the actors' settings lookups (`kyubi/src/room_settings.rs`)
    ends a timed one whose minutes are over before each lookup
    (`kyubi_ui::workspace::end_dnd_if_over`), and each window's status
    line says "Do not disturb: ended after N min". View test
    `a_timed_do_not_disturb_ends_before_a_lookup_and_says_so` (the serve
    loop's call itself has no test: the `kyubi` crate has no GPUI test
    support). Left: a T1b step that turns do-not-disturb on, has a peer
    send, and sees `notifications.withheld` stay where it was. Built
    2026-12-14 (M6 task 16C): `kyubi-e2e/tests/gui.rs`'s
    `with_the_notifier_the_content_levels_and_do_not_disturb_hold_and_labels_read`
    turns on a one-minute do-not-disturb, has `peer-a` send in `archive`
    (where account 1 alone of the kyubi accounts is, so a message is one
    notification), waits for the row, waits for the timer to end it, has
    the peer send again, and sees `withheld` grow by that one message
    alone. The minute is the margin for the first message's facts, which
    reach the window on their own path, not the timeline's: no log event
    says a notification was silenced. Passed in CI run 49186555229
    (2026-12-14), gui-linux and gui-windows;
  - the taskbar badge. Waits on upstream (read again 2026-12-13:
    `gpui-pre` 0.3.14's platform trait has no badge, overlay icon or
    dock-tile call, only `set_dock_menu`);
  - the total broken down by account. The counts exist (the core's
    `account_counts`, NT-18, per account in `notifier.rs`); the surface
    does not. accounts-and-crypto.md puts it on the badge's hover, which
    has no API, or in the account manager
    (`workspace/account_manager.rs`, another task's file in M6 round 8),
    and a snapshot field needs a protocol version. Left;
  - a test that the room list re-sends a room when only its counts
    change. Read in the source 2026-12-13, not tested: matrix-sdk-ui
    0.20.0's `merge_stream_and_receiver` sends a `Set` for every room a
    `RoomInfoNotableUpdate` names, and matrix-sdk 0.20.0's event cache
    sends one with `READ_RECEIPT` when the counts it computes change.
    Left: an actor test whose second sliding-sync response carries only
    the account's own read receipt for a mention, and sees the room's
    entry sent again with its count cleared;
  - `ToastNotification.ExpiresOnReboot` (D62's recorded gap) and a path
    for `notifications.images`. Both wait on upstream (read again
    2026-12-13: `system_notifications.rs` sets no `ExpiresOnReboot`, and
    `SystemNotification` in `gpui-pre` 0.3.14's `platform.rs` holds a
    tag, a title, a body and actions, no image); nothing has been posted
    upstream;
  - whether an invite should notify, which is the owner's to say
    ([Q580](docs/open-questions.md#for-the-user); the core's NT-14
    reports none);
  - T1b steps at the `sender` and `full` levels. Built 2026-12-14 (M6
    task 16C), passed in the same run, in the same test:
    `notifications.content` set through the settings editor (application
    file), then a peer's message in `archive`: at `sender` the body is
    "sender: New message" and holds no text, the title names Account 1;
    at `full` it is "sender: text", one notification for one message.
    The title's room part is not read
    ([Q265](docs/open-questions.md#for-the-user)). Left: every
    notification rather than the latest, which needs a snapshot field
    and so a protocol version.

  Done when each is built and tested, or recorded as waiting on upstream
  or declined by the owner.

- [ ] Network decisions not yet made
  ([verification.md](docs/verification.md#account-policy-and-accepted-urls);
  the fail-open readings were closed on 2026-11-30, ledger entry
  "Network decisions (fail-open readings closed)"):
  - `network.tor.detect_environment` was not an input of `policy_check`.
    Specified 2026-12-07 as NP-9, in the frozen-spec commit "Freeze the
    spec of NP-9": `policy_check` takes the resolved setting and reads a
    plain system while it is off; the verus-prover's gate run confirmed
    it the same day. Since 2026-12-07 the account's client passes the
    resolved setting; what is left is in the item "Onboarding asks
    `env_in_force`";

  - the redirect hops that EG-16 to EG-20 leave followed
    ([Q119](docs/open-questions.md#for-the-user)); a non-web scheme is
    refused by reqwest itself;

  - onboarding asks for the policy before the server name, but
    `policy_check` needs both;

  - `http://name.onion.` is accepted with an empty harness list. Read on
    2026-12-13, from source alone (nothing was built or connected): the
    name reaches Tor with its dot, and neither Tor reads it as an onion
    address.
    - *The dot reaches the SOCKS request.* `url_parts` and
      `build_client` (`crates/kyubi-matrix/src/account.rs`) hand the
      homeserver text on unchanged, and `make_http_client`
      (`crates/kyubi-net/src/lib.rs`) carries out a Tor permit, of
      either policy, as a reqwest `socks5h` proxy to the endpoint,
      touching no destination host. url 2.5.9 keeps a trailing dot
      (`src/host.rs`, `Host::parse_cow`, through idna 1.1.0's
      `domain_to_ascii_from_cow` with `DnsLength::Ignore`), reqwest
      0.13.5 copies the URI's host (`src/connect.rs`, `socks::connect`),
      hyper-util 0.1.21 writes it as the domain
      (`src/client/legacy/connect/proxy/socks/v5/mod.rs`), and
      `target_host` (`tor/kyubi-tor/src/tor.rs`) passes the bytes to
      arti as text.
    - *`tor` (arti-client 0.48.0, `tor/Cargo.lock`): refused, so it
      fails closed.* `impl FromStr for Host` in `src/address.rs` takes a
      name for an onion address only when it ends in `.onion`, which
      `name.onion.` does not, and then asks hostname-validator 1.1.1
      (`src/lib.rs`, `is_valid`), which refuses an empty last label. The
      answer is `TorAddrError::InvalidHostname`, before any circuit
      (`TorClient::connect_with_prefs` in `src/client.rs` calls
      `into_tor_addr` first), and `outcome` in
      `tor/kyubi-tor/src/tor.rs` makes it a general SOCKS failure. So
      nothing leaves, and NP-1 accepts a homeserver that can never
      connect.
    - *`tor-external` with C tor: read as an ordinary name, so it would
      go to an exit.* Read at `tor-0.4.9.18` (tagged 2026-12-02) and at
      `main` commit `7102877824d0` (2026-12-05), the functions alike in
      both: `string_is_valid_nonrfc_hostname` (`src/lib/net/address.c`)
      allows one trailing dot, and `parse_extended_hostname`
      (`src/core/or/connection_edge.c`) compares what follows the last
      dot with `onion`, which for `name.onion.` is the empty string, so
      the answer is `NORMAL_HOSTNAME`. Nothing after it in
      `connection_ap_handshake_rewrite_and_attach`, nor in the
      `connection_ap_handshake_rewrite` it calls first, refuses the
      name, unless the SOCKS port is set to onion traffic only or the
      user's own address map says otherwise. This is an inference from
      the source, not an observation: the request would leave as a
      stream to an exit relay, which learns the onion name and, the
      scheme being `http`, would see the login in clear if it answered.
      What an exit's resolver does with the name was not read. Other Tor
      programs a user may point `tor-external` at were not read.
    - *The same reading elsewhere.* EG-16 and EG-25 read a redirect hop
      to `http://x.onion.` as a hop to an onion host (verification.md
      §13, "The core compares"), so the same holds for a hop. An
      `https://name.onion.` homeserver takes the same two paths, with
      TLS between kyubi and whoever answers.

    For the owner to decide
    ([Q310](docs/open-questions.md#for-the-user)), since each changes
    the core or what the shell hands on: (a) NP-1 and the hop rules
    refuse an onion host written with trailing dots; (b) the dots are
    taken off before the name reaches matrix-sdk and the SOCKS request,
    so what Tor gets is what the core judged; (c) it stays as it is for
    `tor`, where it fails closed, and is refused for `tor-external`
    alone. Until then `http://name.onion.` under `tor-external` rests on
    the user's Tor;

  - a development build with a harness file but an empty allowlist keeps
    secrets in the fixture store (ST-3) while NP-1 accepts real
    homeservers. Decide whether ST-3 should also require a non-empty
    allowlist ([Q311](docs/open-questions.md#for-the-user)). Proposed on
    2026-12-13, for the owner to read, in
    [verification.md §20](docs/verification.md#20-storage-decisions),
    "Proposed: an empty harness allowlist": two ways to close it, in
    ST-3 or in NP-1, and what each leaves. Nothing in the core changed.

  Done when each is decided and, where it changes the core, re-proved
  with a ledger entry.

- [ ] Profiles hold accounts ([D37](docs/architecture.md#decision-records)):
  a core property that the layout's `transfer` and `open` never carry an
  account's panel into a window of another profile. Built (M3,
  2026-12-01): the registry field naming each account's profile,
  `default` for every account so far. Done when the property is in
  verification.md §1 and proved, and moving an account between profiles
  closes its panels in the old profile's windows.

  The property was specified on 2026-12-07 by the verus-specifier as
  `kyubi_core::layout`'s `admits`, `Layout::open_within` and
  `Layout::transfer_within`
  ([verification.md §1](docs/verification.md#1-workspace-and-layout-tree),
  LT-44 to LT-46), in the frozen-spec commit "Freeze the spec of LT-44
  to LT-46". `transfer` is private to the crate now, so the checked edit
  is the only public one between windows. Left:
  - for the verus-prover, **as a list of its own**: nothing else in the
    crate uses these nine items, so one that does not close holds up no
    other proof, and it is to be left failing with its full `ensures`
    and reported. Without changing a specification function, a
    `requires` or an `ensures`:
    - the private `at_home` and `all_admitted`, loops with a `decreases`
      and no invariant, and `transfer_within`, whose one open clause is
      the `OtherProfile` exit (the facts it read are the item's);
    - `lemma_lt45_an_open_names_no_new_account` and
      `lemma_lt45_a_transfer_names_no_new_account`, the two hard ones,
      over `open`'s and `transfer`'s contracts and the histories
      (`pushed`, `replaced`, `transferred`, `jumps_after`);
    - `lemma_lt45_an_open_keeps_a_window_to_its_profile` and
      `lemma_lt45_a_transfer_keeps_both_windows_to_their_profiles`,
      which follow from those two;
    - `lemma_lt46_a_closed_account_is_named_nowhere` and
      `lemma_lt46_moving_an_account_keeps_a_window_to_its_profile`, over
      `close_account`'s contract.

    `admits`, `open_within` and `lemma_lt44_an_account_has_one_home`
    verify as committed. All nine proved 2026-12-07 (M6 R5-C), through
    private lemmas over the jump list, the closed list and `keep`;

  - for the shell (`kyubi-ui`, none of it built): one `ProfileRef` for
    each profile and one `AcctRef` for each account across every window;
    each window's profile; every `open` call through `open_within` with
    the registry's rows, after which plain `open` can become private to
    the crate; `workspace::MoveToWindow` through `transfer_within`; an
    action that moves an account between profiles and runs
    `close_account` in every window of the old one; `AccountHandle`s
    held by profile;

  - for the verus-specifier, once the owner has answered
    [Q195](docs/open-questions.md#for-the-user): the same check on the
    other edits that take a panel's facts as given (`insert`, `split`,
    `replace_context`, `open_thread_tab`, the loaders), and that every
    edit keeps a workspace confined.

  The owner answered Q195 on 2026-12-12
  ([D79](docs/architecture.md#decision-records)), and the specifier's
  part is frozen as LT-48 to LT-51 (the item "The owner's answers to
  Q145 and Q195 in the core and the shell", below, says what is left).
  `transfer` and `transfer_within` are gone, so the shell's part has no
  `workspace::MoveToWindow`; `open_within` takes the rows alone, and
  `Layout::single` and the loaders take the window's profile.

- [ ] Removing an account
  ([accounts-and-crypto.md](docs/accounts-and-crypto.md#account-markers)).
  Until an account was removed, each account's registry `order` (ST-7:
  one more than the greatest in use) was also its position, and
  `kyubi-ui` passed the `order` value to `marker_colour` (MK-1). Removal
  leaves a gap, and the two differ: orders 0 and 8 would give neighbours
  one colour. *The marker colour part is gone since 2026-12-21*
  ([D140](docs/architecture.md#decision-records)): an account's colour
  is its identity colour or neutral, never its place, so `order` is not
  renumbered and nothing reads it for a colour. Done when removal is
  finished as listed below; it is built since 2026-12-07 (M6 R6-A).

  The removal itself was specified on 2026-12-07 by the verus-specifier
  as `kyubi_core::storage`'s `Removals` (`idle`, `running`, `begin`,
  `done`) with its `RemovalTicket`
  ([verification.md §20](docs/verification.md#20-storage-decisions),
  ST-13 to ST-17), in the frozen-spec commit "Freeze the spec of ST-13
  to ST-17": one removal at a time, the steps in a fixed order with the
  secrets first among the deletions and the registry entry last, a
  failed step ending the run, and no "Remove account" with the keys at
  stake unless the user confirmed. It says nothing about the `order` of
  the accounts that stay. Left:
  - for the verus-prover, without changing a specification function, a
    `requires` or an `ensures`: `lemma_st14_the_order`. Everything else
    verifies as committed. Proved 2026-12-07 (M6 R5-C), through a
    private lemma that gives the rank of the step at each place of a
    plan;
  - for the shell: built 2026-12-07 (M6 R6-A).
    `kyubi_matrix::account::manager::Manager` holds the process's one
    `Removals` (`begin_removal`, `removal_done`, `delete`).
    `kyubi_matrix::account::removal` has an effect for each
    `RemovalStep` that takes the ticket, refuses another step's, and
    reads the account from it: `sign_out` and `stop_actor` through the
    account's own actor (the new `SignOut` and `Stop` commands; a handle
    of another account is refused), the five deletions in
    `RemovalPlaces`, each of which counts what is gone as deleted, and
    `ClosePanels` in `kyubi-ui` (`close_account`, LT-32).
    `AccountBook::remove` deletes the entry and leaves the other
    entries' `order`; the key pool forgets the account when the run
    finishes. The account manager's dialog
    (`kyubi-ui/src/workspace/removal.rs`) asks about the settings, has
    the account's actor read `is_last_device` and the recovery state
    when the user confirms (`ReadKeyLoss`), and shows the key-loss
    warning when the core answers `KeyLossUnconfirmed`. A removed
    account keeps its slot in the window, so no other account's index or
    `acct:<n>` moves. Tested, in tests CI runs and this machine did not:
    `kyubi-matrix`'s `tests/removal_effects.rs` (every storage effect
    refusing another step's ticket; the actor effects refusing another
    account's handle; a removal that deletes the account's secrets,
    directories, settings and entry and nothing of another account; a
    removal run again over what is gone; a built client's directories
    deleted once it is dropped) and `kyubi-ui`'s
    `workspace/removal_tests.rs` (the dialog asking through the selected
    account alone; `ClosePanels` closing that account's panels alone;
    the end of the run). Left:
    - a live check with `kyubi-ctl fixture remove` against the harness,
      and a test of `SignOut` and `Stop` on a running actor against a
      server: built 2026-12-13 (M6 task 11C), passed in CI runs
      49146223911 (`3f2f6d16`) and 49149509979 (`79030732`, where the
      gui test first checks that its acct-id search finds the account)
      on Linux, the gui test also on Windows. The T1a test
      `e2ee::sign_out_ends_the_device_on_the_server_and_stop_ends_the_actor`
      (`SignOut` answers `true` and the device leaves `GET /devices`;
      `Stop` is answered, the events end, no command is taken after) and
      the T1b test
      `gui::with_the_account_manager_a_renamed_device_shows_on_the_server_and_removal_signs_it_out`
      (`fixture remove` of one of two accounts in the live window: the
      device leaves `GET /devices`, no file or directory under the root
      is named after its `acct-id`, it stays in its slot as `removed`,
      and the other account still syncs and sends);
    - "Sign out everywhere": since 2026-12-23 two steps of the account's
      page (D543), not one run: sign out all other devices, then remove
      the account. The removal reads its facts after the other sessions
      have ended, so with no recovery it warns that this is the last
      device; the first step's own question warns of the keys before
      them;
    - the dialog's offer to set up recovery first
      (accounts-and-crypto.md, step 1): built 2026-12-13 (M6 task 9B).
      With the key-loss warning shown, `alt-r`
      (`account_removal::SetUpRecoveryFirst`) closes the dialog with
      nothing removed, opens the account's verification panel and starts
      `verification::SetUpRecovery` there. Tested, in a test CI runs and
      this machine did not: `kyubi-ui`'s
      `set_up_recovery_first_closes_the_dialog_and_sets_up_that_account`.
      Not checked in the live app;
    - the settings store's inverse of `set_account`: built 2026-12-13
      (M6 task 9B). `Settings::forget_account` drops the account's
      `AccountInfo`, the file read from its settings directory and the
      record of the store's own write there, and the window calls it
      when a removal finishes (`account_removed`); a settings directory
      the user kept is read again by the next reload, reached by no
      account context. Tested, in tests CI runs and this machine did
      not: `kyubi-settings`'s
      `a_forgotten_account_resolves_nothing_and_leaves_the_others` and
      `kyubi-ui`'s `a_removed_account_leaves_the_settings_store`;
    - a storage step whose blocking thread ends without an answer loses
      its ticket, and the core's run stays busy until the process ends
      (verification.md §20, Not proved); the status line says to
      restart;
    - after a run that passed the sign-out and then failed, "Remove
      account" fails again at the sign-out (the token is revoked, or the
      actor stopped), and only "Forget locally" finishes it; the dialog
      does not say so ([Q210](docs/open-questions.md#for-the-user));
    - an account whose actor fails to start loses its registry entry
      again (`Manager::add`, since 2026-12-07), but its store key,
      session and directories stay, as do those of a process that died
      in a removal. A failed login leaves the same behind (found
      2026-12-13): `Manager::add` creates the store key before the login
      and the onboarding client opens the account's stores, and a
      refused login deletes neither. Not built (M6 task 9B): §20's
      `Removals` hands out a ticket only from `begin`, which the shell
      asks when the user confirms the dialog, and the shell deletes
      nothing of an account without a ticket, so the add cannot borrow a
      "Forget locally" run; a user's removal running at the time would
      also answer `Busy`. For the verus-specifier: a decision for what
      an add that failed leaves, whose inputs are how far the add got
      (the store key created, the stores opened, the session written,
      the registry entry written, the actor started or not) and whether
      a removal runs, and whose wanted properties are that everything
      the add created for its new `acct-id` is deleted, the secrets
      first and the registry entry last as in ST-14, nothing of any
      other account, and a failed step leaves the rest for the orphan
      check of the next start (§20, Not proved);
  - for the owner: the readings of
    [Q193](docs/open-questions.md#for-the-user), among them what the
    next start makes of a removal the process died in. An answer that
    changes the order of the steps changes the core's plan only; one
    that records a removal in the registry needs a registry field and a
    start step that finishes it.

  The marker position was specified on 2026-12-07 by the verus-specifier
  as `kyubi_core::markers`' `marker_position` and `auto_marker_colour`
  ([verification.md §22](docs/verification.md#22-account-markers-and-selection-moves),
  MK-2 and MK-3), in the frozen-spec commit "Freeze the spec of MK-2 and
  MK-3", which holds nothing else. **It awaits the owner's answer to
  [Q191](docs/open-questions.md#for-the-user)** (the plan's U11): it
  takes the reading that the position is counted and `order` is not
  renumbered. Should the owner choose renumbering, that commit and the
  proof's commit (M6 R5-C) are reverted, removal renumbers the later
  entries, and `marker_colour` stays as it is. Left, under the reading
  specified:
  - for the verus-prover, without changing a specification function, a
    `requires` or an `ensures`: `marker_position` (a loop with a
    `decreases` and no invariant) and the four lemmas,
    `lemma_mk2_without_a_gap_the_position_is_the_order`,
    `lemma_mk2_positions_follow_the_orders`,
    `lemma_mk2_a_removal_moves_the_later_accounts_up` and
    `lemma_mk3_neighbours_differ_across_a_gap`. `auto_marker_colour`
    verifies as committed. The specifier had them wait for the owner's
    answer; the brief of M6 R5-C asked for them as frozen, in a commit
    of their own. Proved 2026-12-07 (M6 R5-C), the first MK-2 lemma by
    counting the orders below and above the account's as sets;
  - for the shell: built 2026-12-07 (M6 R6-A), in a commit of its own
    that an answer for renumbering reverts. `Marker::new`
    (`kyubi-ui/src/accounts.rs`) takes the orders and calls
    `auto_marker_colour`; `Workspace::refresh_markers` passes the
    registry's (`Manager::orders`), read after an account starts or is
    removed and after a settings write, or the window's own accounts'
    when the registry cannot be read; `AccountBook::remove` leaves the
    other entries' `order` alone. Tested: `marker_colour_and_tag` in
    `kyubi-ui/src/accounts.rs` (the orders 0 and 8 get two colours), run
    by CI. Left: the owner's answer to Q191.
    *Superseded 2026-12-21 by D140:* MK-1 to MK-3,
    `kyubi_core::markers`, `Marker`'s colour, `Manager::orders` and
    `accounts.marker_color` are removed, Q191 is moot, and nothing of
    the marker position is left.

- [ ] The Unix startup check of file modes (from "The
      privacy-and-security batch", now under Done).
      `kyubi_core::storage::mode_acceptable` and `mode_refusals` are
      verified
      ([verification.md §20](docs/verification.md#20-storage-decisions),
      ST-11 and ST-12) and nothing calls them. On Unix, at startup, the
      shell is to read `st_mode` of `<config>`, `<data>`, `<cache>` and
      each store's directory, ask `mode_acceptable`, refuse to open the
      store when it answers no and say why from `mode_refusals`,
      comparing no bit itself
      ([File permissions](docs/privacy-and-security.md#file-permissions)).
      Whether the check also reads the owner is
      [Q159](docs/open-questions.md#for-the-user). Done when the check
      runs at startup on Unix and a test shows a store whose directory
      others can read refused with the core's reasons.

- [ ] Previews and media ask the core first (from "The
      privacy-and-security batch", now under Done).
      `kyubi_core::egress`'s `preview_requested` and `media_loads` are
      verified
      ([verification.md §13](docs/verification.md#isolated-slots), EG-23
      and EG-24). Nothing requests a URL preview, and since 2026-12-16
      every avatar asks `media_loads` before it is fetched
      (`kyubi_matrix::account::avatars`); no other media is fetched, and
      an avatar that is held back has no click that loads it yet. The
      one call site of `Media::get_media_preview` is to ask
      `preview_requested` first, and every fetch of a media item or an
      avatar `media_loads`, with the inputs the Done entry lists.
      Whether media of other servers, and items of no room, load is
      [Q160](docs/open-questions.md#for-the-user). Done when a view test
      shows an invite's avatar and a room preview's media waiting for a
      click under the default, and a T1a test shows no `/preview_url`
      request in an encrypted room with the setting on.

- [ ] Isolated slots for the per-destination Tor route (from "The
      privacy-and-security batch", now under Done).
      `kyubi_core::egress::isolated_slot` is verified (EG-21,
      [verification.md §13](docs/verification.md#isolated-slots)), and
      nothing calls it: `kyubi-net` refuses the route
      `Tor(PerDestination)` as not wired, and M6 does not build it. Once
      it is built, `kyubi-net` keeps one list of the slots it has opened
      or is opening and acts on `isolated_slot`'s answer before any
      await, as the Done entry says. Done when a test shows two requests
      for one pair made together on one slot, a second host on another,
      and a failed registration that leaves no entry.

- [ ] ICE servers from `ice_kept` (from "The privacy-and-security
      batch", now under Done). `kyubi_core::egress::ice_kept` is
      verified (EG-22,
      [verification.md §13](docs/verification.md#isolated-slots)), and
      nothing calls it: no calls module exists
      ([Calls](docs/privacy-and-security.md#calls)), and M6 builds none.
      A calls module splits each ICE server URI into its scheme and
      `transport` value, asks `ice_kept` and hands libwebrtc the URIs it
      names and no other. Done when that module exists and a test shows
      a relay that is not over TLS or TCP left out of what libwebrtc is
      given.

- [ ] Onboarding asks `env_in_force` (from "The privacy-and-security
      batch", now under Done). The core's `env_in_force` is verified
      (NP-9,
      [verification.md §13](docs/verification.md#account-policy-and-accepted-urls)),
      and no shell code asks it. Onboarding is to ask it before it
      prefills a new `tor-external` account's endpoint or preselects a
      policy, and the form for a new account offers no policy yet. Done
      when it does and a view test shows the Tails preselection made
      with detection on and not with it off.

- [ ] Which timeline rows are newly failed sends, and when a Tor connection
  is lost, for the verus-specifier (from "The live-region announcer"
  under Accessibility, M6 task 8A, 2026-12-13). The announcer core
  (`kyubi_core::announce`, section 34) hears `Heard::SendFailed` and
  `Heard::TorLost`, but nothing in the window may decide when either
  happened: AN-9 made the like decision for new messages a core
  function. Failed sends: inputs, a timeline batch's diff kinds, the
  send states of the rows it carries and the mirror's rows before it;
  wanted, each row whose send state became failed in this batch, once,
  and no row that was failed already or that a reply to a confirmation
  (`ConfirmSend`, `NeedsConfirmation`) only redraws. Tor: inputs, an
  account's route kind and its previous and new `AccountState`; wanted,
  a loss only for a `tor` or `tor-external` account that was connected
  and now waits for Tor, and not for one that restores or resumes into
  waiting. Whether the actor can tell those apart from
  `AccountEvent::State` alone, or needs a new event, is for its owner
  (`kyubi-matrix` `actor.rs`). Until then the window feeds the announcer
  neither. Done when both are specified and verified with their ledger
  entries, and the window feeds the announcer from them alone.

      Failed sends, specified 2026-12-14 by the verus-specifier and
      frozen, not proved (M6 task 18B):
      `kyubi_core::announce::newly_failed`
      ([verification.md §34](docs/verification.md#34-announcements),
      AN-10; ledger entry "Announcements (failed sends)"). Given the
      rows held of a timeline before a batch and the rows the batch
      carries, each as its key and send state, it names the carried rows
      heard: a failed send whose row was last seen as something else,
      once for a key. It reads no diff kinds: the row's key does what
      they were wanted for.

      Proved 2026-12-14 by the verus-prover, without a change to a
      statement (ledger entry "Announcements (failed sends), verified"):
      `newly_failed`'s body and the three lemmas; the gate on
      `kyubi-core` gave 4056 verified and 0 errors. The entry's note
      for the specifier, that the contract's echo clause is a matching
      loop wherever it stands as a fact, a verified caller's context
      included, is answered: restated 2026-12-14 (M6 task 19B) over the
      failed row alone, triggered on `heard@.contains(i)`, and shown
      equivalent by two lemmas (ledger entry "Announcements (AN-10's
      clause on a local echo restated), verified"; verification.md
      §34).

      Open for the shell, after that proof: `kyubi-ui`'s announcer asks
      `newly_failed` for each batch of a room timeline, before the
      mirror applies it, and steps the announcer with
      `Heard::SendFailed` once for each place heard. What a call would
      build into behaviour without the owner's word, none of it with a
      Q-number: that a row which fails, is sent again and fails again
      within one batch is heard once; that a row held as failed which
      one batch carries as sending and then as failed is heard; and
      section 34's reading that assertive announcements are not limited
      in rate, which is the announcer's (AN-4) and not this rule's. That
      a send which fails is heard once, and that a row failed already or
      never seen is not, is this item's and rests on none of them. The
      shell asks for one timeline where a send is drawn in two (a
      room's and a thread's). The first two readings are
      [Q317](docs/open-questions.md#for-the-user)'s. Wired 2026-12-22 on
      both (`kyubi-ui`'s `announcer::failed_in`, test
      `a_send_is_heard_when_it_fails_and_not_again`): either corner can
      be changed when the owner says so, and an unheard failure helps
      nobody.

      The independent test, by neither Verus role
      ([D77](docs/architecture.md#decision-records)), was built
      2026-12-22 in `kyubi-ui`'s `announce_runs_tests.rs`: every list of
      up to two held rows (a key once, since a row's key is its identity
      in its timeline) and up to three carried rows over two keys and the
      four send states, 23,985 cases, against a walk that keeps each
      key's last state in a map, and the runs named here one by one. It
      passes.

      A lost Tor connection, specified 2026-12-22 by the verus-specifier
      and proved the same day by the verus-prover:
      `kyubi_core::announce::TorWatch`
      ([verification.md §34](docs/verification.md#34-announcements),
      AN-11; ledger entries "Announcements (a lost Tor connection)"). One
      watch for each account, stepped with the account's policy and every
      state its actor publishes, says when a state is a loss: a `tor`
      account that synced now waits for Tor, once for an outage. It is a
      reading of [Q315](docs/open-questions.md#for-the-user), which stays open for the owner to change it. A running account hears of its bridge from its connect gate (D312, 2026-12-22).


      Its independent test, by neither Verus role, is in the same file:
      every policy and every run of up to four account states, 64,420
      cases, against a search back from each `WaitingForTor`, and the
      runs of a sync that reports its error first, a restore into
      waiting, a pause and a resume, a state told twice, and two outages
      with a sync between them.

- [ ] The timeline's paging keys, for the verus-prover, then a shell
      task, and a test by neither Verus role. Specified 2026-12-12 by
      the verus-specifier in `kyubi_core::timeline_list`
      ([verification.md §36](docs/verification.md#36-timeline-list),
      TL-15 to TL-17), in the frozen-spec commit "Freeze the spec of the
      timeline's paging keys (TL-15 to TL-17)" (D77). `page_selection`
      takes the mirror's rows, the selected key, the rows on screen (the
      list's visible range, or none) and one of four moves, and answers
      where the selection goes, as `move_selection` does.

      Proved by the verus-prover on 2026-12-12, without a change to a
      specification function, a `requires` or an `ensures` (ledger
      entry "Timeline list (the paging keys)"): the body and the five
      lemmas. The mutants it plans were not run (D84).

      Built in the shell on 2026-12-22, for timelines and event panels:
      four actions (`ctrl-d`, `ctrl-u`, `pagedown`, `pageup`, D25) that
      ask `page_selection` and do with the answer what the panel does
      with `move_selection`'s
      (`view_tests::paging::the_paging_keys_move_by_what_is_on_screen`).
      They build in readings the owner has not confirmed
      ([Q272](docs/open-questions.md#for-the-user)): that the keys move
      the selection and do not scroll under it, that a page is the rows
      on screen the selection may rest on, that half a page rounds down
      to at least one row, that an unknown screen moves one row, and
      that from no selection a paging key does what `j` or `k` does.
      An answer that differs changes the specification first.

      Open for a test (D77, written from ui-and-keyboard.md and §36's
      properties by an agent that has not read `spec_page_move`): in
      `kyubi-matrix`'s `tests/timeline_list.rs`, every key on every list
      of up to six rows, every selection and every range of rows on
      screen, against a rule that walks the rows one press of `j` or `k`
      at a time. Built by plan task 5T3 (2026-12-13), by neither Verus
      role, for the one case that rests on no reading of
      [Q272](docs/open-questions.md#for-the-user):
      `tl15_to_tl17_a_lone_row_stays_selected_under_every_paging_key`,
      every list of up to six rows with exactly one row the selection
      may rest on (KS-35), that row selected, under every key, with the
      rows on screen unknown and as every range (empty ones and ones
      past the list included): the selection stays on that row, the
      newest it may rest on. Checked 2026-12-13 against the proved body
      and against the frozen spec's stub, in a scratch crate on
      `kyubi-core` and eyeball-im alone: it passes on the one and fails
      on the other. Waiting on Q272, since the design's whole text is
      "half a page / a page": every other case of the rule that walks
      the rows one press of `j` or `k` at a time, which rests on its
      unconfirmed readings (that the keys move the selection, what a
      page and half a page count, no wrap, an unknown screen, no
      selection); an empty list is what the stub answers. Done when the
      gate passes with the function in it, the panel calls it and the
      test runs.

- [ ] The composer's `enter`, for the verus-prover, then a shell task,
      and a test by neither Verus role. Specified 2026-12-12 by the
      verus-specifier in `kyubi_core::composer`
      ([verification.md §32](docs/verification.md#32-the-composers-draft),
      SL-12 and SL-13), in the frozen-spec commit "Freeze the spec of
      the composer's enter (SL-12, SL-13)" (D77). `enter_step` takes the
      key (`enter` or `secondary-enter`) and the completion menu while
      one is open (how many entries, and the place of the selected one)
      and answers `Accept` with the entry's place, or `Send`.

      Proved by the verus-prover on 2026-12-12, without a change to a
      specification function, a `requires` or an `ensures` (ledger
      entry "The composer's draft (what `enter` does)"). The mutants
      it plans were not run (D84).

      Open for the shell (plan task 7B), once the proof has landed: the
      composer's handler asks `enter_step` on each press, accepts the
      entry answered or sends. The design binds both keys to
      `composer::Send`, and a handler of one action cannot tell which
      key was pressed, so the two keys need two actions or an argument
      (D25); `secondary-enter` has no binding yet. Until the composer
      has a completion menu the call passes no menu, and that rests on
      no reading: without a menu both keys send. With a menu, a call
      builds in one reading the owner has not confirmed, that `enter`
      sends on a menu with no selected entry
      ([Q271](docs/open-questions.md#for-the-user)).

      Test by neither Verus role (D77), written by plan task 5T3
      (2026-12-13) from ui-and-keyboard.md's Composer table and its row
      of what kyubi-core decides, without reading `spec_enter_step`:
      `composer_tests::sl12_enter_accepts_the_selected_completion_and_otherwise_sends`,
      both keys with no menu and with every menu of up to three entries
      and every selection, a place past the end included;
      `secondary-enter` sends on every one, and `enter` accepts each
      selected entry the menu holds. Checked 2026-12-13 against the
      proved body and against the frozen spec's stub, in a scratch crate
      on `kyubi-core` alone: it passes on the one and fails on the
      other. Left out until [Q271](docs/open-questions.md#for-the-user)
      is answered: `enter` on a menu with no selected entry and on one
      whose selection is past its end (twelve menus). Done when the gate
      passes with the function in it, the composer calls it and the test
      runs.

      Shell built 2026-12-14 (plan task 18D): `composer::Send` takes an
      argument, `secondary` (none is `enter`, so `kyubi-ctl do
      composer::Send` keeps its meaning), and `secondary-enter` is bound
      under `Composer > Input` to it with `secondary: true`, in both
      presets; the palette and `kyubi-ctl do` list the one action. The
      handler (`Workspace::enter_from`) asks `enter_step` on every press
      of either key with no menu, since the composer has none, and sends
      on `Send`; nothing calls it with a menu, so nothing rests on Q271.
      View test: `view_tests::composer::enter_and_secondary_enter_send_from_either_composer`,
      both keys and the argless action from a timeline panel's composer
      and from a thread panel's. Since 2026-12-22 the open menu is
      passed and `Accept` carried out
      ([D410](docs/architecture.md#decision-records)); a menu always has
      a selected entry, so Q271 does not arise. Left: the twelve menus
      above once [Q271](docs/open-questions.md#for-the-user) is
      answered.

- [ ] The composer's send decisions in the verified core. Three
      decisions of [D180](docs/architecture.md#decision-records) are
      made in `kyubi-matrix`'s shell over plain data, which D15 puts in
      `kyubi-core`: `markdown::compose`, whether a draft goes out as
      typed, formatted or not at all; `markdown::plain_text`, the `body`
      with `[Spoiler]` for each hidden stretch, whose property is that
      no text run under a spoiler node is named in it; and
      `SendChecks::outgoing`'s reading of `composer.markdown`, as SA-11
      reads `composer.confirm_send`. Found by the `shell-reviewer`
      (2026-12-21). For the verus-specifier, then the auditor and the
      prover. Done when the three are proved, the shell calls them, and
      the ledger has their entry.

- [ ] A quick switch for read-only rooms.
      [D350](docs/architecture.md#decision-records) is set in the
      settings editor, for one room or space in the room's own
      ([D146](docs/architecture.md#decision-records)), which the line in
      place of the composer opens. Left: turning it on and off in one
      step, and seeing it in the navigator. Done when a room's menu and
      an action turn `composer.read_only` on and off for that room, and
      the navigator marks a read-only room.

- [ ] A draft that names its own account. Text typed as one account may
      hold another own account's user ID, which links the two as a paste
      does ([D351](docs/architecture.md#decision-records)). An idea, not
      decided: whether a send should ask when the text holds the user ID
      of an own account of another profile. Done when the owner has said
      yes or no.

- [ ] Markdown in a caption. An attachment's caption goes out as typed
      (`kyubi_matrix::account::attachments`), while a message is read as
      Markdown ([D180](docs/architecture.md#decision-records)), so
      `||text||` in a caption is not hidden. AT-4 says the caption is
      the event's `body`, which a caption with a spoiler could not keep.
      Done when AT-4 says what a formatted caption's `body` and
      `formatted_body` are, `composer.markdown` governs captions, and
      the review dialog's field is coloured as the composer is.

- [ ] Spoilers that span paragraphs, and a spoiler's reason. A
      `||spoiler||` with an empty line inside is sent as typed, bars and
      hidden text included; only the missing colour in the composer
      warns of it ([D180](docs/architecture.md#decision-records)). There
      is no way to type a reason, which Matrix's `data-mx-spoiler` can
      carry. Done when a spoiler over several paragraphs is hidden in
      each, or its message is refused, and the owner has said whether a
      reason is wanted and how it is typed.

- [ ] The composer's send key setting. `composer.send_key` (room scope,
      `enter` or `ctrl-enter`,
      [configuration.md](docs/configuration.md)) is registered, has a
      schema and settings-editor row, and is read by nothing: the
      composer's keys are the keymap's whatever its value (found
      2026-12-14 by plan task 18D). What `ctrl-enter` makes `enter` do,
      and which key then sends, is
      [Q318](docs/open-questions.md#for-the-user). Done when Q318 is
      answered and the composer follows the setting in a view test, or
      the setting is removed.

- [ ] Custom-event edits and reaction rows, for the verus-prover and
      then a shell task. Specified 2026-12-07 by the verus-specifier as
      the new `kyubi_core::custom_event`
      ([verification.md §39](docs/verification.md#39-custom-event-edits-and-reaction-rows),
      CE-1 to CE-13), in the frozen-spec commit "Freeze the spec of
      custom-event edits and reaction rows (CE-1 to CE-13)".
      `applied_edit` takes the item the edits name, the account's user
      and the edits held, each with its room, sender, type and flags and
      with where it stands in time (still on its way, or its timestamp
      and its event ID's bytes), and answers the place of the edit that
      applies, or none. `reaction_row` takes the item, the account's
      user and the reactions held, and answers the row's groups: the
      key, the places of the reactions counted, one for each user and
      the earliest first, and the place of the account's own.

      Proved by the verus-prover on 2026-12-07, without a change to a
      specification function, a public signature or a lemma's statement
      (ledger entry "Custom-event edits and reaction rows"): the private
      `id_before`, `stands`, `placed`, `key_met` and `group_of`,
      `applied_edit` and `reaction_row`, and the thirteen lemmas that
      were open, so the whole of CE-1 to CE-13 verifies in the gate
      (`just check`: 3,595 verified and 0 errors in `kyubi-core`). The
      frozen bodies and the private functions' contracts were kept, with
      one change to an exec body that leaves its answer as it was:
      `reaction_row` binds each group before it pushes it, so that a
      ghost record of the group's first place goes in between.

      Left for the shell, once the proofs have landed: the service of
      [Module-side
      aggregation](docs/features-and-mscs.md#limits-of-the-module-path),
      which is not built, and no module needs it yet. For each item of a
      module that asks for it, it keeps the events whose relation names
      the item, one entry for each event ID with the facts §39 lists,
      marks an entry when its event is redacted or decrypted, notes the
      account's own edits and reactions when the room's send queue takes
      them and drops a note once its echo is held or the queue reports
      it cancelled, as the polls actor does for responses; it asks both
      functions whenever what it holds for an item changes, with
      everything it holds, and turns each place answered into the event
      there at once. The renderer shows the `m.new_content` of the edit
      answered and the groups in the order answered. Also left: tests
      against a mock homeserver that an edit by another sender, of
      another type and a clear edit of an encrypted event are not
      applied, that the valid edit with the latest timestamp is whatever
      order `/relations` and sync deliver, and that a row counts a user
      once;
      [Q49](docs/open-questions.md#settled-by-a-test-or-prototype)'s
      test, answered 2026-12-14: matrix-sdk-ui 0.20.0 fills a custom
      item's reactions with remote reactions and their redactions
      (`custom_reactions::a_custom_item_carries_its_reactions`), so the
      service need not collect reactions itself; whether it still does,
      for the cases the test left out (own local echoes, encrypted
      custom events) or for the core's order, is not decided; and
      the owner's answers to [Q223](docs/open-questions.md#for-the-user)
      and [Q224](docs/open-questions.md#for-the-user), which may change
      the order of edits and of a row. What `1` … `9` do with a row's
      `mine` (send a reaction or redact one) is not specified: the
      toggle and `RowAction` are as they were. Done when the gate passes
      with these functions in it and a module's renderer draws an edited
      custom event and a reaction row through them.

- [ ] Theme contrast, for the verus-prover and then a shell task.
      Specified 2026-12-07 by the verus-specifier as the new
      `kyubi_core::theme`
      ([verification.md §37](docs/verification.md#37-theme-contrast),
      BC-1 to BC-5), in the frozen-spec commit "Freeze the spec of the
      theme contrast check (BC-1 to BC-5)". `meets` says whether two
      colours have 4.5:1 (text) or 3:1 (what is not text), by WCAG's
      ratio over the sanitizer's luminance table. `contrast_findings`
      takes a theme's colours as `ThemeColours` and answers each pair
      the design names that lacks its contrast: the four text tokens on
      the four surfaces, the focus ring, the border, the accent and
      (until D140, 2026-12-21) the account colours beside the four
      surfaces, and the hint labels' text on their background. "Account
      badge shapes", which verification.md's list named beside it, is
      closed without a specification: the design replaced the badge
      shape with the marker's colour and tag, and the `auto` colour is
      MK-1.

      Proved by the verus-prover on 2026-12-07, without a change to the
      specification (ledger entry "Theme contrast"): the private
      `check_surface`, `contrast_findings`, and the lemmas of BC-1, BC-3
      and BC-4, so the whole of BC-1 to BC-5 verifies in the gate.

      Built-in themes now use Suzuri's values (D91, D98) and
      `kyubi-ui`'s `theme::tests` runs `contrast_findings` over
      `kyubi-dark` and `kyubi-light` since 2026-12-16. Left for the
      shell: run the check in the user theme loader (converting each
      token to an opaque colour and showing findings as diagnostics
      while still loading). The test covers the two high-contrast themes
      since 2026-12-22 (D400). Since D140 (2026-12-21, specified, audited and proved
      again; ledger entries of that day) the account colours are gone
      from the pairs, 29 in all. The owner's answer to
      [Q177](docs/open-questions.md#for-the-user) may change the pairs.
      Done when the theme loader and all four built-in themes run the
      check.

- [ ] The keymap's conflict findings, for the verus-prover and then a
      shell task. Specified 2026-12-07 by the verus-specifier in
      `kyubi_core::keys`, in a new private submodule `conflicts`
      ([verification.md §15](docs/verification.md#15-keyboard-tools),
      KT-12 to KT-18), in the frozen-spec commit "Freeze the spec of the
      keymap conflict findings (KT-12 to KT-18)". `conflict_findings`
      takes the keymap's bindings (layer and the shell's number for the
      action) and one `Probe` for each key-context stack and keystroke
      sequence: the matcher's matches in its order with the depth each
      matches at and whether a view handles it, the matcher's pending
      flag with the longer bindings, and whether the stack holds
      `Input`, the first keystroke is printable and how many keystrokes
      there are. It answers the clashes, overrides, ambiguities,
      bindings reachable in text and bindings no view handles.
      `finding_severity` is the design's table, and also serves the
      three kinds the loader finds of one entry.

      Proved by the verus-prover on 2026-12-07, without a change to the
      specification (ledger entry "Keyboard tools (keymap conflict
      findings)"): the private `first_clash`, `clash_at`, `override_at`,
      `match_owned`, `longer_owned`, `handled` and `probe_findings`,
      `conflict_findings`, and the lemmas of KT-13, KT-14, KT-15 and
      KT-18. The lemma of KT-17 was proved the same day, once the
      verus-specifier had amended it with a length bound on the keymap
      (Done, "A length bound for MB-1, MB-2 and KT-17"). KT-15 and KT-17
      as amended on 2026-12-19 (KT-2 of the audit of 2026-12-16 and
      three audits of the amendment) were proved again the same day
      (ledger entry "Keyboard tools (keymap conflict findings: an ambiguity whichever binding came first), verified").

      Left for the shell, once the proofs have landed: the keymap
      loader and the checker of
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#conflict-detection).
      Every view and overlay registers the stacks it can produce and
      the actions it handles there. For each stack and each sequence
      of the keymap, as GPUI parsed it, the checker builds one `Probe`:
      `matched` from `Keymap::bindings_for_input`, in its order (each
      match's depth from `KeyBindingContextPredicate::depth_of`, or the
      stack's length for a binding with no predicate, and whether a
      view of the stack handles its action); `pending` from the same
      call; `longer` from `possible_next_bindings_for_input`, every
      binding it lists, in the order it gives them; and, since
      2026-12-19 (KT-15 and KT-17 amended for the audit of 2026-12-16
      and the verus-auditor's findings), `complete` and `extending`
      from `Keymap::bindings()` by place, in the keymap's order, each
      place once: each binding that is not a `false` or `unbind` entry
      (`gpui::is_no_action`, `gpui::is_unbind`), whose predicate
      matches the stack or which has none, and whose keystrokes are
      the sequence (`KeyBinding::match_keystrokes` gives `Some(false)`,
      for `complete`) or extend it (`Some(true)`, for `extending`).
      Each `BindingSeen` carries its layer, its action number, and
      `disables`, set exactly on `false` and `unbind` entries.
      `bindings` is the whole keymap the probes were taken from, the
      component library's snapshot included.
      `bindings_for_input` and `possible_next_bindings_for_input`
      return cloned `KeyBinding`s without their index, so the checker
      needs its own mapping from those to places; the
      `KeyBindingMetaIndex` cannot be that key, since it names a layer
      and, for the user's, must stay 0 or none (below). The checker
      asserts that every place in every list of every probe is below
      `bindings.len()`, that `longer` is within `extending` and
      `matched` within `complete`, and that no list holds a place whose
      `disables` is set. The loader tags the layers so that the user's
      `false` entries disable what they name: in `gpui-pre` 0.3.14 a
      `NoAction` binding takes out only bindings with
      `meta >= no_action_meta`, and a binding without a meta counts as
      0 (`src/keymap.rs`, read 2026-12-19), so the user's layer gets
      meta 0 or none and every other layer a larger one, the component
      library's snapshot re-tagged if `gpui_component::init` left it
      without one. A test runs the checker over the defaults and every
      module and fails on an error; the keymap editor shows the
      findings. Which chords an operating system reserves is specified
      since 2026-12-12 as a proposed table (KT-20 to KT-22, the open
      item "The chords the OS reserves"); the loader reports one
      through `first_reserved`. The owner's answers to
      [Q175](docs/open-questions.md#for-the-user),
      [Q366](docs/open-questions.md#for-the-user) and
      [Q375](docs/open-questions.md#for-the-user) may change what a
      clash, a profile's binding and a binding no view handles are.
      Done when the gate passes with these functions in it, the test
      over the shipped keymap runs the checker, and a test shows that
      a `false` entry of the user's file takes a default and a binding
      of the component library's snapshot out of `bindings_for_input`'s
      answer.

- [ ] The chords the OS reserves, for the verus-prover, then a shell
      task, and a test by neither Verus role. Specified 2026-12-12 by
      the verus-specifier in `kyubi_core::keys` (the `chords` module;
      [verification.md §15](docs/verification.md#15-keyboard-tools),
      KT-20 to KT-22), in the frozen-spec commit "Freeze the spec of the
      chords the OS reserves (KT-20 to KT-22)" (D77). `reserved_chord`
      takes an operating system and one keystroke (five modifiers and a
      key) and answers whether that system reserves it; `first_reserved`
      takes a binding's keystrokes and answers the place of the first
      reserved one.

      Proved by the verus-prover on 2026-12-12, without a change to a
      specification function, a `requires` or an `ensures` (ledger
      entry "Keyboard tools (chords the OS reserves)"). The mutants it
      plans were not run (D84).

      Open for the shell (plan task 17C, with the keymap loader), once
      the proof has landed: the loader converts each keystroke of each
      binding and asks `first_reserved` with the system kyubi runs on,
      and reports a finding of the kind `Reserved` with
      `finding_severity`'s severity. Only the design's five examples
      rest on no reading: `alt-f4` and `alt-space` on Windows,
      `cmd-space` and `cmd-tab` on macOS, and `ctrl-space`. Every other
      row of the table, that a reserved keystroke anywhere in a
      sequence makes the finding, and one table for every Linux desktop
      are a proposal the owner has not confirmed
      ([Q273](docs/open-questions.md#for-the-user)), so a loader built
      before the answer reports the five examples alone.

      Open for a test (D77, written from ui-and-keyboard.md's table and
      §15's by an agent that has not read `spec_reserved_chord`): in
      `kyubi-ui`, each row as a keystroke GPUI parses, on its system and
      on the two others; the five examples; every default binding of
      kyubi's on every system, none reserved; and each row with one
      modifier more. Written by plan task 5T3 (2026-12-13), by neither
      Verus role:
      `conflict_tests::kt20_the_designs_examples_are_reserved`, the
      design's five examples, each reserved on its system (`ctrl-space`,
      which the row names for no one system, on each), and a binding
      that starts with one found at its first keystroke whatever
      follows. Checked 2026-12-13 against the proved body and against
      the frozen spec's stub, in a scratch crate on `kyubi-core` alone:
      it passes on the one and fails on the other. Left until
      [Q273](docs/open-questions.md#for-the-user) is answered: the other
      rows, the examples on the other systems, a row with one modifier
      more, a reserved keystroke later in a sequence and the one Linux
      table. Left for the loader's call: each keystroke as GPUI parses
      it, and kyubi's default bindings on every system. Done when the
      gate passes with the functions in it, the loader calls them and
      the test runs.

- [ ] Verified islands in the shell crates (D18): timeline merging and
      local-echo reconciliation, the SOCKS handshake in `kyubi-tor` (the
      step between `kyubi-socks` and arti; tested, not yet attempted),
      format-to-core conversions, and whatever else the ledger suggests.
      Each attempt, successful or not, gets its ledger entry and lists
      its trusted assumptions. **Not in M6**: the owner moved the
      islands out of the milestone on 2026-12-12, after reading what
      their trusted assumptions would cost.

      Where it stands. On master since 2026-12-07: `kyubi-settings`,
      `kyubi-media`, `kyubi-matrix` and `kyubi-tor` are Verus crates
      (`verify = true`, header-only `trusted.rs`, in `just verify` and
      `just verify-heavy`), verifying nothing yet. Not on master: the
      frozen specs of sections 40 to 43 (IC-1 to IC-6 settings
      conversion, IM-1 to IM-7 attachment inputs, IT-1 to IT-7 timeline
      merge, IX-1 to IX-4 SOCKS handshake), written by the M6 R8-C
      specifier run on the local branch `t3/m6-r8c-design`, with the
      four trusted modules it proposed kept untracked in that worktree's
      `.handover/`. Those specs rest on 19 trusted assumptions: 13 that
      only declare a library type's shape (serde_json's `Value`,
      `Number`, `Map`; kamadak-exif's `Tag`, `Context`, `In`; nom-exif's
      `TrackInfoTag`; lofty's `ItemKey`; archery's `SharedPointerKind`;
      imbl's `GenericVector`; eyeball-im's `VectorDiff`; tor-error's
      `ErrorKind`) and 6 that claim behaviour: serde_json's `as_i64`
      reads only the number, a map's entries collect in iteration order,
      and imbl's `len`, `get`, `new` and `push_front` do what they say.
      A wrong behaviour claim would make an island's proof wrong with no
      error from Verus.

      The next attempt keeps the type declarations and makes no
      behaviour claim: each island converts a library value to a type
      vstd already specifies (`Vec`, kyubi's own enums) at its edge, in
      code that names the library type but relies on nothing its
      functions return, and proves over that (an imbl `Vector` copied to
      a `Vec`, a JSON value read into a plain value first). A spec that
      needed a behaviour claim is restated over the converted value or
      dropped, through the verus-specifier (D71). Done when each island
      that is attempted verifies with only type-declaration assumptions,
      the owner has reviewed those, and its ledger entry lists them.
      Before starting, weigh the 2026-12-06 audit's advice
      ([recommendation 6 and the conclusion](docs/audits/2026-12-06-verus.md))
      to add no proofs until reference tests show what proofs catch
      beyond them.

- [ ] The owner's answers of 2026-12-12 in the core and the shell
      ([D78](docs/architecture.md#decision-records); Q114, Q115, Q119,
      Q136, Q160 in
      [open-questions.md](docs/open-questions.md#for-the-user)). Spec
      changes for the verus-specifier, then the verus-prover (D71, D77):
      LR-4's span of an opaque ID ends at a space or control byte
      (Q114); EG-16 to EG-20 refuse the two hops Q119 names; NT-2's
      `spec_shows_body` and the posted text read the two new
      notification settings (Q136); EG-24's `media_loads` reads whether
      the item's server is the account's own and the new media setting
      (Q160). Shell: register the three room-scope settings (names and
      defaults per D78) in `kyubi-settings` and pass them to the core.
      Done when each changed component verifies with 0 errors and its
      ledger entry, the settings are registered and read, and the tests
      show each answer's behaviour. Built 2026-12-12 (M6 task 2C): the
      logging layer drops the SDK's `device_id`, `curve25519_key` and
      `ed25519_key` fields from events and spans before the redactor
      (Q115; `crates/kyubi/src/logs.rs`, test
      `the_sdks_device_id_and_key_fields_are_dropped`, which pins the
      three names).

      Redirect hops and media, specified and frozen on 2026-12-12
      ([verification.md §13](docs/verification.md#redirect-hops), EG-25
      to EG-27; ledger entry "Network decisions (two more refused hops,
      another server's media)"): `HopRefusals` has a fifth flag,
      `off_onion`; an isolated slot's `other_host` counts trailing dots;
      `MediaItem` holds `own_server` and `other_servers`; and
      `own_media_server` is new. Proved by the verus-prover the same day
      (ledger entry "Network decisions (two more refused hops, another
      server's media), verified"): the three bodies and the lemmas.
      Left: the mutants the ledger entry plans, which under D84 the
      independent mutation pass runs, not the prover. For the shell: the setting
      `privacy.media.autoload_other_servers` (**`true`**, `false`; room
      scope; `replace`; ordered `false` ⊑ `true`) in `kyubi-settings`
      and in configuration.md's registry (registered 2026-12-16, and
      passed with the item's server for every avatar); `kyubi-net`'s
      `HopRefused` naming the fifth rule, since a hop refused by it alone has no rule
      in its text today; and the same for a message's media, once it is
      fetched. Then the tests of the next item, and the
      owner's word on the readings
      ([Q264](docs/open-questions.md#for-the-user)).

      Notifications, specified and frozen on 2026-12-12
      ([verification.md §10](docs/verification.md#10-notification-decision),
      NT-21 to NT-24; ledger entry "Notification decision (the text of
      an encrypted room and the room's name are settings)"):
      `spec_shows_body` takes the setting, `NotifySettings` and `Shown`
      hold `encrypted_text` and `show_room`, `EventFacts` holds
      `room_name`, a `Notification` holds `room`, `NotifyReads` holds
      the two reads, and `posted_text`'s title holds the room. Proved
      by the verus-prover the same day (ledger entry "Notification
      decision (the text of an encrypted room and the room's name are
      settings), verified"): the three bodies and the lemmas. Left: the
      mutants the ledger entry plans, which under D84 the independent
      mutation pass runs, not the prover. The shell's part was
      built on 2026-12-23 ([D503](docs/architecture.md#decision-records)):
      both settings are registered and read for each event, the actor
      reports the room's `m.room.name`, and the egress review was made
      again. Left: the tests of the item after
      next, and the owner's word on the readings
      ([Q265](docs/open-questions.md#for-the-user)).

      The log redactor, specified and frozen on 2026-12-12
      ([verification.md §6](docs/verification.md#6-log-redactor), LR-9;
      ledger entry "Log redactor (where an opaque ID's span ends)"):
      `free_ok` and `is_residue` read `opaque_span_ok`, the span of an
      opaque ID that ends at the first space or control byte. `find` and
      `apply` keep their signatures and contracts, so the shell changes
      nothing. Proved by the verus-prover the same day (ledger entry "Log
      redactor (where an opaque ID's span ends), verified"):
      `longest_opaque` and `longest_free` (at a `!` the longer of a room
      ID with a domain and the span), the no-residue proof in
      `redact/residue.rs` and the seven lemmas of LR-9. Left: the
      mutants the ledger entry plans, which under D84 the independent
      mutation pass runs, not the prover. Then the test of the third item from here,
      and the owner's word on
      [Q266](docs/open-questions.md#for-the-user).

- [ ] Tests of the two refused hops and of another server's media that
      do not come from the specification (EG-25 to EG-27,
      [D77](docs/architecture.md#decision-records)), by neither Verus
      role. Wanted, for the hops, beside `kyubi-net`'s redirect tests: a
      table of hosts (two onion hosts, one of them also with a trailing
      dot and in capitals, two clear-web hosts, one also with a trailing
      dot) under both schemes and every kind of route, each pair's
      answer against the answer to
      [Q119](docs/open-questions.md#for-the-user) written as code, with
      the leak harness's `http` to `http` hop and a `direct` client's
      hop to an onion host followed. For media, in `kyubi-matrix`'s
      `tests/media.rs`: every item of its table under each `own_server`
      and each reading of the setting against "held back exactly when
      another server's and not read as on", and `own_media_server` over
      pairs of names, an empty one, one in capitals and one with a port
      among them. Done when the tests fail on the bodies of the frozen
      spec, which still answer by the old rules, pass on the proved
      ones, and the row in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      says so.

- [ ] Tests of the two notification settings that do not come from the
      specification (NT-21 to NT-24,
      [D77](docs/architecture.md#decision-records)), by neither Verus
      role. Wanted, in `kyubi-matrix`'s `tests/notify.rs`: the table of
      NT-2 again with `notifications.show_encrypted_text` on and off,
      against the answer to [Q136](docs/open-questions.md#for-the-user)
      written as code; the room named or not under each
      `notifications.show_room`, each content level and an empty name;
      two accounts that receive one event under every pair of the two
      settings, with the text and the room shown only where both allow;
      each of the two reads as a value, failed and absent through
      `settings_as_read`; and `posted_text`'s title with a room, with
      and without labels. Done when the tests fail on the bodies of the
      frozen spec, pass on the proved ones, and the row in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      says so.

      The core's part, built 2026-12-13 by neither Verus role, in
      `tests/notify.rs`: `nt21_the_text_of_an_encrypted_room_follows_its_setting`
      (the NT-2 table with the setting on and off),
      `nt22_the_room_is_named_where_its_setting_allows_it` (each content
      level, an empty name), `nt21_nt22_two_accounts_that_agree_on_both_settings`,
      `nt23_the_two_settings_are_taken_as_read` (each as a value and
      failed) and `nt24_the_posted_text_carries_the_room_it_names` (with
      a label, a hidden one and none), against the answer to Q136 written
      as code. All five pass on the proved bodies and fail on the frozen
      spec's: checked 2026-12-13 by running the file's core-level tests in
      a scratch crate against `kyubi-core` as the frozen-spec commit
      "Freeze the specs of hint rows, ..." left it; `nt24` fails there
      because that commit's `decide_notification` names no room, and that
      its `posted_text` leaves the room out of the title as well rests on
      reading its body. Left out on Q265: two
      accounts whose settings differ (1), the test taking both on and both
      off; the room named at `generic` and `sender` (2); a merged
      notification's room name as another account holds it (3), the test
      giving both events one name; where in the posted text the name goes
      (4), the test checking only that it is there; a room of unknown
      encryption (5); each setting with nothing read (6). The two accounts
      share one content level, since cutting two levels to the lower is
      Q136's open part. The row in Property tests in the shell says so.
      Left: those cases once Q265 is answered, and the actor's tests once
      it reads the two settings (held on Q265).

- [ ] A test of where an opaque ID's span ends that does not come from
      the specification (LR-9,
      [D77](docs/architecture.md#decision-records)), by neither Verus
      role. Wanted, beside the log corpus of the `kyubi` binary: values
      with a `!` or a `$` before a space, before each control byte, at
      the end of the value and before a visible byte; opaque IDs of
      every length up to 255 bytes and beyond; bytes from `0x80` up
      after a sigil; and room IDs with a domain whose localpart holds a
      space; each against the spans worked out with the standard
      library's searches, and `failed! retrying in 5s` coming out as it
      went in. Done when the test fails on the frozen spec's `find`,
      which still spans to the next NUL, passes on the proved one, and
      the row in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      says so.

      The part that rests on no reading of Q266, built 2026-12-14 by
      neither Verus role, in the `kyubi` binary's
      `src/logs/opaque_span_tests.rs`, beside the logging layer's tests:
      `lr9_the_text_of_q114_is_kept` (the answer's example and the same
      words with a `$`, through `find` and `apply`),
      `lr9_a_span_ends_at_each_space_and_control_byte` (each sigil before
      the space and each of the 33 control bytes, after a word, at the
      end of the value and before a letter or a digit),
      `lr9_ids_of_every_length` (IDs of 1 to 300 letters and digits after
      each sigil, ended by a space, a tab, `0x7F` and the end of the
      value) and `lr9_random_values` (2,000 values of words, IDs and lone
      sigils between spaces and control bytes), each against the spans
      worked out with the standard library's searches, with each span's
      text and kind and `apply`'s output; and, in `logs.rs`'s tests,
      `an_opaque_ids_span_ends_at_a_space`, through the layer's
      `Redactor`. The four tests of the new file pass on the proved
      `find` and fail on the frozen spec's, which spans
      `failed! retrying in 5s` from its `!` to the end: checked
      2026-12-14 by including the file in a scratch crate on `kyubi-core`
      alone, built once as the frozen-spec commit "Freeze the specs of
      hint rows, ..." (aa06c1c2) left it and once as origin/master
      (3e82bacd). The `Redactor` test runs only where the binary's tests
      run, in CI. Left out on Q266: a room ID with a domain, and with it
      one whose localpart holds a space (no value holds a `:`); bytes
      from `0x80` up after a sigil (1); and punctuation after a sigil or
      inside a span (2). The row in Property tests in the shell says so.
      Left: those cases once Q266 is answered.

- [ ] The owner's answers to Q145 and Q195 in the core and the shell
      ([D79](docs/architecture.md#decision-records)). Spec changes for
      the verus-specifier, then the verus-prover (D71, D77): KT-5 orders
      hint targets by rows (overlapping vertical extents), then left to
      right; the workspace holds its profile, the cross-window
      `transfer` goes, and every edit that adds a panel is checked
      against the workspace's profile (LT-44 to LT-46). Shell: hint mode
      passes target bounds as before; `kyubi-ui` stops passing the
      profile to each layout edit and drops any cross-window move. Done
      when KT-5 and the layout properties verify with 0 errors and their
      ledger entries, and tests show a row-ordered hint labelling and a
      refused panel of another profile.

      Hint rows, specified and frozen on 2026-12-12
      ([verification.md §15](docs/verification.md#15-keyboard-tools),
      KT-19; ledger entry "Keyboard tools (hint rows)"): `reads_before`
      orders by rows, `HintTarget` holds the bottom edge, and `kyubi-ui`
      passes it (`workspace/hints.rs`). Proved by the verus-prover the
      same day (ledger entry "Keyboard tools (hint rows), verified"):
      the private `comes_before` and `reading_order` by rows and the
      four lemmas of KT-19. Left: the mutants the ledger entry plans,
      which under D84 the independent mutation pass runs, not the
      prover; the test of the next item; and the owner's word on
      the readings ([Q263](docs/open-questions.md#for-the-user)).

      The layout, specified and frozen on 2026-12-12
      ([verification.md §1](docs/verification.md#1-workspace-and-layout-tree),
      LT-48 to LT-51; ledger entry "Workspace and layout tree (the
      workspace holds its profile)"): a `Layout` holds its profile, which
      `single`, `from_nested`, `prune` and `restore_session` take;
      `transfer`, `transfer_within` and LT-25 are gone; `open_within`
      reads the workspace's profile; and `insert_within`,
      `split_within`, `replace_context_within`,
      `open_thread_tab_within`, `from_nested_within`, `prune_within`,
      `apply_layout_within` and `restore_session_within` are new. Proved
      by the verus-prover the same day (ledger entry "Workspace and
      layout tree (the workspace holds its profile), verified"): the
      eight bodies and the lemmas of LT-49 to LT-51. Left: the mutants
      the ledger entry plans, which under D84 the independent mutation
      pass runs, not the prover. For the shell: `kyubi-ui` makes every
      workspace with `ProfileRef::new(0)` today
      (`workspace.rs`), and is to make each with its window's profile;
      its calls of `open`, `insert`, `split`, `replace_context`,
      `open_thread_tab`, `open_in_place` (since 2026-12-18, LT-57) and
      the loaders go through the checked forms
      with the registry's rows, after which the plain forms become
      private to the crate, since until then the core does not enforce
      that a panel's account enters only through a check; the new-tab
      panel then lists only the rooms of accounts at home in the
      window's profile (D112, `offers` in `workspace/new_tab.rs`; found
      by the shell review of 2026-12-19); and
      ui-and-keyboard.md still binds `space m w`
      (`workspace::MoveToWindow`) and `ctrl-w shift-t`, and lists
      dragging a tab out of the window, with no edit behind them since
      D79. Then the tests of the item after next, and the owner's word
      on the readings ([Q267](docs/open-questions.md#for-the-user)).

      For the verus-specifier, then the verus-prover (found by the
      second audit of LT-57, 2026-12-18, ledger entry "Workspace and
      layout tree (open in place, D112)"): the checked forms' success
      arms do not say that a start panel's facts are refused.
      `open_in_place_within`'s `Ok` arm states `open_in_place_contract`
      and admission, neither of which says `facts.role !is Start`, and
      there is no clause on when the result is `Ok`, so a body that made
      a start panel would meet it; the plain `open_in_place` states it.
      `insert_within` and the other checked forms have the same shape.
      Done when each checked form's contract says when it succeeds, as
      its plain form does, and the proofs hold.

- [ ] A test of hint rows that does not come from the specification
      (KT-19, [D77](docs/architecture.md#decision-records)), by neither
      Verus role. `kyubi-ui`'s `hint_tests` checks the order of
      `hint_labels` against a sort by top and left edge, over targets
      whose rows do not overlap, so it cannot tell the row rule from the
      old one. Wanted: the order of `hint_labels` over random targets
      with heights against rows grouped apart from the core's
      definition, by sorting the targets by top edge and merging extents
      that overlap, then by left edge within a row; and the cases of
      [Q263](docs/open-questions.md#for-the-user) by hand: the two
      targets of Q145 whose tops differ by a pixel, a staircase, a tall
      target beside two stacked ones, edges that touch, and a target of
      no height. Done when the test is in `hint_tests`, fails on the
      order by top and left edge, passes on the proved function, and its
      row in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      says so.

      The part that rests on no reading of Q263, built 2026-12-14 by
      neither Verus role, in `hint_tests`:
      `kt19_random_rows_read_top_to_bottom_and_left_to_right` (500 random
      lists of up to 30 targets in up to five rows, given in a random
      order, against the rows grouped by sorting the targets by top edge
      and merging overlapping extents, then by left edge; in more than
      300 of them that order is not the order by top and left edge) and
      `kt19_overlapping_targets_read_left_to_right` (the two targets of
      Q145 whose tops differ by a pixel, given in either order; a tall
      target and a short one inside its extent; two rows of two, with
      their labels). Both pass on the proved `hint_labels` and fail on
      the frozen spec's, which reads by top and left edge (the Q145 pair
      came out the higher one first): checked 2026-12-14 as for LR-9, by
      including `hint_tests.rs` in a scratch crate on `kyubi-core` alone
      at aa06c1c2 and at origin/master (3e82bacd). Left out on Q263: a
      chain of targets each overlapping the next but not all one another
      (1), the staircase and the tall target beside two stacked ones
      among them; edges that touch (2); a target of no height (3); and
      two targets of one row with one left edge (4). So the random rows
      are built with every target of a row crossing one line, at least a
      pixel between rows and different left edges in a row. The order by
      left edge alone (5) is the only one `HintTarget` allows, as it
      holds no right edge. The row in Property tests in the shell says
      so. Left: those cases once Q263 is answered.

- [ ] Tests of the checked edits and loaders of the layout that do not
      come from the specification (LT-48 to LT-51,
      [D77](docs/architecture.md#decision-records)), by neither Verus
      role. `kyubi-ui`'s `tests/layout/profiles.rs` checks `admits` and
      `open_within` against its own table of homes, and since D79 makes
      each window with its profile. Wanted there: each of
      `insert_within`, `split_within`, `replace_context_within` and
      `open_thread_tab_within` against that table, for every kind of
      panel, with the plain edit's refusals passed on and the profile
      asked first; the random runs with all five checked edits; each
      checked loader over descriptions built by hand, with a panel of
      another profile's account in each region, among the pruned panels,
      in a region `restore_session` replaces and in an unused fallback,
      and as the carried panel of `apply_layout_within`; and that every
      workspace made keeps the profile it was made with through every
      edit. Done when the tests fail on the stubs of the frozen spec,
      pass on the proved functions, and the row in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      says so.

      The part that rests on no reading of Q267, built 2026-12-14 by
      neither Verus role, in `tests/layout/profiles.rs`:
      `lt49_each_checked_edit_follows_the_table` (each of
      `insert_within`, `split_within`, `replace_context_within` and
      `open_thread_tab_within` with a new context of every kind of panel
      at a live target: a panel the table admits is made as the plain
      edit makes it on a twin window, any other is refused with
      `OtherProfile` and nothing changed),
      `lt49_checked_edits_pass_the_plain_edits_refusals_on` (a closed
      panel and its group, an index past the end, a thread tab from a
      navigator), `lt51_checked_edits_keep_every_window_within_its_profile`
      (40 random runs of 150 steps of the five checked edits, closes,
      undos, redos, reopens, jumps and `close_account` over two windows
      of one profile and one of another: an admitted panel is never
      refused for the profile, any other is refused with nothing
      changed, no window holds a panel of another profile's account and
      each keeps its profile), `lt50_a_loader_of_admitted_panels_is_the_plain_loader`
      (each checked loader over descriptions built by hand whose panels
      are admitted: the plain loader's workspace and report, of the
      profile asked for, and the loader's own refusal passed on) and
      `lt50_no_loader_gives_a_window_another_profiles_panel` (a panel of
      another profile's account, of one listed twice and of one not
      listed, as a centre tab, in the dock, among the pruned panels, in a
      session's dock that `restore_session` replaces, in a fallback used
      and unused, and as the panel `apply_layout_within` carries: no
      window a checked loader gives holds it, and the admitted twin loads
      as the plain loader loads it). All five pass on the proved bodies
      and fail on the frozen spec's stubs, which refuse everything:
      checked 2026-12-14 as for LR-9, by including `profiles.rs` in a
      scratch crate on `kyubi-core` alone at aa06c1c2 and at
      origin/master (3e82bacd). That each workspace keeps its profile
      (LT-48) is asserted inside them and not shown to fail on its own.
      Left out on Q267: whether a loader refuses such a description
      whole or drops the panel (1), so no test asks a loader for
      `OtherProfile`; whether a pruned panel, a replaced region or an
      unused fallback is asked about (2), and whether the four edits
      beside `open_within` ask the profile before their own refusals, so
      at a closed target a panel of another profile is only checked to
      be refused; and `replace_context_within` and
      `open_thread_tab_within` with a context open already (5). The
      comparisons call the plain forms, which Q267 (4) asks whether to
      make private. The row in Property tests in the shell says so. Left:
      those cases once Q267 is answered.

- [ ] The owner's answers to Q138, Q140, Q161, Q162, Q179, Q186 and Q187
      in the core and the shell
      ([D80](docs/architecture.md#decision-records)). Spec changes for
      the verus-specifier, then the verus-prover (D71, D77): KS-24's
      `needs_confirmation` reads `key_pool.confirm` (Q138); AT-9 and
      AT-10 (or AT-6) have a video always need a confirmation (Q161);
      AT-19's `saved_name` takes the seven extensions and cleans the
      name (Q162); PL-20 to PL-24 also ask again when sync returns
      (Q179); the benign parts of a keep list are not findings (Q187).
      Read Element X's source for a poll end's text and match AT-5's
      table to it (Q140). Shell: register `key_pool.confirm` (room
      scope, `ask` default, tag `security`) in `kyubi-settings` and pass
      it to the core; `kyubi-media` reports a type with no parser as
      parsed with an `Unknown` finding (Q186) and runs the JPEG keep
      list over the re-encoder's output (Q187); the poll actor asks
      again when sync returns. Done when each changed component verifies
      with 0 errors and its ledger entry, the setting is registered and
      read, and tests show each answer's behaviour.

      The pooled row's confirmation, specified and frozen on 2026-12-12
      ([verification.md §3](docs/verification.md#3-key-pool-policy),
      KS-41; ledger entry "Key-pool policy (the confirmation as a
      setting)"): `asks_first(action, row, confirm)` beside
      `needs_confirmation`, with `PoolConfirm` and `ConfirmRead`.
      Proved by the verus-prover the same day, the spec unchanged: the
      body asks `needs_confirmation` and is false under a value read as
      `allow`. Left, for the shell: `key_pool.confirm`
      (**`ask`**, `allow`; room scope; ordered `ask` ⊑ `allow`, asking
      the safe end; tag `security`) in `kyubi-settings`
      and in configuration.md's registry; the read for the action's
      room in the acting account's context, passed as a `ConfirmRead`
      (a value that is neither as `Failed`); and the five calls of
      `needs_confirmation` (`kyubi-matrix`'s `account/actor.rs`,
      `pins.rs`, `reporting.rs` and `threads.rs`, `kyubi-ui`'s
      `workspace/row_actions.rs`) moved to `asks_first`, the actor
      reading the setting again when a command arrives, after which
      `needs_confirmation` goes. accounts-and-crypto.md ("asks for
      confirmation every time") changes with the behaviour. A call of
      `asks_first` builds in the readings of
      [Q284](docs/open-questions.md#for-the-user): that a failed or
      absent read asks rests on none (the task's brief names it), and
      so does `allow` as the answer gives it; which room and context
      the read is for, and that an unknown value fails, are Q284's.

      The back-fill on a return of sync, specified and frozen on
      2026-12-12
      ([verification.md §26](docs/verification.md#26-poll-tally), PL-26
      to PL-28; ledger entry "Poll tally (a back-fill asked for again
      when sync comes back)"): `sync_returned(last, now)`,
      `BackfillWatch::returned(seed)`, which may give a `ReturnWait`,
      and `BackfillWatch::back_due(run, now)`. Proved by the
      verus-prover the same day, the spec unchanged: the three bodies
      and the proofs of `lemma_pl26_a_return_gives_a_wait` and
      `lemma_pl28_five_retries_and_one_a_return`. The shell asks since 2026-12-22 (Done, "A poll whose answers did not load asks again when sync returns").

      Read 2026-12-12 by the verus-specifier (plan task 4S2), for Q140,
      and not specified: Element X iOS and Android send two texts for a
      poll's end, alike but for a full stop, each with the poll start's
      event ID and neither with the top answer
      ([Q140](docs/open-questions.md#for-the-user) has the files and
      commits). AT-5's table keeps `The poll has ended.` until the owner
      answers [Q298](docs/open-questions.md#for-the-user): which text,
      and whether the event ID belongs in it. Then, for the
      verus-specifier: `Generated::PollEnd` carries the event ID as
      text; for the shell: `account/polls.rs` passes it. Q186 needed no
      spec change: AT-6 is unchanged by it, and the change is
      `kyubi-media`'s.

      Specified 2026-12-13 by the verus-specifier (plan task 4S2), for
      Q162: AT-26 to AT-29
      ([verification.md §17](docs/verification.md#17-attachment-decisions)),
      in the frozen-spec commit "Freeze the spec change of the saved
      name's cleaning (AT-26 to AT-29)". `saved_name` keeps its
      signature; its answer takes thirteen extensions for the shell's,
      holds no separator, colon, control character or bidirectional
      control, is no reserved device name of Windows and has at most
      255 bytes. AT-18 and AT-19 are superseded in part. Proved
      2026-12-13 by the verus-prover (plan task 4P2) against the frozen
      spec, unchanged: the body, `shell_interpreted` with the seven
      further extensions, and the eight lemmas; the private `safe_tail`
      that `lemma_tail_not_interpreted` reads now compares three bytes
      (ledger entry "Attachment decisions (the saved-file name
      cleaned)"). Since
      2026-12-22 saving calls `saved_name` (D300), and so builds in the
      readings of
      [Q296](docs/open-questions.md#for-the-user), which the owner has
      not confirmed (`_` as the replacement, the colon, the embeddings,
      `_` before a device name, the cut at 240 bytes with an extension
      of at most 16), while the seven extensions and that the name is
      cleaned at all rest on the owner's answer.  Written by neither Verus role
      (D77), 2026-12-13 (plan task 5T2), in `kyubi-media`'s
      `tests/cleaned.rs`, from the design, the owner's answer to Q162
      and Microsoft's page on naming files:
      `at26_the_seven_added_extensions_are_interpreted` (each of the
      seven in three spellings, behind dots and spaces, gets `.bin`
      under a type without an entry),
      `at27_separators_and_control_characters_are_replaced` (both
      separators, every C0 control character, DEL, the C1 controls and
      offered paths: none reaches the answer, nothing else is taken
      away, and the answer is no shorter),
      `at27_overrides_and_isolates_are_removed` (exact answers),
      `at28_reserved_device_names_are_changed` (`CON`, `PRN`, `AUX`,
      `NUL`, `COM1` to `COM9` and `LPT1` to `LPT9` in three spellings,
      bare and with one extension; names that only look like one
      unchanged), `at29_long_names_are_cut_keeping_their_extension`
      (names of 239 to 300 bytes of one-, two- and four-byte characters:
      at most 255 bytes, the extension kept, the stem cut from its end)
      and, on Windows, `at27_at28_at29_each_answer_is_a_file_on_windows`
      (every answer created as a file of exactly that name in a folder
      of its own). All pass on the proved body (`cargo nextest run -p
      kyubi-media`, 2026-12-13) and fail on the frozen spec's, read in
      commit c4fc129e, which was the old rule with six extensions and no
      cleaning. Left until Q296 is answered, so no case asks for them:
      what a character is replaced by, the colon, the embeddings and the
      marks, how a device name is changed, `COM0` and the superscript
      digits, a device name before a second extension, and where a long
      name is cut.

      Specified 2026-12-12 by the verus-specifier (plan task 4S2), for
      Q187: AT-24 and AT-25
      ([verification.md §17](docs/verification.md#17-attachment-decisions)),
      `jpeg_benign` and `found_places` in the new `attachment::found`,
      in the frozen-spec commit "Freeze the spec change of which parts of
      an image are findings (AT-24, AT-25)". A JPEG's JFIF header without
      a thumbnail is the one benign part; the findings are the parts a
      strip leaves out but for the first benign one, and the keep list
      over its own output finds nothing. Proved 2026-12-13 by the
      verus-prover (plan task 4P2) against the frozen spec, unchanged:
      both bodies and the six lemmas (ledger entry "Attachment decisions
      (which parts are findings)"). Open for the shell (`kyubi-media`): ask
      `jpeg_benign` for each JPEG segment and `found_places` for the
      findings among an image's parts, in both parses, and run
      `kept_places` over the re-encoder's output. A call builds in the
      readings of [Q297](docs/open-questions.md#for-the-user), which the
      owner has not confirmed: that the JFIF header alone is benign,
      whatever its version and density; that only the first passes; and
      that none passes after the end. Running the JPEG keep list over
      the re-encoder's JPEG rests on the owner's answer and on no
      reading; running a list over the re-encoder's other output (PNG,
      or lossless WebP since D85) is not answered. Written by neither
      Verus role (D77), 2026-12-13 (plan task 5T2), in `kyubi-media`'s
      `tests/found.rs`, from the design, the owner's answer to Q187 and
      the JFIF header's layout:
      `at24_at25_jfif_headers_as_real_encoders_write_them` (the header
      `image`'s encoder writes is benign and its JPEG has no finding;
      ffmpeg's corpus JPEG has its comment alone; the corpus's camera
      and motion photos have their findings listed by hand, the video
      after the end among them),
      `at24_jfif_headers_and_other_segments_written_by_hand` (the JFIF
      specification's header benign; one holding a thumbnail, JFXX,
      EXIF, XMP, ICC, IPTC and a comment not),
      `at25_every_list_of_up_to_five_parts` (every list of kept, dropped
      and ending parts, with no part or one part before the end flagged
      benign, against the rule written apart),
      `at25_the_keep_lists_output_has_no_finding` (what `kept_places`
      names of each such list has none) and
      `at25_png_webp_and_gif_files_of_known_parts`. All pass on the
      proved bodies (`cargo nextest run -p kyubi-media`, 2026-12-13) and
      fail on the frozen stubs, read in commit c4fc129e: `jpeg_benign`
      answered `false` and `found_places` nothing. Left until Q297 is
      answered: a JFIF header of another version or density than those,
      a second benign header in one file, and one after the end. A
      camera's own JFIF header is not in the corpus (its camera photo
      carries ffmpeg's).

- [ ] Tests of the pooled row's confirmation setting that do not come
      from the specification (KS-41,
      [D77](docs/architecture.md#decision-records)), by neither Verus
      role. Wanted, in `kyubi-matrix`: `asks_first` over every action,
      both provenances and every read (`ask`, `allow`, failed, nothing
      read), the input list built through a `match` with no wildcard,
      against the answer to [Q138](docs/open-questions.md#for-the-user)
      written as code; and, once the actor reads the setting, an actor
      test that a pin, an unpin, a report and a reply on a pooled row go
      out unconfirmed under `allow` and are refused under `ask` and
      under a failed read. Done when the tests fail on the stub of the
      frozen spec, pass on the proved body, and the row in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      says so.

      The core's part, built 2026-12-13 by neither Verus role, in
      `kyubi-matrix`'s `tests/pool_confirm.rs`:
      `ks41_asks_first_over_every_action_row_and_read` (eight actions,
      both provenances and four reads, each list built through a `match`
      with no wildcard: 64 cases, of which 21 ask) and
      `ks41_allow_takes_the_dialog_away_from_every_action_on_a_pooled_row`.
      Each expected value cites D46, D56, the answer to Q138 or
      accounts-and-crypto.md ("Acting on a pooled message"); a forward
      asks on that section's sentence, proposed beyond D46 (until D252,
      which has the shell refuse it; the core's rule is unchanged). The failed
      read asks on its "a value that cannot be read asks", and the unread
      setting on this file's note that a failed or absent read asking
      rests on none of Q284's readings; both change if the owner's answer
      to Q284 (1) differs. Both tests pass on the proved body and fail on
      the frozen spec's stub, which always asks: checked 2026-12-13 by
      running the file in a scratch crate against `kyubi-core` as the
      frozen-spec commit "Freeze the specs of the pooled row's
      confirmation setting, ..." left it, where each fails on a case that
      does not ask. The row in Property tests in the shell says so. Left:
      the actor test, once the actor reads the setting (held on Q284).

- [ ] The owner's answers to Q158 and Q170 in the core and the timeline
      ([D82](docs/architecture.md#decision-records)). Spec changes for
      the verus-specifier, then the verus-prover (D71, D77): TL-6 takes
      the range of rows on screen and sends `j` from no selection to its
      oldest row and `k` to its newest; verification.md §36's reading 10
      steps the watch after an answer that loaded rows. Shell: the
      timeline panel passes the rows on screen and steps the watch on
      such an answer. Done when the timeline list verifies with 0 errors
      and its ledger entry, and tests show `j` and `k` from no selection
      landing on the screen's top and bottom rows and a page whose rows
      came before its answer going on loading.

      Specified 2026-12-12 by the verus-specifier
      ([verification.md §36](docs/verification.md#36-timeline-list),
      TL-18 and TL-19), in the frozen-spec commit "Freeze the spec
      change of the timeline's first move and a loaded page (TL-18,
      TL-19)". `move_selection` takes the rows on screen
      (`Option<Screen>`), and `PageWatch::answered` answers whether the
      shell steps the watch again.

      Proved by the verus-prover on 2026-12-12, without a change to a
      specification function, a `requires` or an `ensures` (ledger
      entry "Timeline list (the owner's answers to Q158 and Q170)"):
      the new code of `move_selection` and `answered`, and the lemmas.
      The mutants it plans were not run (D84).

      Open for the shell (plan task 7B), once the proof has landed: the
      panel passes the list's visible range to `move_selection`, read
      from the list at the press (`logical_scroll_top` and
      `bounds_for_item`) and never taken from an earlier scroll event,
      whose places a later batch has moved; and it calls `step` when
      `answered` says so. It passes `None` and ignores
      the answer today, which is the behaviour of 2026-12-07. What
      rests on no reading: `j` and `k` from no selection with a row the
      selection may rest on on screen, and no step after a failed page.
      A call builds in readings the owner has not confirmed: with the
      rows on screen passed, what the keys do when the screen holds no
      such row ([Q274](docs/open-questions.md#for-the-user)); with the
      step after an answer, that an answer which arrives before its
      rows may ask for one page more
      ([Q275](docs/open-questions.md#for-the-user)).

      Open for a test (D77, written from the owner's answers in
      open-questions.md by an agent that has not read `spec_first_move`
      or `spec_steps_again`): in `kyubi-matrix`'s
      `tests/timeline_list.rs`, `j` and `k` from no selection on every
      list of up to six rows under every range of rows on screen, and
      runs of the watch in which a step follows each loaded answer and
      no failed one.

- [ ] Take the second independent mutation pass's findings to the
  verus-specifier, and run the pass over AT-30 and AT-31 when they land
  (D84). The first pass ran on 2026-12-13, by an agent that is neither
  role, over CT-13, CT-14, MB-8, LT-47 to LT-52, KV-13 to KV-16, AT-20,
  AT-21, AT-23 to AT-29, AT-32, DN-9 to DN-13, KT-19 to KT-22, EG-25 to
  EG-27, NT-21 to NT-24, LR-9, SL-12, SL-13, TL-15 to TL-19, KS-41,
  RL-21, RL-22 and PL-26 to PL-28: 411 mutants, none of which verified,
  no survivor (the entry "The first independent mutation pass (D84)" of
  [verification-ledger.md](docs/verification-ledger.md)). The second ran
  on 2026-12-14, by an agent that is neither role, over LT-53 to LT-55
  and KS-42 and over every planned mutant the first left: 151 mutants
  (80 of its own from the design, 71 of the specifiers' planned ones
  that are not among them; 32 of them the first pass's leftovers), of
  which 146 are rejected, 22 of those by an argument from a frozen
  statement and not by a run. Each mutant and where it was rejected are
  in the entry "The second independent mutation pass (D84)". One
  leftover, LT-48 (14), is shown there to be impossible against the
  frozen signatures. What the second pass found, none of it fixed (the
  pass changes no spec and no proof):
  - LT-53, a survivor: the misreading "a dock the previews emptied keeps
    its visibility" passes the whole gate (3987 verified, 0 errors).
    That an emptied dock is saved hidden is stated in `saved_visibility`
    and nowhere else.
  - LT-53, refused by Verus only in proof steps, with no frozen
    statement false: "a start panel that carries a preview mark is left
    out too" ("which is not a start panel" is stated in `left_out`
    alone, and every second statement reads `left_out`), and "the
    previews leave highest `PanelId` first" (the order is stated in
    `leaves_out` alone).
  - LT-54, the same and weaker: "a description may list a link twice"
    (the clause of `describes` that no lemma and no other contract
    reads).
  - LT-53, planned (16) ("`left_out` reads the opener's role and not the
    `Preview` mark") is by argument the rule itself under WF-12, so the
    plan's expectation that two statements reject it cannot be met; the
    plan wants another misreading of `left_out`. Verus gave no verdict
    on it: in two runs, the second with `--rlimit 40`, the proof of
    `lemma_lt53_what_a_save_leaves_out` exceeded the resource limit and
    no clause failed.
  - Five private proofs of `layout/describe.rs` (`lemma_ex_history`,
    `lemma_ex_swapped_facts`, `lemma_ex_tabs`, `lemma_ex_weights`,
    `lemma_renumber_acyclic`) exceed the resource limit when the file is
    changed elsewhere, even by an added function; the first four prove
    the negative cases of `lemma_lt54_renumbering_in_values`. The proof
    of `lemma_lt53_what_a_save_leaves_out` does the same under planned
    (16). For the verus-prover, if the specifier's changes touch the
    file.

  Answered by the verus-specifier on 2026-12-14 (ledger entry "Workspace
  and layout tree (what a save keeps, said again)"; a frozen spec, not
  proved). The design holds all four rules (LT-53 and LT-54 say them),
  so no spec function changed and no question is asked: each rule got a
  lemma in `layout/describe_props.rs` that does not read the function
  the pass misread, a second statement for three of them. The survivor
  is false of `lemma_lt53_the_docks_a_save_keeps` and
  `lemma_lt53_an_emptied_dock_is_described_hidden`; the start panel's
  misreading of `lemma_lt53_previews_leave_and_start_panels_stay` and
  `lemma_lt53_every_kept_panel_is_described`; the order's of
  `lemma_lt53_the_start_panel_stands_where_the_highest_preview_stood`;
  and the twice-listed link of `lemma_lt54_no_link_is_described_twice`.
  Each is so by an argument on the pass's own input until the lemmas are
  proved and a pass runs the mutants again. Planned (16) is withdrawn as
  equivalent and replaced in the plan by two misreadings of `left_out`
  that WF-12 does not make the rule. The links' lemma is the weakest
  answer: Verus proves it from `describes` with an empty body, so it
  reads the clause that nothing read and is no statement apart from it;
  a literal clause on `describe` would be, and waits on the five proofs
  below, since it changes `describe.rs`. And the order's lemma states
  one thing the order decides, the start panel's group, not a weight or
  where focus lands. What is left open: the lemmas' proofs and the five
  proofs' resource limit, in the item "A workspace as its description,
  for saving" above, for the verus-prover; and the survivor and the
  three refused misreadings run again against the proved lemmas, by the
  next pass.

  Run again on 2026-12-14, after the proofs landed, by an agent that is
  neither role (ledger entry "The second mutation pass's open mutants
  run again (D84)"): the survivor, the three refused misreadings and the
  specifier's planned (16a), (16b) and (27) to (32), which are eight
  mutants, and planned (20), each alone against the whole gate with
  `--no-cheating` (3998 verified, 0 errors without a mutant). No
  survivor. Six are rejected by a run: the survivor, which is (27), and
  (28) and (29) at three clauses of `lemma_lt53_the_docks_a_save_keeps`;
  (16b) at the second clause of
  `lemma_lt53_previews_leave_and_start_panels_stay`; the twice-listed
  link, (31), at `lemma_lt54_no_link_is_described_twice`; and the slip
  (32) at `saved_vis`. Three are rejected by an argument on the plan's
  input, Verus's errors being proof steps inside the public lemmas the
  plan names and not their statements: the start panel's misreading,
  (16a), in `lemma_lt53_previews_leave_and_start_panels_stay` and
  `lemma_lt53_every_kept_panel_is_described`; and the order's, (30) and
  (20), in
  `lemma_lt53_the_start_panel_stands_where_the_highest_preview_stood`.
  `lemma_lt53_an_emptied_dock_is_described_hidden` had no error under
  (27): its proof reads the statement of the docks' lemma, where the
  error falls. Nothing goes back to the verus-specifier as a survivor.
  In the ten runs, each of which changed `describe.rs`, none of the five
  fragile proofs exceeded the resource limit; `lemma_saved_from_wf` did
  once, under (28).

  The fourth pass (the run again above is the third) ran on 2026-12-15,
  by an agent that is neither role, over the rules proved on 2026-12-14
  and 2026-12-15: GT-14 (as restated), GT-15 to GT-17, PN-1 to PN-4,
  AN-10 (as restated), TH-14 to TH-17, TL-20 to TL-25, RN-12 to RN-15
  and RG-13 to RG-16 (ledger entry "The fourth independent mutation pass
  (D84)"). 409 mutants, each against the whole gate with `--no-cheating`
  (4152 verified, 0 errors without a mutant): 305 of its own and 104 of
  the specifiers' planned ones that are not among them, so 184 of the
  188 planned mutants have a result; the other four cannot be written
  against the signatures as frozen (AN-10 (17), and (15), (19) and (20)
  of TL-20 to TL-25). 390 are rejected by a run, all 234 slips among
  them, and 15 by an argument from a frozen statement. What it found,
  none of it fixed (the pass changes no spec and no proof), for the
  verus-specifier:
  - RG-14, a survivor: "any of the core's identifiers of that text may
    be named, not the first" passes the whole gate (4152 verified, 0
    errors) as a change to `spec_core_defined` alone. That the first is
    named is stated there and nowhere else that is frozen. With the body
    changed too ("the last") Verus refuses it in private helpers alone,
    whose contracts are the prover's, with no frozen statement false.
    The two differ only where the core lists one text twice.
  - TL-23, refused by Verus only in proof steps, with no frozen
    statement false: "where two panels hold one event, the last listed
    is shown". "The first listed" is stated in `spec_event_open` alone.
    It is a reading that Q321 holds (verification.md §36, reading 31),
    by which the shell never comes to hold two such panels.
  - AN-10, the same: "a row the batch has carried as failed before is
    not heard in it again". A row held as failed, or never seen, that
    one batch carries as failed, then as sending, then as failed again
    is heard at the later place by `spec_newly_failed` alone; no case,
    no other lemma and no literal clause of `newly_failed` says so.
  - RG-15's literal clause on unknown identifiers, whose trigger the
    prover noted: no mutant slipped past it, and none can for want of an
    instance. But as the whole contract of a clone of `check_contexts`
    the clause is refused for the committed body too, and it is accepted
    once seven literal clauses of RG-13 and RG-14 stand beside it (the
    entry names them), so a change to those could make it fail. The
    prover's remedy stands: a trigger on a term at the antecedent's own
    level.
  - Thin, not open: five misreadings (one of GT-14, three of AN-10, one
    of RG-14) are rejected by an argument on a literal clause alone,
    because no case of a public lemma has their input. The entry names
    the inputs.
  - Of the 37 mutants that change only a reading an open question holds
    (Q320, Q321, Q323 to Q327), 36 are rejected by a run; the other is
    the finding on TL-23.

  Answered by the verus-specifier on 2026-12-15, a component at a time
  (frozen changes to the proved specifications, each with a ledger entry
  of that day; no rule's meaning, no specification function and no exec
  signature changed, and no question is asked):
  - RG-14, the survivor (entry "Registry duplicates (the core's first
    identifier said again, the clause on unknown identifiers
    restated)"). "First" is stated twice more: by a literal clause of
    `check_contexts` (no identifier of the core before the one a report
    names has the declaration's text) and by `lemma_rg14_cases`, in
    values over a core that lists one text twice. Verus accepts both as
    frozen, the lemma with an empty body. On a copy of the crate the
    survivor is refused at the lemma's statement and at the clause, and
    "the last" at both, with the private helpers accepted.
  - RG-15's clause on unknown identifiers (the same entry): restated
    over `r.unknown@.contains(n)`, which the goal names at its own
    level, with two lemmas that state that it is the frozen clause. As
    the whole contract of a clone it is accepted for the committed body
    with one assertion as its proof, and refused for a body that reports
    nothing. Proved 2026-12-15 by the verus-prover (M6 task 24P),
    without a change to a statement (ledger entry of the same name,
    verified): `lemma_rg15_unknown_by_place_gives_contains` and
    `lemma_rg15_unknown_contains_gives_by_place`; and the clause in
    `check_contexts` has a proof that stands alone, since the private
    `lemma_unknown_in_literal_terms` now concludes the clause as the
    contract states it. On a copy of the crate the clause is accepted as
    the whole contract of a clone with that proof.
  - RG-14, the thin misreading: the list of `lemma_rg14_cases` has a
    core context that two entries declare, both reported.
  - AN-10, the batch no statement spoke of (entry "Announcements (AN-10
    on four more inputs)"):
    `lemma_an10_a_row_drawn_failed_fails_again_later_in_the_batch`, in
    values: a row held as failed, or never seen, that one batch carries
    as failed, sending and failed is heard at the last place and not at
    the first. Verus accepts it with an empty body. With the row held as
    failed the batch is a corner Q317 holds, with a redraw in front; the
    reading is kept as frozen.
  - AN-10, the three thin misreadings (the same entry):
    `lemma_an10_cases_of_two_entries_two_sends_and_a_sent_row` has a key
    held twice, two rows that fail in one batch and an earlier row of
    the batch that is `Sent`. Proved 2026-12-15 by the verus-prover (M6
    task 24P; ledger entry of the same name, verified).
  - TL-23, reading 31 (entry "Timeline list (of two panels that hold one
    event, the first listed)"):
    `lemma_tl23_of_two_panels_the_first_listed_is_shown`, in values, two
    panels that hold one event in both orders. It states the reading as
    frozen and nothing else, so an answer to Q321 changes that lemma and
    one conjunct of `spec_event_open`. Verus accepts it with an empty
    body, so nothing of it is open for the prover; on a copy of the
    crate "the last listed" and "any that holds it" are refused at its
    statement.
  - GT-14, the thin misreading (entry "Gate evaluation (GT-14 for a room
    one list alone names)"): `lemma_gt14_a_room_one_list_names`, in
    values, a room watched alone, a room opened alone and a room with
    resolutions alone. Proved 2026-12-15 by the verus-prover (M6 task
    24P; ledger entry of the same name, verified).

  Nothing of these answers is open for the verus-prover: the gate on
  `kyubi-core` gave 4159 verified and 0 errors on 2026-12-15 with the
  four lemmas above proved. What they leave open of the fourth pass's
  findings is for the next independent pass (D84): the survivor, the
  misreadings above and the planned mutants of the four entries run
  against the gate, since the specifier's runs on a copy of the crate
  are no verdict of it.

  Not in any pass, because they have not landed: AT-30 and AT-31. Done
  when the verus-specifier has answered each finding of the second and
  the fourth pass with a strengthened spec or a recorded reason to leave
  it (and each survivor no longer passes the gate, or is recorded as
  accepted), AT-30 and AT-31 are run and recorded in a ledger entry by
  an agent that is neither role for them, and every survivor of that run
  has gone to the verus-specifier the same way.

- [ ] Rewrite the code `-V check-api-safety` shaped
      ([D75](docs/architecture.md#decision-records)). Since the flag
      went, `for` loops, indexing, `?` and `vec!` are allowed in
      verified code again, but the core still has the `while` loops and
      other rewrites the flag forced, kept "until a change touches it".
      The owner asked on 2026-12-18 to rewrite it on purpose, after the
      audit findings (the audit items above). Intended outcome: module
      by module, a frozen spec left unchanged, the exec code written as
      plain Rust where Verus accepts it, each proof passing again and
      each attempt in the ledger. Done when no `while` loop or other
      flag-shaped construct remains that plain Rust could replace, with
      the list of those kept and why.

- [ ] The property test of image packs
      ([verification.md](docs/verification.md#118-image-packs)), by
      neither Verus role and by an agent that has not read
      `image_packs`' specification functions (D77). `pack_list`,
      `image_use`, `picture_name` and `packs_due` are specified and have
      no check that does not come from the specification. What it covers
      is in verification.md, *Property tests in the shell*, "Image
      packs". Done when it stands in `kyubi-matrix` and `kyubi-ui` and
      passes on the proved bodies.

- [ ] The property test of merged reactions
      ([verification.md](docs/verification.md#132-reactions-of-one-meaning)),
      by neither Verus role and by an agent that has not read
      `reactions`' specification functions (D77). `merge_reactions` and
      `press` are specified and have no check that does not come from
      the specification. What it covers is in verification.md,
      *Property tests in the shell*, "Reactions of one meaning". Done
      when it stands in `kyubi-matrix` and passes on the proved bodies.

- [ ] The property test of adding an account
      ([verification.md](docs/verification.md#98-adding-an-account)), by
      neither Verus role and by an agent that has not read
      `add_account`'s specification functions (D77). What it covers is
      in verification.md, *Property tests in the shell*, "Adding an
      account". Done when it stands in `kyubi-matrix` and passes on the
      proved bodies.

- [ ] Check editing an account, component 121 (AE-1 to AE-13;
      [verification.md](docs/verification.md#121-editing-an-account),
      [D540 to D544](docs/architecture.md#decision-records)). Audited
      (D89), frozen again and proved on 2026-12-23. Left: the owner's
      reading of the top-level clauses (high-stakes) and the independent
      mutation pass (D84). Done when both are and the ledger says so.

- [ ] The property test of editing an account
      ([verification.md](docs/verification.md#121-editing-an-account)),
      in `kyubi-matrix`, for neither Verus role (D77), written from D540
      to D544 and
      [accounts-and-crypto.md](docs/accounts-and-crypto.md#editing-an-account)
      without reading `account_edit`'s specification functions: every
      restart from every policy, allowed and not, busy and not, followed
      through a write that succeeds and one that fails, with every
      policy the registry may then be read to hold, and none; random
      device lists, with and without the own device, some naming a
      device twice, against the standard library's `filter`; every value
      of the three facts behind the warnings; the word in every case,
      cut, doubled and with every kind of white space, against
      `trim_matches(' ')`; every stage of a deed under every input,
      built through a `match` with no wildcard, and random runs against
      a history the test keeps itself: nothing sent before the
      agreement, one request at a time, done only on the server's word;
      and every status with every errcode, with and without a password.
      Done when the test exists, fails on the frozen spec's stubs and
      passes on the proved bodies.

- [ ] What the account's page leaves out
      ([D540](docs/architecture.md#decision-records),
      [ui-and-keyboard.md, Editing an account](docs/ui-and-keyboard.md#views)).
      Built 2026-12-23: connection, new Tor circuit, devices,
      deactivation. Left: changing the account's password, which needs
      the server's password stage as signing devices out does, and says
      whether other devices are signed out with it; and the account's
      own name and picture, which every room of the account sees change.
      Done when both are on the page with an action, a key and a palette
      row each, and pass the egress review.

- [ ] Check the command language, component 114, once more
      ([verification.md](docs/verification.md#114-the-command-language),
      D460 to D462). `kyubi-core::command` is proved, and the composers
      of `kyubi-ui` read every command with it (2026-12-23); a unit test
      there holds each table to `well_formed`, since one lemma of CL-8
      is false for a long name with white space of CL-8's list. Intended
      outcome: the owner has read the top-level statements of CL-8,
      CL-18 and CL-22. Done then, and when the mutants of the
      component's ledger entry are rejected.

- [ ] Offer nothing at a flag given twice (B400,
      [bug-ledger.md](docs/bug-ledger.md)). `place_at` says that the
      second `-rb` of `/ban -ra -rb` is a flag being typed. Intended
      outcome: CL-13 says that nothing completes there, as for `-r=b`.
      Done when the specifier has changed the clause, it is proved, and
      `command_rules_tests` takes that answer alone.

- [ ] Decide in the core when a command about rooms asks (D15, D461).
      `kyubi-ui`'s `workspace/room_commands.rs` decides itself that
      `/join`, `/topic` and `/roomname` ask where they name several
      rooms, that `/leave` always does, and what `--yes` and `--dry-run`
      change, over plain data. The review of 2026-12-23 found no wrong
      answer. Intended outcome: one function of `kyubi-core::command`
      gives the answer from the command, the number of rooms and the
      flags, with the sentences of D461 as its `ensures`. Done when the
      shell asks it and decides nothing.

- [ ] Ask matrix-rust-sdk for a reason in `Room::leave`,
      `Room::invite_user_by_id` and `Client::join_room_by_id` (D463).
      Version 0.21.0 and `main` have none (read 2026-12-23), so Kyubi
      sends requests of its own, an invitation that shares history goes
      out twice, and an invitation cannot be accepted with a reason.
      Intended outcome: one request each, through the SDK. Done when a
      release takes a reason and Kyubi's own requests for it are gone.

- [ ] Offer a reason in the dialogs that join a room, and show the
      reasons of others where a timeline shows who joined, left or was
      invited (D463). Kyubi draws no such rows yet, so a reason is read
      only on an invitation's page and in the members view. Intended
      outcome: what `/join --reason` can say can be typed in the dialog
      too, and it is read in the room. Done when both are built, or the
      owner has said that the dialogs stay as they are.

- [ ] Take slash commands into the workspace walk (B401, B402, B406 and
      B408, [bug-ledger.md](docs/bug-ledger.md)): commands run from the
      composer, over a fake account that holds its answers back for a
      random number of steps. Intended outcome: a key goes where the
      caret was drawn, and what was agreed to is done or named as not
      done. Done when the walk has these steps and fails on each of the
      four bugs put back.

- [ ] Retire BR-13. `/broadcast` reads its flags with the command
      language since 2026-12-23, so only `kyubi-ui`'s
      `broadcast_rules_tests` still calls
      `kyubi-core::broadcast::read_flags`. Done when the function, its
      specification functions and lemmas and its tests are gone, and
      [verification.md §49](docs/verification.md#49-sending-to-several-rooms)
      marks the property retired.

- [ ] Show what a spoiler is about. `/spoiler --reason` sends a reason
      (`data-mx-spoiler="<reason>"`,
      [spec](https://spec.matrix.org/v1.19/client-server-api/#spoiler-messages)),
      and `kyubi-core::rich_text` drops it, so a spoiler's reason is
      seen in other clients and in the plain body alone. Intended
      outcome: the reason stands before the covered text, as text, with
      the limits the rest of a message has. Done when a message with a
      reason shows it in the timeline and HS-9 still holds.

- [ ] **Turning off what notifications show leaves what was shown.** On
      Windows, with `notifications.content` at `full`, turning off
      `notifications.show_encrypted_text`, choosing a lower content or
      muting the account leaves earlier notifications with their text in
      the system's history until kyubi quits; only turning notifications
      off clears it (D62, D503). Wanted: the history is cleared when one
      of these settings gets stricter, at any scope. Done when a view
      test counts the clearing for each of them, and
      privacy-and-security.md (item 15 of the notification review) says
      so.

- [ ] **A space's level says how many of its rooms follow it.** A room
      follows a space's settings only if it names that space as its
      canonical parent (Q31), and many rooms a space lists name none
      (seen on 2026-12-23 in the running app). The dialog of the levels
      says so in words, but not which rooms are meant. Intended outcome:
      it names the number of listed rooms that follow and of those that
      do not, and offers to set the latter at once. Done when a view
      test covers a space with both kinds.

- [ ] **The number on a room misses mentions from before the start.**
      The number is matrix-sdk's `num_unread_mentions`, which counts
      only messages the client has loaded, and the room list asks for
      each room's newest one alone. A room with two unread mentions
      showed 1 right after signing in, where the homeserver said 2
      (2026-12-23, in the running app); had the newest message been no
      mention, it would show a dot alone. D432 fills such gaps only
      after a session's first sync. Intended outcome: the number is
      right without opening the room, for encrypted rooms as far as the
      messages can be read. Proposed: the homeserver's `highlight_count`
      where it is higher and the room is not encrypted, decided in
      `levels`, unless the account has read further than the homeserver
      knows. Done when a mock-server test with a cut-short first sync
      shows the full number, and reading the room takes it away at once.

- [ ] **The property test of the notification levels** (NL-1 to NL-7,
      [verification.md §117](docs/verification.md#117-notification-levels)),
      by neither Verus role (D77), from D500 to D502 without reading
      `levels`'s specification functions. Done when every combination of
      the inputs of `room_level`, `lets_through` and `level_marks` is
      checked against tables written from the records, and `total_marks`
      against a sum over random rooms, the row in the property-test
      table says so, and the tests fail on the frozen stubs.

- [ ] **Edit keywords in kyubi.** A level of "Mentions and keywords"
      (D500) counts and notifies for the keywords in the account's push
      rules, and only another client can add or remove one. Intended
      outcome: an account's settings list its keywords, with a field to
      add one and a button to remove one, by mouse and by keys. They
      stay push rules on the homeserver, where they are today, so every
      client of the account shares them; the page says so. Done when a
      word added there notifies in a room at "Mentions and keywords" and
      is gone from the rules after it is removed.

- [ ] The tests of encrypted databases (DB-1 to DB-7, component 130;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by somebody who has not read
      `kyubi-core::database`'s specification functions (D77), in
      `kyubi-sqlite`, written from
      [D630 and D631](docs/architecture.md#decision-records). What they
      cover is in the row "Encrypted databases": each function over
      every input, and moves of real files stopped after each step. Done
      when those of the functions fail on the frozen spec's stub bodies,
      and all pass on the proved ones.

- [ ] Mutate the spec of the palette's order, component 122
      ([verification.md §122](docs/verification.md#122-the-palettes-order),
      ledger entry "The palette's order, verified"). Done when the
      mutation pass ([D84](docs/architecture.md#decision-records)) has
      run with each survivor fixed or explained. Its slips on the second
      pass concern `keys::highest_first`.

- [ ] Mutate the spec of how well a text fits what is typed
      ([§15](docs/verification.md#15-keyboard-tools), KT-23 to KT-27;
      with it QS-2, QS-5, QS-6 and PA-6), ledger entry "How well a text
      fits what is typed, not verified", which holds the plan. Done when
      the mutation pass ([D84](docs/architecture.md#decision-records))
      has run with each survivor fixed or explained.

- [ ] The test of a press on a dock's button (LT-59,
      [D491](docs/architecture.md#decision-records)), by neither Verus
      role and by an agent that has not read LT-59's specification
      functions (D77). What it covers is in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell),
      "Workspace and layout tree". Done when it stands in `kyubi-ui`'s
      `tests/layout`, fails on the frozen spec's stubs and passes on the
      proved bodies. Among its cases: with a group of the dock zoomed, a
      dock that is shown with room for it, one that is shown without,
      and an auto-hide one, of which the press hides only the first
      (D491 as corrected on 2026-12-23).

- [ ] The account as a badge in the inbox
      ([D496](docs/architecture.md#decision-records)). A room's line in
      the inbox shows the account's avatar and the room's side by side.
      Intended outcome: the badge a tab has (`Workspace::with_account`),
      with the account's name still in a tooltip. Done when a view test
      finds the badge on the room's avatar.

- [ ] A dock that is empty and stored as shown takes room from the right
      dock (found 2026-12-23 while D491's specification was read). LT-23
      gives the left dock its place first, and does not ask whether it
      has a panel. `ToggleDockAutoHide` can store such a state, since it
      has no guard for a dock with no panel. Intended outcome: an empty
      dock counts as hidden in `dock_extents`, or is never stored as
      shown. Done when LT-23 says so and is proved.

- [ ] The tests of D493, D494 and D495
      ([architecture.md](docs/architecture.md#decision-records)), by
      neither Verus role and by an agent that has not read the
      specification functions (D77), in `kyubi-ui`. What they cover is
      in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell).
      Done when they fail on the frozen spec's stubs and pass on the
      proved bodies: `focus_frame` over every input, with `off`, `dim`,
      the focus in the centre and in a dock and both kinds of theme
      (UC-12, UC-14; `the_frame_of_every_case` in
      `tests/core/identity_colours.rs` covers them, but its author had
      seen the specification); `row_mark` and `field_outlined` over
      every input (AP-7, AP-8), each list built through a `match` with
      no wildcard; and `can_jump` in `tests/layout/jumps.rs` against
      what a jump then does (LT-60).

## Testing and automation

- [ ] Two tests of the readers beside messages fail when the machine is
      overloaded. On 2026-12-23
      `readers::a_reader_stands_at_the_last_message_they_read` waited in
      vain for a new avatar in 2 of 60 runs, five copies of the
      `readers` and `read_only` tests at a time on four cores, and
      `readers::nobody_types_in_a_room_the_account_left` failed once
      beside a test that kept a core busy and passed alone. Not known: a
      slow machine alone, or an update of a member that the actor loses.
      Done when the cause is named, and either the actor or the tests
      are repaired and 60 such runs pass.

- [ ] Take out the shared CI runs once their days are over (D220,
      [architecture.md](docs/architecture.md#decision-records)). The
      owner allowed them until 2026-12-25, when `scripts/land.py` goes
      back to one feature a run by itself. Intended outcome: nothing of
      them is left. Done when `scripts/land_together.py`, its tests, the
      `--withdraw` option, the `land/**` exceptions in `check.yml` and
      `check-verus.yml`, and what AGENTS.md and
      [testing-and-automation.md](docs/testing-and-automation.md) say of
      them are gone, and no `land/*` branch is left on origin. If the
      owner would rather keep them, a D-record says so instead.

- [ ] The end-to-end test
      `outage::a_recovered_account_starts_its_delays_over` failed three
      times on Windows landings of changes it cannot reach (2026-12-20
      and 2026-12-21, jobs 156212282895, 156327104355 and 157195324601,
      [check-ledger.md](docs/check-ledger.md)): the account came back
      after 4.0 s, 1.7 s and 1.4 s where the test allows 1.2 s.
      Inferred, not shown: the test waits a fixed 500 ms after `Syncing`
      for the room list's `Running`, which starts D107's delays over,
      and a slow runner reports it later. Intended outcome: the test
      waits for the reset itself (an event or log line saying the count
      started over) rather than a fixed span. Done when the cause is
      shown and the test passes 20 Windows runs in a row.

- [ ] The session test
      `session_tests::a_read_file_is_restored_set_aside_and_saved`
      failed once at seed 18 on Windows (landing job 156242169825,
      2026-12-20, [check-ledger.md](docs/check-ledger.md)): the layouts
      writer's answer, sent from a tokio blocking thread, woke a GPUI
      task during the test scheduler's step ("not deterministic").
      Intended outcome: the test waits for the write's answer through
      the test dispatcher, or the writer is faked, so that no tokio
      thread wakes a GPUI task. Done when the cause is shown and the
      test passes the 50-seed `just test-ui` on Windows and Linux three
      times running. It failed again on `ci/d120` (run 50666927735); the
      cause is now shown (check-ledger.md, its second entry), and the
      test calls `allow_parking`, which GPUI's test scheduler requires
      of a test whose tasks are woken from another thread. What remains
      is the three 50-seed runs.

- [ ] A random walk of the workspace (family W of
      [bug-ledger.md](docs/bug-ledger.md#checks-the-entries-call-for),
      2026-12-19). Nine of the first seventeen bugs (B3, B5, B8, B9,
      B10, B12–B15) would have been found before anyone met them by one
      check that knows none of them: layer 5's planned workspace machine
      ([testing-and-automation.md](docs/testing-and-automation.md#5-property-and-model-based-tests)),
      never built. Intended outcome: a proptest-state-machine test in
      `kyubi-ui` over a fixture workspace of two accounts, whose
      transitions are actions, keys and pointer moves to random points,
      with background events (log records, room-list reorders, an
      account's removal) and failures of fallible dependencies and OS
      calls (the log reloader, the secret clipboard) allowed between any
      two steps, a draw and a key dispatch among them. After every step
      it judges by: the frame drawn equals the frame a forced full
      redraw draws (`Window::refresh`, then `Window::painted_quads`,
      with cursor blink and animations stopped); what is drawn agrees
      with each panel's `Snapshot`; every state kept per panel names a
      live panel; the focused element is drawn and takes keys; a key or
      press acts on the entry last drawn selected; what the UI claims is
      what is running; and, at the end, save then restore gives the same
      workspace. proptest-state-machine is a new dependency, so its
      version needs the owner's go-ahead. Done when the test runs on CI
      with a fixed case count and time, its first run's findings are
      bug-ledger entries, and each of B3, B5, B8, B10 and B12–B15, put
      back in a scratch branch, is found by it.

      Built 2026-12-19 on `t3/workspace-random-walk-test`:
      `kyubi-ui`'s `workspace/walk_tests.rs` and `paint.rs`, described
      in layer 5 of
      [testing-and-automation.md](docs/testing-and-automation.md#5-property-and-model-based-tests).
      It runs 24 cases from proptest seed 1 in every `kyubi-ui` run
      (14.4 s on a Linux runner, `on-ci` run 50530809563; 48 cases
      take 25 to 31 s a seed). Its oracles: the frame drawn equals a
      forced full redraw's; paint order (below); the focused element is
      drawn, and focus on a panel's own handle is where its rule puts
      it; per-panel state names live panels of its kind; drawn agrees
      with the snapshot; a selection follows its entry across a
      background event; enter in a new-tab panel opens the entry last
      drawn selected; the log filter the settings claim runs; save,
      restore and save gives the same file. It found B66, B67, B68,
      B70, B71 and B72 (fixed, each with a regression test) and B69
      (upstream, the next item). Mutants in scratch branches
      (`ci/walk-mutant-*`), each found by its own signature: B3 (stale
      frame, a timeline row's hover fill; run 50527460416, seeds 1
      and 5 of 6 at 48 cases), B14 (focus on a reopened new-tab
      panel's own handle; 50527483408, seeds 1 to 4), B56 (paint order,
      the ring's band over the counter; 50527490883, 6 of 6), B12
      (selection, a new-tab selection kept by row; 50530802693, seeds
      1 and 3 of 4 at 200 cases) and B13 (focus on a filter no frame
      draws after a layout load; 50530806327, seeds 1, 3 and 4 of 4 at
      200 cases). The first B12 and B13 runs at 48 cases found neither:
      one action among hundreds rarely made a new-tab panel or loaded a
      layout, so layout edits became a step of their own, and racing
      events became those that change rows.

      The paint-order check (`paint::checks::crossings`) is an
      approximation: it judges quads only, as `Window::painted_quads`
      gives them, with no element identity; glyphs, icons and images
      are sprites, which only gpui-pre's `bench-support` feature shows,
      so text is not checked. A border painted after a fill is judged
      when its band runs at least 2 px along the fill's edge and across
      the fill's full width, the fill reaches outside the border's own
      element, no opaque fill painted between them covers the place,
      and the border is not inside a quad marked by
      `paint::overlay_mark`. Fills over fills are not judged (siblings
      overlap by design), rounded corners are taken as square, and an
      overlay not marked is judged as content. Known false positives,
      each cleared on the branch: edges that only meet, a fill hidden
      under an opaque one, an overlay's divider over what lies beneath
      the overlay, an overlay's own border drawn in strips just outside
      its mark. Its false negatives are what it cannot see: text,
      icons, and a fill painted over another element.

      Remains:
      - Transitions not yet taken: dock and divider drags, window
        resizes, scroll-wheel events, drag and drop, layout loads with
        a saved layout's arguments, IME and text selection, the real
        OS secret clipboard's calls (the walk fakes it), notifications,
        a full log ring (B5), and the timeline's own keys under
        account activity.
      - Oracles not yet judged: a press acts on the entry last drawn
        under it (only enter is judged, by `opened_as_shown`); "on
        nothing that is not drawn"; state tied to a selection beyond
        new-tab and navigator selections; the selected element's bounds lie
        within its panel's after a step that moves the selection (B100).
      - Mutants of B5, B8, B10 and B15 not yet run. B8 should fall to
        the claims oracle with the reloader failing; B5 needs a full
        ring and B10 a wheel scroll, which the walk does not take; B15
        needs a restore in the middle of a walk, where the walk
        restores only at its end.
      - The walk works around B69 (`pointer_rests`); remove the
        workaround when the next item is done.
      - Optional: a scheduled run with other seeds and more cases.
        The first wider runs (200 cases, seeds 1 to 4) found B71, B72,
        B73 (open, its own item) and
        two faults of the walk's own (the check-ledger entry "the
        workspace walk at 200 cases").

- [ ] A hover style stays drawn after the pointer leaves (B69 in
      [bug-ledger.md](docs/bug-ledger.md), 2026-12-19). `gpui-pre`
      0.3.14 paints an element's hover style by where the pointer is
      when the frame is drawn, but repaints it only when a pointer move
      finds the hover changed from what earlier moves saw
      (`elements/div.rs`, `Interactivity`'s hover listener). An element
      that comes under a resting pointer (a list reordered under it, a
      press with no move first) stays highlighted after the pointer
      leaves, until something else draws. Intended outcome: the bug
      reported upstream with a minimal reproduction (after reading the
      project's AI policy), or fixed in a patch under a D-record; then
      the workspace walk's `pointer_rests` workaround removed. Done when
      the walk passes without the workaround.

- [ ] Random faults and peer orders in end-to-end runs (families N and P
      of
      [bug-ledger.md](docs/bug-ledger.md#checks-the-entries-call-for),
      2026-12-19). `kyubi-e2e`'s relay cuts a connection on a fixed
      schedule, and every peer scenario runs in one order; B2 and B4
      were found by the owner and a review, B1 by a flaky test that was
      a random order by accident. Intended outcome: a fault plan at the
      relay that, from a logged seed, cuts, stalls, resets, redirects,
      cuts bodies short or answers 5xx for random spans, judged by "once
      the faults stop, every account syncs again within its bound" and
      "the state shown names the fault's class"; and peer scenarios
      whose actions come in a seeded random order, judged by "everything
      a peer sends kyubi is shown". Done when both run in the e2e job
      with their seeds in the log, and B4, put back in a scratch branch,
      is found.

- [ ] Interleavings of the shell's shared structures (family C of
      [bug-ledger.md](docs/bug-ledger.md#checks-the-entries-call-for),
      2026-12-19). B7, a record kept twice by a scan racing a writer,
      was found by reading. Intended outcome: a list of the shell's
      structures that more than one thread writes or reads, and loom or
      shuttle tests of each that judge every schedule against the same
      operations run in order. A new dev-dependency needs the owner's
      go-ahead. Done when the list is in
      [testing-and-automation.md](docs/testing-and-automation.md) and
      each item has a test or a reason it needs none.

- [ ] An idle soak with rate budgets (family S of
      [bug-ledger.md](docs/bug-ledger.md#checks-the-entries-call-for),
      2026-12-19). B11, a hook that woke accounts on every address
      refresh, would have shown as a rate in the log of an idle app.
      Intended outcome: a scheduled CI job per OS that runs the app with
      fixture accounts idle for an hour, then checks the log outline
      against budgets per event (wakes, sync restarts, requests a
      minute), stated in
      [testing-and-automation.md](docs/testing-and-automation.md). Done
      when it runs on Linux and Windows and its budgets are recorded
      with the first runs' counts.

- [ ] Account timing under D11's budget (family T of
      [bug-ledger.md](docs/bug-ledger.md#checks-the-entries-call-for),
      2026-12-19). B52 to B55, four ways two accounts' requests came
      closer than D11's least gap, were found by the D90 review, and
      B52's unit tests asserted the gap the code gave. Intended outcome:
      a test over fixture accounts in two profiles, on a virtual clock,
      whose random user actions reach several accounts (settings changes
      such as `key_pool.enabled`, undecryptable rows, paging keys,
      window and divider drags that span frames) while the shell's
      askers are busy, and which records each account's request
      instants. It judges by "no two accounts' requests that one action
      caused are closer than the least gap" (D11; the gap's size waits
      on [Q378](docs/open-questions.md#for-the-user)). Done when it runs
      on CI with a fixed case count, and B52 and B55, put back in a
      scratch branch, are found.

- [ ] **The secret read-back test's second copy failed once on Linux.**
      On 2026-12-19 `secret_clipboard::readback_tests::readback_linux`
      failed in a landing's `test (ubuntu-26.04)` job (155748665697)
      with `ClipboardError::Os` on its second copy, after a clear, in a
      change that does not reach the clipboard (check ledger, that day).
      The cause is not known: the display's clipboard after a clear
      (Xvfb and `xclip`, or the headless sway) is the first suspect.
      Done when the failure is explained and fixed, or the test has
      passed twenty runs in a row on CI and the entry says so.

- [ ] What D93's tools have not been seen to do
      ([D93](docs/architecture.md#decision-records), 2026-12-17). Not
      run yet: `just app-install` on Linux with a real build;
      `ci-macos.yml` closing its own issue; a Windows release build
      printing to the terminal it was started from, and its dialog when
      it refuses to start; a fork. Done when each has run and what it
      showed is recorded here, or a failure is an item of its own.

- [ ] `just check` misses rustdoc and the fuzz crate
      ([D83](docs/architecture.md#decision-records), 2026-12-13). Twice
      since D83 a change passed `just check` and failed CI's `clippy`
      job on a rustdoc link (stack C's `layout::background`, 2026-12-12;
      5C's `kyubi-matrix` attachments module linking private items,
      2026-12-13), and once its `fuzz` job, because `fuzz/` is its own
      workspace that no quick stage builds (5C's change to
      `kyubi_media::Settings`, 2026-12-13). Intended outcome: a stage of
      `just check` that runs `cargo doc --no-deps` with warnings denied
      for the root-workspace crates the change touches and their
      dependents, and a `cargo check` of the fuzz targets whose crates
      the change touches, both chosen by `scripts/check-plan.py` as the
      other stages are. Done when each stage runs only when a change can
      affect it, `just check-plan-test` covers its selection, and D83's
      table has its time.

- [ ] The restore tests' stop hang came back after the re-ask fix
      (2026-12-13). Commit 13783db (2026-12-12) made the actor ask the
      room list's sync loop to stop again every 100 ms until
      `SyncService::stop` returns, for matrix-sdk-ui 0.20.0's lost stop.
      On 2026-12-13 CI's Linux test job on `ci/device-verify-4c` (run
      49063788039, first attempt) failed
      `kyubi-matrix::it restore::a_restored_account_is_built_with_its_own_receive_from`
      at the step "the added actor stops: not done within 60s"; the
      rerun passed, and the change under test did not touch the stop
      path. So either the re-ask does not cover every way the stop is
      lost, or a second hang shares the symptom. Intended outcome: the
      cause found (reproduce with the restore tests under
      `cargo nextest --stress-count` on Linux or Windows, and log the
      stop's steps by name), fixed or worked around, and reported
      upstream with the first race if it is the SDK's. Done when a
      stress run of the restore tests passes with no stop over the step
      limit. Seen again at the same step on 2026-12-17, in
      `a_restored_account_builds_its_client_with_its_own_threading`
      (CI's Linux `test` job on `ci/landing`, job 154164429361, commit
      83b400ef), under a change to CI workflows alone.

- [ ] The poll-in-a-thread end-to-end test timed out once (2026-12-13).
      CI's `e2e` job on `ci/t6c` (run 49086069072, tip 7b9ed28e) failed
      `kyubi-e2e::it polls::a_poll_in_a_thread_is_tallied_and_takes_a_vote`
      at "waiting for the poll in the thread's timeline, with its
      relations" after 30 s; the same change rebased (run 49087813935)
      passed. The test registers its own peer and room, and the change
      under test touched only the seeder's other rooms. Intended
      outcome: the cause found under a stress run of the test against
      the harness homeserver (the thread timeline's relations arriving
      late, or the 30 s step being too short under load), and fixed or
      the wait justified. Done when a stress run of the test passes with
      no step over its limit. It timed out a second time at the same
      step on 2026-12-13: CI's `e2e` job on `ci/t9bc` (run 49109140818
      attempt 1, tip a5342a62), a change that touched the other poll
      tests' `round` and the T1a harness's client handle, not this test;
      its rerun (attempt 2) passed, and the change landed as `cdf6f645`.
      A third time at the same step (real.rs:311, after 30 s) on
      2026-12-14: CI's `e2e` job on `ci/t19a-s1` (run 49365760708
      attempt 1, job 151924862831, tip 9f973651, a `kyubi-core`-only
      change); the rerun of the failed job passed. A fourth time on
      2026-12-17 (run 49971158396 attempt 1; its rerun passed). The
      run's `e2e-logs` artifact holds nextest's output and tuwunel's
      start lines only, no outline of the actor's log. Read in the test
      (M6 task 20C): it waits for the thread's root in the main
      timeline, not for the poll start, before it resolves and opens the
      thread, so the poll can reach the account's sync before or after
      the thread timeline takes its first items from the event cache.
      Which order the failing runs had is not known.

- [ ] `just fmt` formats every file
      ([D83](docs/architecture.md#decision-records), 2026-12-12). The
      rule is `just fmt` then `just lint` before every commit (D93), and
      `just lint` is change-aware, but `just fmt` still runs
      `cargo verus fmt --all` over both workspaces and verusfmt over the
      islands: 218 s on a tree with nothing to format (measured
      2026-12-12 on a Windows development machine shared with other
      builds), against 47 s for `just check` after a `kyubi-ui` change.
      Intended outcome: `just fmt` formats only the files and crates the
      narrowed check of `just lint` would check (`fmt_plan` in
      `scripts/check-plan.py`), with the whole run kept as
      `just fmt all` and the same fall-backs to it. Done when `just fmt`
      after a one-file change takes seconds, `just check-plan-test`
      covers its selection, and D83's table has the measurement.

- [ ] What the test layers still lack, after each runs from one command
  (Done below, 2026-12-06;
  [testing-and-automation.md](docs/testing-and-automation.md#assurance-layers-for-the-shell)).
  Built on 2026-12-13 (M6 task 7C), each run locally in a `kyubi-ui` and
  `kyubi-matrix` test build: the action-registry drift test
  (`kyubi-ui`'s `workspace::drift_tests`, layer 4), golden semantic
  snapshots of the default layout, the navigator and a timeline panel
  (`workspace::golden_tests`), and `kyubi-matrix`'s log-event list as an
  insta snapshot in place of `tests/golden/log-events.txt` (layer 7).
  And `iterations = 50` in CI: the `test` job runs `just test-ui` again
  with `ITERATIONS=50` (`kyubi-ui`'s 190 tests passed that way locally
  in 113 s; the CI step itself has not run yet). Left:
      - view tests: the drift test over the feature-module crates'
      actions, which `kyubi-ui`'s tests do not link; - snapshots: the
      keymap schema, once the user keymap loader generates one; golden
      snapshots of the other views (settings editor, account manager,
      space browser, thread panel, log); `kyubi-net`'s log-event list
      (insta is not a dev-dependency there yet) and `kyubi-tor`'s
      (`tor/`'s workspace has no insta); - fuzz targets for the other
      parsers the design names: the keymap parser, once the user
      keymap file and its loader exist (`kyubi-ui/src/keymap.rs`:
      "come later"; a target needs its parse in a file without GPUI,
      as `formatted_body` includes `html.rs`), and saved layouts and
      `session/windows.enc` once they exist. Built on 2026-12-12 (M6
      task 1C): `settings_jsonc`, `settings_yaml`, `settings_toml`,
      `helper_stdout` and `attachment`
      ([testing-and-automation.md](docs/testing-and-automation.md#8-fuzzing)
      has what each asserts and its first runs); `attachment` asserts
      that a strip keeps the type for images only, until
      [Q255](docs/open-questions.md#for-the-user) is answered.

- [ ] The dock resize keys
      ([ui-and-keyboard.md](docs/ui-and-keyboard.md#default-keymap)):
      the design binds `space d <` and `space d >` (the focused side
      dock narrower and wider by 2 em) and `space d -` and `space d +`
      (the bottom dock by 1 line) to `workspace::ResizeDock`, but
      `kyubi-ui`'s `keymap.rs` has no row for them, so the action is
      reached only through `kyubi-ctl do` (found by the drift test,
      2026-12-13). From inside a dock with no split on the axis,
      `ctrl-w <`, `>`, `-` and `+` resize the dock already (the core's
      `resize_toward`); what is missing is the design's keys, which also
      reach the most recent side dock from the centre. Done when the
      vim-like preset binds the four keys, the `standard` preset reaches
      the action through the palette or a chord, a view test resizes a
      dock through them, and the drift test's exception for
      `workspace::ResizeDock` is gone.

- [ ] Keep the input of a fuzz crash
      ([testing-and-automation.md](docs/testing-and-automation.md#8-fuzzing)).
      On Windows a panicking target ends through Rust's abort, a
      fail-fast (`0xc0000409`) that libFuzzer's crash handler never
      sees, so no input lands in `fuzz/artifacts/` (seen 2026-12-12,
      when the `attachment` target's first failure had to be captured by
      a temporary edit that wrote the input to a file). And `fuzz.yml`
      uploads nothing, so a crash on CI leaves only its log. Done when a
      crash on either leaves its input where a person can fetch it (for
      instance an `actions/upload-artifact` step on failure, pinned by
      SHA, and on Windows a panic hook in each target that writes the
      input before the abort), checked by a planted panic.

- [ ] The end-to-end harness
      ([testing-and-automation.md](docs/testing-and-automation.md#end-to-end-matrix-tests)).
      Built (M2 to M4): `just e2e-setup`, `just e2e`, `just e2e-up` and
      `just e2e-down` on Windows, with tuwunel v2.1.0, tor and chutney
      in the `kyubi-harness` WSL distribution; the mock, real, gui, leak
      and tor tiers, whose `RAN` lines name the tests that passed; peers
      that register through the token stage (Q91, for tuwunel); the
      default scenario with two kyubi accounts, a space and its child
      room. The run of 2026-12-02 gave mock 15, real 10 (6 before M5's
      E2EE tests), gui 1, leak 6 and tor 2. In CI since 2026-12-02, and
      green on master `d6af243` (run 47752327392, 2026-12-07): `e2e` on
      Linux ran mock (15 tests), real (28) and leak, `gui-linux` ran the
      gui tier's three tests under Xvfb (Q100, answered that day) and
      `gui-windows` the same on Windows; CI skips the tor tier
      (`no-tor-runtime`, the item "The tor tier in CI"). Left:
      continuwuity (Q7, Q91); the E2EE scenarios beyond the three T1a
      ones built in M5 (Done below): their T0 level, their steps through
      named actions (T1b), key rotation, device names and the key
      pool's; the T2 tier and the parts of T3 that are left. Done when
      `just e2e` runs on Windows and in Linux CI with those tiers. Built
      2026-12-13 (M6 12C): the scenarios are files,
      `e2e/scenarios/default.toml` (the seeder's old default, room for
      room) and `rooms.toml` (the direct rooms `chat` and `note`, the
      encrypted room `secrets`, `history` with 500 messages and the
      pending invite `invitation`), read and seeded by
      `kyubi_e2e_peer::scenario`; JUnit for every nextest tier
      (`.config/nextest.toml`'s `e2e` profile, copied to
      `target/e2e/junit/<tier>.xml`, uploaded by ci.yml's `e2e` and
      `gui-linux` jobs); and the T1a tests
      `scenarios::fixture_load_seeds_the_rooms_scenario_beside_the_running_one`
      and `scenarios::the_peer_store_keeps_one_device_between_calls`,
      the peer store's run. A local run on Windows of the real tier's
      tests (built with `-p kyubi-e2e`, the scenario seeded from
      `default.toml` in 2 s) passed all 32 on 2026-12-13; the JUnit
      upload and the Linux run of the new tests wait on the next CI run.
      Built 2026-12-13 (M6 14C), E2EE scenarios
      ([testing-and-automation.md](docs/testing-and-automation.md#e2ee-scenarios)):
      key rotation at T0, where
      `e2ee_mock::a_member_who_leaves_ends_the_rooms_megolm_session` and
      `..._is_banned_...` run kyubi's actor on its own constructor (Q99)
      against the encryption mocks. Both passed locally on Windows that
      day, and the leave test fails with the member left joined. Key
      rotation at T1a,
      `e2ee::a_member_who_leaves_starts_a_new_session_for_the_next_message`
      and `..._is_banned_...`, passed in CI run 49177029602 (Linux,
      2026-12-13), as did the T0 pair on Linux and Windows. Verification
      through the panel's named actions at T1b,
      `gui::verification_with_a_peer_user_runs_through_the_panels_named_actions`,
      with `kyubi-ctl peer peer-a verify chat` as the peer: its first CI
      run stopped at a wrong action name (`members::RequestVerification`
      is the registered one), after the members view had shown the
      peer's identity. In the second (49180963690), one gui job went
      through matching emoji to `sas_done` and then waited in vain for
      the request's `done`. On the other the flow was cancelled after
      `verification::StartSas`, and the snapshot does not say by which
      side. The test now ends at `sas_done`, as the T1a tests do. A
      cancelled flow fails it at once, with the peer call's answer. In
      the third run (49183117027) it passed on Linux. On Windows the
      peer call's process overflowed its stack, and the test returned at
      once there until 2026-12-14 (M6 17A), when `kyubi-ctl` began
      running each peer call on an 8 MiB thread and the gate went; it
      then passed in both gui jobs of CI run 49207666917 (`gui-linux`
      job 151379741204, `gui-windows` job 151379741140 and its rerun
      151385646503). Device names need nothing more here: the password
      steps passed at T1a and T1b in M6 11C, and the OAuth steps wait on
      an OAuth login
      ([Q12](docs/open-questions.md#settled-by-a-test-or-prototype)).
      Still left of the E2EE scenarios: the T0 level of verification,
      backup and recovery, MSC4268 and the key pool. Also left is the
      key pool's check that a pooled attempt sends nothing from A
      (backup fetch, key request): an ask that A answers with "not held"
      (`key_pool::decrypt_for`) shows nothing a test can wait for, and
      the fetch it must not make needs an active backup on A and a
      recorder in front of A's homeserver. Done for that part when a
      test sees the ask answered and A's recorded requests hold no
      `/room_keys/keys` and no `m.room_key_request`. The key pool's
      quote and read-receipt steps are untested.

- [ ] The network-leak harness beyond its in-process tier
      ([testing-and-automation.md](docs/testing-and-automation.md#11-the-network-leak-harness)).
      Built 2026-12-14 (M6 T6), with the design in
      testing-and-automation.md: the OS-level tier (`just leak-test
      --os`; `e2e/harness/leak-os.sh` on Linux, `leak-os-windows.ps1`
      on Windows; Q90, answered 2026-12-02), in which leak.rs judges
      each probe's `strace` record or Filtering Platform events and two
      canaries must fail that verdict, run in CI's trial jobs
      `leak-os-linux` and `leak-os-windows`, which `gate` does not need
      yet (the owner decides when they join it); and the refused
      `https` to `http` redirect under the hostile environment, for
      `direct` on Linux, in `just leak-test` and the `leak` tier of
      `just e2e`, through `scripts/leak-tls-front.py`.

      First CI run, 49186311671 (`ci/t13c-leak`, 2026-12-14). In
      `leak-os-linux` all 6 clean runs passed and the injected run
      failed; strace caught it too (a loopback port the run does not
      allow). tcpdump on `dummy0` captured 0 packets during the clean
      runs and 9 during the canaries. Both canaries failed the verdict:
      the external one on a non-loopback connection to port 80, the
      lookup one on port 53 and on glibc's `AF_UNIX` connection to
      `/var/run/nscd/socket`, which it tries first. In `leak-os-windows`
      all 5 clean runs passed. The Filtering Platform events caught the
      injected run's loopback connection and the external canary. The
      downgrade run passed in `leak-os-linux` and in the `leak` tier of
      `e2e`. No leak was found. The `real` tier of that run picked up
      the canaries, which refuse to run outside the tier, so it failed;
      it no longer selects `leak::` tests.

      Left: the downgrade run under Tor and on Windows (a Tor client
      trusts only the bundled roots, and Windows's platform verifier
      reads only the system store, so the harness's throwaway CA
      reaches neither without a test hook in `kyubi-net`'s constructor,
      the test-CA design D19 did not take); the `proxy` policy once its
      route is wired; and the two whole-process runs (a dev build
      idling on a seeded data root, and an automation build driven
      through every inventoried path), which need a seeded root with a
      `tor-external` account pointed at a recorder running as its own
      process, a display and a D-Bus session inside the namespace, and
      an `AF_UNIX` allowlist for them. Neither the seeder nor
      `kyubi-ctl` can seed a `tor-external` account yet (2026-12-14). Done when each runs from
      `just leak-test` and `just e2e`.

- [ ] Build paths in a release binary. A release build embeds the
      absolute paths of its sources (panic locations and line tables):
      the cargo registry under the building user's cargo home and the
      checkout. Found 2026-12-14 in the local `just release-check` run:
      the local `kyubi.exe` holds the local user's home path about a
      thousand times, and the CI-built automation binary
      `just ctl-fetch` installed holds the runner's (`runneradmin`,
      `D:\a\kyubi\kyubi`). Release artifacts are built in CI, so a
      shipped binary names no person, but a binary a user builds and
      shares names them, and the paths make builds differ by machine.
      Proposed, not decided: pass `--remap-path-prefix` for the cargo
      home and the checkout in the release build (stable rustc;
      `-Z trim-paths` is unstable), and have `release-check` scan for
      the builder's home path. Done when a decision is recorded and, if
      taken, the release check fails on a binary holding the builder's
      home path.

- [ ] kyubi's single-instance lock on `<data>` (from "The automation
      endpoint and `kyubi-ctl`", now under Done).
      [accounts-and-crypto.md](docs/accounts-and-crypto.md#store-configuration-with-many-accounts)
      has kyubi take a single-instance lock on `<data>` at startup, so
      two processes never sync one account, and `kyubi-ctl` is to judge
      an instance alive from it
      ([testing-and-automation.md](docs/testing-and-automation.md#shape),
      Liveness). The lock is neither designed nor built (no code takes
      it, 2026-12-12), so the bare scan counts an instance alive when
      its endpoint answers `hello`
      ([verification.md §35](docs/verification.md#35-kyubi-ctls-decisions)).
      `keys.enc` does without it (D392): its writers hold a lock of
      their own. The registry `accounts.enc` does not: a second process
      writes it from the copy it read at its start. Done when kyubi
      takes the lock, a test shows a second process on the same `<data>`
      refused, and `kyubi-ctl`'s liveness reads the lock.

- [ ] verify-heavy's Windows workaround rests on a private cargo
      variable. `just verify-heavy` sets
      `__CARGO_TEMPORARY_BUILD_DIR_NEW_LAYOUT_OPT_OUT=1` on Windows
      (Done below, "verify-heavy on Windows"), which cargo's source
      calls a "Temporary opt out that is not part of the public
      interface"; it is known to hold for cargo 1.100 only, and a Rust
      bump checks it again
      ([verus.md, Pins](docs/implementation/verus.md#pins)). Verus's
      driver on upstream `main` still adds a second `--edition` behind
      an argument file (read 2026-12-13), and the report in
      [verus.md](docs/implementation/verus.md#the-rustc-argument-file-on-windows-2026-12-13)
      is not filed. The owner decides whether to file it, and whether
      the recipe may keep depending on the variable, which would take a
      D-record. Done when a pinned Verus release reads the argument file
      and the recipe drops the variable, or when a D-record accepts it.

- [ ] Find why `leak::direct_account_ignores_the_hostile_environment`
      failed once on Windows. Run 48982864250 (`ci/answers-d80`, a
      documentation-only change, 2026-12-12) failed it in 17.2 seconds
      with "0 of 1 logins completed ... login: the client could not be
      built" (`kyubi_matrix::account`'s client-build error), and the
      rerun of the failed job passed. The cause is not known: the
      `direct` client's build may have timed out against the mock server
      under load, or the hostile proxy variables may have reached the
      build. Done when the cause is found and fixed, or the test has run
      green on Windows at least 20 times in a row with the failure
      explained.

- [ ] `gui::two_accounts_send_read_and_pool_keys_in_their_own_panels`
      failed once on Windows at "vault removed from team" (2026-12-13).
      In the same run 49177882196, first attempt, the `gui-windows` job
      (151283526926) timed out after the step's 60 s; its last snapshot
      shows the space browser's edit closed and its list paged to the
      end with `vault` still a child. The rerun of the failed job
      (151290045863) passed. Whether the remove failed or the browser's
      reload read a hierarchy from before the removal is not known: the
      snapshot does not carry the status line. The change under test
      touches no space path. Seen again on 2026-12-14: CI run
      49207666917 (`ci/t17a-t1b`), first attempt, `gui-windows` job
      151379741140 failed the test at the same step (the test ran 155 s,
      as long as its passing runs); that change touches no space path
      either, and the rerun of the job (151385646503) passed. A third
      failure, at another step, on 2026-12-14: master's push run
      49254966064 (c08a4849, 17D's gpui-pre-windows profile change)
      failed the test in `gui-windows` at gui.rs:280, the 15 s wait for
      `kyubi.panel.timeline.2.composer`, which the dump taken right
      after the timeout lists. 17D's own CI run (49250167915) and the
      next master run (49267692111, e45d51b7, the same app code) passed
      `gui-windows`. So the composer appeared at or just past 15 s; why
      it took that long is not known. Done when the cause is found and
      fixed, or the step has passed 20 Windows runs in a row with the
      failure explained.

      Two more sightings on 2026-12-14 (M6 task 20C), one at each step.
      Run 49373059800 (`ci/t19d`, tip 78650712), first attempt, job
      151950833986: gui.rs:280 again after 34 s, the 15 s wait for
      `kyubi.panel.timeline.2.composer` matched 0 while the listing
      (`a11y find *`) taken right after held that ID and
      `kyubi.panel.timeline.3.composer` both. So the composer was in the
      OS tree at the end of the wait, and the selector's find and the
      listing disagreed about it; whether every poll answered 0 or one
      poll took most of the wait the message did not say. Master's push
      run 49370416528 (d085d1ed, a `kyubi-core`-only change no shell code
      calls), job 151941394868: "vault removed from team" after 162 s,
      the snapshot as in the first sighting (edit closed, paged to the
      end, `vault` a child and selected). Neither job uploads the app's
      log outline, and no dump was kept. What is known, read 2026-12-14:

      - *The composer step.* `kyubi-ctl a11y find` (`a11y.rs`, `os_tree`)
        waits until xa11y counts `MIN_FILLED` (5) elements. The filled
        tree's listing shows five native frame elements with IDs
        (`TitleBar`, `SystemMenuBar`, `Minimize-Restore`,
        `Maximize-Restore`, `Close`); that a tree holding GPUI's root
        alone (Q87) shows them too, and so passes the gate, is
        inferred, not seen. It would explain a first poll that answers
        0, not fifteen seconds of them: gpui-pre-windows 0.3.14 never
        calls GPUI's deactivation callback (`window.rs`, `a11y_init`),
        so once the first `kyubi-ctl` process has activated the tree it
        stays built for the later ones. As read in xa11y 0.16.2
        (`query_plan.rs`, `plan_query`; `uia.rs`, `uia_query_plan`),
        the gate's count takes the projected walk, while both the
        selector's `find` and the `*` listing ask for elements and take
        the full walk, which reads every element's patterns and drops an
        element and its subtree that UIA reports unavailable mid-walk
        (`live_snapshot`). So the two finds walked alike, and why the
        selector's polls missed what the listing then found is not
        known.
      - *The removal step.* Two readings fit the snapshot. The removal
        goes through account 2, and `space_edits::edit` refuses it
        (`NotAChild`, no request) while account 2's own state lacks the
        `m.space.child` event its addition a few seconds earlier made;
        a refused edit closes the dialog and does not reload the
        browser. Or the removal succeeded and the reload read a stale
        hierarchy: tuwunel v2.1.0 caches each space's summary
        (`service/rooms/spaces/local.rs`, `cache_put` after reading the
        children), evicting it when a state event is appended
        (`rooms/state/mod.rs`), so a summary computed across the
        removal can be put back after the eviction and outlive it.

      Since this change the test says more on a failure: the composer
      wait gives each poll's count and duration and asks the selector
      once more after the listing, and the removal step gives the log
      outline's `account.space_*` and `account.hierarchy_*` names since
      the press (a reload, `account.hierarchy_paged`, follows only a
      removal that succeeded). Seen again at the removal step on
      2026-12-14: master's push run 49385907652 (af601d94, documentation
      only), "vault removed from team" after 167 s, without these
      diagnostics. With them, `gui-windows` passed in runs 49391250747
      (`ci/t20c-1`, tip 7d9030fa, both attempts), 49392957721
      (`ci/t20c-2`, tip df0b59f2), 49399083282 (`ci/t20c-3`) and
      49409797557 (`ci/t20c-4`). Left: the next sighting's figures, the
      cause, and its fix.

- [ ] The navigator's selection when its list reorders.
      `gui::verification_with_a_peer_user_runs_through_the_panels_named_actions`
      failed on `gui-windows` in run 49392378059 (`ci/t20a`, tip
      edde65d5, first attempt, 2026-12-14) at "account 1's chat": the
      last snapshot holds one timeline panel, on `secrets`, and the
      navigator lists `invitation`, `history`, `secrets` and `chat`,
      with `secrets` selected. The test had seen `chat` selected and
      then acted `navigator::Open` in a second call. The navigator's
      selection is a place in its list (`Workspace::nav.selection`), not
      a room, and `navigator::Open` opens the room at that place
      (`open_selected_room`), so a room list that reorders between the
      two calls opens another room. A user can meet the same: `j` onto a
      room, a message in another room reorders the list, and `enter`
      opens that other room. Since 2026-12-14 (M6 task 20C) the GUI
      tier's `open_room` closes a timeline panel of another room that an
      open adds and selects and opens again, `open_general` goes through
      it, and `select_in_navigator` moves up as well as down, since a
      move stops at the list's ends; that fixes the tests, not the app.
      The design does not say whether the selection follows its room
      when the list reorders
      ([ui-and-keyboard.md](docs/ui-and-keyboard.md), Navigator; NV-1 to
      NV-5 cover moves only), where the members view's selection stays
      on its member (MB-8). A rule that keeps the selection on its room,
      and says where it goes when the room leaves the list, decides over
      plain data and belongs in `kyubi-core` (D15): it waits on
      [Q322](docs/open-questions.md#for-the-user) and then a specifier.
      Done when the design says which, and the navigator does it.

- [ ] Move both lockfiles off yanked versions. `serde`, `serde_core`
      and `serde_derive` 1.0.229 and `pin-project-lite` 0.2.18 are
      yanked in `Cargo.lock` and `tor/Cargo.lock` (2026-12-18);
      cargo-deny only warns. *Intended outcome:* `cargo update -p` to
      the next non-yanked release of each (serde 1.0.230, published
      2026-12-08), past the publish-age cooldown. *Done when* `cargo
      deny check advisories` reports no yanked crate in either
      workspace.

- [ ] Replace `widestring` with the standard library in
      `kyubi-automation`. Kyubi makes one call to it
      (`U16CString::from_str` for an SDDL string,
      `crates/kyubi-automation/src/lib.rs`), which brings a crate of
      13,843 lines with 205 unsafe sites and one owner (Watch, last
      release 2025-10-09). *Intended outcome:* the NUL-terminated UTF-16
      buffer built with `str::encode_utf16` and a pushed `0`, and the
      dependency dropped. *Done when* no kyubi manifest declares
      `widestring` and `kyubi-automation`'s tests pass on Windows CI.

- [ ] Compute blurhashes with kyubi's own code before `blurhash` is ever
      called. `blurhash` 0.2.3 is declared in `kyubi-media` but not yet
      used (`use blurhash as _;`), and has had no release since
      2024-07-23 (Review: stale). *Intended outcome:* the encoding split
      by D15: the component counts, the quantisation of the DC and AC
      values to integers and the base83 text in `kyubi-core`, verified
      over integers; the floating-point DCT over the processed pixels in
      `kyubi-media` under EX-1, with property tests against the
      reference algorithm. *Done when* the core function is verified
      with an `ensures` that the output has the length and alphabet its
      component counts fix and decodes back to the quantised values, the
      shell matches the reference on a test corpus, and `blurhash` is no
      longer declared.

- [ ] Replace `img-parts` with kyubi's own PNG and WebP chunk walks, as
      a verified island
      ([verification.md](docs/verification.md#verified-islands)).
      `img-parts` 0.4.2 (one owner, 2,815 lines, Watch) lists the chunks
      of every PNG and WebP image kyubi strips before sending, beside
      kyubi's own JPEG and GIF walks; a chunk it misreads is metadata
      that leaves the machine. *Intended outcome:* PNG and RIFF/WebP
      walks (with the chunks inside `ANMF` frames) over bytes inside
      `kyubi-media`'s island, using Vest's combinators as a technique
      source or as a dependency if a D-record allows it
      ([research](docs/research/2026-12-18-verified-rust-crates.md));
      kyubi's JPEG and GIF walks may move into the same island.
      *Done when* the walks are verified with `ensures` that the listed
      parts cover the input exactly once in order or the walk refuses,
      the pipeline tests pass, and no manifest declares `img-parts`.

- [ ] Decide whether kyubi's own EXIF and video-metadata reading
      replaces `kamadak-exif` and `nom-exif`. Both have one owner and
      read every file kyubi strips (Watch: `kamadak-exif` 6,112 lines;
      `nom-exif` 15,519 lines, medium, and it brings the unmaintained
      `chrono`). `kamadak-exif` is the re-parser D51 and D52 chose, so
      replacing it needs a superseding D-record. *Intended outcome:* a
      measured answer: which tags and boxes kyubi reads from each, and
      whether a verified TIFF/IFD walk and an ISO-BMFF box walk in the
      island of the item above cover them. *Done when* the answer is
      recorded with a D-record, and either the walks replace the crates
      or each crate has kyubi's own `cargo vet certify`.

- [ ] Audit the keyring crates before a public release. `keyring-core`
      and its three store crates (`apple-native-keyring-store`,
      `windows-native-keyring-store`,
      `zbus-secret-service-keyring-store`) each have one owner and hold
      the store keys ([D14](docs/architecture.md#decision-records));
      together they are about 6,600 lines with 21 unsafe sites (Watch).
      They are thin OS bindings, so the rule keeps them rather than
      replacing them. *Intended outcome:* kyubi's own review of each
      locked version, recorded with `cargo vet certify`. *Done when* the
      four are certified in a committed cargo-vet store (the last item
      below) and each bump re-certifies by `cargo vet diff`.

- [ ] Certify the stale interface crates kyubi keeps. `secrecy` (286
      lines), `tower-layer` (596), `tower-service` (377), `eyeball`
      (1,464) and `raw-window-handle` (1,848, already covered by an
      import) are in Review for age alone; each is a type or trait that
      reqwest, matrix-sdk or GPUI requires or a tiny wrapper, so the
      rule keeps them. *Intended outcome:* each read and certified.
      *Done when* each locked version passes `cargo vet` from kyubi's
      store or an import.

- [ ] Deal with the unmaintained transitive crates. Ten carry RustSec
      `unmaintained` advisories that `just deny` does not report
      (cargo-deny's default `unmaintained = "workspace"`): `rustybuzz`
      and `ttf-parser` (GPUI's text stack), `instant` and
      `rustls-pemfile` (gpui-component), `zvariant`, `zvariant_derive`
      and `zbus_names` (zbus 5), `chrono` (GPUI, matrix-sdk,
      `nom-exif`), `paste` (GPUI, `image`, `lofty`, arti) and
      `humantime` (arti). *Intended outcome:* each tracked through its
      parent (an upstream issue, or a parent bump that drops it), and
      `deny.toml` set to `unmaintained = "all"` with a dated `ignore`
      entry per advisory ([Q363](docs/open-questions.md#for-the-user)).
      *Done when* each has a recorded route out and `just deny` passes
      with the setting.

- [ ] Judge the crates deep in the tree one by one
      ([D842](docs/architecture.md#decision-records)). *Problem:* the
      audit of 2026-12-18 sorted every locked crate by numbers, but the
      crates in Review that others bring in, about 200, were not judged.
      *Intended outcome:* first those that read another party's bytes,
      network data or keys, found by reading who calls them (names that
      suggest it, not checked: `fdeflate`, `date_header`, `js_int`,
      `growable-bloom-filter` and `simdutf8` in the root graph,
      `hostname-validator` in `tor/`). Each gets a verdict with its
      reason: keep, reach the parent, or replace with verified code.
      *Done when* a new dated research record holds a verdict for each
      crate that reads such data, and each replacement or upstream
      change is an item of its own.

- [ ] Sort the GPUI crates again. *Problem:* the audit of 2026-12-18 saw
      `gpui-pre` 0.3.14 and `gpui-component` 0.11.0, and kyubi has used
      `gpui` 0.3.0 and `gpui-component` 1.0.0 since 2026-12-21
      ([D137](docs/architecture.md#decision-records)).
      *Intended outcome:* the same signals for GPUI's crates and all
      they bring along, unsafe and C code included, FreeType on Linux
      above all. *Done when* a new dated research record holds them and
      [dependencies.md](docs/dependencies.md#the-audit-of-2026-12-18)
      names what changed.

- [ ] Commit a cargo-vet store for both workspaces. Neither has a
      `supply-chain/` directory; the audit ran cargo-vet 0.10.3 in a
      scratch copy with the nine audit sets of its registry, which cover
      169 root and 94 `tor/` packages fully. *Intended outcome:*
      `supply-chain/` (root) and `tor/supply-chain/` with those imports,
      exemptions for the rest, and a CI step running `cargo vet
      --locked`. *Done when* the step passes on CI and the items above
      record their certifications there.

- [ ] Test the strip of metadata inside a WebP animation frame (the D90
      review of the Kani branch, 2026-12-19). No test builds an `ANMF`
      frame whose data holds a chunk the core drops:
      `tests/corpus/animated.webp` has its EXIF and XMP at the top
      level, the Kani frame harness checks the spans but not the
      verdicts, and the `attachment` fuzz target checks only for panics
      and the type. A strip that kept an inner `EXIF` would pass every
      check, since the re-parse uses the same walk
      ([verification.md](docs/verification.md) states that the shell
      writes exactly the parts `kept_places` names). Intended outcome: a
      `kyubi-media` test over a hand-built animated WebP whose frame
      holds `VP8 `, an odd-sized `EXIF` and `XMP `, asserting that
      `examine` reports the metadata, that the stripped file lacks the
      seeded bytes, and that the frame's data is its header plus the
      kept chunk exactly. Done when the test passes on CI.

- [ ] Mock servers dropped in a fresh poll. An async test that drops a
      `MatrixMockServer` when tokio's budget for the current poll is
      used up spins for ever ([check-ledger.md](docs/check-ledger.md),
      2026-12-22 and 2026-12-23). Three tests did and are mended; the 40
      or so other files of `kyubi-matrix` tests that start one are not
      looked at. The helper is `tests/mock_server.rs` (2026-12-23),
      which `notify`, `mark_read` and `downloads` use: a server dropped
      on a thread of its own. Remaining: the other files. Done when no
      test drops a mock server by itself and a loop of the suite shows
      no hang.

## Feature modules

The module path is built (2026-12-03): `kyubi-feature-api` (trait, gate,
registries, flag macro, widget-kit trait), the freeze in
`crates/kyubi/src/features.rs`, server and room facts and services in
`kyubi-matrix`, and the gate's evaluation and wiring in
`kyubi-ui/src/features.rs`
([features-and-mscs.md](docs/features-and-mscs.md#the-featuremodule-trait)).
What is left:

- [ ] A capability at its spec default reads as not advertised.
      `kyubi_matrix::account::facts::server_facts` reads the keys a
      module's gate names from ruma's `Capabilities` serialized again,
      and ruma leaves a capability out when it has its default value
      (`m.change_password` with `enabled: true`: `skip_serializing_if =
      "ChangePasswordCapability::is_default"`, ruma-client-api 0.26.0
      `src/discovery/get_capabilities.rs` L83-L88 and L330, read
      2026-12-07). A gate that names such a capability would see it
      missing where the server allows it. No module of this release names
      a capability, so nothing is gated wrongly yet; found by the timer
      test of 2026-12-07 (`facts.rs`), which pins the current reading.
      Done when every named key reads as the server answered it,
      `m.change_password` at `true` included, with a test.

- [ ] A timeline rebuilt for a new claim set keeps its place: restore
      the scroll anchor by event ID once the timeline panel has its
      `ListState`, and measure what a rebuild costs
      ([Q47](docs/open-questions.md#settled-by-a-test-or-prototype)).
      The rebuild itself is built (`OpenTimeline` with a new
      `TimelineClaims`; rows get new keys). A rebuild is the common
      path, not a rare one: a room's timeline opens before its room
      facts arrive, with no module active, so in a room where any module
      is active every open builds and paginates twice. The panel's reply
      target and pending confirmation survive a rebuild and name keys of
      the old timeline (a source panel keeps the source it took, since
      2026-12-13), so a pending reply then fails with `NoSuchRow`.
      Whether a gate change means a rebuild is the core's since
      2026-12-05 (`kyubi_core::timeline::rebuild_due`, EF-11): only when
      terms 2 and 3 of the filter would answer differently for some
      event. With the modules of this release that is never, since the
      only item types a module declares are the poll start's, which the
      fallback admits anyway, so a room with `polls` active is built
      once (`kyubi-feature-api`'s test
      `a_timeline_is_rebuilt_only_when_its_filter_would_answer_differently`).
      A module that claims a state type, or a type on the protocol deny
      table, still rebuilds. Since 2026-12-07 the panel has its
      `ListState` (`kyubi-ui`'s `workspace/timeline_list.rs`), and every
      reset drops its scroll anchor: a rebuild, and also opening a room
      whose timeline is already open, which has the actor send its rows
      again as a reset, scroll the panel to its end, and a selection
      kept by key may then stand off screen. Done when the selected
      event is still selected after such a rebuild and the panel's other
      row references follow it, with tests.

      *Built, 2026-12-13 (M6 task 14B), tested by tests CI runs and not
      yet run locally:* for each live-timeline row of an event, the
      actor's forwarding task asks the account's key interner which key
      the event's row had before (`Keys::carry`), and sends the pairs
      with the batch (`AccountEvent::Timeline`'s `carried`). The interner
      pairs by event, whatever made the key change: a rebuild, an SDK
      reset within one timeline, or a closed timeline opened again.
      Before the core is asked about the batch, each panel of the
      timeline moves its selection, reply target, waiting confirmation
      and send and revealed spoilers to the new keys, and so do a source
      panel's row (which then reads the live row again rather than the
      source it took) and an open report dialog's row (`timeline_list.rs`,
      `source.rs`, `reporting.rs`). `selection_after` reads the old
      list's keys through the same pairs. A batch that replaces the list
      (EF-10) on a panel scrolled away from its tail puts the list back
      at the row of the event that stood at the top of its view, as far
      into it; a list that followed its tail keeps following. Tests:
      `view_tests/rebuild.rs` and `Keys::carry`'s unit test in `rows.rs`.
      They model a rebuild whose first batch holds every row of the old
      timeline, and a reset that sends a timeline's rows again under the
      same keys. What the actor's first batch after a rebuild holds is
      measured since 2026-12-14 (M6 task 19C,
      [Q47](docs/open-questions.md#settled-by-a-test-or-prototype),
      `kyubi-matrix`'s
      `actor_timelines::a_rebuilt_timeline_reads_the_store_and_asks_the_homeserver_nothing`):
      in every local run the room's last chunk alone (the 20 synced
      events), then 30 more rows from the event-cache store by the fill,
      with no `/messages` request; as read in the source, the shrink
      that leaves the last chunk is a background task's and can lose
      the race, and then the first batch holds every event the cache
      held. So the case below, an event missing from the first batch, is
      the common one for any panel scrolled further back: the event
      arrives only when later pages reach it, read from the store, and
      nothing pages back to it by itself.

      As built, when that first batch lacks an event (the rebuilt
      timeline may start with fewer rows, and its first-screen fill adds
      more in later batches): a selected event moves by TL-9 to the
      nearest row of the old list that the new rows hold, another event,
      and does not come back when its own row arrives; a list whose top
      event is missing is left at its end; the reply target, a waiting
      confirmation or send, the spoilers, a source panel's row and a
      report dialog's row keep their old keys and move when their
      event's row arrives with its pair. Before this change the
      selection lapsed (TL-10). What is left:
      - a feature module's send held for its confirmation
        (`PendingSend::Module`) keeps its row inside the module's
        closure, which the shell cannot move; after a rebuild it names
        the old row.
      - where the list stands and what is selected when an event is
        missing from the rebuilt rows: the item for the verus-specifier
        below.

- [ ] Where a timeline panel's list stands, and what it selects, after a
      batch that replaces its rows, for the verus-specifier (found
      2026-12-13, M6 task 14B). A batch that replaces the list (EF-10)
      drops its scroll position, and after a rebuild the first batch may
      lack events the old rows held, which later batches bring (the
      first-screen fill). Today the shell decides the placement itself
      over plain data: it reads whether the list followed its tail and
      the key at the top of its view, and puts the list back at the row
      with that key (through the actor's pairs) when the new rows hold
      one, and otherwise leaves it at its end. The selection is the
      core's `selection_after` over the old keys read through the pairs,
      so a selected event not yet arrived moves to a neighbour for good.
      Wanted: one core function that owns the whole placement, the case
      found by key and the tail test included. Inputs: the keys the list
      held, read through the pairs; the rows after the batch
      (`ListRow`); the key at the top of the view and the offset into
      it; whether the list followed its tail; the selected key. Readings
      to choose between for an event not yet arrived (none built): wait
      for it (and until when: the fill's end, a user move), the nearest
      row that stood after it and is left, else before, as TL-9 does,
      the selected row, or the end; and the same for a selection whose
      event a later batch brings back. Done when a core function answers
      both, with meaningful `ensures`, and `timeline_list.rs` calls it.

- [ ] The rest of the module UI. *Built, 2026-12-13 (M6 task 11A),
      tested by tests CI runs and not yet run locally:* the settings
      editor's "Experimental" group and its "takes effect at the
      account's next start" note, from `FeatureModule::start_settings`
      (threads lists its flag and `threads.subscriptions`), with
      `settings_editor`'s `module_settings_are_grouped_and_noted`
      ([Settings contributions](docs/features-and-mscs.md#settings-contributions));
      the Features view (`features::Open`, `space o f`) of account by
      module with the account-level `GateReason` and each service's last
      `AccountEvent::ServiceStatus` word, in the snapshot as protocol
      19's `features` model, with `features::tests`'
      `feature_lines_follow_the_resolution_and_service_statuses` and the
      view test `view_tests::features`; which-key group names and key
      contexts in fragments
      ([Feature-module bindings](docs/ui-and-keyboard.md#feature-module-bindings);
      their startup check is the item below). Not yet confirmed: the
      a11y tier's contract check of the Features view (the a11y test
      opens the other views by action), and the editor's "Experimental"
      group in a live session, since no module this build links is
      `Experimental` (threads, pins, reporting and spaces are `Spec`,
      polls `Accepted`). *Built, 2026-12-13 (M6 task
      12A), tested by tests CI runs and not yet run locally:* view
      source as a panel of its own (`source.rs`, view `source`, key
      context `EventSource`, protocol 22's `source` model), with
      `view_tests::source`'s `the_source_opens_in_a_panel_of_its_own`;
      the fallback's non-plain `m.text` through 11B's sanitizer and
      parse cache, spoilers masked, with `rich_rows`'
      `the_fallback_shows_what_the_sanitizer_keeps`, `features::tests`'
      `fallback_rows_say_what_the_table_says` and `view_tests::source`'s
      `a_fallback_row_s_formatted_text_is_sanitized`; a module row's
      text in the timeline and thread panels' snapshots
      (`RowSnap::text`: the renderer's label, or what the fallback
      shows), with `features::tests`'
      `the_renderer_is_chosen_through_the_core`; and another module's
      actions on a space browser where their `when` predicate matches
      its key context (the spaces module's own have been there since
      2026-12-04), with `space_browser::tests`'
      `a_browser_takes_the_actions_meant_for_it`. Readings the owner has
      not confirmed, built in: every non-plain representation is read as
      HTML whatever its `mimetype`; a module with a room predicate is
      installed on a browser by its account-level resolution, with no
      room in its `ActionCx`; a source panel shows what it took when it
      opened once the timeline no longer holds the row, and forgets it
      when the account is removed; `g c` on a timeline copies the
      selected row's source without opening the panel. The three choices
      behind the first three are the verus-specifier's item below.
      *Built, 2026-12-14 (M6 task 19D):* a source longer than its panel
      scrolls by key, `source::ScrollDown` and `ScrollUp` (`j`/`down`,
      `k`/`up`) a line and `source::ScrollToTop` and `ScrollToBottom`
      (`g g`/`home`, `shift-g`/`end`) to its start and end, each panel
      with a scroll position of its own, refused off a source panel,
      with `view_tests::module_ui`'s `a_long_source_scrolls_by_key`; the
      paging keys are not bound there, since what a page is waits on
      [Q272](docs/open-questions.md#for-the-user) on the timeline;
      `timeline::ToggleSpoilers` (`g h`) on a timeline panel reveals a
      fallback row's spoilers, as the sanitizer's text in the clear,
      where the core's choice for the room shows a non-plain `m.text`
      representation, and masks them again, the snapshot's
      `rich.spoilers` saying which, with
      `a_fallback_row_s_spoilers_are_revealed_and_masked_again`; and a
      thread panel has a fallback row's formatted text parsed when it
      draws the row, and the parse measures the row again in every
      thread panel that holds it as well as in the timeline panels, with
      `a_thread_panel_has_a_fallback_row_parsed`. The reveal rests on
      the first reading above, which it does not widen: it shows what
      the masking already parsed. Left: the fallback's formatting and
      links (it draws the sanitizer's text; following a link from an
      unknown event is excluded by design); a thread panel reveals no
      spoiler, as it reveals none of a message's; a row a module's
      renderer draws, which the fallback stands in for after a failed
      parse, offers no reveal, since only drawing it finds the failure.
      *Live `kyubi-ctl` session, 2026-12-14 (M6 task 19D)*, on a local
      `just automation-build` of this change, against `just e2e-up`'s
      `default` scenario on Windows, with `kyubi-a` logged in:
      `features::Open` showed the `features` model with five rows for
      `acct:1` (pins, reporting, spaces and threads active by `spec`,
      polls by `unstable`), no status words yet, and a grid of five rows
      in the panel's tree; `workspace::OpenSettings` showed the
      `settings` model with `next_start` set on `features.threads` and
      `threads.subscriptions` alone; after `peer-a` sent a message to
      `general`, `timeline::SelectNewestRow` and `timeline::ViewSource`
      opened `panel:source`, whose `source` model named the row and said
      `held`, `loaded`, not encrypted, shield `none`; `actions
      --available` listed the four `source::` actions with their
      bindings there, and the keys `j`, `down`, `shift-g`, `k`, `g g`,
      `end`, `home` and `g c` and the four actions by `do` each answered
      without an error and left the focus on the source panel. The
      scroll offset is not in the snapshot, so only the view test reads
      it (the message's source was shorter than the panel). The log
      outline (D22, names only) held the account events of a login and
      open, warnings from matrix-sdk's crypto, room-info and timeline
      targets, one error from `matrix_sdk::http_client` and one
      `log`-bridge error record. Their values went with the session, so
      it was repeated on 2026-12-15 (M6 task 25A; CI's automation build
      of 622df3ea) and the log read with `logs --show`: the first record
      came back, and one like the second only once another process held
      the clipboard.
      The `http_client` error is a library's noise and harmless: the
      404 (`M_NOT_FOUND`) to the first request of `fixture login`, the
      `GET` of `/.well-known/matrix/client` that
      `server_name_or_homeserver_url` makes. matrix-sdk 0.20.0 logs
      every failed request as an error (`src/http_client/mod.rs:237`)
      and then falls back to `/versions`
      (`src/client/builder/homeserver_config.rs`), so any homeserver
      without that file writes it, not the harness's alone.
      The `matrix_sdk_ui::timeline::tasks` warning is "No avatar changes
      to update", written as the peer's message arrived, and harmless
      too: matrix-sdk-ui 0.20.0 writes it (`src/timeline/tasks.rs:313`)
      when a sync changes who uses a display name and no avatar, and
      updates the senders' profiles all the same. The first member event
      the store sees of a user counts as such a change
      (matrix-sdk-base's `store/ambiguity_map.rs`); that the sender's
      came with their first message is inferred.
      The `log`-bridge error is most likely a failed copy, which is
      inferred, since its values are lost: it is stamped about 0.35
      seconds before the command returned whose last call was the
      session's one `g c`, four scroll actions by `do` coming just
      before that. Its `log.module_path` says a direct `log::error!`
      wrote it, since GPUI's `log_err` sets none for a crate from the
      registry (gpui-pre-util 0.3.14, `src/lib.rs`). In the repeat, 27
      copies with the clipboard free wrote no error; the two made while
      a window of another process held the clipboard each wrote a record
      of the same target and fields, "Failed to open clipboard: Access
      is denied", from gpui-pre-windows 0.3.14 (`src/clipboard.rs:352`).
      Two other lines of that file (88, 362) would write the same
      fields, and what held the clipboard on 2026-12-14 is not known.
      That kyubi says "Source copied" all the same is a fault of
      kyubi's, fixed 2026-12-15 (under Done, "A copy that failed is
      reported as made").
      Renderers and
      the fallback read the event's JSON from `original_json()`, so in
      an encrypted room what they see is
      [Q48](docs/open-questions.md#settled-by-a-test-or-prototype).
      Until 2026-12-15 the Features view kept every `ServiceStatus` word
      it was given, so a word a service sent after its module's services
      were told to stop was shown again until the next stop; whether a
      word counts only while the module's account-level resolution is
      active is a choice over plain data, for the verus-specifier beside
      GT-11 before the shell filters it. Specified 2026-12-15 by the
      verus-specifier and frozen, not proved (M6 task 21C, spec batch
      S3): `kyubi_core::gate::status_counts` ([verification.md
      §8](docs/verification.md#8-gate-evaluation), GT-15; ledger entry
      "Gate evaluation (the status words that count)"). Asked with the
      module's account-level resolution when the word arrives, or none,
      and whether the module has services, it says the word counts
      exactly when the module has services and that resolution is
      active, which by GT-11 is exactly while its services run. The rule
      is the design's and rests on no open question, and a call builds
      in no unconfirmed reading. One limit is not a reading:
      `AccountEvent::ServiceStatus` names no run, so a word of an
      earlier run that arrives after the services were stopped and
      started again counts; a run number in the event, which is
      `kyubi-matrix`'s, would tell them apart. Proved 2026-12-15 by the
      verus-prover (M6 task 22B), without a change to a statement
      (ledger entry "Gate evaluation (the status words that count),
      verified"): the body of `status_counts`; the gate on `kyubi-core`
      gave 4,152 verified and 0 errors. Wired 2026-12-15 (M6 task 23A):
      `FeatureState::before_event` asks `status_counts` when a
      `ServiceStatus` arrives, with the module's resolution in the
      account-level list at that moment (none for a module the registry
      does not hold) and the `has_services` it gives `gate_change`, and
      keeps the word only when it counts; a module's words still go on
      `stop_services`. What changed: a word that arrives after its
      module's stop, before the account is resolved or for a module
      without services is neither kept nor shown. A word of an earlier
      run still counts once the services run again, as said above: the
      run number `ServiceStatus` lacks would be `kyubi-matrix`'s to add.
      Built the same day, by neither Verus role
      ([D77](docs/architecture.md#decision-records)), the expected
      values written from the two design sentences
      (features-and-mscs.md, Background services; ui-and-keyboard.md,
      Features view), not from the specification functions or the
      proofs: `features::tests`'
      `a_status_word_is_kept_while_its_services_run` (no resolution,
      each failed check and active, at each of the four tiers, for a
      module with a service and one without, the expected answer a
      `match` with no wildcard arm, with the other module and the other
      account holding the opposite answer; a module this build does not
      hold) and `a_status_word_after_its_services_stopped_is_dropped` (a
      run: before the facts, while running, after the flag went off,
      after it came on again, after the server withdrew the feature);
      and `view_tests::features`'
      `the_features_view_drops_the_words_of_stopped_services`, the same
      in the view's snapshot. All three failed before the call and
      passed after it, locally on Windows on 2026-12-15 (`cargo test -p
      kyubi-ui --lib`); CI's test job has not run them yet. Their
      independence is partial: the agent that wrote them also wired the
      call, and had read `status_counts`' contract, body and
      specification function before. Done when each has its view test.

- [ ] Which rows take `timeline::ToggleSpoilers`, for the
      verus-specifier (plan spec batch S3) and then a shell task. Since
      2026-12-14 (M6 task 19D) `kyubi-ui`'s `Workspace::find_spoilers`
      decides it in the shell: a row takes the toggle when its message's
      HTML body holds a spoiler, or when the core's choice for the room
      is the fallback's `m.text` row (`Choice::Fallback` with
      `FallbackRow::Text`) and the representation it names is not
      `text/plain` (`rich_rows::fallback_html`); a row a module's
      renderer draws takes none, even when the fallback stands in after
      a failed parse. That is a choice over plain data (the row's kind,
      whether its body holds a spoiler, the core's choice and the
      representation's plainness), so per D15 it belongs in `kyubi-core`
      beside the renderer choice. The protocol's `RichSnapshot` doc
      comment still says "What a timeline row draws of its HTML body",
      while a fallback row now carries `rich.spoilers` too; fix it with
      the shell call. `timeline::ToggleDetails` (D139) is decided in the
      shell the same way, by `Workspace::find_details` (the message's
      parsed body holds a `details`); give it a core function beside
      `toggle_taken` when this item is built. Specified 2026-12-15 by
      the verus-specifier and frozen, not proved (M6 task 21C):
      `kyubi_core::renderer::spoiler_text`, which says which text of a
      row the toggle reads (none, the message's formatted body, or the
      representation the fallback shows), and `toggle_taken`, which says
      whether the row takes the toggle once that text is parsed
      ([verification.md §31](docs/verification.md#31-renderer-choice-and-fallback-row),
      RN-14 and RN-15; ledger entry "Renderer choice and fallback row
      (the rows that take the spoiler toggle)"). Readings a shell call
      builds in, not confirmed by the owner
      ([Q326](docs/open-questions.md#for-the-user)): a row whose key a
      module's renderer holds takes no toggle also when the fallback
      stands in after a failed parse, so a formatted representation that
      such a row shows stays masked; no panel but a timeline panel
      reveals, the event panel and the pinned list included; and a text
      the sanitizer kept no spoiler of takes none. What rests on none: a
      row the fallback shows by `body` or as a stub takes none, and a
      row the fallback draws takes the toggle exactly when a reveal
      changes what it shows (RN-12). Not decided by it: whether a reveal
      is forgotten when its row's text changes, and what a message the
      core timeline draws shows of a formatted body that names a spoiler
      (`rich_rows::masked` and `shown_body`), which is still the
      shell's. Proved 2026-12-15 by the verus-prover (M6 task 22B),
      without a change to a statement (ledger entry "Renderer choice and
      fallback row (the rows that take the spoiler toggle), verified"):
      the bodies of `spoiler_text` and `toggle_taken`; the gate on
      `kyubi-core` gave 4,152 verified and 0 errors. Open: the shell's
      call; and a test that does not come from the specification, by
      neither Verus role ([D77](docs/architecture.md#decision-records)),
      which the view test below is if its expected rows are written from
      the design. Done when the rule is a proved core function, the
      shell asks it, and a view test checks a refused and an accepted
      row of each kind.

- [ ] Module key contexts and key groups in the startup check, for the
      verus-specifier and then a shell task. Since 2026-12-13 (M6 task
      11A) a module declares key-group names
      (`FeatureModule::key_groups`) and key-context identifiers
      (`FeatureModule::key_contexts`), and `Modules` collects them; the
      which-key overlay shows the groups after the core's, so the core's
      `which_key` already picks the core's name for a prefix both name
      (KT-3), and nothing reads the contexts
      ([ui-and-keyboard.md](docs/ui-and-keyboard.md#feature-module-bindings)).
      Not checked: a context or group prefix two modules declare, a
      context a module declares that the core defines, and a fragment
      whose predicate names a context neither the core nor its module
      defines. Each is a check over plain data, so it is a `kyubi-core`
      function beside the registry check (RG-1 to RG-11): inputs the
      core's key contexts and group prefixes, each module's declared
      contexts and group prefixes, and the identifiers each fragment's
      predicate names; wanted, each of the three reported with the
      registrations involved, as RG-11 reports a binding. The keymap
      loader, which would read the same identifiers from user files, is
      not built. Specified 2026-12-15 by the verus-specifier and frozen,
      not proved (M6 task 21C): `kyubi_core::registry::check_contexts`
      and `contexts_outcome`
      ([verification.md §29](docs/verification.md#29-registry-duplicates),
      RG-13 to RG-16; ledger entry "Registry duplicates (the modules'
      key contexts and key groups)"). The check takes the core's
      key-context identifiers, every module's declared contexts and
      group prefixes, and every identifier a fragment's predicate names,
      each with its module, and reports four lists by position: declared
      contexts given a second time, declared contexts the core defines,
      group prefixes given a second time, and named identifiers that
      neither the core nor the fragment's own module defines. Readings a
      shell call builds in, not confirmed by the owner
      ([Q327](docs/open-questions.md#for-the-user)): one module that
      gives a name twice is reported like two modules; a context only
      another module declares is unknown to a fragment; a module's group
      prefix that the core also names is not reported, so the core's
      group prefixes are not an input; and a debug build refuses to
      start on any report, while a release build writes a diagnostic and
      drops nothing. What rests on none: the three reports this item
      asks for. For the shell task: the core's key contexts have no list
      in code, so it adds one and a test that the list holds what the
      views set; it passes each identifier a predicate tests and the key
      of each comparison; and it passes group prefixes as `kyubi-ui`
      spells them for the which-key overlay. Proved 2026-12-15 by the
      verus-prover (M6 task 22B), without a change to a statement
      (ledger entry "Registry duplicates (the modules' key contexts and
      key groups), verified"): the bodies of `check_contexts` and
      `contexts_outcome` and the proof of `lemma_rg15_cases`; the gate
      on `kyubi-core` gave 4,152 verified and 0 errors. Open: the
      shell's call; and a test that does not come from the
      specification, by neither Verus role
      ([D77](docs/architecture.md#decision-records)). Done when the
      startup check calls it and a test with a module that declares each
      case passes.

- [ ] Three choices M6 task 12A left in the shell, for the verus-specifier
  and then a shell task (D15). Each decides over plain data in
  `kyubi-ui` today; each wants a `kyubi-core` function with `ensures`
  that state the rule, and the shell calling it. Done when the shell
  calls all three and their tests pass. All three were specified on
  2026-12-15 by the verus-specifier and frozen, not proved (plan spec
  batch S3, M6 task 21C), each with the readings listed under it as the
  shell has them and each reading a clause of its own, so that an answer
  from the owner ([Q323](docs/open-questions.md#for-the-user) to
  [Q325](docs/open-questions.md#for-the-user)) changes a clause and not
  the rule. A shell call builds those readings in, as the shell's own
  code does today. All three were proved on 2026-12-15 by the
  verus-prover (M6 task 22B), without a change to a statement (ledger
  entries "Gate evaluation (the actions a space browser installs),
  verified" and "Renderer choice and fallback row (formatted text and
  the source panel), verified"): the bodies of `browser_installs`,
  `source_shown` and `formatted_text`; the gate on `kyubi-core` gave
  4,152 verified and 0 errors. Open for each: the shell's call; and a
  test that does not come from the specification, by neither Verus role
  ([D77](docs/architecture.md#decision-records)), which
  verification.md's "Property tests in the shell" names.
  - Which module actions a space browser installs
    (`space_browser::browser_keeps`). Inputs: the entry's module, the
    browser's own module (`spaces`), whether the entry's `when`
    predicate matches the browser's key context (GPUI's `KeyContext`
    match, done in the shell), and the module's account-level
    resolution. Answer now: install when the entry is the browser's own
    module's or its predicate matches, under the account-level
    resolution. Readings built in, not confirmed by the owner
    ([Q323](docs/open-questions.md#for-the-user)): a module whose action
    wants a room is installed on a browser by its account-level
    resolution, with no room in its `ActionCx`; the spaces module's own
    entries are installed whatever their `when`. Specified:
    `kyubi_core::gate::browser_installs`
    ([verification.md §8](docs/verification.md#8-gate-evaluation),
    GT-16; ledger entry "Gate evaluation (the actions a space browser
    installs)"), asked with whether the action is the browser's own
    module's, whether its `when` matches, and the module's account-level
    resolution or none. A call builds in both readings. What rests on
    neither: nothing of a module that is inactive for the account, or
    not resolved yet, is installed. The second reading has no input to
    change: nothing marks an action that wants a room, so an answer of
    "no" adds one. The navigator's filter (the spaces module's actions
    meant for it) and a room panel's (every module's but `spaces`) are
    the same kind of choice and are still the shell's.
  - What a source panel shows (`source::shown_source`). Inputs: whether
    the panel's account is present and not removed, the account mirror's
    row for the panel's row key if it holds one (with its source, which
    may be absent), and the source the panel took when it opened. Answer
    now: nothing once the account is gone; the mirror's source while the
    mirror holds the row, even when that source is absent; otherwise the
    taken one. Readings built in, not confirmed
    ([Q324](docs/open-questions.md#for-the-user)): the panel keeps
    showing what it took after the timeline drops the row; the mirror's
    copy wins while it is held, so a later edit replaces what was taken;
    the panel forgets it on account removal. Specified:
    `kyubi_core::renderer::source_shown`
    ([verification.md §31](docs/verification.md#31-renderer-choice-and-fallback-row),
    RN-13; ledger entry "Renderer choice and fallback row (formatted
    text and the source panel)"), asked with whether the account is
    held, whether the mirror holds the row and with a source, and
    whether the panel took one. A call builds in the three readings,
    each a clause of the contract. What rests on none: the mirror's
    source is shown while the mirror holds the row with one, and nothing
    where neither holds a source.
  - What a fallback row's formatted text is
    (`rich_rows::formatted_text`, with `module_rows::fallback_text`'s
    choice of representation). Inputs: whether the chosen representation
    is plain (`FallbackText`'s flag), and for a non-plain one the parse
    cache's state (not asked or pending, done with nothing to show, done
    with text), the spoiler mask, and since 2026-12-14 (M6 task 19D)
    whether the timeline panel reveals the row's spoilers
    (`timeline::ToggleSpoilers`). Answer now: a plain representation as
    it is; a non-plain one as the sanitizer's text with spoilers masked,
    or in the clear when revealed, "Formatted text with nothing to show"
    when the sanitizer keeps nothing, and "Formatted text" while the
    parse is not in. Readings built in, not confirmed
    ([Q325](docs/open-questions.md#for-the-user)): every non-plain
    representation is read as HTML whatever its `mimetype`; the
    placeholder, not `body`, stands in while the parse is pending.
    Specified: `kyubi_core::renderer::formatted_text` (the same section
    and entry, RN-12), asked with the representation's kind
    (`text/plain`, `text/html`, any other), what its parse gave and
    whether the panel revealed the row. A call builds in both readings;
    the first only for a representation that is neither `text/plain` nor
    `text/html`, which the shell must report as `TextKind::Other`, so
    `FallbackText` has to carry the kind and not only whether it is
    plain. What rests on neither: a `text/plain` representation is shown
    as it is, and a spoiler is in the clear only when the panel revealed
    the row. Which representation is shown is `fallback_row`'s already
    (RN-6).

- [ ] Spaces: the rest of the module
  ([Spaces](docs/features-and-mscs.md#spaces)). Built 2026-12-03:
  `kyubi-feature-spaces` (gate, flag, event types), the space browser in
  `kyubi-ui/src/workspace/space_browser.rs` (paging under the core's
  `HierarchyPermit`, open, join over `via`, browse as), and the actor's
  `kyubi_matrix::account::spaces`, with mock-server and T1a tests. Built
  2026-12-04: the browser's actions are the module's (`spaces::*`, with
  their bindings), carried out through `HostRequest` variants on the
  view host (D57), with the module's binding, request and placement
  tests; and `spaces::Preview` (a summary through the panel's account)
  and `spaces::Leave` with the `LeaveSpaceHandle` choice, answered by
  keyboard, with `kyubi-matrix` mock-server tests and `kyubi-ui` unit
  tests (features-and-mscs.md, Spaces); and the T1b check of the browser
  through `kyubi-ctl` (open from the navigator's `team` tab, snapshot,
  preview and join the seeded `lobby`, leave `team` with it), in
  `kyubi-e2e`'s `gui` tier. Left:
  - In-place expansion of subspaces. Built 2026-12-05 (M6 S-wire4):
    `spaces::Expand` (`right`) and `spaces::Collapse` (`left`, also from
    a child shown in place) in the module, carried out through
    `HostRequest::ExpandSpaceChild` and `CollapseSpaceChild`. The
    browser keeps an `Expansion` for each subspace shown in place, with
    the chain of `ChildLink`s from the panel's space down to it, each
    listed by the account whose page listed the row
    (`workspace/space_browser.rs`, `chain_below`), and asks
    `kyubi_core::space::descendant_permit` before each of its pages. A
    subspace pages under a number of its own on the panel's account's
    actor, whose context is (account, subspace), so the actor's own
    permit check applies unchanged. Join, preview and `LoadMore` go
    through the list that holds the child; `RemoveChild` refuses a child
    shown in place; "browse as" and closing the panel close every
    expansion. Rows carry `depth` and `expanded` in the snapshot and
    `aria_level` and `aria_expanded` in the tree. Tests:
    `kyubi-matrix`'s
    `spaces::a_subspace_pages_in_place_only_through_the_panels_listing`
    (mock server: a chain another account listed gets no permit, the
    panel's own permit pages nothing there, the one page requested is
    the subspace's) and `kyubi-ui`'s
    `workspace::space_browser::tests::a_subspace_pages_only_through_the_panels_own_listing`
    and `collapsing_drops_what_is_under_it`. Left: a view test that
    draws a nested row, and a T1b check through `kyubi-ctl` (the seeded
    `team` space has no subspace yet). Built 2026-12-13 (M6 R6-C): the
    view test
    `workspace::view_tests::spaces::a_subspace_shown_in_place_draws_its_rows_one_level_deeper`
    (`HostRequest::ExpandSpaceChild` opens and pages the subspace on the
    panel's account, its page's room is drawn under it at depth 1 with
    the subspace expanded, and a collapse from that room selects the
    subspace and closes its list; a room does not expand), and the T1b
    step `nested_row` in
    `gui::two_accounts_send_read_and_pool_keys_in_their_own_panels` over
    a seeded public subspace `projects` of `team`, with its public room
    `roadmap`, which no kyubi user joins (`right` lists `roadmap` right
    under it at depth 1, `left` hides it). Done 2026-12-13: both passed
    on Linux and Windows in CI run 49087813935 on `ci/t6c` (tip
    `4a0cff52`, landed as `f9cfa793`). Nothing of this part is left.
  - Each row's "whether each local account has joined". Built
    2026-12-05: each local account's actor reports its joined rooms from
    its local room list (`Command::JoinedRooms`, no request, D11), asked
    again with each page; the window numbers rooms by `SpaceRef`'s
    equality across accounts (`kyubi-ui/src/workspace/space_edit.rs`),
    and each row's marks are the core's `joined_by`, drawn and in the
    snapshot's `joined_by`. Left: a test that draws the marks for two
    accounts (none exists; `joined_by` itself is verified, SH-7). Built
    2026-12-05 (M6 S-wire4):
    `workspace::view_tests::a_browser_row_marks_the_accounts_that_joined_it`
    (two fake accounts report their joined sets; each row's snapshot
    marks name the accounts that joined it, across accounts by handle).
    `SpaceRef::of` over `Keys::room` builds a row's handle in a test,
    with the room ID's type inferred.
  - `AddChild` and `RemoveChild`. Built 2026-12-05
    ([D63](docs/architecture.md#decision-records)): `spaces::AddChild`
    (`c`) and `spaces::RemoveChild` (`shift-d`, the selected child) ask
    every local account's actor for its `EditorLocal` of the browser's
    space, offer the accounts `space_editors` names in registry order
    (`spaces::NextEditor`, `tab`), and on `spaces::ConfirmEdit` ask
    `space_edit_permit` for the one offered and send the permit to its
    actor; an add first opens a room picker over that account's joined
    rooms, ranked by `kyubi_core::keys::rank` like the palette, whose
    keys it shares. `spaces::CancelEdit` drops it. The browser's context
    is `SpaceBrowser editing` meanwhile, its `AlertDialog` is
    `kyubi.panel.space_browser.<p>.edit`, the picker is
    `kyubi.room_picker`, and snapshots carry `edit`. Tests: the module's
    action and binding tests, and the T1a test
    `spaces::a_space_child_is_added_and_removed_through_the_permitted_account`
    (an account at the level adds a room and removes it, under the
    core's permit; an account that has joined neither is offered
    nothing). Left:
    - the child's `m.space.parent`: done 2026-12-22 (Done, "A room added
      to a space keeps its own home space unless the user asks");
      whether a removal clears it is open
      ([Q146](docs/open-questions.md#for-the-user));
    - paging again after an edit: built 2026-12-05 (M6 S-wire4). After
      an add or remove succeeds, the browser opens a fresh list under
      its number on its actor and loads the first page again under the
      core's permit (`Workspace::reload_browser`), closing its
      expansions, whose chains came from the replaced pages. Test:
      `kyubi-matrix`'s
      `spaces::a_browser_opened_again_pages_from_the_start` (mock
      server: after the last page, the first page is requested again
      without a token and the rows are replaced). The UI half has no
      view test; the T1b step `offer_and_picker` (below) shows the
      browser listing the added room after the add, passing in CI since
      2026-12-13;
    - a `kyubi-ui` view test of the offer and the picker, and a T1b
      check through `kyubi-ctl`. The harness of
      `kyubi-ui/src/workspace/view_tests.rs` builds the rows and
      accounts such a test needs. Built 2026-12-13 (M6 R6-C): the view
      test
      `workspace::view_tests::spaces::the_offer_names_the_editor_and_the_picker_adds_through_it`
      (the browser browses as account 1, only account 2 is at the level,
      and only account 2 is offered; the picker over account 2's rooms
      closes and opens again, the room chosen by keyboard is added
      through account 2 under its own permit, a remove goes the same
      way, a cancelled edit sends nothing and account 1 is sent no
      edit), and the T1b step `offer_and_picker` (the seeder gives
      `kyubi-b` level 50 in `team`; `c` offers account 2 alone, the
      picker takes `vault` typed and `enter`, the browser lists it, and
      `shift-d` and `y` remove it again). Done 2026-12-13: both passed
      on Linux and Windows in CI run 49087813935 on `ci/t6c` (tip
      `4a0cff52`, landed as `f9cfa793`).
  - The browser's context menu into the settings editor at the (account,
    space) scope: not in the M6 brief; the editor's space scope is not
    built either.
  - A space left other than from a space browser (another client, or a
    kick) left the navigator on that space's tab, which then listed
    nothing. Built 2026-12-05: after every batch of changes to the
    browsed account's spaces the navigator asks the core's
    `kept_tab_after` (RL-16), which sees the SDK's `clear` and `append`
    as one change, and browses the pinned tab when the tab's space is
    gone (`kyubi-ui`'s `workspace/nav_tab.rs`, with unit tests over the
    mirrored list). Left: a T1b check through `kyubi-ctl` that a space
    left from another client moves the navigator to the pinned tab. Done
    when that check passes. Done 2026-12-13: the T1b step
    `space_left_elsewhere` (M6 R6-C) passed on Linux and Windows in CI
    run 49087813935 on `ci/t6c` (tip `4a0cff52`, landed as `f9cfa793`).
    The browser's own `leave_nav_tab`, which did the same at a leave, is
    removed (2026-12-22). Nothing of this part is left.
  - The space list view and `FilterBy`, `ClearFilter`, `NextSpace`,
    `PrevSpace`: not planned. The owner accepted D59 on 2026-12-04
    ([Q132](docs/open-questions.md#for-the-user)): the navigator's space
    tabs replace them. Done 2026-12-13 in the design docs:
    features-and-mscs.md's Spaces section describes the navigator's tabs
    filtering one account's room tree with the SDK's `SpaceFilter`
    instead of the view and its four actions, and its settings line no
    longer names `spaces.bar` or `spaces.merge_across_accounts`;
    ui-and-keyboard.md drops the space list from the views table, the
    `classic` preset row and its diagram, the layout-file example, the
    filter-link pairs and the navigation-panel keys; the glossary's
    view, navigation panel and link entries in architecture.md name the
    navigator instead. configuration.md never listed the two settings.
    The owner may later want configurable navigation views, one
    resembling the space list; keep the space filter and tab order as
    core data over one account's lists so such a view can be added.

- [ ] Threads: the rest of the module
  ([Threads](docs/features-and-mscs.md#threads)). Built 2026-12-03:
  `kyubi-feature-threads` (gate, flag, `threads.*` settings, fourteen
  `threads::` actions with bindings, the hook that hides thread replies
  in room timelines), the view host (`kyubi_feature_api::host`), the
  thread panel and thread list in `kyubi-ui/src/workspace/threads.rs`
  (badges, list filter and subscription toggle from
  `kyubi_core::thread_rules`), the actor's
  `kyubi_matrix::account::threads` (thread timelines, thread list,
  subscriptions, threaded receipts, per-thread counts, the thread
  memory) and `ThreadingSupport` from the flag at account start, with
  mock-server tests. Built 2026-12-04: the main timeline's thread rows.
  A root's row carries matrix-sdk-ui's thread summary (reply count,
  latest reply) and, where the timeline hides thread replies, the
  thread's facts, which the actor's forwarder reads and reads again on
  the room's event-cache and room-info updates
  (`kyubi_matrix::account::threads::Roots`, `TimelineRow::thread`); the
  timeline panel draws the summary and the core's `thread_badge` mark
  under the row (`kyubi-ui/src/workspace/thread_rows.rs`). An inline
  thread reply (the module off) carries its thread and draws an "in
  thread" link, `timeline::SelectThreadRoot` (`g r`), which selects the
  loaded root. Snapshots carry both (`RowSnap::thread`, `kyubi-ctl`'s
  `thread` attributes). Tests: `main_timeline_rows_carry_their_thread`
  (kyubi-matrix, mock server), `thread_rows::tests` (kyubi-ui), the T1a
  threads test (the root's reply count and facts) and the T1b
  `thread_panel` check (a reply sent from the thread panel, then the
  root's row in the snapshot). Done when each item below is built with
  its test, or recorded as not planned. Left:
  - `threads::NextUnread` and `threads::PrevUnread`. In the thread list
    they select the nearest unread thread, which the core's
    `next_unread` (TH-13, verified 2026-12-04) answers from the shown
    threads' marks. Built 2026-12-05 for a thread panel: it asks
    `next_unread` over the room's loaded thread list
    (`ThreadsUi::unread_from`, with the unit test
    `the_next_unread_thread_from_a_thread_panel`) and shows the thread
    it finds in the panel's own place with the core's `replace_context`
    (LT-31), so it needs no opening timeline. Where no list is loaded
    the first move asks for one through the panel's own account
    (`keep_thread_list`) and says so. Built 2026-12-13 (M6 task 7A): the
    move waits in the panel and is carried out by itself once the list's
    first page has ended (`Idle`) (`Workspace::carry_out_unread`, after
    the frame), while the panel still has focus and shows the thread it
    was asked from. It is dropped when the panel loses focus or shows
    another thread, when the list fails to load (the notice says so),
    when a later move is answered at once, and when the panel's composer
    holds a draft, which the move would drop with the panel (checked
    when the page ends and again after the frame, before the panel is
    replaced; the notice says the panel was kept). The wait is bounded
    by the first page, with no timer: since 2026-12-13 the actor's
    forwarder loads every page itself (`ForwardList::page`, the first
    page and each `threads::LoadMore`) and sends a page's entries before
    the `Idle` that ends it, since the SDK's `ThreadListService` appends
    a page before its `paginate` returns (matrix-sdk-ui 0.20.0,
    `thread_list_service.rs`), so a list empty at that `Idle` has no
    thread, and the move is dropped saying no other thread is unread.
    Before, a separate paging task could send `Idle` ahead of the page's
    entries. Tested by `kyubi-ui`'s
    `workspace::view_tests::threads::the_next_unread_move_is_carried_out_when_the_list_arrives`
    (the list asked for once through the panel's account; the actor's
    order fed in, an empty list, `Loading` and the page's entries, with
    no move before the `Idle`; the move made at the `Idle` and the found
    thread streamed; `PrevUnread` made at once with the list loaded; and
    a waiting move dropped when the user focused another panel),
    `an_empty_finished_list_drops_the_waiting_move` (dropped at the
    first page's `Idle` with the notice, and a thread listed later moves
    nothing) and `a_draft_typed_while_waiting_keeps_the_panel` (the
    panel, its draft and no opened thread kept, with the notice), run by
    CI only. The forwarder's order has no actor test: the mock server
    tests in `kyubi-matrix/tests/threads.rs` wait for the entries and an
    `Idle`, not for their order. When a waiting move is carried out or
    dropped is the shell's rule, over plain data (the focused panel, the
    thread the panel shows and the one asked from, the list's paging,
    whether it failed, and whether the panel's composer holds a draft):
    a core function for it is the verus-specifier's to write (D15). The
    property it should state: a move is carried out at most once, only
    while its panel has focus, shows the thread it was asked from and
    holds no draft, and only from a list whose page has ended; and it
    waits no longer than the first page. Loading the list when a thread
    opens stays out, as a request the user did not ask for. The T1b
    check: built 2026-12-14 (M6 task 16C), `kyubi-e2e/tests/gui.rs`'s
    `with_the_threads_module_threads_open_as_tabs_and_next_unread_moves`:
    account 1 replies in a thread (and subscribes where the server
    offers it, so the thread counts for it, TH-5), opens a second thread
    in its place, `peer-a` replies in the first (the new
    `kyubi-ctl peer <role> thread <room> <text> --root <root text>`),
    the first root's row shows the thread unread, and `n` in the second
    thread's panel shows the first there. The first CI run (49186555229,
    2026-12-14, on Linux and Windows alike) showed every step but the
    last passing, and found that the panel the move fills shows the
    found thread's replies but not its root: the model's `root_sender`
    and `root_text` stayed empty and no row was the root for the minute
    the test waited, where a thread opened with `t` has them. The test
    now tells that panel apart by its thread's key, and passed in CI run
    49189565835 (2026-12-14), gui-linux and gui-windows. It failed once,
    on gui-windows in run 49192090054 (2026-12-14): after `n` the second
    thread kept focus for the whole minute while the first root's row
    showed its thread unread, and the snapshot cannot tell which way the
    move went, since the move decides from the room's thread list,
    loaded by the press, not from the row's mark. The step now fails at
    once on a notice that ends the move and names the status line and
    the thread log events since the press. Left: the cause of that
    failure. The root in a panel the unread move fills: found and fixed
    on 2026-12-14 (M6 task 20C). The panel's root is the actor's
    `ThreadEvent::Info` root, which `threads.rs` (`read_items`) takes
    from the thread timeline's items, and the thread the move found had
    been open before. A thread opened, closed and opened again names its
    root (`threads::a_reopened_thread_names_its_root_again`, passed on
    both `test` jobs of CI run 49392957721), and so does one reopened
    after a reply came by sync, plainly or with a previous-batch token
    (`a_thread_reopened_after_a_synced_reply_names_its_root_again`,
    `a_thread_reopened_after_a_sync_with_a_token_names_its_root_again`).
    One reopened after a sync that reports a gap (a limited timeline)
    did not (`a_thread_reopened_after_a_sync_gap_names_its_root_again`,
    failed on both `test` jobs of CI run 49399083282 and locally: one
    root fetch, two `/relations` pages). As read in matrix-sdk 0.20.0,
    the limited sync leaves the thread's event cache holding only its
    last chunk, the later reply, behind a gap (`thread/state.rs`,
    `handle_sync`, `shrink_to_last_reloaded_chunk`); the thread
    timeline's `paginate_backwards` runs one round of the cache's
    pagination (matrix-sdk-ui `timeline/pagination.rs`), which fills the
    gap from `/relations` with events the store holds already, drops
    them all as duplicates and the gap with them
    (`thread/pagination.rs`,
    `conclude_backwards_pagination_from_network`), and adds nothing; the
    actor paged once, so the root, in the stored chunk before, never
    came. The actor's open now pages up to 30 events through the
    thread's event cache, `ThreadPagination::run_backwards_until`, which
    runs rounds until the thread's start or 30 events; with it the four
    tests pass, the gap variant in 10 of 10 local stress runs. The GUI
    test checks again that the panel the move fills names its root and
    shows its row (`root_text`, `root_sender`, the root's row), and
    passed on `gui-linux` and `gui-windows` in CI run 49409797557
    (`ci/t20c-4`, tip 11c73333), where before the fix it failed on both
    (49186555229); the four reopen tests passed on both `test` jobs
    there. The UI also holds the root's sender and text in the room's
    thread list; taking the header from there over the actor's root
    would be a rule over plain data for the core (D15), and is not
    needed. Only the list's loaded pages count, so a thread on a later
    page is not found until `threads::LoadMore`; and a draft in the old
    thread's composer is dropped with its panel, as `threads::Close`
    drops it.

    Specified 2026-12-14 by the verus-specifier and frozen, not proved
    (M6 task 19B): `kyubi_core::thread_rules::UnreadWait`
    ([verification.md §27](docs/verification.md#27-thread-rules), TH-14
    to TH-17; ledger entry "Thread rules (a move that waits for the
    thread list)"). `pressed` answers a press: the thread to show or
    that there is none, from a list whose first page has ended, and
    otherwise that the list is asked for or waited for, with the move
    left waiting. `looked` answers what becomes of a waiting move: made
    only in a focused panel that shows the thread it was asked from and
    holds no draft, from a held list whose first page has ended and did
    not fail; dropped for a panel the user left, a list that is gone or
    failed, a draft, or no other unread thread; and waiting otherwise,
    no longer than the first page. Done once it is proved, asked and
    tested.

    Proved 2026-12-14 by the verus-prover (M6 task 20B), without a
    change to a statement (ledger entry "Thread rules (a move that waits
    for the thread list), verified"): the bodies of `pressed` and
    `looked` and the proof of `lemma_th14_cases`; the gate on
    `kyubi-core` gave 4099 verified and 0 errors.

    In the shell since 2026-12-22 (D381, which keeps the readings of
    [Q320](docs/open-questions.md#for-the-user)): each thread panel
    holds an `UnreadWait`, `pressed` answers the key, and `looked` is
    asked for each panel whose move waits after the frame and after
    every change of focus. A list asked for again starts with its first
    page not ended. Tested in `view_tests::threads`.

    Open, by neither Verus role
    ([D77](docs/architecture.md#decision-records)): the independent test
    in `kyubi-ui`, its expected answers written from
    [ui-and-keyboard.md](docs/ui-and-keyboard.md#threadpanel)'s text on
    the two keys in a thread panel and from the property above, not from
    `spec_unread_press` or `spec_unread_look`. Every press: a list held
    or not, its first page ended or not, its last page failed or not,
    both directions, over every list of up to three marks and every
    place of the panel's own thread or none. Every look: a move waiting
    or none, the panel focused or not, the thread the same or another,
    the list as before, a draft or none, over the same lists, each input
    list built through a `match` with no wildcard. And runs of presses
    and looks over one panel that count the threads shown: at most one
    for each press, none after the panel lost focus, none while the
    first page has not ended, and no move left waiting once it has. Done
    when it fails on the frozen specification's stubs, passes on the
    proved bodies, and the row "Thread rules" of
    [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
    says so.

    Built 2026-12-15 by neither Verus role (M6 task 22A), for what rests
    on no reading of Q320, in `kyubi-ui`'s `tests/core/unread_wait.rs`
    (a module of the `layout_props` test binary), each input list built
    through a `match` with no wildcard and the thread a move goes to
    worked out by a walk of the list:
    `th14_a_press_shows_a_thread_only_from_a_list_whose_first_page_ended`,
    every press from no waiting move and from one, over every way the
    list stands, every list of up to three marks, every place of the
    panel's thread or none and both directions: a thread is shown only
    from a list whose first page has ended; a held list whose page ended
    and did not fail answers at once, with the nearest unread thread or
    none, and leaves no move waiting; no list held asks and the move
    waits; a held list whose page has not ended shows nothing, and one
    that holds no thread yet and has not failed says nothing and the
    move waits.
    `th15_th16_a_look_makes_a_move_once_only_where_the_design_allows_it`,
    every look over the same lists, with no move waiting or one in each
    direction, focus or none, the same thread or another and a draft or
    none: with no move waiting nothing is shown; a thread is shown only
    in the focused panel, from the thread asked from, with no draft and
    from a held list whose page ended, and it is the nearest unread one;
    no move waits after a show, a drop, or a look at a held list whose
    page ended; where everything allows it the move is made, or dropped
    as `NoneUnread`, and where only the page has not ended it waits.
    `th16_runs_show_at_most_one_thread_for_each_press`, 2,000 seeded
    runs of 40 presses and changes of focus, thread, draft, list, pages
    and marks, the shell looking after each: at most one thread shown
    for each press, from a thread a move was asked from, only in the
    focused panel with no draft from a held list whose page ended, no
    move waiting past that page, and over a hundred moves made by a
    look. All three fail on the frozen specification's stubs and pass on
    the proved bodies: checked 2026-12-15 by including the file in a
    scratch crate on `kyubi-core` alone, extracted at 422e8f1c and at
    origin/master (7d353fed), with each extract's sources touched before
    its build (a shared target dir otherwise replays the other extract's
    build). They fail through their positive cases, as the stub's press
    answers `Nothing`; the checks that only forbid were not shown to
    fail on their own. Left out while Q320 was open, and still to write
    now that its readings hold (D381): which move waits after a press
    while one waits (reading 1); a press between the first page's
    threads and its end (3); a press or a look at a list whose last page
    failed (2, 4); which drop a look answers where more than one
    applies, and a draft typed before the page has ended (4); a look
    that finds no list, beyond that it shows nothing (5); and a move
    whose panel loses focus and gets it back, so the runs check only
    that no thread is shown at a look without focus, not "none after the
    panel lost focus" (6). When the shell looks and sets "the first page
    has ended" (3, 7) are the shell's, for its call.

  - Automatic receipts and typing notices. Built 2026-12-05, through the
    core's `kyubi_core::send::receipt_permit(focus, asked, kind)`
    ([verification.md §9](docs/verification.md#9-sending-account-checks),
    SA-1 to SA-3, with the thread of
    [D61](docs/architecture.md#decision-records)):
    `kyubi-ui/src/workspace/receipts.rs` reports the focused timeline or
    thread panel's `FocusFacts` after every frame's reconcile (a change
    of focus, rows, window activation or a composer's draft or focus
    redraws), asks for a read permit once per (account, context, newest
    row) and for a typing permit on each draft change, sends each permit
    to the actor of the account it names, and ends a typing notice once
    no permit is issued. `kyubi_matrix::account::receipts` takes the
    permit by value and is the only caller of `Timeline::mark_as_read`
    and `Room::typing_notice` for automatic sending: the receipt goes to
    the timeline the permit names, public or private as
    `privacy.receipts.public` resolves for the room, and a typing notice
    only where `privacy.typing.send` (registered in `kyubi-settings`,
    default `false`) resolves to `true`; a setting that cannot be read
    takes its safe end. The main timeline's receipt is unthreaded, or
    `main` where the timeline hides thread replies (matrix-sdk-ui 0.20.0
    `TimelineFocusKind::receipt_thread`). Tests: `kyubi-matrix`'s
    `receipts::` (mock server: no permit for an unfocused panel, another
    account's panel, a timeline scrolled up or an inactive window; one
    private unthreaded receipt under the focused panel's permit; `main`
    and public with the setting; a thread panel's receipt carries its
    root; no open timeline sends nothing; typing follows the setting and
    `StopTyping` ends only what it started; two accounts in one room
    send one receipt), `kyubi-ui`'s `workspace::receipts::tests` (the
    focus scenarios through the reported facts) and the T1a test
    `receipts::a_read_receipt_goes_only_from_the_focused_panel_at_its_tail`.
    Left:
    - `at_tail`. Since 2026-12-07 (M6 R3-A) a timeline panel reports its
      list's state: it follows its tail or is scrolled to its end
      (`TimelineLists::at_tail`;
      `receipts::tests::only_the_focused_panel_gets_a_permit` shows a
      scrolled-up panel gets no read permit). Since 2026-12-13 (M6 task
      7A) a thread panel draws its rows through a `ListState` of its own
      (`threads.rs`, `ShownThread`), one item a row of its thread's
      mirror, with the core's `list_call` for each diff as a timeline's
      list (TL-1 to TL-3; a diff that does not fit opens the thread
      again), the selection revealed where the core's `selection_place`
      puts it, and a scroll event redrawing the workspace; it reports
      its list's state the same way (`ThreadsUi::at_tail`). Tested by
      `workspace::view_tests::threads::the_thread_panels_list_reports_its_tail`
      (a read permit naming the thread at the tail, none for a new row
      while scrolled up, one again back at the tail, the root's
      selection leaving the tail, an unfit diff opening the thread
      again), run by CI only; whether the test window gives the rows
      enough height to stay scrolled up is what that run shows. Left: a
      live check that the receipt goes out when the user scrolls back to
      the end.
    - A GPUI view test that drives the workspace itself. Built
      2026-12-13 (M6 task 7A):
      `workspace::view_tests::threads::the_workspace_hands_read_permits_only_for_the_focused_panel`
      counts the read permits two fake `AccountHandle`s are handed: one
      for the focused timeline, once; none while the navigator has focus
      or for a preview opened from it; one again when focus comes back;
      none for a new row while the window is inactive and one on its
      activation; and the other account's own permit when its panel is
      focused. Run by CI only. Typing notices are not driven by it.

  - Not planned for the first release (the owner, 2026-12-06): the room
    list's badge with thread counts (TH-6, TH-7). Since 2026-12-13
    `RoomEntry` carries the room's own counts, and a room entry's label
    reads `room_badge` over them with no threads. `room_badge` with
    threads is drawn only in the thread list's header, over the threads
    it has loaded, because the SDK offers no way to list a room's
    threads' counts without the thread list.

  - Desktop notifications for thread replies. The decision is built
    (2026-12-04): `kyubi_core::notify::decide_notification` puts an
    event the shell reports as a thread reply to `reply_notifies`, with
    the room's `threads.notify` and the thread's subscription (NT-9,
    over TH-8 and TH-9). Built 2026-12-05: the account's notification
    facts carry the thread's mode and subscription for a reply while the
    module is active, and the window's notifier asks the core (the item
    "Desktop notifications: what is left").

  - The "in thread" link selects its root when the root is among the
    loaded rows, and since 2026-12-07 opens a root that is not in an
    event panel ([D68](docs/architecture.md#decision-records), the item
    "An event that is not loaded opens in a new panel"). Rows a module's
    renderer or the generic fallback draws (a poll that roots a thread)
    show no thread part. Built 2026-12-13 (M6 task 7A): such a row
    carries its thread part as any row does, the summary under it and in
    its label (`render_timeline_row`). Tested in `kyubi-matrix` by
    `threads::a_poll_that_roots_a_thread_carries_its_summary` (mock
    server: a poll start with a bundled thread is a dispatched row that
    carries the root's summary), run by CI only; the drawn part has no
    view test of its own, as the message root's has none.

  - Room timelines open before the module's account-level resolution
    changes keep their focus; a change re-focuses only timelines opened
    after it. Q47 is answered (2026-12-14): rebuilding a room's timeline
    within one client asks the homeserver nothing in the measured case,
    and the rebuilt rows come from the event cache: in every local run
    from the room's last chunk, older rows coming back from the store as
    pages reach them (or every row the cache held, when its shrink loses
    the race the source allows). The cost is no longer what stands in
    the way; whether a change should rebuild the timelines already open,
    and the panel's place after it (the verus-specifier's item "Where a
    timeline panel's list stands"), are not decided by that answer, and
    nothing is built for them.

  - `threads.open_in = "tab"` with `threads.tab_replaces`
    ([D60](docs/architecture.md#decision-records)). Built 2026-12-04:
    the setting is registered in `kyubi-feature-threads` (default
    `true`, max scope profile), and with it on the thread opens through
    the core's `open_thread_tab` (LT-43, verified), which puts it in the
    timeline's own group in place of the timeline's earlier thread tab;
    with it off the thread is inserted as another tab, as before.
    Tested: `kyubi-ui/tests/layout_props.rs` (the replacement at the tab
    index, an open context focused, a refused open changing nothing, a
    docked timeline) and the module's settings test. Two readings are
    the owner's to confirm. A timeline in a dock opens its thread as
    `split` mode does, in the centre, because LT-16 keeps opened content
    out of docks without a link; the item's earlier text had every
    thread tab land in the timeline's own group. With the setting off,
    the shell's `insert` still puts a docked timeline's thread tab in
    the dock, which LT-16 does not cover (`insert` is not an open).
    *2026-12-22:* the shell no longer uses `insert` for it; both values
    go through `open_thread_tab`
    ([D330](docs/architecture.md#decision-records)). The T1b check of
    the tab mode: built 2026-12-14 (M6 task 16C), not yet run, in the
    same test: with `threads.open_in = "tab"` set in the application
    file, `t` opens a thread as a tab in its timeline's group, and `t`
    on another message opens that thread in the first's place, one
    thread tab left, the first gone (`tab_replaces`, default). Passed in
    CI run 49186555229 (2026-12-14), gui-linux and gui-windows, before
    the test's later NextUnread step failed there, and with the whole
    test in CI run 49189565835 (2026-12-14).

  - Pooled decryption in thread timelines (D46). Built 2026-12-06 (M6
    S5c): a thread timeline's forwarder holds the account's seat in the
    key pool, as the room timeline's does: it tells the pool's asker
    which rows its own client cannot decrypt, marks each row from the
    seat, and converts the rows again when the pool's results for the
    room change. A thread panel's row the pool shows carries the
    shared-key badge in its label and its snapshot's `pool`. Test: the
    T1a test `e2ee::key_pool_decrypts_a_thread_for_another_account` (A
    starts a thread and replies before B is invited; B's thread timeline
    shows the reply decrypted by A, marked with A). Built 2026-12-07 (M6
    S6a): KS-24 on thread replies. `ThreadCommand::Send` carries the
    user's confirmation (`confirmed`), and the actor asks the core's
    `needs_confirmation(Reply, ..)` over the root's provenance from the
    seat (`row_provenance`, KS-33), with the root looked for in the
    thread's timeline and then the room's; an unconfirmed reply to a
    pooled root is refused (`ThreadError::NeedsConfirmation`). A root
    loaded in neither (a thread timeline holds its root only once its
    cache reaches the thread's start) counts as undecryptable for the
    question, so it asks exactly when the pool shows a result for the
    root and never holds back a reply to the account's own root; that
    reading is the shell's, for the owner to confirm. `threads::Open` on
    a pooled row no longer refuses: it asks through the timeline panel's
    pooled-row confirmation (`Act::OpenThread`, the snapshot's
    `confirm.action` `open_thread`), and `pooled_row::Continue` opens
    the thread with its root marked confirmed while a panel shows the
    thread, so that panel's replies carry the confirmation; once no
    panel shows it the mark goes, and opening it again asks again. One
    confirmation covering every reply of an open thread panel, where D46
    says a reply asks "every time", is a reading for the owner to
    confirm. Tests: the T1a test above, extended (B's unconfirmed reply
    refused, its confirmed one queued), and `kyubi-ui`'s
    `workspace::view_tests::opening_a_thread_on_a_pooled_row_asks_first`
    (nothing resolved before `Continue`, the reply then confirmed).
    Built 2026-12-13 (M6 task 7A): a thread panel opened another way
    (the thread list, a move to the next unread thread,
    `show_thread_in_place`) carries no confirmation, and a reply the
    actor refuses with `ThreadError::NeedsConfirmation` waits behind the
    panel's held-send dialog (`ThreadWaiting::PooledRoot` in
    `threads.rs`), in the panel's one slot through the core's
    `hold_send` (SA-15), with the D46 text naming the decrypting account
    from the root's row in the room's loaded timeline ("another account"
    when it is not loaded) and the replying one. `send_as::Confirm`
    (`enter`) sends that reply again with the root confirmed, and with
    the send-as confirmation it already carried; `send_as::Cancel` drops
    it; the snapshot's `send_as` names `pooled_thread_reply`. Nothing
    reads `key_pool.confirm`
    ([Q284](docs/open-questions.md#for-the-user)). Tests:
    `workspace::view_tests::threads::a_reply_to_a_pooled_root_waits_for_its_confirmation`
    and `a_reply_to_a_pooled_root_asks_after_the_send_as_check`, run by
    CI only. Readings for the owner to confirm: the confirmation covers
    the one reply and the next asks again (D46's "every time"), where a
    thread opened confirmed from its row covers every reply of its
    panel; the pooled root's question shares SA-15's one slot with
    `composer.confirm_send`'s, so a send arriving while either waits is
    refused; and the dialog's keys are `send_as::Confirm` and
    `send_as::Cancel`, with no `pooled_row::OpenInDecrypter`.

  - The client's threading support follows `features.threads` and
    `threads.subscriptions` resolved for the window's profile when the
    account manager is built, while the gate reads the flag at account
    scope and `threads.subscriptions` has max scope `account`. The order
    problem, read again on 2026-12-06 (M6 S5c): for a new login it does
    not arise. `kyubi_matrix::account::manager::add` makes the account's
    `acct-id` just before its `ClientSpec`, so the account can have no
    layer of its own yet and the profile's value is the account's (the
    window adds accounts to its own profile). It arises (1) when an
    account that has its own layer is restored at startup, which no path
    does yet (the item "Kyubi's state at rest wired into the app"): the
    restore must resolve both settings in the account's context
    (`Context::Account`) before `build_client`, while the account is not
    yet registered with the settings store (`Settings::set_account` runs
    in the window once the actor has started); and (2) when either
    setting changes at account scope after the client is built, which
    needs the client rebuilt (not Q47's timeline reopen, see below).
    Since 2026-12-07 (M6 R7-A) the restore path passes the account's own
    resolution: `kyubi`'s `restore_inputs` resolves
    `encryption.backup_download`, `features.threads` and
    `threads.subscriptions` in each registry account's
    `Context::Account`, after `set_account` registered it, and
    `Manager::restore` builds each client with them. Tested since
    2026-12-07 (M6 R10-B), by CI only (`just check` runs no test):
    `kyubi`'s
    `tests::the_restore_resolves_threading_in_each_accounts_own_context`
    (one account's layer turns subscriptions on, another's turns threads
    off, while the profile and the window's context keep threads on
    without subscriptions) and `kyubi-matrix`'s
    `restore::a_restored_account_builds_its_client_with_its_own_threading`
    (an account added with the manager's threading off syncs without the
    MSC4308 extension, and restored with its own resolution,
    subscriptions on, asks for it). Case (2) stays open. It needs the
    account's client built again, which Q47's answer (2026-12-14) does
    not cover: that measured a timeline rebuilt within one client. What
    a client rebuild costs, and what the account's panels and actor do
    while it runs, are not settled.

  - MSC4308: tested since 2026-12-06 (M6 S5a). `kyubi-matrix`'s
    `threads::the_sync_asks_for_thread_subscriptions_exactly_where_they_are_on`
    (mock server) runs the room list's sliding sync, the SDK path the
    actor's `SyncService` uses, and finds
    `io.element.msc4308.thread_subscriptions` enabled in the request
    exactly when the client has subscriptions and the server advertises
    `org.matrix.msc4306`. Through the actor's own `SyncService` start
    since 2026-12-07 (M6 R10-B): `restore.rs`'s
    `a_restored_account_builds_its_client_with_its_own_threading` sees
    an actor whose client has threading off sync without the extension,
    and the restored actor whose client has subscriptions ask for it.

  - `participated` comes from the root and latest reply being the user's
    own and from replies the user sent through kyubi or saw in an open
    thread timeline; the bundled `current_user_participated` is not
    read, because `ThreadListService` does not pass it on.

- [ ] An event that is not loaded opens in a new panel
  ([D68](docs/architecture.md#decision-records), the owner, 2026-12-06).
  Built 2026-12-07 (M6 S6a) to the design below, read on 2026-12-06:
  `timeline::GoToPinned` on a pinned entry, and the "in thread" link
  (`timeline::SelectThreadRoot`), open an event the panel's timeline has
  not loaded in an event panel (`kyubi-ui/src/workspace/focused.rs`,
  `kyubi-matrix/src/account/focused.rs`, automation protocol 10's
  `event` panel model, `kyubi-ctl`'s aria arm, egress row 1's note in
  privacy-and-security.md). Tests: `kyubi-matrix`'s
  `focused::an_event_opens_with_its_context_as_rows` and
  `focused::an_unresolved_target_fails_without_a_request` (mock server)
  and `kyubi-ui`'s
  `workspace::view_tests::a_pinned_row_is_marked_and_the_list_goes_to_it`
  (the unloaded entry asked for as a focused timeline, the event panel
  focused, the timeline panel and its selection kept, the panel's rows
  with the event selected), and the T1a test
  `pins::kyubi_pins_lists_and_unpins_against_tuwunel`, which now opens
  the pinned entry as a focused timeline through the actor's
  `Command::Focus` (the entry resolved to its event, the event's row
  named). Built 2026-12-13 (M6 task 10B), each compiled under
  `just check`, with CI's test job their first run:
  - the key pool: the focused timeline's rows are marked from the
    account's seat (D46) and its undecryptable rows reported to the
    pool's asker, as a thread timeline's are, and a change in the pool
    sends the rows it changes again; the panel draws the shared-key
    badge and the trust notice, and its snapshot's rows carry `pool`.
    Tested in the view:
    `workspace::view_tests::focused::the_rows_carry_pool_marks_and_page_through_the_watch`.
    The actor's marking has no test of its own (the seat is the crate's;
    a T1a key-pool step would show it);
  - the "in thread" path has its own view test,
    `the_in_thread_link_opens_an_unloaded_root_in_an_event_panel`;
  - the panel draws its rows through a `ListState`: the actor sends the
    rows whole when the timeline opens (`FocusEvent::Rows`, one row for
    each item, virtual ones included) and as diffs after that
    (`FocusEvent::Timeline`), each carried out by the core's
    `list_call`, a diff that does not fit asking for the timeline again;
    the panel opens scrolled to the event's row (the list's top; that it
    is drawn there only a live session shows); older rows are asked for
    (`FocusCommand::Paginate`) when the core's `PageWatch`, one for each
    panel, says so. Tests:
    `focused::older_rows_arrive_as_diffs_on_request` (mock server) and
    the view test above;
  - reopening, as built on 2026-12-07, has its view test,
    `reopening_focuses_the_panel_and_asks_again_only_after_a_failure`
    (the same target focuses its panel and asks nothing; after a failure
    it is asked again under the same number; closing the panel closes
    the actor's timeline).

  Left:
  - a T1b step through `kyubi-ctl` (the pinned entry's event out of the
    live timeline's reach, then `g p`): built 2026-12-13 (M6 9C) as the
    GUI tier's `pins_and_the_event_panel` step (`kyubi-e2e`'s `gui.rs`).
    The seeder's `archive` holds a message `peer-a` pinned under 150
    later ones; with account 1's timeline open there and the step's
    precondition that its rows lack that message, `g p` on the list's
    entry opens an event panel, focused, `opened_from` `pinned`,
    `shown`, its target row the pinned message, and the timeline keeps
    its selection. It passed in CI run 49109140818 (`gui-linux` and
    `gui-windows`, attempt 1) and landed as `cdf6f645`;

  - a thread whose root lies outside the loaded rows comes from a
    reply's row only;

  - the panel scrolls, and so pages, by the pointer only: no action or
    binding moves its rows yet (D25). Built 2026-12-13 (M6 task 11B),
    not yet run: `event::SelectNextRow`, `SelectPrevRow`,
    `SelectOldestRow` and `SelectNewestRow` (`j`, `k`, `g g`, `shift-g`
    and the arrows, `home` and `end`) move the selection through the
    core's `move_selection`, reveal the row and step the watch with its
    place, which the pointer path now reads too (the selected row's, the
    event's until one is selected); tested by
    `view_tests::focused::the_keys_move_the_selection_and_page_through_the_watch`.
    The paging keys were added on 2026-12-22. Left: its green run (CI);

  - newer rows than the context brought are never asked for
    (`paginate_forwards`): when to ask is a decision with no core rule,
    open for the verus-specifier (inputs: the rows' count, the place of
    the last row on screen and the event's, whether a request is out and
    whether the end was reached; wanted: TL-11 to TL-13 read from the
    end of the list, so at most one request is out, none after the end
    is reached, and one is asked only near the end).

    Specified 2026-12-14 by the verus-specifier and frozen, not proved
    (M6 task 19B): `kyubi_core::timeline_list::NewerWatch`
    ([verification.md §36](docs/verification.md#36-timeline-list), TL-20
    to TL-22 and TL-25; ledger entry "Timeline list (the event panel)").
    `step` asks for a page of newer rows exactly when none is
    outstanding, the end is not reached and the last row on screen or
    the selected row is among the list's last ten rows; `answered` ends
    the request and notes the end where the answer says so; `replaced`
    forgets the end. Done once it is proved, asked and tested.

    Proved 2026-12-14 by the verus-prover (M6 task 20B), without a
    change to a statement (ledger entry "Timeline list (the event
    panel), verified"): the bodies of `step`, `answered` and `replaced`;
    the gate on `kyubi-core` gave 4099 verified and 0 errors.

    Open for the actor and the shell, after the proof: a `FocusCommand`
    for newer rows over `Timeline::paginate_forwards`, with its answer;
    a `NewerWatch` for each event panel beside its `PageWatch`, stepped
    after a scroll event, a move of the selection and a batch that
    changed the rows, with the list's length, the end of the scroll
    event's visible range and the selected row's place; and the egress
    inventory's note on the event panel, since the request goes to the
    account's own homeserver as the older rows' does. A call builds in
    four readings no document settles (verification.md §36, readings 24
    to 27; none has a Q-number): the older rows' readings 8 to 12 read
    from the end; no step after an answer, so a page whose rows come
    before its answer does not ask for the next by itself, until Q275 is
    answered for the older rows' TL-19; one request for each direction,
    so one for older and one for newer rows may be out together; and
    nothing asked for an empty list. What rests on no reading: at most
    one request for newer rows is out, none after the end is reached,
    and one is asked only near the end, which is what this bullet asked
    for.

    Open, by neither Verus role
    ([D77](docs/architecture.md#decision-records)): the independent test
    in `kyubi-matrix`'s `tests/timeline_list.rs`, beside the older
    rows', written from this bullet's wanted property and TL-11 to
    TL-13's prose by an agent that has not read `spec_newer_due`: the
    trigger for every list of up to twelve rows, every screen end up to
    two past the list or none, and every selected place or none, against
    "fewer than ten rows after it" counted row by row; and every run of
    up to five events of the watch (a look near the end or away from it,
    an answer of each kind, a replaced list) against a history of the
    run kept apart from the watch. Done when it fails on the frozen
    specification's stubs, passes on the proved bodies, and the row
    "Timeline list" of
    [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
    says so.

    Built 2026-12-15 by neither Verus role (M6 task 22A), for what rests
    on no reading of Q321, in `kyubi-matrix`'s `tests/event_panel.rs`,
    beside `tests/timeline_list.rs`. Not by an agent that has read
    nothing of the rule: before writing it, that agent's look at the
    exec signatures also showed the bodies of `spec_among_last`,
    `spec_screen_at_end` and `spec_near_end` (not `spec_newer_due`) and
    the proved bodies of `step`, `answered` and `replaced`. Its
    expectations are written from this bullet, TL-11 to TL-13 and TL-20
    to TL-22's prose and ui-and-keyboard.md's bound of ten:
    `tl20_tl22_newer_rows_are_asked_at_the_end_one_at_a_time_until_the_end`,
    a fresh watch at its list's end asks, not again while the request is
    out, again after a page that did not reach the end, and never after
    the end;
    `tl20_tl21_a_step_asks_only_near_the_end_and_never_while_out_or_past_it`,
    one step from a fresh watch and after a request out, a loaded page,
    the end and a failure, over every list of up to 24 rows, every
    screen end up to two past the list or none and every selected place
    up to one past it or none: no step asks while the panel shows
    nothing near the end (the last row on screen and the selected row
    each with more than ten rows after it, or none), none while a
    request is out or past the end, and from a fresh watch or after a
    loaded page one asks whose screen ends with at most eight rows after
    its last row; and
    `tl21_tl22_every_short_run_keeps_one_request_out_and_none_past_the_end`,
    every run of up to five events (a step at the end or away from it,
    an answer of each kind, a replaced list) against a history kept
    apart from the watch: no ask while one is out, past an end answered
    since the list was last replaced, or away from the end; and in a run
    with no failure, no unwaited answer and no replaced list, a step at
    the end with nothing out asks. All three fail on the frozen
    specification's stubs (`step` never asks) and pass on the proved
    bodies, checked as for the thread rules' item, in the same scratch
    crates. Left out on Q321 (reading 24 and its readings 8 to 12, 26
    and 27): where "near the end" stops (the bound of ten itself, a
    screen ending past the list or before its first row, the selected
    row's clause on its own), an empty list, a request asked again after
    a failed one, an answer to a request the list was replaced under or
    that nobody waits for, and whether a replaced list forgets the end.
    The test of the actor's request and the shell's call waits for them;
    the paragraph stays open for these cases;

  - whether a reopen asks the actor again is decided in the shell
    (`open_focused`): a core rule for it is open for the verus-specifier
    (inputs: the (account, room, target) and state of each event panel
    shown, and the target asked for; wanted: a target a shown panel
    holds is never asked for again unless its timeline failed, and keeps
    its number; any other gets a number no shown panel holds).

    Specified 2026-12-14 by the verus-specifier and frozen, not proved
    (M6 task 19B): `kyubi_core::timeline_list::open_event`
    ([verification.md §36](docs/verification.md#36-timeline-list), TL-23
    to TL-25; the same ledger entry). Given every event panel the shell
    holds (account, room, target, number and state), the event asked for
    and the number a new panel would get, it answers the panel that
    holds the event, under its number, asked for again exactly when its
    timeline failed; or a new panel under the fresh number; or nothing,
    where a panel has that number already. Done once it is proved, asked
    and tested.

    Proved 2026-12-14 by the verus-prover (M6 task 20B), without a
    change to a statement (the same ledger entry): the body of
    `open_event` and the proof of
    `lemma_tl23_a_second_open_asks_nothing`; the gate on `kyubi-core`
    gave 4099 verified and 0 errors.

    Open for the shell, after the proof: `open_focused` passes its
    `contexts` as `EventPanel`s with `next_context`, asks `open_event`
    in place of its own search, and carries the answer out. A call
    changes nothing kyubi does today but the refusal of a fresh number
    that is taken, which its counter never gives. It builds in five
    readings no document settles (verification.md §36, readings 28 to
    32; [Q321](docs/open-questions.md#for-the-user)): the same event is
    the same account, room and target by kind and number, so a pinned
    entry and a thread's root of one event are two; a panel asked for
    and not yet answered is not asked for again, also one whose request
    could not be sent; the refusal; the first listed of two panels that
    hold one event; and a panel asked for again keeps its two watches
    until its rows arrive whole. What rests on no reading: a target a
    shown panel holds is never asked for again unless its timeline
    failed, and keeps its number; any other gets a number no shown panel
    holds.

    Open, by neither Verus role
    ([D77](docs/architecture.md#decision-records)): the independent
    test, in `kyubi-matrix` beside the timeline list's, written from
    this bullet's wanted property with the standard library's `find` and
    `any` by an agent that has not read `spec_event_open`: every list of
    up to three panels over two accounts, two rooms, two targets of each
    kind, three numbers and the three states, every event asked for, and
    fresh numbers held and free, each input list built through a `match`
    with no wildcard; and runs of two openings of one event that count
    the requests (one, and two only across a failure). Done when it
    fails on the frozen specification's stub, passes on the proved body,
    and the row "Timeline list" of
    [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
    says so.

    Built 2026-12-15 by neither Verus role (M6 task 22A), for what rests
    on no reading of Q321, in the same `tests/event_panel.rs`, by an
    agent that has not read `spec_event_open`, with the standard
    library's `find` and `any`:
    `tl23_tl24_every_opening_over_up_to_two_panels`, every list of up to
    two panels over two accounts, two rooms, two targets of each kind,
    three numbers and the three states (each built through a `match`
    with no wildcard), every event asked for and fresh numbers held and
    free; and `tl23_tl24_openings_over_three_and_four_panels`, 100,000
    seeded lists of three and four. An event a panel of the same account
    and room was opened on is shown in a panel that holds it, under that
    panel's number, asked for again exactly when that panel failed (the
    built behaviour
    `reopening_focuses_the_panel_and_asks_again_only_after_a_failure`
    tests); an event no panel of the same account and room holds is
    never answered as held, and with a free fresh number opens a new
    panel under it; and a new panel's number is never one a panel holds.
    `tl23_openings_of_one_event_ask_once_and_again_only_across_a_failure`,
    three openings of one event over other rooms' and accounts' panels,
    the actor answering in between, with another room's event opened:
    one request, the same panel each time, and another request only
    after a failure. All three fail on the frozen specification's stub
    (a first opening opens no panel) and pass on the proved body,
    checked as for the newer rows. Every list of three panels is not
    run, as it would be ten million lists. Left out on Q321: whether
    targets of two kinds, or two link numbers, are one event (28), so
    with a panel of the same account and room on another target only the
    new panel's number is checked; what a fresh number a panel holds
    opens (30), only that it is never a new panel's; and which of two
    panels holding one event is shown (31), only that it is one of them
    with its own answer. Readings 29 and 32 are the shell's. The
    paragraph stays open for these cases.

  The design:
  - Actor: a `kyubi_matrix::account::focused` module that opens a
    `TimelineBuilder` with
    `TimelineFocus::Event { target, num_context_events, thread_mode: Automatic { hide_threaded_events: false } }`
    (matrix-sdk-ui 0.20.0) and receipt tracking disabled, so opening it
    sends nothing, and forwards its rows whole, as the pinned-events
    list does, in a row-key space of its own, with the target's row key.
    `Command::Focus(FocusCommand::Open { room, target, focus })` names
    the event by what the UI holds: a pinned-list entry (`RowKey`,
    resolved through the pins module's list) or a thread (`ThreadKey`,
    through the thread interner's root), never by an event ID;
    `FocusCommand::Close { focus }` ends it. `AccountEvent::Focused(..)`
    carries the rows. `focus` is an interned number the window makes, as
    thread contexts are.
  - Window: a panel kind for (account, room, focus) with its own context
    key, opened from the timeline panel with the layout core's
    `open(from, facts, OpenKind::Target)` (D8, D17), so the original
    timeline keeps its live tail and context; it draws its rows with the
    target selected, ids `kyubi.panel.event.<p>.row.<k>`, a `Snapshot`
    model, the automation protocol's panel model and `kyubi-ctl`'s aria
    arm; closing the panel closes the actor's timeline (as
    `reconcile_threads` does). The receipt path issues no permit for it:
    `receipts.rs` reports only timeline and thread panels.
  - Tests: a mock-server test with
    `MatrixMockServer::mock_room_event_context` (the target and its
    context arrive as rows, nothing else is requested), a view test
    (`GoToPinned` with the entry not loaded opens the panel beside the
    timeline and leaves the timeline's context), and a T1a or T1b step.

- [ ] Pinned events: the rest of the module
  ([Pinned events](docs/features-and-mscs.md#pinned-events)). Built
  2026-12-03: `kyubi-feature-pins` (gate `ClientOnly` from v1.1 with the
  room predicate "may send `m.room.pinned_events`", flag, `pins::Pin`
  and `pins::Unpin` with bindings `space p p` and `space p u`), the
  actor's `kyubi_matrix::account::pins` (pin and unpin through
  `Room::pin_event` and `unpin_event`, the list on
  `TimelineFocus::PinnedEvents`), and the list in the timeline panel
  (`kyubi-ui/src/workspace/pins.rs`: `timeline::ShowPinned` on
  `space o p`, `]` and `[`), with mock-server tests and a T1a test. Done
  when each item below is built with its test, or recorded as not
  planned. Left:
  - Pin and unpin on a row the key pool decrypted ask first
    ([D56](docs/architecture.md#decision-records)). Built 2026-12-04:
    the actor asks the core's `needs_confirmation` (KS-24) and the
    timeline panel's pooled-row confirmation carries the pin and the
    unpin as it carries a reply. An entry of the pinned-events list is
    unpinned without the question, since the list's rows carry no
    key-pool mark. Tested 2026-12-07 (M6 R1-C):
    `workspace::view_tests::pin_unpin_and_report_on_a_pooled_row_ask_first`
    (the pin and the unpin of a pooled row wait for
    `pooled_row::Continue` and then carry the confirmation; the
    account's own row and a list entry go out without it); the actor's
    refusal of an unconfirmed one is in the T1a key-pool test. Compiled
    under `just check`; CI's test job is its first run.

  - A pinned mark on the timeline's rows, and jumping from a list entry
    to its event. Built 2026-12-06 (M6 S5a): a live row carries
    `TimelineRow::pinned` from the room's pinned events (the actor's
    forwarder follows `pinned_event_ids_stream`), the panel draws and
    labels it "pinned" and the snapshot's `RowSnap::pinned` gives it,
    and `timeline::GoToPinned` (`g p`) selects the list's selected entry
    in the timeline where the actor finds its event loaded
    (`PinCommand::Locate`). Tests: `kyubi-matrix`'s
    `pins::the_pinned_list_arrives_as_rows_and_unpins` (the entry
    located with a live timeline, not without) and `kyubi-ui`'s
    `workspace::view_tests::a_pinned_row_is_marked_and_the_list_goes_to_it`.
    An event the timeline has not loaded opens in an event panel since
    2026-12-07 ([D68](docs/architecture.md#decision-records), the item
    above). Since 2026-12-07 (M6 R3-A) the selected row is scrolled into
    view wherever it stands: `GoToPinned` selects through the core's
    `selection_place`, and the panel's list reveals it
    (`workspace/timeline_list.rs`; the scroll itself is checked only in
    a live session). Built 2026-12-06 (M6 S5c): the automation
    protocol's row carries `pinned`, and the T1b step `pinned_mark` sees
    the mark on a row a peer pinned
    (`kyubi-ctl peer <role> pin <room> <text>`).

  - Not planned for the first release (the owner, 2026-12-06): the
    MSC4238 pinned read marker, once it is accepted.

  - A T1b test that pins through `kyubi-ctl`. The view test of the pin
    actions is built (2026-12-07, M6 R1-C):
    `workspace::view_tests::pin_unpin_and_report_on_a_pooled_row_ask_first`
    sends `PinSelected` and `UnpinSelected`, the requests the module's
    `pins::Pin` and `pins::Unpin` hand the host, and sees the actor's
    commands and the "Pinned" and "Unpinned" notices; the module's
    actions are not linked into `kyubi-ui`'s tests, so its handler's
    request is the module crate's own test. The list's selection and
    `GoToPinned` are tested since 2026-12-06. The T1b test is built
    2026-12-13 (M6 9C) as the GUI tier's `pins_and_the_event_panel` step
    (`kyubi-e2e`'s `gui.rs`): `peer-a` invites `kyubi-a` to the seeded
    `archive`, where the seeder gave it power level 50, and sends a
    message; in account 1's timeline `space p p` on that row pins it
    through the module's binding, the row says `pinned`, and the list
    `space o p` shows holds it beside the seeded pinned message. Tested
    in CI: the step runs in
    `gui::two_accounts_send_read_and_pool_keys_in_their_own_panels`,
    which the `gui-linux` and `gui-windows` jobs passed in run
    49109140818 (recorded with the event panel's half in the item above)
    and in master's run 49284749689 (3269dba1, 2026-12-14).

  - A pin made just after the account starts, before the room
    subscription's first response, could read a pinned list the store
    kept from an earlier session and overwrite a newer one. Built
    2026-12-13 (M6 task 10B): a pin and an unpin read the list from the
    homeserver (`Room::load_pinned_events`, `404` as an empty list)
    before every change, never from the room's info, and a failed read
    sends nothing (`PinError::Request`); the event is added or removed
    as `Room::pin_event` and `unpin_event` do, and the state event sent
    with `send_state_event`. Tests (`kyubi-matrix/tests/pins.rs`):
    `a_change_reads_the_homeservers_list_over_the_stores` (the store
    holds one list, the homeserver another; the sent list is built from
    the homeserver's, and an unpin it makes needless sends nothing) and
    `a_failed_read_sends_no_list`. Compiled under `just check`; CI's
    test job is their first run. Adding or removing the event is a
    decision over the list, made in the shell as the SDK made it.
    Specified 2026-12-14 by the verus-specifier and frozen, not proved
    (M6 task 18B): `kyubi_core::pins::pin_edit`
    ([verification.md §40](docs/verification.md#40-pinned-events), PN-1
    to PN-4; ledger entry "Pinned events"). Given the homeserver's list
    as numbers, the event and pin or unpin, it answers the list to send
    or nothing: a pin of a listed event and an unpin of an unlisted one
    send nothing, a pin appends the event once and keeps every other
    entry where it was, and an unpin removes the event's first entry and
    keeps the others' order. Done once it is proved, asked and tested.

    Proved 2026-12-14 by the verus-prover, without a change to a
    statement (ledger entry "Pinned events, verified"): `pin_edit`'s
    body and the four lemmas; the gate on `kyubi-core` gave 4056
    verified and 0 errors.

    The pin call, wired 2026-12-14 (M6 task 20A): `Pins::change` numbers
    the event IDs of the list it read and the event for the one call
    (equal IDs, equal numbers; `pinned_list`), asks `pin_edit` with
    `PinEdit::Pin`, and sends the IDs of the answer in its order; an
    answer that named a number the call did not give, which PN-2 rules
    out, would be refused as `PinError::Unnumbered` with nothing sent.
    It builds in no unconfirmed reading and changes nothing kyubi did.

    The unpin call, wired 2026-12-22: Q316 is answered by
    [D380](docs/architecture.md#decision-records), PN-3 was specified
    again (an unpin removes every entry of the event), audited and
    proved, and `Pins::change` asks `pin_edit` for a pin and an unpin
    alike.

    The pin half built 2026-12-14 (M6 task 20A), by neither Verus role
    ([D77](docs/architecture.md#decision-records)): `kyubi-matrix`'s
    `pins::a_pin_sends_what_the_rule_and_the_sdk_send`, its expected
    values written from
    [Pinned events](docs/features-and-mscs.md#pinned-events), the
    specification's `m.room.pinned_events` and matrix-sdk 0.20.0's
    `Room::pin_event`, not from the specification functions or the
    proofs: every list of up to four entries over three events (121),
    repeats included, served by a mock homeserver, under a pin of each
    event through the actor, against a rule written with the standard
    library (`contains`, `push`) and against the body the SDK's own
    `Room::pin_event` sends for the same list from the same homeserver.
    Passed locally on Windows on 2026-12-14 with the other seven `pins`
    tests (`cargo test -p kyubi-matrix --test it -- pins::`); CI's test
    job has not run it yet. The unpin half, built 2026-12-22 by the
    shell's author:
    `pins::an_unpin_sends_what_the_rule_and_the_sdk_send_in_the_end`,
    the same lists against D380's rule and against the SDK's
    `unpin_event` asked until the event is gone.

  - The actor never closed a live timeline, so the room subscriptions it
    holds for open timelines grew over a session. Built 2026-12-13 (M6
    task 10B): `Command::CloseTimeline` ends the room's forwarder, drops
    the timeline and resubscribes without the room (`subscribe_rooms`),
    and the room's next opening builds its rows under the next
    generation's keys (log event `account.timeline_closed`). The UI
    sends it from `FeatureState::keep_rooms` for each room whose claim
    set it drops, that is a room whose live timeline it opened and that
    no timeline, thread or thread-list panel shows any more. Test:
    `kyubi-ui`'s `the_timeline_is_opened_again_when_the_gate_changes`
    (no close while a panel shows the room, one close once none does).
    The actor-level test is built and passed locally (2026-12-14, M6
    task 19C): `kyubi-matrix`'s
    `actor_timelines::a_closed_timeline_leaves_the_room_subscriptions`,
    a started actor over `MatrixMockServer`, sees a sliding-sync request
    after `OpenTimeline` subscribe to the room with its
    `m.room.pinned_events`, and after `CloseTimeline` every request from
    the first without the room stay without it. Which rooms `keep_rooms`
    drops is the core's GT-14, asked since 2026-12-14 (M6 task 20A;
    "Shell-side decisions of the M6 wiring"). Left: what the UI keeps of
    a closed timeline's rows (its mirror stays until the next opening
    resets it).

- [ ] The members view
  ([ui-and-keyboard.md, Views](docs/ui-and-keyboard.md#views); the owner
  decided on 2026-12-06 that M6 builds one). Built 2026-12-07 (M6 S6a):
  `timeline::OpenMembers` (`space o m` in `Timeline && !Input`) opens
  the focused timeline's room's members view, a navigation panel of
  (account, room) placed by the layout core's
  `open(from, facts, OpenKind::Target)`, and asks the panel's account's
  actor, and no other (D11), for the joined members once
  (`Command::Members`, `kyubi_matrix::account::members`:
  `Room::members(RoomMemberships::JOIN)`, which asks the account's own
  homeserver for `/members` when the store does not hold them all,
  egress row 1). Each member comes as the actor's interned `UserKey`,
  its display name if set and whether it is the account itself; no user
  ID reaches the view, its accessibility IDs (`kyubi.panel.members.<p>`,
  `.state`, `.list`, `.member.<k>`) or its snapshot model `members`
  (automation protocol 11, `kyubi-ctl`'s aria arm). `j`/`k` and
  `down`/`up` (`members::SelectNext`, `SelectPrev`) move the selection
  through the core's `move_selection`, and `r` (`members::Refresh`)
  reads the list again; key context `Navigation Members`. Tests:
  `kyubi-matrix`'s
  `members::the_joined_members_arrive_by_key_with_their_display_names`
  (since 2026-12-07, M6 R7-C,
  `members::the_members_arrive_by_key_with_membership_power_and_role`)
  and `members::an_unknown_room_is_refused_without_a_request` (mock
  server), and the view test named in the reporting item. Left:
  - how the view orders and filters members (by power, by name, creators
    first as MSC4289 asks, a filter field) is a decision over plain data
    with no core function: for the verus-specifier, inputs each member's
    key, display name, power level and creator flag, and the filter
    text; wanted property: the order is a permutation of the members,
    total and stable, and a filter keeps exactly the members it matches.
    Specified 2026-12-07 by the verus-specifier as
    `kyubi_core::members::member_order`
    ([verification.md §38](docs/verification.md#38-member-order-and-filter),
    MB-1 to MB-7), in the frozen-spec commit "Freeze the spec of the
    member order and filter (MB-1 to MB-7)": it takes each member as
    `MemberSeen` (creator flag, power level, folded display name as code
    points, empty for none) and the folded filter text, and answers the
    places of the members to list, creators first, then by power level
    and by name, members it does not tell apart in the order given. It
    does not read the key: the answer names members by place.

    Proved by the verus-prover on 2026-12-07, without a change to the
    specification (ledger entry "Member order and filter"): the private
    `named_before`, `occurs_at`, `matches` and `placed`, `member_order`,
    and the lemmas of MB-3 to MB-6. The lemmas of MB-1 and MB-2 were
    proved the same day, once the verus-specifier had amended them with
    a length bound on the members (Done, "A length bound for MB-1, MB-2
    and KT-17"). The prover kept the frozen body, which is quadratic:
    for a room of ten thousand members one answer copies about fifty
    million places (inferred from the body, not measured).

    Built in the shell 2026-12-07 (M6 R7-C): the actor sends each
    member's power level (`Power::Creator` for ruma's
    `UserPowerLevel::Infinite`, MSC4289) with the key, the display name
    and `own`; the view folds each display name and the filter field's
    text with the palette's `fold` (EX-3), asks `member_order` for the
    members of the membership it shows, and draws the places answered.
    It asks when the list arrives, the filter changes or another
    membership is shown, never while drawing, since the frozen body is
    quadratic. The filter field is `kyubi.panel.members.<p>.filter`
    (`members::FocusFilter` `/`, `ClearFilter` `escape`, `LeaveFilter`
    `enter`). The owner's answer to
    [Q178](docs/open-questions.md#for-the-user) may change the order;
    the view builds to the frozen reading. Members the core does not
    tell apart keep the SDK's order, which may differ between reads: two
    members without a display name and of one power level may swap
    places when the list is read again
    ([Q207](docs/open-questions.md#for-the-user)).

  - Invited, left and banned members, with power and role. Built
    2026-12-07 (M6 R7-C): the actor reads joined, invited, left and
    banned members (`RoomMemberships::JOIN | INVITE | LEAVE | BAN`; a
    knock is not listed), each with its power level as ruma reads it
    from the room's power levels and matrix-sdk's
    `RoomMemberRole::suggested_role_for_power_level` (`Role`); the view
    shows one membership at a time, `]`/`[` (`members::NextMembership`,
    `PrevMembership`) moving through joined, invited, left and banned,
    each row with its role and power (`.member.<k>`'s label; the
    snapshot's `membership`, `power`, `role`, automation protocol 13).
    How the memberships share the view, and knocks, is
    [Q206](docs/open-questions.md#for-the-user).

  - "Opens the DM with a member". Built 2026-12-07 (M6 R7-C):
    `members::OpenChat` (`enter`, `o`, `l` in `Members && !Input`) asks
    the panel's account (`MembersCommand::OpenChat`), whose actor asks
    the core's `link_opens` over `Client::get_dm_rooms` for the member,
    as a link to the member would (LA-8, LA-9; `links::opens`, shared),
    and the view opens the room through `OpenKind::Target`. Built
    2026-12-13 (M6 13A): with no joined direct room the core answers
    `AskChat`, and the panel asks whether to start one, an `AlertDialog`
    (`kyubi.panel.members.<p>.chat`, key context
    `Navigation Members chat_asking`, the snapshot's `chat` with the
    member's key, automation protocol 23) that keeps the member it asks
    about while the selection moves. `room::StartDm` (`enter`) sends
    `MembersCommand::StartChat`, whose actor asks `link_opens` again,
    confirmed, over the direct rooms the client holds then: one joined
    meanwhile opens, and otherwise the core's `Chat` creates the room
    through `links::start_dm` (`create_dm`, inventory row 47, now naming
    both paths; log event `account.member_chat_started`).
    `room::CancelStartDm` (`escape`) drops it; `members::OpenChat` is
    refused while it waits, and so is the question while the report
    dialog is open. Tests: `kyubi-matrix`'s
    `members::a_confirmed_chat_opens_the_direct_room_or_creates_one`
    (mock server: one `createRoom`, `is_direct`, inviting the member)
    and `kyubi-ui`'s
    `workspace::view_tests::members::a_member_without_a_direct_room_is_offered_one_and_it_starts_on_yes`;
    compiled under `just check`, first run in CI. While the account
    creates the room the panel asks no new question and starts no second
    chat, so one yes creates one room (the view test
    `a_chat_being_started_blocks_a_second_one`). Left: a member who is
    another local account is asked about and started like any other
    ([Q239](docs/open-questions.md#for-the-user) covers this path too);
    the account's own member, whom the list includes, is offered a chat
    with itself, and refusing that is a decision over plain data for the
    core (inputs: whether the member is the account; wanted: no question
    and no `Chat` for it), not a shell rule; and `reporting::ReportUser`
    opens its dialog even while the question waits (the question's keys
    are then out of reach until the report closes), since the report
    dialog's code does not read the question. `v` and `s` (open right,
    below) are not bound in the members view.

  - A live `uniform_list`. Built 2026-12-07 (M6 R7-C):
    `MembersCommand::Open` makes the actor follow the room: room event
    handlers for `m.room.member` and `m.room.power_levels`, which the
    SDK calls after it has written the sync to the store under sliding
    sync as under `/sync`, read the list again from the store
    (`Room::members_no_sync`, no request) once per burst and send it as
    `MembersEvent::List`; the view sends `MembersCommand::Close` when no
    members view shows the room, which removes the handlers. `Refresh`
    (`r`) reads through `Room::members`. The rows are a `uniform_list`
    inside `.list`; only the rows on screen are elements, so tests read
    the snapshot.

  - Where the selection goes when the list changes under it is not
    decided: the item "The members view's selection when its list
    changes" below, for the verus-specifier.

  - User IDs ([Q207](docs/open-questions.md#for-the-user), the owner's;
    the default on record is no). Built: no user ID reaches the view,
    its accessibility IDs or its snapshot; a member without a display
    name shows as "A member without a display name". What a yes would
    change is in Q207.

  - Tests (M6 R7-C; compiled under `just check`, first run in CI):
    `kyubi-matrix`'s
    `members::the_members_arrive_by_key_with_membership_power_and_role`,
    `members::a_creator_of_a_version_12_room_has_the_creators_power`,
    `members::an_unknown_room_is_refused_without_a_request`,
    `members::an_open_list_follows_a_member_who_joins` (the list sent
    again from the store, none after `Close`) and
    `members::a_members_direct_room_is_found_and_none_is_refused` (mock
    server); `kyubi-ui`'s
    `workspace::view_tests::members::the_members_view_orders_filters_and_follows_its_list`
    and
    `workspace::view_tests::members::opening_a_member_opens_their_direct_room_through_the_panels_account`.

  - A T1b step through `kyubi-ctl`, on R17-A's list (M6 plan): with a
    seeded room of several members and a direct room between the seeded
    user and one of them, `space o m` from the room's timeline; the
    `members` model lists the joined members in §38's order with their
    roles; `/` and a typed filter narrow it and `escape` clears it; `]`
    shows the invited; a peer who joins while the view is open is listed
    without `r`; `j` and `space r u` report a member; `enter` on the
    member with the direct room opens that room's timeline. Built
    2026-12-14 (M6 task 16C), passed in CI run 49186555229 (2026-12-14),
    gui-linux and gui-windows: `kyubi-e2e/tests/gui.rs`'s
    `with_the_members_view_members_are_ordered_filtered_followed_and_chatted_with`,
    in its own instance with account 1 alone: `space o m` from `hall`'s
    timeline; the joined members in §38's order (checked over the
    snapshot's own role, power and name, so either room version's
    creator passes) with peer-b a moderator at 50 and the account a
    user; `/`, `peer-b` typed and `escape`; `peer-a` invites `kyubi-b`,
    `]` lists it as invited, `[` goes back, and `kyubi-b`'s join from
    another client is listed without `r`, still in order; `enter` on
    `peer-a` asks (`AskChat`, the snapshot's `chat` naming the member),
    `enter` (`room::StartDm`) creates the direct room and focuses its
    timeline, and `enter` on `peer-a` again opens that room, once,
    asking nothing (asked again while the account's `m.direct` has not
    come back through sync, the question is dropped and the open
    retried, for a minute at most). The direct room is the one the step
    makes, not a seeded one: a seeded direct room of `kyubi-a` would
    list in its navigator's pinned tab, which the two-account test polls
    to hold `general` alone. Reporting a member (`j`, `space r u`) stays
    the two-account test's `report_from_timeline_and_members`. Not
    tested: `v` and `s`, which are not bound in the members view
    (above); binding them is app behaviour, outside this test task.
    Untested live by hand: none of the R7-C behaviour has run in the
    live app yet.

- [ ] The members view's selection when its list changes, for the
      verus-specifier (the item "The members view" above;
      [verification.md §38](docs/verification.md#38-member-order-and-filter),
      whose "Not proved" leaves it open). Where the selection goes when
      the members listed change under it is a decision over plain data
      with no core function. Since 2026-12-07 (M6 R7-C) the shell keeps
      the selection on its member's key while that member is listed and
      selects nothing otherwise, after a new list, a filter change or
      another membership shown. Inputs: the selected key, the keys
      listed before in order, and the keys listed after in order. Wanted
      property, for the specifier to settle: a member still listed stays
      selected; the answer is a listed key or none; and what is selected
      when the member is no longer listed (none, its neighbour by the
      old order, or the first), in keeping with the navigator's
      `move_selection` (NV-1 to NV-5). Done when the core has the
      function with its `ensures` and the members view calls it.

      Specified on 2026-12-12 by the verus-specifier (M6 task 1B),
      proved the same day by the verus-prover (M6 task 2A), and not yet
      called: MB-8, `selection_after`
      ([verification.md §38](docs/verification.md#38-member-order-and-filter)),
      in the frozen-spec commit "Freeze the spec of the members view's
      selection (MB-8)". It takes the keys listed now, in the order
      drawn, and the selected key, and answers the selected member's
      place or none: the selection is dropped, as the design says and
      the view does, and neither a neighbour nor the first member is
      selected in its stead, so the keys listed before are not an input.
      The owner confirmed that reading the same day
      ([Q250](docs/open-questions.md#for-the-user)).

      Done by the verus-prover (plan task 2A, 2026-12-12): the body of
      `selection_after` and the proofs of its three lemmas, against the
      frozen spec; the gate on `kyubi-core` has no error in `members`,
      and Verus rejected every planned mutant (ledger entry "Member
      order and filter (the selection after a list change)").

      Open for the shell (plan task 3C): the members view asks
      `selection_after` for every list it is about to draw and before
      every step, as "When the view asks" says there; its own search for
      the key goes.

      Done by plan task 5T3 (2026-12-13), by neither Verus role
      ([D77](docs/architecture.md#decision-records)): the independent
      test in `kyubi-ui`'s `member_order_tests`, its expected values
      written from [ui-and-keyboard.md](docs/ui-and-keyboard.md#views),
      this item and the answer to Q250 and not from the specification
      functions: `mb8_the_selection_stays_on_its_member_or_is_dropped`,
      every list of up to four keys out of three against no selection,
      each key and a key never listed, by the standard library's search
      (a list that holds a key twice, which the view never draws, is
      checked only for a place that holds the key), and
      `mb8_the_designs_cases`. Checked 2026-12-13 against the proved
      body and against the frozen spec's stub, in a scratch crate on
      `kyubi-core` alone: it passes on the one and fails on the other.

- [ ] The polls module, what is left after 2026-12-06
  ([features-and-mscs.md](docs/features-and-mscs.md#limits-of-the-module-path),
  MSC3381). Left:
  - The `/poll` slash command. Built 2026-12-07 (M6 R1-C):
    `/poll <question> | <answer> | ...` in a timeline or thread panel's
    composer splits its text at each `|` into the question and the
    answers, asks the core's `check_poll_draft` (PL-17) and dispatches
    `polls::Create` for a poll of one selection with its results shown;
    a refused draft stays in the composer with the actor's sentence for
    the fault (`kyubi_matrix::account::polls::draft_text`), and `/poll`
    alone opens the dialog. Test: `kyubi-feature-polls`'s
    `module::the_poll_command_makes_a_create_the_core_allows` (compiled
    under `just check`; CI's test job is its first run). From a thread
    panel the poll starts in the room's timeline, as `polls::Create`
    does from anywhere, and `/poll` alone is refused there, since the
    host opens the dialog in timeline panels only; whether a thread
    panel should start a poll in its thread or open the dialog is the
    owner's to say.
  - The owner kept the toggle's readings
    ([Q149](docs/open-questions.md#for-the-user), 2026-12-06) and
    decided which ballot a vote starts from
    ([Q150](docs/open-questions.md#for-the-user),
    [D67](docs/architecture.md#decision-records)). Built 2026-12-06 (run
    F8): the whole of a vote is the core's `vote_ballot`
    ([verification.md §26](docs/verification.md#26-poll-tally), PL-18
    and PL-19), which the actor asks with the events it holds, where
    their back-fill stands and the account's own responses still on
    their way. The actor notes each response when the room's send queue
    takes it and drops the note once the event the queue says the server
    made of it is among those held, or when the queue reports it
    cancelled. A vote after a failed back-fill is refused
    (`PollError::Incomplete`, said in the status line like every poll
    refusal). Tests: `kyubi-feature-polls`'s `ballot::` (the core
    against a model), and `kyubi-matrix`'s
    `polls::a_toggle_sends_the_cores_next_ballot` (a second toggle
    before the echo keeps the first answer),
    `an_echoed_response_no_longer_stands_in_for_the_tally` and
    `a_vote_after_a_failed_backfill_is_refused`. What was left then:
    - a failed back-fill is asked for again: built 2026-12-07 (M6 R9-B)
      to the frozen reading of
      [Q179](docs/open-questions.md#for-the-user), which the owner may
      still change. The rule is the core's
      `kyubi_core::poll::BackfillWatch`
      ([verification.md §26](docs/verification.md#26-poll-tally), PL-20
      to PL-25, proved 2026-12-07). The aggregator
      (`kyubi_matrix::account::polls`) keeps a watch in each poll's
      entry in place of `finished` and `complete`, begins it with the
      poll's first back-fill, steps `ended` when a back-fill ends with
      its number and a seed drawn from the operating system for that
      call (`getrandom`, now a normal dependency of `kyubi-matrix`),
      arms one timer for each wait and steps `due` when it fires; the
      vote path steps `voted` after reading `standing`, under one lock,
      and asks for the back-fill the watch asks for. Each watch carries
      a tag no other watch of the account had, every back-fill and timer
      carries its watch's tag, a report under another tag is dropped,
      and dropping a room's polls stops its back-fills and timers. With
      no seed from the operating system no timer is armed and only a
      vote asks again (`account.poll_backfill_unseeded`). New log events
      `account.poll_backfill_asked` and `account.poll_backfill_waiting`.
      Tests: `kyubi-matrix`'s `polls::`
      `a_failed_backfill_is_asked_again_after_the_cores_wait`,
      `a_vote_on_a_failed_poll_asks_again_and_the_next_vote_goes_through`
      and `a_dropped_polls_wait_asks_nothing_of_the_new_watch` (the wait
      injected through `Polls::with_waits`), and the unit tests
      `a_failed_end_waits_and_the_wait_asks_again` and
      `a_dropped_watchs_reports_reach_no_later_watch` in `polls.rs`
      (compiled under `just check`; CI's test job is their first run);

    - a response still in the send queue from an earlier run of kyubi is
      noted: built 2026-12-07 (M6 R9-B). The notes are kept for the room
      rather than in the poll's entry, so they outlive it and wait for
      the poll's row; when the actor starts to watch a room's queue it
      notes each response `subscribe` hands over, ahead of the notes
      made since, in the queue's order. Tests:
      `polls::a_response_the_queue_held_before_is_noted` (a response
      held back by a disabled queue) and the unit test
      `held_responses_come_before_later_notes` (compiled under
      `just check`; CI's test job is their first run);

    - the lagged-broadcast and aggregator-ordering races: built
      2026-12-07 (M6 R9-B). A report of the queue that no note matched
      is kept, up to 64 a room, for a note made after it (a sent report
      gives the note its event, a cancelled one keeps the response from
      being noted), and an echo whose `unsigned` part carries a note's
      transaction drops the note whether or not the queue's report
      arrived, so a report that the server took a response, missed by a
      lagged broadcast, no longer leaves its note behind. Tests: the
      unit tests `a_report_before_its_note_is_found_by_the_note`,
      `a_cancel_before_its_note_keeps_it_from_being_noted`,
      `an_echo_with_the_notes_transaction_drops_it`,
      `an_echo_kept_before_the_note_keeps_it_from_being_noted` and
      `unmatched_reports_are_bounded` (compiled under `just check`; CI's
      test job is their first run). Left open:
      - a cancellation the actor misses by a lagged broadcast has no
        echo and leaves its note until the room's polls are dropped.
        Nothing in kyubi cancels a queued poll response today (no code
        holds the queue's send handle), so it cannot happen yet. Closing
        it means reading the queue again after a lag and deciding what a
        note whose transaction left the queue unseen (sent or cancelled,
        unknown which) stands for: a decision over plain data, for the
        verus-specifier (D15), with the notes and the transactions the
        queue still holds as inputs and, as the wanted property, that a
        vote never starts from a response that can no longer reach the
        server, nor drops one that may still be echoed. Done when the
        core gives that rule and an actor test of a missed cancellation
        shows the note gone. Not specified: the verus-specifier stopped
        on it on 2026-12-14 (M6 task 19B). For a transaction that left
        the queue unseen the two halves of the wanted property pull
        apart (kept, a vote may start from a cancelled response;
        dropped, a vote may lose a sent response whose echo is still to
        come, D67's fault), nothing the actor holds tells the two apart
        before the echo, and no design document chooses; a third rule,
        refusing a vote until the note is settled, is a refusal the user
        sees that none describes. It waits on the owner's answer to
        [Q319](docs/open-questions.md#for-the-user), and rests on no
        reading of Q286. What was found is in
        [verification.md §26](docs/verification.md#26-poll-tally) ("A
        missed cancellation has no rule");
      - the echo's transaction is the server's to send (verification.md
        §26, Not proved). Probed 2026-12-13 (M6 9C) with curl against
        the harness's tuwunel v2.1.0: an event sent with a transaction
        came back to the sending token's `/v3/sync` and simplified
        sliding sync (MSC4186) with `unsigned.transaction_id` set. The
        T1a assertion is built (2026-12-13, M6 9C) in `polls::round`,
        run by both rounds: a room event handler on the account's client
        (`OwnEchoes`, the aggregator's own channel) waits for the
        account's five responses to come back by its sync and checks
        that each carries its transaction. Tested in CI: run 49284749689
        (master at 3269dba1, 2026-12-14), the `e2e` job's `real` tier
        passed `polls::a_poll_is_tallied_voted_on_and_ended` and
        `polls::an_encrypted_poll_is_tallied_voted_on_and_ended`, whose
        round ends with that wait. A server that does not send it still
        leaves a note whose report was missed until the room's polls are
        dropped;

    - a T1a check of two toggles in quick succession against tuwunel:
      built 2026-12-07 (M6 R9-B) in `kyubi-e2e`'s `polls::round`, run by
      both rounds: over the account's own ballot of both answers it
      toggles the first and then the second without waiting for an echo,
      and the poll ends with no answer counted, which only a second
      toggle that started from the first one's queued ballot gives.
      Tested in CI: run 49101709361 (master at fe094e72, 2026-12-13),
      the `e2e` job's `real` tier passed
      `polls::a_poll_is_tallied_voted_on_and_ended` and
      `polls::an_encrypted_poll_is_tallied_voted_on_and_ended`, whose
      round ends with the quick toggles, and both `test` jobs passed
      `kyubi-matrix`'s `polls::a_toggle_sends_the_cores_next_ballot`.
  - A poll that roots a thread shows no thread part in the room timeline
    (the threads item).
  - An a11y step that reads a poll row's label from the live window:
    built 2026-12-07 (M6 R9-B) in the GUI tier's `poll_dialog` step
    (`kyubi-e2e`'s `gui.rs`, `poll_row_label`), since the `a11y` tier
    runs the `empty` fixture, which has no poll: once the account's own
    poll row shows, GPUI's tree (`kyubi-ctl a11y dump --unredacted`)
    holds a node labelled `poll, open: Lunch?`, the polls module's label
    as `module_rows::prepare_in` draws it. Tested in CI: in run
    49101709361 (master at fe094e72, 2026-12-13) the `gui-linux` and
    `gui-windows` jobs passed
    `gui::two_accounts_send_read_and_pool_keys_in_their_own_panels`,
    which runs `poll_dialog` and its `poll_row_label` wait on every run.

## Spikes that settle open questions

- [ ] The account actor against Synapse and continuwuity (Q7). M2 ran it
      against tuwunel only (Done, below).

- [ ] The account actor's next steps. Each needs a `kyubi-core` decision
  written and proved first (D15); M2's report gives their specs:
  - the account state after `SessionChange::UnknownToken`: built
    2026-12-05. The actor's state is the core's `AccountState`
    ([verification.md §18](docs/verification.md#18-account-state), AS-1
    to AS-8), kept in one `StateCell` that the sync task, the session
    task and the shutdown step through `after_sync`,
    `after_unknown_token` and `after_stop`. The automation protocol's
    `token_rejected` is `soft_logged_out` or `signed_out`, and the key
    pool is told of a rejection as before (KS-36). `kyubi-matrix`'s
    `account_state::` tests drive the cell through soft and hard
    rejections from every state the actor enters. Left:
    - a test of a running actor against a mock server that answers
      `M_UNKNOWN_TOKEN`, soft and hard;
    - the actor does not stop its sync and send paths by the state: the
      requests fail on the rejected token, and no send is refused
      because the account is signed out;
    - the UI shows a signed-out state's name and offers nothing for it
      but the account manager's removal (since 2026-12-07): signing in
      again is not built;
    - the edges the actor cannot take yet: unlocking, the Tor bridge,
      pausing and resuming, an unsupported server and signing in again.
      Specified 2026-12-07 by the verus-specifier as
      `kyubi_core::account_state`'s `at_restore`, `after_unlock`,
      `after_bridge`, `after_pause`, `after_resume`,
      `after_server_check`, `sign_in_again` and `after_sign_in`
      ([verification.md §18](docs/verification.md#18-account-state),
      AS-9 to AS-15), in the frozen-spec commit "Freeze the spec of AS-9
      to AS-15". No `AccountState` variant was added, so no `match` in a
      shell crate changes. Left:
      - for the verus-prover, without changing a specification function,
        a `requires` or an `ensures`: the two lemmas over runs,
        `lemma_as15_a_run_without_the_user_never_starts` and
        `lemma_as15_only_a_tor_account_waits_for_tor`. Every function
        and every other lemma verifies as committed. Proved 2026-12-07
        (M6 R5-C), each by induction over the run;
      - for the shell (`kyubi-matrix`'s actor and manager): start each
        registry entry where `at_restore` says, built 2026-12-07 (M6
        R7-A: `StateCell::restored`, with `after_bridge` asked before
        anything is built and `after_server_check` for a server without
        simplified sliding sync); step the other edges through the one
        `StateCell`, in the order and at the moments section 18's "When
        the actor steps" gives, with `after_bridge` and then
        `after_sync` asked after every step that answers `Starting`;
        replace the store exactly when `sign_in_again` answers
        `Replaces`; a test of a `tor` account whose helper exits and
        returns;
      - for the shell, since 2026-12-19 (AS-6 and AS-11 amended for the
        audit's V-1 and V-3, and the stepping rule widened after the
        verus-auditor's audit and re-audit; section 18's "When the actor
        steps"), once it takes the run-time bridge (the `kyubi-tor`
        helper item), the pause and the port rebuild: after a `Ready`
        that leaves `Starting`, start the account's `SyncService` (or
        the rebuilt client's) before asking `after_sync`; step the stop
        a pause causes through `StateCell::stopped` like any stop; (a)
        hold every start that needs a new actor (a resume, a login, an
        unlock, a restart for a changed decryption setting) until the
        account's previous actor's `Command::Stop` has been answered, if
        one was sent; (b) rebuild a `tor` account's client for a changed
        helper port inside the actor, without `StateCell::stopped`, and
        end the old service's state stream and the task that steps it
        before the new service starts; (c) in `actor::start_with` (a
        just-added account), ask `StateCell::bridge_reported` with the
        gate's state before the sync service starts, and start nothing
        while it answers `WaitingForTor`;
      - for the owner: the readings of
        [Q192](docs/open-questions.md#for-the-user);

  - the send-as check and its `SendPermit`: the timeline panel's sends
    take it since 2026-12-05; the rest is the item "Wire the send-as
    check into every send path" (SA-4 to SA-7);

  - the timeline's `VectorDiff`-to-`ListState` mapping, selection and
    back-pagination trigger; until 2026-12-07 the timeline panel drew
    its last 50 rows in a plain column and paginated once, 30 events, on
    open. Specified 2026-12-07 by the verus-specifier as
    `kyubi_core::timeline_list`
    ([verification.md §36](docs/verification.md#36-timeline-list), TL-1
    to TL-14), in the frozen-spec commit "Freeze the spec of the
    timeline list (TL-1 to TL-14)":
    - `list_call(len, diff)`: the `ListState` call for one diff
      (`Splice`, `Replace` for a set, `Reset`, `Nothing`, or `Unfit` for
      a diff that names a place the list does not hold) and the row
      count after it;
    - `selection_place`, `move_selection` (`Next`, `Prev`, `Oldest`,
      `Newest`) and `selection_after` (the old keys, the rows as they
      are, the selected key), each answering a place and whether it is
      the newest row the selection may rest on;
    - `PageWatch` (`idle`, `step`, `answered`, `replaced`): whether to
      ask for older rows, one request at a time, never past the
      timeline's start.

    Proved 2026-12-07 by the verus-prover, without changing a
    specification: the private `place_of`, `rest_from`, `rest_before`,
    `key_place`, `left_from` and `left_before`; `selection_place`,
    `move_selection` and `selection_after`; and the lemmas
    `lemma_tl4_the_selected_row_is_the_first_of_its_key`,
    `lemma_tl5_the_nearest_row_on_either_side`,
    `lemma_tl5_a_move_goes_to_the_nearest_row`,
    `lemma_tl8_the_selected_row_stays_selected` and
    `lemma_tl9_a_vanished_row_gives_way_to_the_nearest_left`, with
    `list_call`, the private `rests_at`, `PageWatch`'s four functions
    and the lemmas of TL-1, TL-2, TL-3, TL-11, TL-12 and TL-13 confirmed
    as committed (ledger entry "Timeline list", verified; the gate gave
    3,168 verified, 0 errors).

    Built in the shell 2026-12-07 (M6 R3-A), the `ListState` timeline:
    each timeline panel draws its account's mirror through a
    `gpui::ListState` of one item per mirror row (`kyubi-ui`'s
    `workspace/timeline_list.rs`, and `AccountModel::apply_timeline`,
    which asks `list_call` before each diff and applies an `Unfit` one
    to nothing; the panel then reports it and opens the timeline again).
    The selection is a row key moved by `move_selection` (`j`, `k`, and
    the new `timeline::SelectOldestRow` on `g g` and `home`,
    `timeline::SelectNewestRow` on `shift-g` and `end`), placed by
    `selection_place` for a selection by key (`SelectRow`, `GoToPinned`,
    `SelectThreadRoot`, a hint) and by `selection_after` after each
    batch and after a gate or a setting changed what the rows show. One
    `PageWatch` per timeline shown, shared by its panels and dropped
    when the timeline is built again (`FeatureState::take_rebuilt`),
    stepped after a scroll event, a move and a batch that changed the
    rows; the actor's new `Command::Paginate` loads `PAGE` (20) events
    back on a task of its own and answers `PageAnswer`, which is
    reported to the watch that asked, a failure, a dropped answer and a
    refused command included. Tests:
    `workspace::view_tests::the_selection_follows_its_row_across_a_splice`
    and `the_timeline_asks_for_older_rows_one_request_at_a_time`, and
    the T1a test `the_actor_answers_a_request_for_older_rows`; compiled
    under `just check`, first run by CI. Left:
    - rows hold no focus handle, so the selected row does not take GPUI
      focus and `Replace` splices with none (ui-and-keyboard.md,
      Keyboard selection and focusable rows);
    - done 2026-12-22: `ctrl-d`, `ctrl-u`, `pagedown`, `pageup` and
      `g u` have their actions (§36 reading 13);
    - a page whose rows arrive before its answer stops `g g`'s loading
      until the next move ([Q170](docs/open-questions.md#for-the-user));
    - scrolling, revealing and the tail state run only in a live
      session; no view test lays the list out and scrolls it;
    - two readings wait on the owner:
      [Q157](docs/open-questions.md#for-the-user) (whether a focused
      timeline always has a selected row) and
      [Q158](docs/open-questions.md#for-the-user) (`j` from no
      selection, built as the newest row);

  - the navigator's lists (the §14 item above) and its selection moves:
    since M3 (2026-12-01) the room tree's selection, the account rail
    and the space tabs move with a clamp in `kyubi-ui`, and each tab
    lists its rooms in the SDK's order;

  - the reveal decision for `snapshot --unredacted` and `logs --show`.

  Also left: receipts (none are sent; tracking is off), the composer as
  a `TextareaState` with no completions, the start delay (D11), and the
  media fetcher (Q73). `build_client` departs from the
  [companion's table](docs/implementation/matrix-sdk.md#building-a-client)
  in one way left (the third, no `with_encryption_settings`, closed in
  M5 on 2026-12-02, Done below). The second, `homeserver_url` where the
  table has `server_name_or_homeserver_url`, is closed since 2026-12-13
  (M6 task 9B): on the onboarding stage `build_client` resolves what the
  user typed through `.well-known` discovery, the core judging the host
  the SDK contacts first (`first_contact`) and then the host the answer
  names, before the client's first request to it; a login response's
  `well_known` no longer moves the homeserver
  (`respect_login_well_known(false)`); `login_password` builds the
  account's client for the resolved homeserver and `Manager::add`
  records it in the registry (`resolved_homeserver`). Tested, in tests
  CI runs and this machine did not: `kyubi-matrix`'s `tests/account.rs`
  (`onboarding_resolves_the_server_name_through_well_known`,
  `onboarding_refuses_a_discovered_homeserver_the_core_refuses`,
  `onboarding_judges_the_host_a_bare_server_name_first_contacts`,
  `onboarding_without_well_known_keeps_the_typed_url`). Not exercised:
  discovery over an onion server name
  ([Q14](docs/open-questions.md#settled-by-a-test-or-prototype)), and a
  live account added by a bare server name. Left:
  - no `connect_timeout` or `read_timeout` on the reqwest builder; Tor
    needs longer waits than a direct route (Q41). Checked 2026-12-13 in
    matrix-sdk 0.20.0's source (M6 task 9B): the SDK's own client sets
    neither either (`HttpSettings::default` has `read_timeout: None`,
    and `make_client` never calls `connect_timeout`); it sets only a
    total per client, which kyubi's client gets per request from
    `RequestConfig` (30 s by default, `DEFAULT_REQUEST_TIMEOUT`), and
    that total includes the connect. So a `direct` client already waits
    as the SDK's own does. What is left is a choice of values: how long
    a `tor` or `tor-external` client waits to connect (circuit building
    included) and in total per request, and whether `direct` sets a
    connect bound below the total. Q41 records the Tor values as not
    chosen, and no design document or decision record chooses them, so
    nothing is built: values chosen go in a decision record first.
    Before a `read_timeout` is set, read reqwest 0.13.5's source for
    when it runs; one below the sliding-sync long poll would end healthy
    requests.

  Since M5 (2026-12-02) `login_password` waits for the SDK's encryption
  setup with no bound of its own. matrix-sdk 0.20.0 retries a request
  that fails with a transient error (5xx, 429) for up to 15 minutes in
  total when its `RequestConfig` has no retry limit (`make_backoff`,
  `http_client/native.rs`), so a login against a failing server can
  stall that long per request. Bound it with Q41's timeout values, or
  report the wait to the UI. Not built 2026-12-13 (M6 task 9B): a
  `tokio::time::timeout` around `wait_for_e2ee_initialization_tasks`
  would leave the SDK's task running, since it holds its own handle on
  the onboarding client, writing the stores beside the account's own
  client. The bound belongs in the onboarding client's `RequestConfig`
  (a `retry_limit` or `max_retry_time`, which `make_backoff` reads with
  kyubi's client too, since the SDK's `HttpClient` wraps any reqwest
  client with the builder's `RequestConfig`); its value is the same open
  choice as the timeouts above.

- [ ] Kyubi's state at rest wired into the app (D14, D32). Built (M2 and
      M3): `kyubi_matrix::storage` (the `SecretStore` trait, the OS
      keyring and the fixture store, the per-account store key, the
      state key, the sealed `accounts.enc`, the session in the keyring
      or `session.enc`); `kyubi` picks the store with
      `kyubi_core::storage::choose_secret_store`; `build_client` opens
      the stores under the account's key; the session is written after
      login and on every `TokensRefreshed`; `AccountBook` writes each
      new account's registry entry with `next_account_label`,
      `next_order` and its profile (D37); the registry's homeservers are
      the automation gate's stored list. Evidence:
      `crates/kyubi-matrix/tests/storage.rs`. Restoring accounts at
      startup is built since 2026-12-07 (M6 R7-A,
      [D73](docs/architecture.md#decision-records), proposed; Q71 and
      Q72 answered): `Manager::restore` lists every registry entry when
      the window opens, in `order` and in the state `at_restore` gives
      it, and starts each account the core puts in `Starting` after its
      own delay, its client built from the `/versions` answer its store
      holds; a second `fixture login` of the same user finds the account
      again by its `acct-id` (protocol 17). Evidence, which only CI
      runs: `kyubi-matrix`'s
      `restore::an_added_account_restores_offline_with_its_stored_rooms`
      (an account added through the account manager restores after a
      restart, its stores opened under its key, without its server) and
      `restore::as9_entries_start_paused_locked_or_starting_and_only_starting_ones_wait`,
      and `kyubi-ctl`'s
      `a_second_fixture_login_of_the_same_user_finds_its_account`. A
      relaunched instance lists its accounts on the rail and syncs them:
      the T1b test
      `gui::with_the_window_relaunched_its_accounts_return_to_the_rail_and_sync`
      (2026-12-14, M6 17A) logs two accounts in, relaunches the
      automation build on the same root with nothing logged in after it,
      and finds the same `acct-id`s, labels, rail order and marker
      colours, both accounts `syncing` after their start delays, and in
      each account's `general` a message sent after the relaunch. It
      passed in both gui jobs of CI runs 49202663666 and 49207666917.
      Not checked: a `just dev-run` on a root that holds accounts, where
      the OS keyring holds the secrets instead of the fixture store. The
      passphrase fallback with `keys.enc` was built on 2026-12-23 (D392,
      under Done). Left: that check; `session/windows.enc`; and the size
      of an `OAuthSession` (Q37). Done when those are.

- [ ] The `kyubi-tor` helper and its supervisor, what is left after M4
      (Done, below;
      [privacy-and-security.md](docs/privacy-and-security.md#the-kyubi-tor-helper)).
      The app starts the helper with the first `tor` account and stops
      it after the last, with `network.tor.bridges` and the startup
      delay's bound, and has "Restart Tor"
      ([D312](docs/architecture.md#decision-records), 2026-12-22; Done,
      below). Left: `dormant`, which needs the paused-account state and
      `network.tor.dormant_when_idle`; rebuilding a running account's
      client when the helper's port changes
      ([Restart](docs/privacy-and-security.md#restart), step 5);
      `network.tor.transports`; a segment for Tor in the status bar and
      "waiting for Tor" on an account that was restored (the login form
      shows both); `.well-known` discovery over an onion server name
      (Q14's remainder); a test that `kyubi-tor` stands beside the
      installed `kyubi`, where `HelperCommand::beside_executable` looks
      (`app.yml` builds both); and the `tor` tier in Linux CI. Delays
      are whole seconds ([Q120](docs/open-questions.md#for-the-user)).
      Done when a `tor` account added through the app survives a helper
      restart on a new port, with each gate opening after its own delay.

- [ ] IPv4-only `direct` clients, what is left
      ([D43](docs/architecture.md#decision-records)): a change to
      `network.direct.ipv4_only` applies only to accounts added after
      the next start, because the binary reads it once for the account
      manager; and the leak harness has no `direct` run with it on. Done
      when a settings write rebuilds the `direct` accounts' clients and
      `just leak-test` covers the IPv4 binding.

- [ ] The screen-capture exclusion beyond its first form
      ([D42](docs/architecture.md#decision-records)). Built (M4,
      2026-12-01): the setting, `SetWindowDisplayAffinity` on Windows,
      the core's fallback on a failed read (SC-1 to SC-4) and a
      status-line notice
      ([privacy-and-security.md](docs/privacy-and-security.md#screen-capture)).
      Left: keeping "notice shown" across runs, which waits on D32's
      window state file, so the notice now returns on every start; the
      built-in `private` profile; `NSWindow.sharingType` on macOS and
      the "no effect" label on Linux.

- [ ] The settings editor beyond its second form. Built (M3, 2026-12-01;
      rebuilt 2026-12-21, D150): `kyubi_ui::settings_editor`, opened by
      `workspace::OpenSettings` or the window bar's settings button for
      the focused panel's context, editing the application, profile and
      account files through `Settings::write`, with a scrolling list
      under section headings, search with `@modified`, `@tag:`,
      `@scope:`, `@id:` and `@feature:`, and a checkbox, drop-down list
      or text field by the value's type
      ([ui-and-keyboard.md](docs/ui-and-keyboard.md#settingseditor)).
      Left, from
      [configuration.md](docs/configuration.md#the-settings-ui): the
      filters `@stored:`, `@managed` and `@deprecated`; an editor for a
      map's entries in place of JSON; the row menu ("Use for all
      profiles" (D145), copy ID, copy as JSONC, YAML or TOML, open in
      file); condition-block targets and the user's lock file; fan-out
      to all accounts in a room; the confirmation before moving a
      security-ordered setting toward its unsafe end; hiding deprecated
      settings; the settings text view and the Problems panel; and
      writes off the UI thread. A file edited outside kyubi is seen only
      at the next start until the watcher exists (the settings store
      item below). Done when each is built or dropped from
      configuration.md.

- [ ] Settings per profile, account and room
      ([D145, D146](docs/architecture.md#decision-records),
      [plan](docs/plans/settings-scopes.md#work)). Built 2026-12-21: the
      max scopes, and every reader resolves for its window's or
      account's profile. Built 2026-12-22: the editor's "All profiles"
      (D150). Built 2026-12-22: what cannot be read counts as its safest
      value (D147), and a room's and a space's own values are sealed in
      the account's `rooms.enc`, changed through its actor
      (`Command::ChangeRoomSettings`). Built 2026-12-22: the editor of
      one room or space, opened from its menu, and
      `room::ResetSettings`. A profile the account manager was not told
      of at the start refuses every login without Tor, saying that
      `network.require_tor` is on. It is told of `default`, the
      registry's profiles and those with a settings directory, so a
      profile made while kyubi runs, or an empty one without a
      directory, needs its settings resolved when the login asks, before
      profiles can be made in the app. `switch_profile_now`, which
      nothing calls yet, lifts the capture exclusion of the profile it
      leaves before that profile's last frame is replaced: lift it only
      after the new profile's first frame, by a rule beside SC-1 to
      SC-3, with a test, before a switch is offered. To do, in the
      plan's order: the move of old plain tables into the sealed file,
      and dropping a room's values when the user forgets it, once the
      app can forget a room; presets; the two-window theme test (Q424).
      Q423 is open. Done when a view test sets a setting on two profiles
      and one room and each context reads its own value, and a test
      shows that no file under `<config>` holds a room ID after a room
      edit.

- [ ] Sealed settings edited as text, and from a terminal
      ([D620 to D622](docs/architecture.md#decision-records),
      [configuration.md](docs/configuration.md#editing-sealed-settings-as-text)).
      Built 2026-12-23: an account's own settings are sealed, and the
      settings store gives out, checks and takes back the text of one
      account, room or space. To do: the temporary file and its session
      in the settings editor, by `kyubi_core::sealed_settings`'s
      `text_edit_step`; a `kyubi config` subcommand that edits the same
      texts, authenticated as `kyubi logs` is (D74); the move of old
      room tables from an account's text into `rooms.enc`
      (`Settings::fold_rooms`); and a change to `rooms.enc` that starts
      from the file, under a lock, as one to `settings.enc` does. Done
      when a test edits each scope through a file and finds every
      comment again, none is left after an end or a crash, and the
      command and the app keep each other's changes.

- [ ] Kyubi's data on Windows in the folder that does not roam (B621,
      [bug-ledger.md](docs/bug-ledger.md)). `<data>` should be
      `ProjectDirs::data_local_dir`
      ([privacy-and-security.md](docs/privacy-and-security.md#saved-files))
      and is `data_dir`. Existing data has to move whole, before
      anything opens it, or stay usable where it is. Done when a new
      start on Windows writes nothing under the roaming folder but
      `<config>`, and an old one's accounts are still there.

- [ ] A lint for settings read in too broad a place (B98,
      [bug-ledger.md](docs/bug-ledger.md)). A setting whose max scope is
      `room` can be read for `Place::Account` alone, and a room's own
      value is then ignored without a word. Wanted: a check, in the
      registry's tests or `just lint`, that each such read outside the
      account actors is on a list with its reason. Done when removing an
      entry of the list fails the check.

- [ ] The settings store over the core's layer model. Built (M3,
      2026-12-01): `kyubi_settings::store::Settings` reads every scope
      file with the core's `permits`, builds a context's layers for
      `LayerStack::new`, answers `get`, `inspect` and typed groups, and
      writes through `Settings::write`, confirmed against
      `expected_after` (SR-20) with an atomic rename
      ([configuration.md](docs/configuration.md#as-built-in-kyubi-settings);
      evidence in `crates/kyubi-settings/tests/`: `resolve.rs` with
      configuration.md's worked examples 1 to 6, `write.rs`,
      `convert.rs`). Left: the watcher (the store records its own
      writes' hashes for it); built-in profiles and conditional
      defaults; and the actors' use of the store (the GUI's began
      2026-12-01: the settings editor and account markers). Done when a
      file edited outside kyubi re-resolves its contexts.

- [ ] `kyubi config`: the parts left after the first subcommands. Built
      (M3, 2026-12-01): `check`, `path`, `defaults`, `schema` and
      `get <key> [--explain] [--profile <name>]`
      ([configuration.md](docs/configuration.md#where-diagnostics-appear)).
      Left: miette rendering of `check`; `defaults --format`
      `jsonc|yaml|toml`; `get` for an account, room or space context,
      which needs the account registry without opening the keyring;
      `config convert`; and the machine policy directory, whose
      locations are only proposed, so `kyubi` passes none to the store
      yet. Done when each is built or dropped from configuration.md.

- [ ] Settings registry and schemas: the parts left after the first
      registry. Built (M3, 2026-12-01): `#[derive(Setting)]` and
      `#[derive(SafeOrder)]` in `kyubi-settings-macros`, the inventory
      registry and the keys in `crates/kyubi-settings/src/groups.rs`,
      and `kyubi config schema`, which writes the four scope schemas
      from the core's `permits` answer, only those whose text changed
      (`kyubi_settings::schema::write_schemas`). Left: the write at
      startup, the keymap and theme schemas, conditional defaults,
      runtime enums (`replace_subschema`), and the registry test that
      inline code spans in descriptions name registered keys. Done when
      kyubi writes the schemas at startup and an editor completes keys
      from them.

- [ ] Tests for the key pool's rejected-token and own-decryption paths
      ([accounts-and-crypto.md](docs/accounts-and-crypto.md#the-local-key-pool),
      KS-32, KS-33, KS-36). Since 2026-12-02 the account actor tells the
      pool of a rejected token (`KeyPool::token_rejected`, which ends
      the account's candidacy and drops the results it decrypted) and of
      a row its own client decrypted (`Ask::Decrypted`, which stops the
      row waiting). No test drives either: the T1a and T1b key-pool
      tests pass without them. Since 2026-12-03 the unit test
      `a_rejected_token_reverts_what_the_account_decrypted_for_another`
      in `kyubi-matrix/src/key_pool.rs` shows a rejected token reverting
      a row the account decrypted for another and asking that row again
      of every candidate. Left: a test that shows a row that stops
      waiting once the account's own client decrypts it.

- [ ] Decrypt from any device with the shield before the row's time, and
      `encryption.send_to` as a setting
      ([D135](docs/architecture.md#decision-records),
      [accounts-and-crypto.md, Shields](docs/accounts-and-crypto.md#shields)).
      Built 2026-12-21: `encryption.receive_from` defaults to
      `any-device`; `encryption.send_to` is registered (account,
      `tighten-only`, `verified-devices` ⊑ `cross-signed-devices` ⊑
      `all-devices`) and reaches `with_room_key_recipient_strategy`
      through `ClientSpec::send_to`, `ClientSettings::send_to` and
      `Manager::with_send_to`; a row head draws the SDK's red or grey
      shield before the time (`kyubi-ui` `workspace/trust_mark.rs`),
      with its words in a tooltip, a `Status` node and the row's label.
      Tests, passed in on-ci runs 50784207447 and 50785379005
      (2026-12-21): the registry and resolver tests and schema snapshots
      of `kyubi-settings`, `send_to_maps_to_its_recipient_strategy`,
      `the_restore_resolves_receive_from_in_each_accounts_own_context`
      (now with `send_to`), and the view test
      `a_shield_stands_before_the_time_of_a_row_that_has_one`. An
      undecryptable row says why (`rows::Utd` from `UtdCause`, or the
      key pool's own read for a refusal), tested by
      `an_undecryptable_row_says_why`. Left: the shield in the
      automation snapshot's row (a protocol bump);
      `encryption.strict_shields` registered and read with
      `get_shield(true)`; a T1a test in which a peer without
      cross-signing sends to kyubi and the row arrives decrypted with
      the `unsigned device` shield, and one in which each
      `encryption.send_to` value decides who gets the room key (the
      built client's strategy cannot be read back, matrix-sdk 0.20.0
      `base_client()` is `pub(crate)`), and a pooled pair on the default
      `any-device` (every pool test attaches with
      `cross-signed-or-legacy`); an account added while kyubi runs is
      built with `encryption.send_to` and `encryption.receive_from` as
      resolved at start, not after a settings write since
      (`Manager::with_send_to`, as `with_receive_from` since
      2026-12-12); and the shield beside the text of a red-shielded
      message where kyubi shows it without its row: a desktop
      notification, a reply preview, the pinned-events list and a thread
      summary (shell review of D135, 2026-12-21).

- [ ] A changed `encryption.receive_from` or `encryption.send_to`
      restarts the account's actor
      ([matrix-sdk.md, Building a Client](docs/implementation/matrix-sdk.md#building-a-client)).
      The settings are registered and read when an account starts
      (2026-12-12; `encryption.send_to` 2026-12-21), so a change made
      while the account runs applies only at its next start, which the
      settings editor says beside them and `encryption.backup_download`
      since 2026-12-23. What made it more than a stop and a start is
      built since 2026-12-23 for a changed connection (D541):
      `Manager::restart` hands the key table on, and the window's
      `take_over` has the account's open tabs ask again. Left: the
      core's `may_restart` allows a restart for a connection or a new
      circuit alone, so a changed setting needs a reason of its own
      there, and `Manager` has to read both settings again at a restart.
      Done when a settings write that changes an account's resolved
      value restarts that account's actor with the new value (and no
      other account's), and a test shows the pool's record of the value
      change with it.

- [ ] Encryption in the UI
      ([accounts-and-crypto.md](docs/accounts-and-crypto.md#encryption-per-account)).
      Built (M5, 2026-12-02): the actor's commands and events for
      verification, recovery, backup and device state, and invites with
      the Q70 choices (Done below). Built (M6, 2026-12-07, R8-A): the
      verification panel in the account's context, with its five flow
      actions bound to keys, asked of the core (`allowed`, `permits`)
      and readable in the snapshot (protocol 16); `shift-v`
      (`members::RequestVerification`) in a members view; the recovery
      key's one-time display, copied only marked
      (`kyubi_ui::secret_clipboard`, Windows only), and the masked
      recovery-key field; the view tests
      `a_verification_is_accepted_and_its_emoji_confirmed`,
      `a_member_is_asked_to_verify_from_the_members_view` and
      `the_recovery_key_is_shown_once_and_never_snapshotted`
      (`kyubi-ui/src/workspace/verification_tests.rs`), compiled by
      clippy here and run by CI only. Left: opening the panel when a
      request arrives, which needs an open from the layout core that
      leaves focus where it is (now a notice names the account; item
      below). The failed-invite notice
      ([When the history share fails](docs/accounts-and-crypto.md#when-the-history-share-fails-q70))
      cannot name the cause: matrix-sdk 0.20 returns one error for the
      share and the invite request. Done when a `TestAppContext` test
      accepts a verification and compares emoji through named actions
      and the snapshot (written, 2026-12-07; its first CI run is
      pending), and the T1b tier does the same in the window (R18-A).

      Built (M6, 2026-12-13, plan task 12B): the marker's "unverified
      device", "recovery not set up" and "recovery incomplete" states, on
      the rail and in timeline and composer headers, each the name of one
      status value (`verification::CryptoMark`), in the accessible labels
      and in the snapshot's account `marks` (protocol 20); the unit test
      `the_marker_names_each_encryption_state_that_has_a_mark`. The space
      browser's and thread panels' markers do not draw them. The selected
      member's identity in the members view, from `MemberIdentityStatus`
      through the panel's account, asked when the selection moves and
      again on `members::Refresh` and on the account's verification
      events, in the `.identity` status and the snapshot's `identity`;
      the view test
      `the_selected_members_identity_is_read_through_the_panels_account`
      (compiled by clippy here, run by CI; line, command and test were removed on 2026-12-23, D497). The invite dialog
      (`invite::Open`, `space i u` in a timeline; the user ID read by the
      core's parser through `Invitee::parse`, its field's value kept out
      of the accessibility tree and the snapshot) and the failed-invite
      notice in the room's timelines, with `invite::RetryWithHistory`
      (`space i r`) and `invite::SendWithoutHistory` (`space i w`), each
      taking the invite's key and refusing without one when several
      wait; the snapshot's timeline `invite` and `failed_invites`
      (protocol 20); the view test
      `a_failed_invite_waits_for_the_users_choice`
      (`kyubi-ui/src/workspace/invite_tests.rs`, compiled by clippy
      here, run by CI).

      Built (2026-12-17): verifying this device from the window. The
      panel asks the account's other devices
      (`verification::VerifyDevice`) or takes the recovery key, each of
      its actions has a button, and a banner in the navigator and a
      button in the account manager lead to it while the device is
      unverified. View tests
      `this_device_asks_the_accounts_others_to_verify_it`,
      `an_only_device_is_told_to_use_the_recovery_key` and
      `the_window_leads_to_an_unverified_device`; the T1a test
      `e2ee::a_second_device_verified_by_the_first_reads_old_messages`.

      The panel opens by itself when a request arrives since 2026-12-22;
      the view's attention to a new tab out of sight is open in
      [Q251](docs/open-questions.md#for-the-user). Left: the invite dialog's
      sentence when the invitee is another local account, which needs
      an own-account decision for invites: for the verus-specifier, an
      answer over the account's user ID, the typed user ID and the
      profile's user IDs as read (or unread), whose property says when
      the dialog names the invitee as one of the user's accounts.
      `key_verification::party` (KV-13) answers this for verification
      only, and the list it reads waits on
      [Q258](docs/open-questions.md#for-the-user); whether the dialog
      then asks before sending is the owner's
      ([Q312](docs/open-questions.md#for-the-user)). The space browser's
      and thread panels' markers. R18-A is done (2026-12-14, M6 14C and
      17A): in the window, with `kyubi-ctl peer verify` as the other
      user, the panel accepts a peer's request and compares the emoji
      through `verification::Accept`, `AcceptSas` and `Confirm`
      (`gui::with_the_verification_panel_a_peers_request_is_accepted_and_its_emoji_compared`),
      and the app's own request goes from the members view through
      `StartSas` and `Confirm`
      (`gui::verification_with_a_peer_user_runs_through_the_panels_named_actions`);
      both passed in both gui jobs of CI run 49207666917 (`gui-windows`
      in job 151379741140 and its rerun 151385646503). The panel is
      opened by `verification::Open`, never by the arriving request
      (Q251).

- [ ] Whether a verification request may go out while another with the
      same user is going is decided in the shell (2026-12-17,
      `none_going_with` in `kyubi_matrix::account::actor`): it refuses
      one while the core still offers to cancel a flow with that user
      (KV-1), because matrix-sdk-crypto 0.20 cancels both. It is a
      decision over plain data and belongs in the core (D15). For the
      verus-specifier: an answer over the steps of the flows with one
      user, whose property is that a request is permitted only when
      every one has ended. Done when it verifies and the actor asks it.

- [ ] Cross-verifying own accounts, off by default
  ([Cross-verifying own accounts](docs/accounts-and-crypto.md#cross-verifying-own-accounts-optional-off)).
  Nothing is built. The two decisions were specified on 2026-12-07 by
  the verus-specifier as `kyubi_core::key_verification`'s
  `cross_query_permit` and `cross_sign_permit`
  ([verification.md §25](docs/verification.md#25-verification-actions),
  KV-9 to KV-12), in the frozen-spec commit "Freeze the spec of KV-9 to
  KV-12". Left:
  - for the verus-prover, without changing a specification function, a
    `requires` or an `ensures`: the private `listed` and `key_copy`,
    each a loop with a `decreases` and no invariant. Both public
    functions and the three lemmas verify as committed. Proved
    2026-12-07 (M6 R5-C), each by a loop invariant;
  - before anything is built: the key query and the signature upload, in
    each direction, as rows of the egress inventory with what each
    homeserver learns, and their review (D16);
  - for the shell: the setting `accounts.cross_verify`; the action and
    its dialog, with the second confirmation for a pair with a Tor
    account; the key query taking the `CrossQueryPermit` and
    `UserIdentity::verify` the `CrossSignPermit`, after comparing the
    identity's master key with `permit.key()` once more; the mutual
    direction after the core's delay; a test that neither request is
    sent for a pair that is not listed;
  - for the owner: the readings of
    [Q194](docs/open-questions.md#for-the-user).

- [ ] Refuse interactive verification between own accounts
      ([Cross-verifying own accounts](docs/accounts-and-crypto.md#cross-verifying-own-accounts-optional-off)).
      The design says kyubi never runs interactive verification between
      two of its own accounts, because the DM room links them on both
      homeservers. `RequestVerification` and an incoming request from
      another user do not check whether that user is a local account.
      Left: a `kyubi-core` decision over the profile's account list and
      the other user, asked before a request is sent or accepted. Done
      when it verifies and a test shows a request between two local
      accounts refused.

      Specified on 2026-12-12 by the verus-specifier (M6 task 2B) and
      proved the same day by the verus-prover (M6 task 3A), not yet
      called: KV-13 to KV-16
      ([verification.md §25](docs/verification.md#25-verification-actions)),
      in the frozen-spec commit "Freeze the spec of the refusal to
      verify between own accounts (KV-13 to KV-16)". `party` says who
      the other user is, from the account's user ID, the other user's
      and the user IDs of the user's own accounts as the shell read
      them: the account's own user, another of the user's accounts,
      anyone else, or a user kyubi cannot place because the list could
      not be read. `request_permit` issues a permit for the account's
      own user and for anyone else, and for no other user while the list
      cannot be read. `permits_with` and `allowed_with` leave a flow
      with another of the user's accounts `Cancel` alone. Which accounts
      the list holds, and what a locked account does to it, is
      [Q258](docs/open-questions.md#for-the-user); whether `Cancel`
      stays and whether such a request is shown is
      [Q259](docs/open-questions.md#for-the-user). The properties are on
      the high-stakes list, so the owner reads the four functions'
      top-level `ensures`.

      Done by the verus-prover (plan task 3A), 2026-12-12: the bodies of
      `party`, `request_permit`, `allowed_with` and `permits_with`, and
      the proofs of `lemma_kv13_what_the_list_changes` and
      `lemma_kv14_who_is_refused`, against the frozen spec; the gate on
      `kyubi-core` accepts them (ledger entry "Verification actions (no
      flow between own accounts)"). The planned mutants were not run by
      the prover, under D84, the owner's amendment of D77 of 2026-12-12
      ([decision records](docs/architecture.md#decision-records)); they
      are left for the independent mutation pass.

      Open for the shell (plan task 4C): the actor asks `request_permit`
      before each call an outgoing request makes, and `party` then
      `permits_with` before each command of a flow, and the panel asks
      `allowed_with`, as "When the shell asks" says there. What a call
      would build into behaviour, and so waits on the owner: which
      accounts the list the actor passes holds, the profile's or every
      profile's; that a locked account makes the list count as not
      read; that a list that was not read refuses every other user;
      and that user IDs compare byte for byte, all four Q258's; and
      that a request from another of the user's accounts is shown and
      takes `Cancel` alone, which is Q259's. The refusal of a request
      between two unlocked accounts of one profile rests on none of
      them.

      Built by the shell (plan task 4C, 2026-12-12), only where every
      answer to Q258 and Q259 refuses: `kyubi_matrix::account::own_users`
      holds the user ID of each account whose session kyubi read in this
      run (at a restore, before the start delay, and after a login), by
      profile, until its removal finishes. Each actor gets its profile's
      list (`Options::own_users`) and gives it to the core as read. The
      actor's `request_verification` asks `request_permit` before
      `request_user_identity`, which it calls for the permit's user, and
      again for the identity's user before `request_verification` (the
      SDK's one call that makes the room and sends the request); a
      refusal answers `CryptoError::OwnAccount` and nothing reaches the
      homeserver. `permitted` asks `party` and then `permits_with` in
      place of `permits` before each of a flow's five commands, so a
      flow with another account of the profile takes `Cancel` alone and
      every other flow is as before. Where the answers differ the actor
      keeps what kyubi did before the list existed, and so builds no
      reading in: a locked account, and one paused since kyubi started,
      have no user ID kyubi read, and are left out of the list rather
      than making it count as not read (Q258 (2)); the list is never
      given as not read (Q258 (3)); only the profile's own accounts are
      on it (Q258 (1)); user IDs are not brought to one spelling (Q258
      (4)); and `Cancel` and the request's display stay as they were
      (Q259). Tests, written by neither Verus role: `kyubi-matrix`'s
      `own_accounts::every_pair_against_every_list` (four user IDs, two
      differing in the case of one letter, against all 85 lists of up to
      three and a list not read, expected values from `==` and
      `contains`),
      `own_accounts::every_step_action_and_party_against_the_table`
      (KV-1's table written out, with the rows of an own account), and
      the actor test
      `own_accounts::a_request_between_two_accounts_of_a_profile_is_refused`
      (no key query for the other account; one for another user). Still
      open: the panel's `allowed_with`, which needs the party in the
      verification events and so touches Q259 (2), whether the panel
      says why; an actor test of a flow with an own account taking
      `Cancel` alone, which needs an incoming request (T1a); and every
      part that waits on Q258 and Q259.

      Done (plan task 4C, 2026-12-12), by neither Verus role
      ([D77](docs/architecture.md#decision-records)): the independent
      test in `kyubi-matrix` and the first of the two actor tests, as
      above. Left: the actor test of a request from one of the user's
      accounts taking `Cancel` alone.

- [ ] Verification with a user who shares no DM room
      ([Q124](docs/open-questions.md#waiting-on-upstream)). A request
      that `UserIdentity::request_verification` sends into a new DM
      room, before the other user joins, never reached a matrix-sdk peer
      against tuwunel v2.1.0. A request made right after kyubi joins a
      DM opens a second one, because `m.direct` returns only with a
      later sync. Q124 was answered on 2026-12-02 (D47): create the DM,
      wait for the other user's join and for `m.direct` to sync back,
      then send the request; the wait is cancellable and shown. Left:
      building it. Done when a T1a test verifies a user who shares no DM
      room with the account.

      Checked against master on 2026-12-13 (plan task 13B): no core
      function decides when the wait ends or what a cancel of it undoes,
      so those are the next item's, for the verus-specifier. Until then
      the actor refuses a request when the SDK finds no direct room with
      the user (`Client::get_dm_room`, the lookup
      `UserIdentity::request_verification` makes), after the key query
      and before any room is made: the answer is
      `CryptoError::NoDirectRoom`, no room is created and no request is
      sent, where before the SDK made a room and sent the request at
      once. Tested against `MatrixMockServer` by `kyubi-matrix`'s
      `verify_direct_room::` tests: with no direct room, no `createRoom`
      and no event; with a direct room both joined and `m.direct` lists,
      the request goes into it, once. At T1a,
      `a_request_to_a_user_who_shares_no_direct_room_invites_them_to_nothing`
      has the peer invited to nothing (written 2026-12-13, run by CI's
      e2e job only). Left: the next item, which waits on the owner's
      answer to [Q313](docs/open-questions.md#for-the-user), then the
      shell on its answer: the wait as actor state (the command answered
      at once with a key, its progress as an `AccountEvent`, so the
      actor's loop is not held and a cancel can be read), `request_permit`
      asked before `create_dm` and again before the request, the
      verification panel's row for the wait with its role, label,
      accessibility ID and `Snapshot` field, the cancel as a named action
      with a binding, a palette entry and `kyubi-ctl do` support (D25),
      and the T1a test.

- [ ] The wait before a verification request in a new direct room, for
      the verus-specifier
      ([D47](docs/architecture.md#decision-records); found by plan task
      13B, 2026-12-13). Two decisions of the wait D47 asks for have no
      core function
      ([verification.md §25](docs/verification.md#25-verification-actions)
      specifies who may be asked, KV-13 to KV-16, not when). When the
      wait ends: inputs, for the room the wait runs in, the other user's
      membership as the account's client last saw it (none, invite,
      join, leave, ban, knock) and whether the account's `m.direct`, as
      synced back, lists that room for that user alone (the test
      `Client::get_dm_room` makes); wanted, that the request is sent
      only once the membership is join and `m.direct` lists the room
      (D47, both findings of
      [Q124](docs/open-questions.md#waiting-on-upstream)), at most once a
      wait, and that one wait makes at most one room. What a cancel
      undoes: input the user's cancel at any point of the wait; wanted,
      that nothing is sent after it. A step over the wait's state, in
      the shape D18 gives a synchronous step, `(input, state) -> (state,
      action)`, fits the actor. D47 does not say the rest, which is
      [Q313](docs/open-questions.md#for-the-user), and the specifier
      waits on its answer: what a cancel does to the new room (leave,
      forget or keep it; KV-14's walk-through keeps it when the last
      permit is refused); whether a leave, a ban or a declined invite
      ends the wait, and with what the panel says; a time limit (D47
      names none); whether a direct room
      the SDK already finds but the other user has only been invited to,
      or has left, counts as none (for one who left, matrix-sdk 0.20.1
      invites and sends in one call); whether a
      second request to the same user joins the running wait; and
      whether a wait outlives the actor's stop. A leave on cancel would
      be a request to the homeserver, which egress row 42 of
      [privacy-and-security.md](docs/privacy-and-security.md#the-inventory)
      would then name. Until the function exists the actor refuses the
      request ("Verification with a user who shares no DM room", above).
      Done when the decisions are specified and verified in `kyubi-core`
      with their ledger entry, and the actor takes when to send and what
      a cancel does from them alone.

- [ ] A request that a new room subscription delivers again, untested
      ([Verification](docs/accounts-and-crypto.md#verification)). The
      actor keeps one flow when the subscription it opens for a flow's
      direct room brings the request a second time. The T1a test
      `a_peer_user_asks_kyubi_to_verify_in_the_room_they_share` ran that
      path until 2026-12-12, when it began opening the room before the
      request (Q247), so no test is sure to run it now. Done when a test
      has kyubi's actor take a request in a direct room it has no
      subscription to, the flow's subscription deliver it again, and one
      flow result.

- [ ] A verification request kyubi cannot decrypt when its sync brings
      it is lost ([Q247](docs/open-questions.md#waiting-on-upstream),
      [Verification](docs/accounts-and-crypto.md#verification)).
      *Problem:* matrix-sdk 0.20.0 hands an in-room verification event
      to its verification machine only if it decrypts while its sync
      response is processed, and ignores a request whose sending device
      is not in the store; nothing looks at either again. A user whose
      request comes with a new room key (their first event in the DM, or
      the first after a member reload), or who asks from a device new to
      kyubi, is never shown the request, and kyubi gives no sign of it.
      The same holds between the user's own devices, when the asking one
      has just logged in (seen 2026-12-22, Q247). Found 2026-12-12 as
      the cause of the flaky T1a test
      `a_peer_user_asks_kyubi_to_verify_in_the_room_they_share` (Done),
      from the SDK's source and a traced CI run (Q247). Upstream already
      tracks it: matrix-org/matrix-rust-sdk#7490, #5007, #2896
      and #7492, linked from Q247. *Intended outcome:* the request
      reaches the user. *Left:* the owner decides whether kyubi adds its
      trace to #7490 (an outward post). Until upstream fixes it, a
      kyubi-side narrowing is possible if the owner wants one, for
      instance opening a short room subscription to a direct room whose
      newest event did not decrypt, so the SDK sees the request again
      once the key has come *[inferred, untested]*; it touches
      `actor.rs`. Done when a matrix-sdk release that kyubi uses
      fixes #7490 and #5007, or kyubi narrows the loss, and a T1a test
      has a peer ask in a room where it has not written before and kyubi
      is still shown the request. *2026-12-23:* kyubi narrows the loss:
      when a key opens a request that is already there, the room is read
      again from it on ([D395](docs/architecture.md#decision-records));
      the T1a test `e2ee::a_request_that_comes_before_its_key_is_shown`
      holds the key back and expects the request. *Left:* a request that
      decrypts in time but comes from a device kyubi does not know yet,
      for which no key follows; a test that refuses a reading once and
      expects the next one (B453).

- [ ] The test of from where a room's last messages are read again for a
      verification, which does not come from the specification
      ([verification.md §25](docs/verification.md#25-verification-actions),
      KV-18 to KV-22). The verus-specifier wrote the rule on 2026-12-23
      and nothing checks it apart from them. *Intended outcome:* a test
      in `kyubi-matrix`, by neither Verus role
      ([D77](docs/architecture.md#decision-records)), written from D394,
      D395, Q247 and matrix-sdk-crypto's source without reading the
      specification functions. Done when it runs every list of up to
      three messages over every flag, kind and flow, built through a
      `match` with no wildcard, against a model of the SDK's
      verification machine that takes the messages one by one: no
      reading asks again about a flow that has ended or cancels one that
      runs, and none that would have helped without that is left out;
      when it runs times at and beside both bounds, with the
      milliseconds at both ends of a second, against
      `is_timestamp_valid`'s rule on ruma's own time types; and when
      actor tests show that a late key beside a request that has ended
      does not ask the user again, and that one for a running flow
      leaves that flow running.

- [ ] MSC4268 history to an invitee that has not fetched the inviter's
      identity ([Q123](docs/open-questions.md#waiting-on-upstream)).
      Under `cross-signed-or-legacy` the invitee drops the bundle; the
      T1a tests first give the two accounts a shared encrypted room.
      Left: ask upstream, or design an invitee-side fetch. Done when
      Q123 is answered and a T1a test invites with no shared room.

- [ ] The composer's overrides of gpui-base `Input`
      ([Q44](docs/open-questions.md#settled-by-a-test-or-prototype)): do
      the `Composer > Input` bindings of `enter`, `escape`, `up` and
      `tab`, and parenthesized predicates such as
      `(Composer && empty) > Input`, parse and win over gpui-base's own
      bindings, and what do they take from the input (a newline, the end
      of a composition, its own menus)? M6 settles it with GPUI view
      tests in `kyubi-ui` (plan task 18D, 2026-12-14).
      *Intended outcome:* a dated answer in Q44 that says which half a
      headless test window settles and which half needs a platform IME.
      Done when the view tests run in the gate and Q44 records what they
      show.

      Built 2026-12-14 (18D): the four `q44_` tests in
      `crates/kyubi-ui/src/workspace/view_tests/composer.rs`, passing on
      Windows 11 locally (`cargo test -p kyubi-ui --lib`); Q44 records
      them as a partial answer and D87 (proposed) keeps the binding
      route. Left: their run in CI (Linux and Windows), and the half a
      headless window cannot test, a real IME composing under the
      bindings on each platform, which stays open in Q44.

- [ ] Unmatched pending sequences
      ([Q109](docs/open-questions.md#settled-by-a-test-or-prototype)):
      when a multi-stroke sequence matches nothing, does GPUI type the
      pending keystrokes into a focused text input? M6 settles it with
      GPUI view tests in `kyubi-ui` (plan task 18D, 2026-12-14), with
      sequences bound in the tests alone, since kyubi's default keymap
      binds none in a context that holds a text input (rule 3 of
      [Multi-stroke sequences](docs/ui-and-keyboard.md#multi-stroke-sequences-and-the-1-s-timeout)).
      *Intended outcome:* a dated answer in Q109 for a key that ends the
      sequence, the one-second timeout, a prefix bound on its own, a
      chord prefix and a change of focus. Done when the view tests run
      in the gate and Q109 records what they show.

      Built 2026-12-14 (18D): the three `q109_` tests in
      `crates/kyubi-ui/src/workspace/view_tests/composer.rs`, passing on
      Windows 11 locally (`cargo test -p kyubi-ui --lib`), and the answer
      in Q109. Left: their run in CI, after which this item moves to
      Done.

## Planned features and exploratory plans

Research-backed proposals written between 2026-12-08 and 2026-12-10
under [docs/plans/](docs/plans/README.md). Each item below is
**proposed** (unbuilt; no accepted `D`-record changed and no new
`Q`-numbers minted yet). Before starting implementation on any item,
promote its candidate questions to
[open-questions.md](docs/open-questions.md) and record the user's
choices as `D`-records. The plans of 2026-12-18 (media, profile
switcher, log viewer, terminology) already have their `Q`-numbers.

- [ ] Decide what a mention in a message to several rooms does. Q407's
      answer and [D132](docs/architecture.md#decision-records) keep
      mentions and `@room` as mentions in every room; D410, proposed
      later, sends them as names that call nobody, since a link tells
      the other rooms of a person they may not know. The code follows
      D410, while the picker still warns that `@room` may notify a room.
      Done when the owner has chosen, a record says so, and the picker's
      words and the sends agree, with a test of each.

- [ ] Forward messages the key pool opened. A message this account shows
      with another local account's key is refused
      ([D252](docs/architecture.md#decision-records)), because the pool
      did not say whether its text was a file's name or hid a spoiler.
      Since B440 it gives the formatted body, so a spoiler is known; a
      file still is not. Done when the pool gives the file as the
      account's own rows have it, `forwarded_as` says what such a
      message is forwarded as and whether it asks first
      (`RowAction::Forward`, KS-24), and a test holds that a spoiler and
      a file name read through the pool are not sent in clear.

- [ ] Pre-send image redaction and censoring editor
      ([plan](docs/plans/image-redaction-editor.md),
      [privacy-and-security.md](docs/privacy-and-security.md#images),
      [D16, D25](docs/architecture.md#decision-records)). *Problem:*
      `kyubi-media` strips file metadata (`AT-1` to `AT-19`), not visual
      secrets inside pixels (passwords, tokens, emails, taskbar clocks,
      bystanders' faces). *Intended outcome:* a keyboard- and
      mouse-driven pre-send editor launched from `attachment_review`
      that flattens solid opaque boxes (default for text, because blur
      and pixelation are recoverable), crops, and optional photo blur
      (`image::imageops::fast_blur` in locked `image` 0.25.10) before
      re-encoding, thumbnailing, blurhash and the `kamadak-exif`
      re-parse, backed by verified integer geometry and forced re-encode
      in `kyubi-core::redact`. Later phases add opt-in auto-detection
      with checkable per-finding boxes and sticky exceptions: local
      MIT-licensed YuNet faces (`rten` / `tract-onnx` spike), local
      `ocrs` OCR fed into Kyubi's deterministic PII rules, optional
      local grounding VLM in a no-network helper, and optional
      explicitly confirmed, pre-masked remote scans (e.g. TypeSafe Jev
      1.14 via hybrid OCR-span `noul`/`choice` with ZDR, plus optional
      `box` + companion `noul` where enabled). *Done when:* Phase 1
      ships manual solid/blur/mosaic/crop editing with verified core
      rules, named `redact::*` actions, a11y/snapshot tests and golden
      flattening tests showing originals never leak into outputs or
      thumbnails (later auto-detection phases tracked separately once
      their spikes and candidate decisions close).

- [ ] Unified background tasks view and rate-limited batch queue
      ([plan](docs/plans/background-tasks-view.md),
      [D11, D17, D25, D46](docs/architecture.md#decision-records)).
      *Problem:* long-running work (uploads, downloads, backup upload,
      key export/import, `ffmpeg` conversions, model downloads, poll
      backfills, account removal, Tor bootstrap and bulk room actions)
      has no single place to inspect progress, see HTTP 429
      `retry_after_ms` countdowns, or pause, cancel and retry.
      *Intended outcome:* a verified sans-IO `kyubi-core::tasks` state
      machine with honest capability flags (`can_pause`, `can_cancel`,
      `can_retry`), per-account concurrency/backoff isolation (D11), a
      compact status-line summary, an ordinary dockable `Tasks` panel
      (default bottom dock) with `ProgressBar` a11y nodes and coarse
      live-region announcements, and a per-account batch runner with
      `RequestConfig::retry_limit(1)` so server rate limits surface
      visibly. Note from locked `matrix-sdk` 0.20.0 (2026-12-08):
      uploads expose `TransmissionProgress` and backup sync exposes
      `UploadState`, while `Media::get_media_content` buffers whole
      responses (streaming byte downloads require a `kyubi-net`
      `bytes_stream` path). *Done when:* `kyubi-core::tasks` is
      verified, the status indicator and `Tasks` panel are wired to
      uploads, backup upload, key export/import, account removal and Tor
      bootstrap with named `tasks::*` actions, view/a11y tests and a
      mock-server test of HTTP 429 countdown, pause and cancel on a
      batch job.

- [ ] The navigator's room tree: the owner's readings and one decision
      ([verification.md, 41](docs/verification.md#41-room-tree),
      [D38](docs/architecture.md#decision-records)). `kyubi-core`'s
      `room_tree` is proved, and since 2026-12-16 the navigator draws
      its tree, its reveal and its accounts' marks from it. *Left:*

      - [Q341](docs/open-questions.md#for-the-user): four readings the
        navigator now follows, for the owner to confirm;
      - which of several rows of one room a reveal selects. The shell
        takes the first (`settle_reveal` in
        `crates/kyubi-ui/src/workspace/navigator.rs`); it is a decision
        over plain data and belongs in the core (D15), once the owner
        has said which.

      *Done when:* Q341 is answered or its readings confirmed, and the
      core names the row a reveal selects.

- [ ] Reconcile the multi-account navigator with free split panels
      ([plan](docs/plans/navigator-and-splits.md),
      [design/README.md](docs/design/README.md),
      [D17, D38, D59, D91, D94, D98](docs/architecture.md#decision-records)).
      *Problem:* an account rail, space tabs and room tree read like a
      single-focus container, creating visual contradiction and unclear
      split setup when D17 centre splits show rooms from several
      accounts and spaces at once; D38's single-column dock also clips
      after 2–3 space tabs, while extending space tabs over the centre
      triggers the containment illusion. *Intended outcome:* keep the
      navigator strictly decoupled inside the left dock using **G2**
      (owner preference 2026-12-08: horizontal account avatar strip
      across the top of the left dock — showing each account's Matrix
      profile picture or deterministic initials on an MXID-hashed colour
      with no 3-letter tag, owner preference 2026-12-09 — over a single
      vertical space rail beside the room tree, with an optional
      expanded icon+label toggle and `G5` searchable space popover
      fallback when narrow; rejects dual vertical rails `G6` to avoid
      competing icon columns), allow **optional additive multi-select**
      (`ctrl-click`, `navigator::ToggleAccount` / `ToggleSpace`) over a
      unified non-empty `BrowseSelection` set (plain click stays
      single-select; multi-select groups rooms under collapsible
      `(avatar) Space` section headers in rail order without
      reshuffling, keys spaces by `(AcctRef, SpaceTab)` per D59, unifies
      with D38's "all accounts" view, and resets on `escape` or clear
      pill), default to **VS Code-style preview tabs** (single-click
      replaces the preview tab; double-click / `shift-enter` /
      `panel::KeepOpen` keeps a non- preview tab; focusing/scrolling no
      longer auto-promotes, refining `ui-and-keyboard.md`),
      **hide each tab group's tab bar when it holds only 1 panel**
      (`tabs.visibility = "auto"` so single-room and simple splits look
      like a standard Matrix client), embed the
      **member list as an inline sidebar inside each room panel**
      (`timeline::ToggleMembers`, owner preference 2026-12-09: always
      inline rather than a focus-following right dock or floating
      overlay, collapsed per panel when narrow), add two-tier presence
      pips (browsing vs live panel), add a collapsible `"On screen"`
      section listing open panels by tab group when ≥ 2 panels exist,
      highlight the destination group when the navigator is
      focused/hovered, add empty-split creation with an inline
      cross-account room picker plus `o` + hint group targeting and
      drag-and-drop split zones, add explicit `navigator::RevealFocused`
      (`space n s`) with optional `navigator.sync = "follow_focus"`, and
      keep named layout perspectives keyboard/palette-driven by default
      (titlebar pills opt-in). *Done when:* G2 mockup details (account
      overflow, rail expand toggle, preview promotion on draft/receipt
      focus) are confirmed (updating D38 and `ui-and-keyboard.md`),
      `kyubi-core::layout` adds and verifies the new targeting,
      empty-split, preview, reveal and presence helpers, and the updated
      navigator passes view tests and live `kyubi-ctl` split workflows.
      *Built (2026-12-16,
      [D91](docs/architecture.md#decision-records)):* the account strip
      over the space rail and the tree, the presence dots, "On screen",
      previews on a single click, no tab bar for a single panel, the
      member sidebar and `navigator::RevealFocused` (`space n r`), with
      the reveal and presence rules in `kyubi_core::room_tree`.
      *Built (2026-12-17, D99, D100):* previews that focus does not
      keep, `navigator::OpenTab`, and dragging a room or a panel into a
      split or a tab bar. Left: the rest of the above, from several
      accounts or spaces browsed at once to the hint-group targeting and
      layout perspectives.

- [ ] Discord-grade threads: independent notifications, sidebar listing
      and cross-room inbox ([plan](docs/plans/discord-grade-threads.md),
      [features-and-mscs.md](docs/features-and-mscs.md#threads),
      [D49, D53, D58, D60, D61](docs/architecture.md#decision-records)).
      *Problem:* Matrix threads still hide inside rooms, lack per-thread
      notification granularity (`FollowAll` vs `WatchQuiet` vs `Muted`),
      and on servers without MSC4306 (stock Synapse, Tuwunel) or inside
      muted rooms (whose `override` push rule beats MSC4306's
      `postcontent` rule) a followed thread cannot trigger desktop
      notifications under current `kyubi-core::thread_rules` (`TH-8`,
      accepted D53). *Intended outcome:* add a 5-variant per-thread
      policy (`Default`, `FollowAll`, `WatchQuiet`, `MentionsOnly`,
      `Muted`) in sealed `Purpose::ThreadMemory` (`v2`) bridged to
      MSC4306 where advertised; **supersede D53** once approved so
      `FollowAll` notifies locally while still respecting account mute
      (D66), DND and session-start window (D65/D69); show capped,
      auto-collapsing active/pinned thread sub-items beneath rooms in
      the navigator's room tree (no background `/threads` fan-out); let
      threads open standalone in any split with
      `threads::OpenParentRoom`; add a cross-room `ThreadInbox` panel
      (`Following`, `Mentions`, `Other`) and `t:` quick-switcher prefix;
      add local-only thread nicknames now and track MSC4360 and MSC4558
      upstream. *Done when:* the D53 revision is recorded, updated
      `thread_rules`/`notify` proofs pass, unopened-room sliding-sync
      delivery is measured against Tuwunel and Synapse, and sidebar
      threads, standalone thread panels and `ThreadInbox` pass view and
      `kyubi-ctl` tests.

- [ ] Internationalisation (i18n) and localisation (l10n)
      ([plan](docs/plans/i18n-and-l10n.md),
      [D15, D22, D23, D25](docs/architecture.md#decision-records)).
      *Problem:* all UI strings are hardcoded English literals; bare
      source-string extraction would fail on context collisions (such as
      `"Cancel"`, `"Pin"`, `"Space"`), multi-form plurals, gender/case
      and word order around inline GPUI elements. *Intended outcome:*
      adopt semantic-ID **Project Fluent** (`.ftl`) with compile-time
      checked accessors (`i18n-embed-fl`, `fluent-typed`, or a small
      `fluent-syntax` codegen script) plus **ICU4X** (`icu` 2.4.x;
      `Unicode-3.0` is already allowed in `deny.toml`) for locale-aware
      dates, numbers, lists and collation, per-module `.ftl` domains,
      `appearance.language` live switching and a `qps-ploc`
      pseudolocale. Keep `kyubi-core` pure with typed enums (replacing
      hardcoded `"New message"` in `notify.rs`), and keep `kyubi-matrix`
      and `kyubi-net` independent of `kyubi-i18n` so outbound wire text
      (`AT-5`), HTTP headers (no `Accept-Language`), log event names,
      `accessibility_id`s and snapshot tags stay strictly fixed English.
      *Done when:* the binding crate is chosen, `kyubi-i18n` and
      `just l10n-check` land, every visible string in `kyubi-ui` and
      `kyubi-feature-*` routes through `.ftl` (checked via `qps-ploc`),
      a compile/dependency test blocks `kyubi-i18n` from `kyubi-matrix`,
      and a11y tests pin `en`.

- [ ] Runtime declarative theming beyond colours
      ([plan](docs/plans/runtime-theming.md),
      [design/themes/](docs/design/themes/),
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#theme-files-and-tokens),
      [Q177](docs/open-questions.md#for-the-user)). *Problem:* the
      existing theme table covers only semantic colours, while themes
      should safely customise widget geometry and material at runtime
      (rounded/squared/folder/pill tabs, flat vs faux-3D bevels, drop
      shadows, 2-stop gradients, borders, panel gaps, density) from
      TOML/JSONC/YAML files without code execution or network access.
      *Intended outcome:* a three-layer versioned theme schema
      (palette/semantic fills, global geometry/bevel/shadow/density/type
      tokens, and curated `[widgets.*]` recipes) built on `gpui-pre`
      0.3.14's native primitives — including GPU-rendered `inset: true`
      `BoxShadow`s (`shaders.wgsl:1123` / `shaders.hlsl:996`) for
      faux-3D bevels without per-side border colours — mapping into both
      Kyubi's `WidgetKit` and `gpui-component` 0.11.0's
      `SemanticThemeConfig`, with hot reload, cycle-checked `inherits`,
      `theme.schema.json`, verified bounds clamping and anti-spoofing
      opacity minimums (so themes cannot hide encryption shields,
      key-pool badges or account markers), gradient-endpoint contrast
      checks, and `theme::ResetToBuiltIn`. *Done when:* the three-layer
      schema loads TOML/YAML/JSONC themes at runtime with verified core
      clamping and contrast checks, at least two visually distinct
      themes (flat and bevelled/compact) render cleanly in screenshot
      tests, and invalid theme files fall back safely with diagnostics,
      among them one that still names the palette `[users].user_colors`,
      which loads with a diagnostic naming `[hashed].hashed_colors`
      ([D106](docs/architecture.md#decision-records)).

- [ ] Exploratory: sandboxed plugin / extension system ("maybe")
      ([plan](docs/plans/plugin-system.md),
      [D5, D6, D10, D11, D15, D16, D20, D23, D37](docs/architecture.md#decision-records)).
      *Problem:* decide whether and how third-party runtime extensions
      could work in a pure-Rust, privacy-first, Tor-capable E2EE client
      without breaking transport isolation or leaking keys/messages.
      *Intended outcome:* **defer until after the first release** and
      exhaust declarative options first (themes, keymaps, layouts,
      slash-command templates, room filters, compiled-in `FeatureModule`
      crates). Native dynamic libraries (`abi_stable`, `stabby`) are
      rejected because they share process memory and OS sockets. If
      runtime plugins are later chosen, target WebAssembly Component
      Model + WIT (`wasmi` or `wasmtime`, the latter requiring
      `Apache-2.0 WITH LLVM-exception` in `deny.toml`) inside a separate
      network-denied `kyubi-plugin-host` helper process (D5 pattern),
      rendering only bounded declarative `WidgetNode` ASTs, gated by
      verified default-deny capabilities, per-account sandbox isolation,
      hash pinning, `--no-plugins` safe mode and explicit taint warnings
      whenever `read.room_messages` meets any egress capability.
      *Done when:* the user either records a decision not to support
      runtime plugins, or approves 3–5 motivating use cases and kicks
      off the Stage 1 WIT / `wasmi`-vs-`wasmtime` spike.

- [ ] Optional hashed (or random) outbound attachment filenames
      ([privacy-and-security.md](docs/privacy-and-security.md#file-names-bodies-and-generated-text),
      [D15, D23](docs/architecture.md#decision-records)). *Problem:*
      neutral outbound filenames (`image.png`, `image.jpg`) strip
      original filename PII, but cause filename collisions when a
      receiver saves multiple images from a room. *Intended outcome:*
      add an optional switch beside metadata stripping (replacing or
      extending `privacy.attachments.keep_filenames` with
      `privacy.attachments.filename_mode` supporting `neutral`, `hash`,
      `random` and `original`, default `neutral`, plus a per-send toggle
      in `attachment_review.rs`). In `hash` mode, emit `<hex>.<ext>`
      from a truncated lowercase hex digest (`blake3` 1.8.7 or `sha2`
      0.11.1, both already locked) computed strictly over the
      **processed output bytes** after stripping, orientation, re-encode
      and any redaction — never the raw original bytes — keeping
      `neutral` as the default because deterministic hashes make
      duplicate sends linkable across rooms/accounts and fixed-length
      hex names diverge from default `matrix-sdk` / Element filenames
      (D23). *Done when:* `kyubi-core::attachment` (`AT-1`, `AT-2`) is
      updated and proved so `hash`/`random` take shell-supplied bytes
      and never read the original filename, emitting only
      `[0-9a-f]{N}.<allow-listed-ext-or-bin>`, the setting and pre-send
      review control ship with view tests, and a unit test checks the
      digest reflects stripped output bytes rather than raw input bytes.

- [ ] Unified privacy dashboard and same-homeserver startup deferral
      ([plan](docs/plans/privacy-dashboard.md),
      [privacy-and-security.md](docs/privacy-and-security.md#matrix-leak-controls),
      [D6, D11, D15, D16, D22, D23, D25, D37, D46](docs/architecture.md#decision-records)).
      *Problem:* exposed potential PII (carry-over public device display
      names from prior clients or OAuth/MAS, stale or unverified
      devices, previously set `m.tz` profile timezone, public profile
      fields and per-room overrides, bound 3PIDs, homeserver-visible
      IPs, relaxed privacy overrides, and cross-account linkage such as
      two accounts sharing a homeserver, exit IP or room) is scattered
      with no single audit panel or mitigation for same-homeserver
      session timing overlap beyond D11 startup jitter.
      *Intended outcome:* a dockable `ViewKind::PrivacyDashboard` panel
      backed by a pure, verified `kyubi-core::privacy_audit` module
      taking only opaque IDs and flags (`PA-1`..`PA-7`), reusing
      `kyubi_core::device_name` (`DN-1`..`DN-8`) to flag and
      clear/replace device names, offering one-click `m.tz` unset via
      `Account::delete_profile_field(ProfileFieldName::TimeZone)`,
      showing `GET /devices` `last_seen_ip` (zero third-party egress,
      masked by default alongside ASN/ISP name) plus optional offline
      country/ASN MMDB and VPN/datacenter CIDR lists (heuristic
      residential-vs-hosting `IpClass` badge, optional
      `privacy.expect_vpn` + `privacy.flagged_asns` warning, showing
      `last_seen_ts` so stale records are not mistaken for active leaks)
      and explicit single-account user-clicked IP check under D16
      (noting Tor's `per_destination` circuit difference), and adding
      `accounts.start_mode` (`auto`, `paused`, `on_demand` with optional
      idle auto-pause) plus optional mutually exclusive account groups
      with a randomized cooldown gap. *Done when:* Phase 1 ships
      verified core audit rules, the dashboard panel with named
      `privacy::*` actions, zero PII/IPs in logs, a11y IDs and
      snapshots, device name anonymization and `m.tz` unset tested
      against mock servers, and Phase 2 (`paused`/`on_demand` and
      exclusive groups) passes state-machine proofs and lifecycle tests
      (offline GeoIP / D16 probe presets tracked as Phase 3).

- [ ] Per-account VPN SOCKS5 proxy pools (Mullvad / IVPN / manual)
      ([plan](docs/plans/per-account-vpn-proxies.md),
      [D6, D15, D16, D20, D48](docs/architecture.md#decision-records)).
      *Problem:* Tor accounts already get isolated per-account circuits
      (`tor/kyubi-tor/src/main.rs:360`, `IsolateSOCKSAuth`), but users
      who cannot use Tor (latency or exit blocks) lack a way to give
      each account a distinct VPN exit IP over a single VPN tunnel the
      way Mullvad Browser's random proxy mode does. *Intended outcome:*
      first wire `Route::UserProxy` in `kyubi-net` (currently
      `ClientError::RouteNotWired("user proxy")` at `src/lib.rs:236`)
      using `socks5h://<ip>:<port>` numeric literals so DNS resolves at
      the proxy and accounts fail closed when a VPN tunnel drops; then
      add a provider-agnostic `proxy-pool` selector inside
      `NetworkPolicy::Proxy` (`EG-6`, calls blocked per D48) that
      assigns each account a sticky, verified-disjoint random exit
      (`kyubi-core`, `PP-1`..`PP-4`, manual or on-restart rotation,
      never per-request). Support manual imported lists first (covering
      Mullvad `10.124.x.x:1080`, IVPN `10.1.x.x:1080`, separate local
      `nym-socks5-client` instances, or user-run `wireproxy`), followed
      by opt-in in-tunnel refresh adapters for Mullvad
      (`api.mullvad.net/network/v1-beta1/socks-proxies` via
      `10.64.0.1:1080`, `10.124.0.0/16` CIDR check) and IVPN (via
      `10.1.0.1:1080`, `10.1.0.0/16` CIDR check) after D16 review; show
      an explicit warning that the VPN provider still sees all accounts
      behind one tunnel and that SOCKS5-over-VPN terminates tunnel
      encryption at the entry node. *Done when:* `Route::UserProxy`
      passes DNS-leak and fail-closed tests, `proxy-pool` disjointness
      and CIDR proofs pass in Verus, `network::RerollProxyExit` and
      manual pool import work in tests, and Mullvad/IVPN refresh
      adapters pass D16 review and mock-fixture tests.

- [ ] Performance at scale, DWIM input composition and CI benchmarks
      ([plan](docs/plans/performance-and-responsiveness.md),
      [D13, D15, D18](docs/architecture.md#decision-records)).
      *Problem:* scaling to thousands of rooms, millions of users and
      hundreds of events/sec on consumer hardware is blocked by concrete
      hot paths already in tree: O(N^2) allocating `member_order`
      (`crates/kyubi-core/src/members.rs:250-355`), full
      `members_no_sync` SQLite reloads on every `m.room.member` event
      (`kyubi-matrix/src/account/members.rs`), O(N^2) `keys::rank`
      (`kyubi-core/src/keys.rs:982-1065`), one `Workspace::notify` per
      `AccountEvent` (`kyubi-ui/src/workspace.rs:3499`), unbounded actor
      channels and room-list views that send every room (the 200-room
      window hid rooms, B80, and was dropped 2026-12-20), plus no CI
      benchmarks or explicit rule for composing fast keyboard sequences
      under load without blocking UI frames. *Intended outcome:* add
      deterministic Linux CI benchmarks (`gungraun` 0.20.1 in
      `.github/workflows/bench.yml`) and local wall-clock and allocation
      benchmarks (`divan` 0.1.21, `just bench`); replace `member_order`
      and `keys::rank` with verified O(N log N) or top-K
      implementations; move to bounded coalescing channels, frame-paced
      draining, entity-scoped `cx.notify()`, debounced incremental
      member deltas, viewport-paged room lists and bounded
      timeline/image caches; classify actions into `SyncLocal`,
      `OptimisticQueued` (per-panel bounded intent queue with
      `kyubi-core::input_queue` `IQ-1`..`IQ-4` ensuring no cross-room or
      destructive mis-fires) and `LatestWinsAsync` cancellation.
      *Done when:* `just bench` and `.github/workflows/bench.yml` run
      synthetic scale suites (5k rooms, 100k members, 500 events/sec),
      `member_order` and `keys::rank` proofs pass at O(N log N), and
      headless `#[gpui::test]` tests confirm coalesced redraws and
      non-blocking DWIM key composition under background event flood.

- [ ] Remappable scoped keybindings, `when` clauses, palette rebinding,
      base keymaps and full Vim/Helix modal modes
      ([plan](docs/plans/keybindings-and-actions.md),
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#keymap-files-feature-bindings-and-conflicts),
      [D9, D25, D28, D50](docs/architecture.md#decision-records)).
      *Problem:* only built-in `vim-like` / `standard` preset tables are
      wired (`crates/kyubi-ui/src/keymap.rs`), user keymaps are outside
      the scope resolver (no per-room bindings), palette rebinding is
      not inline, the current `vim-like` preset copies Vim's `ctrl-w`
      splits without real modal composer editing, there is no Helix mode
      or base keymaps for VS Code / Emacs / tmux / Discord-style users,
      and the default bindings do not match desired browser, editor and
      chat ergonomics. *Intended outcome:* build the TOML/JSONC/YAML
      keymap loader and `keymap.schema.json` using locked `gpui-pre`
      0.3.14's native `KeyBindingContextPredicate` exposed as VS
      Code-style `when` clauses (alias `context`) with `keys = [...]`
      multi-binding and `action = false` unbind; integrate `[keymap]`
      into trusted settings scopes (`application`, `profile`, `account`,
      pinned `space`, `room`, `policy`) compiled via opaque
      `keymap_scope=s<n>` context tags (zero rebuilds on focus change,
      no room IDs in contexts); add inline key-capture rebinding with
      scope/`when` picker and live `KT-12`..`KT-18` conflict preview
      inside the command palette; adopt a Zed-style orthogonal split of
      `keymap.base` (`kyubi` proposed default, `vscode`, `chat`
      replacing `standard`, `emacs`, `tmux` with configurable prefix,
      optional `i3`, `none`) plus mutually exclusive `keymap.modal`
      (`none`, full `vim`, `helix`) and `keymap.modal_scope`
      (`everywhere` or `composer_only`), backed by a verified
      `kyubi-core::modal` state machine (`MD-1`..`MD-5`) driving locked
      `gpui-base` 0.11.0's `TextareaState`
      (`set_selected_range_with_direction`, `range_to_bounds` cursor
      overlay, optional `add_selection` for Helix multi-cursors). In the
      `Kyubi` default base: `ctrl-h/j/k/l` panel focus, `secondary-w`
      close panel, `f4` and context-aware `ctrl-b` sidebar vs composer
      bold, `i`/`escape` composer focus with normal OS text editing,
      `j`/`k` item navigation, `enter` reply, `r` offline fuzzy emoji
      reaction menu (`emojis` 0.9.1), `o` open media/link, `t` thread,
      `e` edit, `x` delete-with-reason, `u` user info, `s` multi-select
      and configurable `l`/`h`/`d` quick reactions (supersedes D28 and
      refines D50 if approved). *Done when:* user and per-room keymap
      overrides load with verified trusted-scope checks, inline palette
      rebinding writes losslessly, the `Kyubi` base and fuzzy reaction
      menu pass conflict-checker and view tests, and `kyubi-core::modal`
      passes Verus proofs and composer modal tests for Vim and Helix.
      *Built (2026-12-17,
      [D101](docs/architecture.md#decision-records)):* the default table
      as the `kyubi` preset of `keymap.preset`, which is the default
      ([The kyubi preset](docs/ui-and-keyboard.md#the-kyubi-preset)),
      with the actions it needed: reopening a closed panel, back and
      forward, moving a panel, the n-th group, copying a message, the
      n-th reaction and a picker over a short list. Left of the table,
      each with the action it names: the quick switcher, the help sheet,
      multi-select, a sender's details, the first unread message,
      search, and the composer's bold, italic and code chords. Left of
      the plan: everything else above. `ctrl-w`'s functions without a
      chord in `kyubi` (zoom, merge, swap, rotate, equal sizes,
      collapse, resize) are in the palette alone. *Rebuilt (2026-12-20,
      [D119](docs/architecture.md#decision-records)):* the `kyubi`
      preset has no `space` leader. Its panel chords take the panel
      modifier (`alt` on Windows and Linux, `ctrl-alt` on macOS), and
      its app chords take `secondary`, holding in text. Added for it:
      finding a room (`secondary-k`), the rooms outside spaces, and the
      n-th and last space. The `ctrl-h/j/k/l`, `f4` and `ctrl-b` rows
      above are gone; the n-th group is in the palette alone
      ([The kyubi preset](docs/ui-and-keyboard.md#the-kyubi-preset)).
      Tested: `on-ci.yml` runs 50653594426 (Linux, 1344 of 1344) and
      50653597934 (Windows, 1355 of 1355) on `99a3577fc`, with the
      keymap tests that walk each system's table for ctrl-alt and AltGr
      chords. The quick switcher is built (D370).

- [ ] Configuration ergonomics: XDG directories, CLI path flags, TOML
      default, full schemas and Vim `:make` validation
      ([plan](docs/plans/configuration-ergonomics.md),
      [configuration.md](docs/configuration.md),
      [D9, D20, D26, D40](docs/architecture.md#decision-records)).
      *Problem:* `directories` 6.0.0 ignores `XDG_*` on macOS/Windows,
      only `--data-root` exists for CLI path overrides,
      `settings.new_file_format` defaults to `jsonc` (`main.rs:240`)
      instead of `toml`, `keymap`/`theme`/`layout` schemas and startup
      schema writes are missing, and `kyubi config check` validates only
      the installed store rather than arbitrary files or stdin buffers
      with editor-friendly paths. *Intended outcome:* honour `XDG_*`
      environment variables cross-platform (evaluating `etcetera`
      0.11.0) and add `--config-dir`, `--data-dir`, `--cache-dir` and
      `--config <file>` flags with precedence proved in
      `kyubi-core::dirs`; switch default `settings.new_file_format` and
      `kyubi config defaults` to `toml`; auto-write all JSON Schemas
      (including `keymap`, `theme`, `layout`) on registry hash change
      with `--print`/`--out`; extend `kyubi config check [FILE...]`
      with `--kind`, `--lang`, `--stdin`, `--strict`, caller-relative
      paths, `--format compact|pretty|json` (`miette` 7.6.0 for
      `pretty`) and documented Vim `:make` / `errorformat` support.
      *Done when:* `kyubi-core::dirs` proofs cover all new overrides,
      TOML is the default for newly created files, all seven schemas
      generate and validate TOML/JSONC/YAML, and `kyubi config check
      <file>` tests pin exact `file:line:col: severity[code]: message`
      quickfix output and exit codes.

- [ ] On-device data security: hardened keyrings, first-class passphrase
      mode, optional auto-lock, memory protection, full SQLite DB
      encryption, and encrypted opt-in logs + hardened in-memory logs
      ([plan](docs/plans/on-device-data-security.md),
      [privacy-and-security.md](docs/privacy-and-security.md#at-rest),
      [D14, D22, D25, D32, D35, D74](docs/architecture.md#decision-records)).
      *Built 2026-12-23:* the encryption of the SQLite databases (D630,
      D631, component 130). Of it, two things are left: less memory
      while matrix-sdk compacts a large media database, which SQLite now
      does in memory; and `on_connect` in matrix-sdk-sqlite and a
      SQLite3MultipleCiphers feature in `libsqlite3-sys`, offered
      upstream, which would replace the vendored crate. The rest is
      open. *Problem:* Windows Credential Manager and unsandboxed Linux
      Secret Service do not isolate keys per app; macOS uses the legacy
      Login Keychain instead of Data Protection Keychain; the passphrase
      is asked for only where no keyring opens (D392, 2026-12-23), so it
      cannot be chosen, changed or moved to or from a keyring, has no
      key files, no pause after wrong tries and no way to start afresh
      once it is forgotten but deleting the data by hand; there is no
      lock or auto-lock; process dump/attach hardening
      (`PR_SET_DUMPABLE`, WER no-heap, process DACL) and locked secret
      buffers are unwired; `privacy.logs.to_file` is unbuilt and must
      write encrypted logs rather than plain JSON Lines (D74), while
      `Redactor.key` and pre-redaction scratch buffers in
      `crates/kyubi/src/logs.rs` are not locked or zeroized; and locked
      `matrix-sdk-sqlite` 0.20.0 value-level encryption leaves plaintext
      millisecond event timestamps (`events.timestamp`), media access
      times (`media.last_access`), thread subscription statuses, row
      counts, value sizes and unencrypted `set_custom_value` rows on
      disk without `PRAGMA secure_delete = ON`. *Intended outcome:*
      upgrade macOS signed bundles to Data Protection Keychain
      (`protected`), move Linux to `oo7` 0.7.3 (Secret Portal isolation
      in Flatpak/Snap), and add optional Windows CNG TPM wrapping; build
      first-class passphrase mode (`KYK1` `<data>/keys.enc`, RFC 9106
      Argon2id, optional keyfiles, zero-re-encrypt rotation and
      `keyring <-> passphrase` migration); write opt-in `<cache>/logs/`
      as framed `KYL1` XChaCha20-Poly1305 streams keyed from `StateKey`,
      authenticate `kyubi logs <file>` through the active key storage
      while keeping dev-only `kyubi-ctl` unencrypted unless testing log
      encryption, and lock/zeroize `Redactor.key`, pre-redaction scratch
      buffers and `LogRing` (D74); add optional auto-lock proved in
      `kyubi-core::lock` (`LK-1`..`LK-8`) with OS sleep/screen-lock
      hooks and clean `Client::pause().await` + actor/key/`LogRing`
      teardown; wire per-platform process hardening
      (`kyubi-platform::harden_process`, including Windows
      `OWNER RIGHTS` `S-1-3-4` process DACL after a UI Automation spike)
      and `SecretBuf` (`mlock`/`VirtualLock`, `MADV_DONTDUMP`,
      `MADV_WIPEONFORK`, opt-in `memfd_secret`); and adopt
      SQLite3MultipleCiphers (`sqlite3mc-src`, ChaCha20-Poly1305,
      `SQLITE_TEMP_STORE=3`, `SQLITE_DEFAULT_SECURE_DELETE=1`, zero
      OpenSSL) via upstream `on_connect`/`bundled-sqlite3mc` or an
      audited fail-closed `sqlite3_auto_extension` bridge. *Done when:*
      Phase 0–4 spikes pass (Windows `S-1-3-4` DACL vs GPUI/NVDA, `oo7`
      parity, `sqlite3mc` WAL/migration benchmark), `kyubi-core::lock`
      and extended `kyubi-core::storage` (`ST-18`..`ST-23`) proofs pass
      in Verus, and T1a/e2e tests verify passphrase unlock/migration,
      encrypted `KYL1` logs + authenticated `kyubi logs`, cryptographic
      lock teardown, and opaque SQLite files on disk.

- [ ] Images in the timeline, at least as previews (the owner,
      2026-12-18). *Previews built 2026-12-22*
      ([D190](docs/architecture.md#decision-records),
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#image-previews)): an
      image message shows its thumbnail, or a tile that says why not,
      with `privacy.media.autoload` and Q160 asked through
      `media_loads`; tested by `kyubi-ui`'s `view_tests/previews.rs` and
      `kyubi-matrix`'s `tests/previews.rs`. The media viewer opens them
      since the same day (D301). Left: images in rows only the key pool
      could decrypt (their rows carry no source), a click on the tile in
      thread and event panels, and animation. Done when each is built or
      ruled out.

- [ ] Write the media design (the owner, 2026-12-18) as a design
      document, raising Q-numbers for what it cannot settle (first step
      done 2026-12-18: [plans/media.md](docs/plans/media.md), Q349 to
      Q355): video previews; downloads and where they go; blurring and
      spoilers as a scoped setting (always show, always blur, or honour
      what the sender set, by the media-spoiler MSC, to be identified
      and checked against spec.matrix.org); galleries; runs of
      consecutive uploads laid out as one gallery using the panel's
      width and height; and a per-room media browser, as its own panel
      or in the panel's sidebar in place of the member list. It goes
      through the egress review (D16) for every fetch it adds. Done when
      the document is linked from architecture.md's requirements table
      and its items are here.

- [ ] Settings for one room from its menu
      ([D161](docs/architecture.md#decision-records)). *Problem:* a
      room's context menu offers ways to open it and nothing that
      changes how kyubi treats that room. *Intended outcome:* an entry
      after a line that opens the settings with that account and room as
      their scope, by a named action, once the design of what can be set
      for a room is settled; `Workspace::room_items` in
      `workspace/context_menu.rs` is the place. Done when a view test
      sets one setting for one room from its menu, by click and by key,
      and another room of the same account keeps its own.

- [ ] Spoilers and blur on media ([plan](docs/plans/media.md),
      [Q349, Q350](docs/open-questions.md#for-the-user)). *Problem:* a
      sender can mark media as a spoiler (MSC4193's unstable keys, as
      Cinny sends them; MSC3725's content warnings), and the owner asked
      for a scoped choice of always show, always blur or honour the
      sender; kyubi reads no mark and has no setting.
      *Intended outcome:* a core function that reads a mark from an
      event's content, the room-scope `media.spoilers` setting with its
      safety order, hidden tiles that fetch nothing until revealed,
      locally blurred previews under `blur`, and `g h` revealing media
      as it reveals text. Waits on Q349 and Q350. *Done when:* view
      tests show a marked image hidden with its reason and no fetch
      requested, an unmarked one blurred under `blur`, and each revealed
      by `g h`.

- [ ] Galleries: one verified layout for runs and MSC4274 galleries
      ([plan](docs/plans/media.md),
      [Q351](docs/open-questions.md#for-the-user)). *Problem:* runs of
      single uploads read as a column of separate rows, and MSC4274
      galleries are not drawn. *Intended outcome:*
      `kyubi_core::media::gallery`, from aspect ratios, the panel's
      width and a maximum height drawn from the panel's height, to one
      rectangle per item (inside the box, no overlap, order kept, rows
      filling the width, total height bounded), specified, audited and
      proved with its ledger entry; the timeline grouping runs by Q351's
      rule and drawing them with an item cursor (`h`/`l`). *Done when:*
      the proof passes and a view test of five consecutive images finds
      one gallery row with five item IDs inside the panel's bounds.

- [ ] Hostile file names through each system's own save dialog (B244,
      B245; [D302](docs/architecture.md#decision-records)). *Problem:*
      the name kyubi offers is proved, and what a dialog then makes of
      it is known only for Windows, from a probe by hand with .NET's
      dialog. macOS's and the Linux portals' were never asked.
      *Intended outcome:* a script for on-ci offers GPUI's own dialog a
      list of hostile names, accepts each, and compares the answer.
      *Done when* it has run on Windows and macOS and one Linux desktop,
      and each difference is ruled out in the core or named in
      [verification.md §17](docs/verification.md#17-attachment-decisions).

- [ ] What the media viewer and saving leave out
      ([D300, D301](docs/architecture.md#decision-records), 2026-12-22;
      [plan](docs/plans/media.md)). *Problem:* a video, a sound and an
      animation can be saved but not played; the viewer steps only
      through the images its panel has loaded; the image or file of a
      message that only the key pool could decrypt can be neither opened
      nor saved; a save shows no progress; and on Windows a saved file
      enters the recent documents, since GPUI's dialog has no switch for
      `FOS_DONTADDTORECENT`. *Intended outcome:* each built, or ruled
      out with a reason: progress in the
      [background tasks view](docs/plans/background-tasks-view.md),
      older images through the media browser's list (Q352), playback
      with Q354. *Done when* each of the five is one or the other.

- [ ] Video posters ([plan](docs/plans/media.md),
      [Q354](docs/open-questions.md#for-the-user)). *Problem:* a video
      row shows nothing of the video. *Intended outcome:* the sender's
      `thumbnail_*` as a poster under `media_loads`, with duration and
      size; videos kyubi sends carry a poster made from the processed
      file; playback as Q354 decides. *Done when:* a view test shows a
      test video's poster and duration, and a sent video's event carries
      a `thumbnail_file`.

- [ ] A room's media browser ([plan](docs/plans/media.md),
      [Q352](docs/open-questions.md#for-the-user)). *Problem:* there is
      no way to see a room's images, videos and files together.
      *Intended outcome:* a `MediaBrowser` view over a timeline the
      actor filters to media (`TimelineBuilder::event_filter`), a grid
      with month headings and a files list, and the timeline's sidebar
      able to hold it in place of the members, as Q352 decides.
      *Done when:* a view test opens it from a room with three images
      and a file, finds all four, and opens one in the viewer.

- [ ] An off-switch for the saved layout
      ([plan](docs/plans/profile-switcher.md),
      [D118](docs/architecture.md#decision-records)). *Problem:* each
      profile's layout is saved, sealed, with no way to ask for none.
      *Intended outcome:* a profile-scope setting that keeps nothing of
      the layout and removes the entry already saved. *Done when* a
      profile with it off starts from `classic` after a restart and its
      entry is gone from `session/windows.enc`.

- [ ] A removed account named in another profile's saved layout
      ([D118](docs/architecture.md#decision-records)). *Problem:* since
      D118 a window writes back other profiles' entries as read, so an
      account removed while no window of its profile is open stays named
      (acct-id, room IDs) in that entry until that profile's window
      saves. *Intended outcome:* an account's removal drops its panels
      and navigator entry from every entry of `session/windows.enc`, the
      layouts kept there under a name (D480) among them. *Done when:* a
      test removes an account of profile B from a profile-A window and
      finds no B entry naming it. The D118 review (2026-12-20) found the
      same in the set-aside copies: any set-aside copies the whole file
      into `windows.enc.rejected-N`, other profiles' stale entries
      included, against `session_plan.rs`'s reason for not setting aside
      a removed account's panels.

- [ ] What the log viewer left open
      ([plan](docs/plans/log-viewer.md#work),
      [D108](docs/architecture.md#decision-records)). *Problem:* the
      viewer landed without the plan's `kyubi-ctl` e2e test that drives
      it by actions (work item 6); its poll task, which reads the ring's
      counter every 250 ms while a log panel is open, runs under no test
      (GPUI's test clock runs every due timer, so the view tests read
      the ring by hand); the table's columns have fixed widths, which
      the user cannot change; the mutation pass (D84) over LO-1 to LO-8
      and LR-13 has not run; no test reads the rendered accessibility
      tree of a log panel to show that no value is in it; and one small
      decision stands in `log_view.rs` and not in the core (D15), found
      by the shell review of 2026-12-22: the dock height `open_log` asks
      for. (The other it found, what is left of a selected range, went
      to the core with D157.) The values in the clear are wiped on
      eviction (D155); wiping the ring on lock belongs to the D74 item
      above. *Intended outcome:* the e2e test; a test that the poll
      picks up a record and stops when the last log panel closes;
      columns that can be made wider by a drag and by an action; the
      pass's kills written down; a test over the tree; that decision in
      the core with a contract. *Done when:* the e2e test and the tree's
      pass on CI, the poll has a test, the widths can be changed, the
      pass is in the verification ledger, and the decision is proved.

- [ ] User-visible words for the window's parts
      ([plan](docs/plans/terminology.md),
      [Q346, Q362](docs/open-questions.md#for-the-user)). *Problem:* the
      owner chose "tab group" and "dock" on 2026-12-23, and what sits in
      a tab group is a "tab" on screen, but no test holds the interface
      to these words. *Intended outcome:* palette labels, action
      descriptions, accessible labels and ui-and-keyboard.md follow the
      plan's option 3 in one commit; the glossary and the action names
      stay. *Done when:* a test lists the palette's labels and none says
      "pane", "panel" or "buffer".

- [ ] Received media keeps to the rules of
      [D841](docs/architecture.md#decision-records). *Problem:* pictures
      are decoded in kyubi's main process, and nothing checks that no
      part of them reaches the disk unencrypted. *Outcome:* sandboxed
      processes, one for the pictures of each profile and a fresh one
      for each video, landed for pictures first, and the proofs and
      tests in the table of
      [privacy-and-security.md](docs/privacy-and-security.md#received-media).
      *Done when* every row of that table is proved or tested, on
      Windows, Linux and macOS, and no decoder of received media runs in
      the main process.

## Work from questions decided by recommendation

What the answers of 2026-12-23 call for and no other item holds
([D840](docs/architecture.md#decision-records)). Each answer is under
its question in
[open-questions.md](docs/open-questions.md#for-the-user), and the owner
may still change any of them, so read it there before starting. A change
to a verified rule begins with the verus-specifier.

- [ ] Logs hide more where it is unclear. *Problem:* a known server name
      stays in a log line before a full stop, as part of a longer name
      and inside escaped text; a media ID stays in a request path; and
      an access token is matched as `access_token=` alone. *Outcome:*
      the redactor does what the answers to Q334 (a) and (d) and to Q369
      say. *Done when* the three rules are specified and proved, and a
      test holds an example of each.

- [ ] Unclear cases of the settings take the stricter value. *Problem:*
      a room whose encryption or kind is not known does not get the
      block that would tighten a setting, `--set` can loosen a
      `tighten-only` setting, and a changed media preview setting can
      have no effect. *Outcome:* the answers to Q332 (a) to (f) and (h),
      and "Limited by" naming the layers that changed the result (Q368).
      *Done when* the resolver's part is specified and proved, and a
      test holds each of the others.

- [ ] The layout's and the navigator's open cases. *Problem:* the key
      that collapses a tab group does not expand it, a saved layout with
      a fault in its focus history is refused whole, docks start at
      their smallest size, and an invited space has no place. *Outcome:*
      the answers to Q333 (a), (f), (g), (h) and (k) and to Q373 (1).
      *Done when* the core's parts are specified and proved, and a view
      test shows the key and the invited space.

- [ ] Previews that show the room without taking the keys. *Problem:* a
      preview into a collapsed group shows only a tab's name, and one
      into the navigator's own group covers the navigator and sends the
      room's read receipts. *Outcome:* the answers to Q633 and Q634.
      *Done when* the layout's rules are specified and proved, and a
      view test shows that no receipt leaves for a room that was only
      previewed.

- [ ] Attachments: what a conversion may change without a word.
      *Problem:* a file converted to JPEG keeps the name `.png`, an
      animated AVIF or HEIC goes out as one still, a kept segment may
      hold any number of bytes, a finding in kyubi's own output can be
      confirmed and sent, and a stripped MP3 can start with stray bytes.
      *Outcome:* the answers to Q255, Q335 (c) to (f) and Q387.
      *Done when* the core's parts are specified and proved, and
      `kyubi-media` has a test for each.

- [ ] Pictures in the timeline. *Problem:* the account's own picture
      goes back to waiting for a click once it is sent, and a picture
      that is not encrypted in an encrypted room looks like any other.
      *Outcome:* the answers to Q480, which changes PI-8, and Q482.
      *Done when* a view test shows both.

- [ ] Starting, stopping and trying again. *Problem:* two Tor accounts
      can start in the same second; an account whose start fails stays
      stopped for the whole run; a sync that ends by itself is never
      started again; a server that fails every third request is asked
      again every second or two; and a send does not wait as long as the
      server asks. *Outcome:* the answers to Q120, Q227, Q364, Q336 (f)
      and Q621. *Done when* the rules are specified and proved, and a
      test on the paused clock shows each.

- [ ] Links and network settings nothing uses yet. *Problem:* a link to
      an onion host can go to the system's browser, whose resolver then
      sees the name; nothing says that an endpoint on another machine is
      reached unencrypted; and an account keeps its isolated slots when
      its network policy changes. *Outcome:* the answers to Q337, and
      the question before a link saying that `network.direct.ipv4_only`
      does not reach the browser (Q386). *Done when* the core's rule
      reads the host, and tests hold the rest.

- [ ] Removing an account. *Problem:* after a sign-out that worked and a
      later step that failed, removing the account again fails; the last
      keys may not have reached the backup; an unverified or abandoned
      device counts as another device; and the account's log file and
      the rejected copies of its layout stay. *Outcome:* the answers to
      Q210, Q336 (h) and (i) and Q389 (b). *Done when* the removal's
      steps are specified and proved, and a test runs a removal again
      after each failed step.

- [ ] Verification and room keys. *Problem:* two accounts in different
      profiles can be cross-signed; an account that has not verified its
      identity can be; a verification can invite somebody back without
      asking; "the emoji differ" does not tell the other side; a request
      between own accounts does not say why it takes only `Cancel`; and
      a message whose sender the account refuses can still be shown
      through another account's key. *Outcome:* the answers to Q194 (4),
      Q259, Q336 (a) to (e), Q377 and Q392. *Done when* the rules are
      specified and proved, and a test shows what each text says.

- [ ] Failed invitations. *Problem:* one can be tried again and not
      dropped, a new try shares keys that already went through, and the
      text gives no cause. *Outcome:* the answer to Q391. *Done when*
      the core's rule is specified and proved, and a view test shows
      "drop" and each class of cause.

- [ ] Device names. *Problem:* the warning names one match only, does
      not know the computer's name without its domain or the server's
      without its port, does not see the names of the user's other
      accounts, and is not asked for the name sent at a login.
      *Outcome:* the answers to Q261 (6), Q340 (f) and Q382. *Done when*
      the rule is specified and proved, and a login with a stored name
      that is flagged sends none.

- [ ] Notifications and announcements. *Problem:* an event without text
      notifies as a name and a colon, and can blank a merged
      notification; a night's messages notify one by one; "do not
      disturb" may last longer than an hour when the computer slept; a
      focused thread announces the room's messages; and a mention in a
      thread shows nowhere. *Outcome:* the answers to Q338 (a), (c) and
      (d) and to Q384 (b) and (c). *Done when* the rules are specified
      and proved, and tests show the merge and the summary.

- [ ] Receipts and typing notices. *Problem:* one move of focus ends one
      account's typing notice and sends another's receipt within
      milliseconds, and a receipt can mark a message the window never
      showed. *Outcome:* the answers to Q383 (a) and (c). *Done when*
      the permit names a row, and a test shows the wait.

- [ ] Timeline, members and polls. *Problem:* a message's own colour is
      not checked on the fills it is drawn on; the selection can rest on
      an edit nobody sees; an invalid last vote leaves the earlier one
      counting; a space in an address looks like its end; two members
      without a name look alike; and a poll that only another account's
      keys open takes no vote. *Outcome:* the answers to Q207, Q339 (d),
      (e), (g) and (h), Q400 and Q620. *Done when* the core's parts are
      specified and proved, and a view test shows the rest.

- [ ] Removing a room from a space offers to clear the room's own link
      to that space (Q146). *Problem:* the link stays and nobody is
      told. *Done when* the dialog offers it, unticked, only where the
      account may do it, the permit names the second event, and a test
      shows both ways.

- [ ] Modules and automation. *Problem:* a module that needs a server
      capability is on when the capabilities could not be read, an item
      of a kind no timeline shows is accepted, `wait gone` can hold
      while the text is on screen, and a session that held a real
      account counts as a test session again once the account is gone.
      *Outcome:* the answers to Q340 (a) to (e), Q380 (2) and Q388.
      *Done when* the rules are specified and proved, and tests hold the
      two commands.

- [ ] A window that could not be hidden from screen capture (Q390 (b)).
      *Problem:* the notice goes with the next one, and nothing tries
      again. *Outcome:* the notice stays until a call succeeds, and
      kyubi tries again whenever the window is shown or takes focus.
      *Done when* a test with a failing call shows both.

- [ ] Images load by themselves only for the focused account (Q481).
      *Problem:* where the panels of two own accounts show one room,
      both fetch a new image within a second, and a server that has both
      accounts could link them by it. *Outcome:* without a click, an
      image is fetched only by the account whose panel has the focus;
      the other's tile waits until its panel is focused. *Done when* the
      rule is specified and proved beside `media_loads`, and a test with
      two accounts in one room sees one request, then the second after
      the focus moves.

- [ ] Limits of image previews as settings (Q355). Not before 26
      December 2026. *Problem:* the 8 MiB without a click, the 64 MiB on
      one and the 60 seconds are fixed, and a large preview over a slow
      route such as Tor fails each time, on a click too. *Outcome:*
      settings for the two sizes and the time, with today's sizes as
      defaults (proposed name of the first:
      `privacy.media.preview_max_mib`), and a clicked preview gets
      longer than 60 seconds. *Done when* the core's rules take the
      sizes as values and are proved for each, and a test over a slow
      server shows a clicked preview arriving after more than 60
      seconds.

## Done

- [x] Emoji in the composer and the other input fields (2026-12-23,
      [D640](docs/architecture.md#decision-records), B641). They are
      drawn in the face `appearance.emoji` names, with the caret, the
      selection and the wrap by its widths, and a sender's name is
      measured with it too. Evidence: `kyubi-ui`'s
      `view_tests::typed_emoji::typed_emoji_are_laid_out_in_the_emoji_faces`
      and `emoji::faces::tests`, and on Windows
      `a_typed_emoji_is_drawn_from_the_setting_s_face` in
      `crates/kyubi/tests/faces.rs`.

- [x] One order for every list that searches names (B551, built
      2026-12-23, [D551](docs/architecture.md#decision-records)). The
      `@` menu, the room switcher, the navigator's filter, the pickers,
      the emoji and the slash commands list an exact name first, then a
      start, a later word, a part inside and letters close together;
      equal people stand by who wrote last and equal rooms by their last
      message. Evidence: `kyubi-ui`'s
      `people_stand_by_fit_and_then_by_who_wrote_last`,
      `rooms_stand_by_fit_and_then_by_the_last_message` and
      `matching::tests`.

- [x] The second check of how well a name fits what is typed
      (2026-12-23, [D551](docs/architecture.md#decision-records), KT-23
      to KT-27, QS-2, QS-5, QS-6). Evidence:
      `crates/kyubi-ui/src/name_rank_tests.rs`, each step by hand and
      4,000 random lists against D551's order written with the standard
      library, which `switcher_order_tests` takes too. Its author had
      read the specification, so it is only partly independent.

- [x] The proof of how well a text fits what is typed (2026-12-23,
      [D551](docs/architecture.md#decision-records),
      [§15](docs/verification.md#15-keyboard-tools), KT-23 to KT-27;
      with it QS-2, QS-5 and QS-6 of
      [§104](docs/verification.md#104-the-quick-switchers-order) and
      PA-6 of [§122](docs/verification.md#122-the-palettes-order)).
      `rank`, `rank_named`, `switcher_order` and `command_order` have
      their bodies. Evidence: `kyubi-core` verifies with 0 errors, and
      `rank_named` over 5,000 names is measured in the ledger entry "How
      well a text fits what is typed, verified".

- [x] The palette lists what a query names (B550, built 2026-12-23,
      [D550](docs/architecture.md#decision-records), component 122).
      `logs` lists "Open the log" first and no command that only has the
      letters. Evidence: `kyubi-ui`'s
      `palette_tests::a_word_lists_only_the_commands_that_have_it` and
      `command_search_tests`, 4,000 random lists against a model.

- [x] The second check of AG-8
      ([D77](docs/architecture.md#decision-records)), the last of the
      five repaired specifications of 2026-12-22. *Done 2026-12-23*:
      `planted_tests` in `kyubi-automation`, by an agent of neither
      Verus role, drives every kind of request in sessions that are and
      are not fixture sessions over a window full of planted text. With
      bug B58 put back it fails; it found B474 and B475, both fixed in
      the same commit ([bug-ledger.md](docs/bug-ledger.md)).

- [x] **The requests one gesture causes take turns from one queue,
      whatever frames they come in** (B55, 2026-12-23,
      [D332](docs/architecture.md#decision-records)). Two accounts whose
      panels reached the start of their rows in different frames of one
      drag asked at once. The core's `timing::TurnQueue` holds each
      account's turn and last send
      ([verification.md §11](docs/verification.md#11-timing-schedule),
      TM-11 to TM-25, proved), and `kyubi-ui`'s
      `workspace/page_turns.rs` calls it for every request for older
      rows. Evidence: `kyubi-net`'s `tests/turn_queue.rs`, written from
      D332 without the specification (D77), and `kyubi-ui`'s
      `view_tests/page_turns.rs`: a drag over several frames, a second
      frame of several accounts, a closed panel, an event panel beside a
      timeline, a key press, the page after an answer, a selection after
      an answer, and no randomness. The key pool, the timeline list and
      the inbox share one definition of the gaps' bounds.

- [x] Two walk findings that are gone, checked 2026-12-23: the keys left
      with an element not drawn after a zoom and a corner press (B73),
      whose steps are a test now, and a button of the space rail not
      drawn hovered (B314), which B347's commit fixed. The walk passes
      at 200 cases from seeds 1 and 3.

- [x] Records of the log viewer that do not stand together could not be
      copied at once (asked for and done 2026-12-23,
      [D157](docs/architecture.md#decision-records)). A click with
      `ctrl` (`cmd` on macOS) adds a row or takes it off, `shift` draws
      a range and both together add one, as in a file list; `x`, `v` and
      `u` do the same by key. Evidence: component 59 (LS-1 to LS-11)
      proved, and `kyubi-ui`'s `view_tests/log_view.rs`, among them
      `rows_are_clicked_as_in_a_file_list` with real clicks and
      `records_are_marked_by_the_keys`.

- [x] Verifying another user stood still for up to 30 seconds at a step,
      or for good (found and fixed 2026-12-23,
      [D394](docs/architecture.md#decision-records), B450 and B451;
      before, "Late in-room verification events",
      [Q125](docs/open-questions.md#settled-by-a-test-or-prototype)).
      The replies matrix-sdk makes in the room list's sync waited for
      the encryption's, and a message that came before its key never
      reached the verification. One short sync after each step, and
      after a key for the room, closes both. Evidence:
      `kyubi-e2e::it e2ee::a_ready_that_comes_before_its_key_is_read_again`
      fails without the second part each time and without the first in
      about every second run; of the two-user test, 11 of 17 runs, six
      at a time, took 35 seconds or more before, and none of 72 took
      more than 13 after. Its steps allow 60 seconds now, not 150.

- [x] A passphrase where there is no keyring
      ([D392](docs/architecture.md#decision-records),
      [privacy-and-security.md](docs/privacy-and-security.md#passphrase-fallback),
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#the-passphrase-window)).
      Done 2026-12-23: kyubi stopped with an error there, and now asks
      for one. Tested by `storage::key_file::tests` (the file opens with
      its passphrase alone, a changed one does not, numbers out of
      bounds take no memory),
      `storage::a_session_never_goes_into_the_keys_file` and
      `unlock::tests`; ST-18 to ST-22 are proved (ledger entry "The
      passphrase fallback, and asking for the own keys again,
      verified"). Looked at on Linux without a Secret Service: a new
      passphrase, a wrong and a right one after a restart, and the
      refusal beside accounts of a keyring. What is left of the plan is
      in "On-device data security" above.

- [x] A recovered device that still counted as unverified (B336). Done
      2026-12-23 ([D393](docs/architecture.md#decision-records)): an
      account that holds its self-signing key while its device reads as
      unverified asks for its own keys again and signs the device if the
      server has it unsigned. Two T1a tests provoke the two causes and
      fail without the request:
      `a_device_that_an_old_answer_made_unverified_heals` and
      `a_device_whose_signature_was_lost_signs_itself`, 30 of 30 runs,
      six at a time. The reset's test waits for its fourth device to be
      verified, 48 of 48 runs, six at a time. IR-20 to IR-24 are proved.

- [x] The per-row backup fetch of `encryption.backup_download =
      once-and-per-message` (KS-25, KS-42,
      [Backups and their download](docs/accounts-and-crypto.md#backups-and-their-download)).
      Done 2026-12-22 (D391), before the owner's answer to
      [Q308](docs/open-questions.md#for-the-user), whose readings it
      follows: the key pool's asker (`kyubi-matrix/src/key_pool.rs`,
      `Fetches`) keeps a `SessionFetch` for each room and session in
      memory, asks `row_seen` at each sight of an undecryptable row, and
      tells `answered` how each `Backups::download_room_key` ended
      (`M_NOT_FOUND` as `NotInBackup`). An open timeline shows the row
      decrypted once the key is in the store. Tested by the T1a test
      `a_row_fetches_its_key_from_the_backup_when_the_setting_says_so`
      against tuwunel: decrypted under `once-and-per-message`, not under
      `once`. The core's part was proved on 2026-12-13 (ledger entry
      "Key-pool policy (the backup re-fetch), verified"). Its
      independent test (D77), by neither Verus role, is `kyubi-matrix`'s
      `tests/backup_refetch.rs` (2026-12-23), written from the sentences
      of verification.md §3 and Q308; six planted faults are caught.

- [x] The test of a broadcast's message in the send queue (BQ-1 to BQ-8,
      component 91;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by an agent that has not read
      `kyubi-core::broadcast_queue` (D77), written from
      [D231](docs/architecture.md#decision-records) and the prose of
      section 91. Built 2026-12-23 as
      `crates/kyubi-matrix/tests/broadcast_queue.rs`: four tables over
      every small input, and 20,000 random runs from a fixed seed
      against a simulated queue. What it covers is in the row. Its five
      tests pass on the proved bodies in about two seconds in a debug
      build, and each of 24 wrong versions of the functions, three of
      them answering the same whatever they are asked, made at least one
      fail. All five fail on the frozen spec's stub bodies. It found two
      sentences of D231 that say otherwise than the library and the
      proof ([D234](docs/architecture.md#decision-records)).

- [x] When a room's send queue takes a message of a broadcast
      ([D231](docs/architecture.md#decision-records)). Done 2026-12-23:
      whether a queue takes the message, and what each of its reports
      comes to, is `kyubi-core::broadcast_queue`'s
      ([component 91](docs/verification.md#91-a-broadcasts-message-in-the-send-queue),
      BQ-1 to BQ-8, verified); `kyubi-matrix::account::broadcast` waits,
      converts and calls. Nothing starts a queue again once its account
      was told to stop (B186 in [bug-ledger.md](docs/bug-ledger.md)).
      Tested by
      `actor_timelines::a_stopped_account_keeps_a_broadcasts_message`
      and `kyubi-matrix`'s `broadcast` tests. The independent property
      test is the item above.

- [x] An account still starting at exit. Done 2026-12-23
      ([D233](docs/architecture.md#decision-records)): tokio dropped the
      actor inside the `tokio::spawn` that refused it on a runtime that
      was shutting down, the client's store entered the runtime from its
      `Drop`, and the process aborted. The actor is now spawned by
      `account::runtime::spawn_owner`, which holds nothing of tokio's
      meanwhile. Tested by
      `an_owner_refused_by_an_ended_runtime_is_dropped`, and by
      `restore::quitting_while_an_account_starts_does_not_abort`, which
      quits at twelve moments of a start; that one passes without the
      fix too, so it guards against hangs more than against the abort.

- [x] End an upload under way when its account is stopped
      ([D233](docs/architecture.md#decision-records), B184 in
      [bug-ledger.md](docs/bug-ledger.md)). Done 2026-12-23: an account
      runs on a tokio runtime of its own, which ends with its actor.
      Tested in `kyubi-matrix`'s `require_tor`, against a homeserver
      behind a relay that reads the beginning of an upload and then
      waits: once "Require Tor" is on, every connection of the account
      closes with the file part sent, and the next start sends the file.

- [x] The property test of the command language
      ([verification.md](docs/verification.md#114-the-command-language)),
      by neither Verus role and by an agent that has not read
      `command`'s specification functions (D77). What it covers is in
      verification.md, *Property tests in the shell*, "The command
      language". Done when it stands in `kyubi-ui` and passes on the
      proved bodies.

      Built 2026-12-23 as `crates/kyubi-ui/src/command_rules_tests.rs`:
      17 tests, which pass on the proved bodies in about four seconds in
      a debug build and all fail on the stubs of the frozen spec
      (`d8401f73`). Each of 20 deliberate slips in its models made it
      fail. `getopt_long` is compared by its recorded answers alone,
      since calling it needs unsafe code. The test looks past two
      answers of `place_at` that the prose does not give, which
      verification.md names.

- [x] One draft per context, shared by every composer of that context
      ([ui-and-keyboard.md, The composer](docs/ui-and-keyboard.md#the-composer),
      proposed). Today each timeline panel has its own `TextareaState`
      and its own draft (`Workspace::composers`, by `PanelId`), so `ctrl-w
      v` on a room gives two drafts that do not share text.
      [Q108](docs/open-questions.md#settled-by-a-test-or-prototype)'s
      prototype (`crates/kyubi-ui/tests/shared_draft.rs`, 2026-12-14)
      fixes what the model must do: keep one input per panel; write
      committed text into the draft and the context's other composers on
      every change; commit an open composition on `Blur`; and never
      write into an input that is composing, which across two windows
      needs a rule the prototype does not give. Its load of the draft on
      focus never ran with a differing draft, so whether a composer needs
      one is for the build to show. The draft also carries the reply
      target and mention ranges, and is stored encrypted with the
      account; mention ranges go through `kyubi_core::composer::edit_mentions`. Done when two
      panels, and two windows, of one room show one draft in a view test
      and a live session, with what a platform IME does on a focus move
      checked by hand or recorded as untested.

      Built 2026-12-22 ([D412](docs/architecture.md#decision-records),
      `crates/kyubi-ui/src/workspace/drafts.rs` over the core's
      `mirror_step`, `load_step` and `store_step`): every composer of a
      room or a thread shows one draft with its mentions and reply
      target, it outlives its panel, and it is stored sealed in the
      account's own store (`kyubi_matrix::account::drafts`). Checked by
      the eleven tests of `view_tests/drafts.rs`, 50 seeds each. Not
      checked: what a platform IME does on a focus move, and two
      windows, which kyubi does not have.

- [x] The draft's mentions and the order of `escape`, for the
      verus-prover and then a shell task. Specified 2026-12-07 by the
      verus-specifier in `kyubi_core::composer`
      ([verification.md §32](docs/verification.md#32-the-composers-draft),
      SL-6 to SL-11), in the frozen-spec commit "Freeze the spec of the
      draft's mentions and of escape (SL-6 to SL-11)". `edit_mentions`
      takes the draft's length, its mention list and one edit, in UTF-8
      bytes, and answers the edit to carry out on the text (the given
      one with each end moved out of any mention), the length after it
      and the mentions after it, or the first fault. `escape_step` takes
      whether a completion menu is open, whether the draft is in edit
      mode and whether it has a reply target, and answers the one thing
      a press does: close the menu, cancel the edit, clear the reply
      target, leave.

      Proved by the verus-prover on 2026-12-07, without a change to the
      specification (ledger entry "The composer's draft (mention ranges
      and the order of `escape`)"): the private `mentions_ok`,
      `snap_start`, `snap_end`, `mentions_after` and `carry`,
      `edit_mentions`, and the five lemmas of SL-6 to SL-9, so the whole
      of SL-6 to SL-11 verifies in the gate.

      Left for the shell, once the proofs have landed: `kyubi-ui`'s
      handler of `composer::Leave` (`workspace.rs`) asks `escape_step`
      on every press, with the state as it is then, and carries out the
      one step answered, in place of its own "reply first, then leave";
      the draft model, when the composer gets mentions, asks
      `edit_mentions` for every edit and keeps what it answers. Also
      left: a view test that the answer agrees with what gpui-base's
      textarea does to its inline tokens, which the specification
      follows from the source alone; and the owner's answer to
      [Q176](docs/open-questions.md#for-the-user). The composer's
      `enter` (accept a completion or send,
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#what-kyubi-core-decides))
      is specified since 2026-12-12 and has the item after this one.
      Done when the gate passes with these functions in it and the
      composer calls both.

      `escape_step` asked since 2026-12-14 (plan task 18D): the handler
      of `composer::Leave` (`Workspace::escape_from`) asks it on every
      press with `completing` false, since the composer has no
      completion menu, `editing` from the panel's edit since 2026-12-22
      ([D250](docs/architecture.md#decision-records)), and `replying`
      from the panel's reply target, and carries out the one step
      answered (clear
      the reply target, or leave), in place of its own "reply first,
      then leave". View test:
      `view_tests::composer::escape_clears_the_reply_target_first_and_then_leaves`.
      Left: the menu's step once the composer has one, the
      `edit_mentions` call once it has mentions (both halves of
      [Q176](docs/open-questions.md#for-the-user): the order of an edit
      and a reply, and text typed inside a mention), and the textarea
      view test above.

      Built 2026-12-22 ([D410](docs/architecture.md#decision-records)):
      mentions are the text field's inline tokens, the menu's step of
      `escape` is carried out, and
      `view_tests::completion::the_core_and_the_field_edit_mentions_alike`
      holds the field to `edit_mentions` over every edit of a draft with
      two mentions. The composer does not call `edit_mentions`: the
      field makes the edit itself, and the test says the two agree.
      [Q176](docs/open-questions.md#for-the-user) still waits for the
      owner; another answer would change both.

- [x] Skin tones in the emoji picker
      ([D411](docs/architecture.md#decision-records)), 2026-12-22:
      `alt-t` and the hand beside the filter go through the six, for the
      grid, the recent emoji and those a short code completes. Kept in
      memory only. Tested by
      `view_tests::completion::a_skin_tone_by_key_and_by_mouse`.

- [x] The property test of completion, the emoji grid and stored drafts
      (CM-1 to CM-13, component 108), 2026-12-22, by neither Verus role
      and from the prose alone (D77): `kyubi-ui`'s
      `completion_property_tests.rs`, 17 tests. All pass on the proved
      bodies and all fail on the frozen spec's stubs (`a3d4707e`, a
      scratch crate on `kyubi-core` alone).

- [x] Completion, the emoji grid and stored drafts, component 108 (CM-1
      to CM-13;
      [verification.md §108](docs/verification.md#108-completion-the-emoji-grid-and-stored-drafts),
      [D410, D411, D412](docs/architecture.md#decision-records)). Done
      2026-12-22: `kyubi-core::completion` says what the composer's menu
      completes and which bytes an entry replaces, how the menu and the
      emoji grid are moved through, and when a draft is shown, stored
      and mirrored. The spec was frozen, audited (D89) and amended in
      `a3d4707e`; the seven bodies and the thirteen open lemmas are
      proved (ledger entry "Completion, the emoji grid and stored
      drafts, verified"). Checked: `check-verus` 51142893326 on
      `1b513fe9`, `kyubi-core` with `--no-cheating`, 5,605 verified, 0
      errors, and the erasure build. The independent test is open under
      *Verified core*.

- [x] An independent look at the tests of the four repaired
      specifications (SA-16, SA-17, RS-10, KV-14 as amended, KV-17,
      SR-25 and SR-26). Done 2026-12-23 by an agent of neither Verus
      role, from the design documents without the specification
      ([D77](docs/architecture.md#decision-records)): no expected value
      departs from the design. `kyubi-net`'s `tests/gates.rs` took the
      moment an opening becomes void from the core's own answer, and
      never tried a helper that ended without an exit code; it reads it
      from the event now and tries both. `own_accounts.rs` has IDs that
      begin or end like one of the user's. The comments say which values
      the design leaves open. A space layer deeper in its chain, which
      `stack.rs` does not try, is in `random_stacks.rs`.

- [x] The screen-capture notices
      ([HS-23-24](docs/audits/2026-12-19-fable-second-look/HS-23-24.md),
      HS23-1, bug B60). Done 2026-12-23: the core decides what the
      status line says of the setting's read and the platform's call
      (SC-5 to SC-8), with a test of all inputs by neither Verus role
      (`capture_notices_tests`) and three of the shell in `stage_tests`.
      The audit of the spec found B471, fixed with it. What a failed
      call should lead to waits on
      [Q390](docs/open-questions.md#for-the-user) (b), and no failing
      call was seen on Windows itself.

- [x] The automation endpoint: what Fable's second look found
      ([HS-19](docs/audits/2026-12-19-fable-second-look/HS-19.md)). Done
      2026-12-23. HS19-1 (bug B58) was done on 2026-12-22 (AG-8). HS19-4
      (bug B59): `screenshot` writes only a file right in the screenshot
      directory, and through no link (`screenshot_tests`). HS19-5: `do`
      without `--panel` answers `NotAvailable` for an action nothing
      handles, as with a panel
      (`do_answers_refused_only_for_its_own_action`).

- [x] A link inside a masked spoiler is opened before the reveal (bug
      B38). Done 2026-12-23: the first click only reveals, the second
      opens the link's question, and `o` says that a spoiler hides the
      link until it is revealed. Refusing `o` too is a reading: the
      design names the click only. Tested in `view_tests::panel_links`,
      which fails without either half of the fix.

- [x] The test of a space's own room order (SO-1 to SO-8,
      [verification.md](docs/verification.md#property-tests-in-the-shell)).
      Done 2026-12-22 by the shell's author, for neither Verus role
      (D77): `kyubi-ui`'s `tests/core/space_order.rs` has the eight
      cases of `change_place`, the runs D450 puts in words, and random
      runs of presses, answers and reports against a model of an
      account. Its three tests fail on the frozen spec's stubs and pass
      on the proved bodies.

- [x] The conflict findings' test after the amendment of 2026-12-19, by
      neither Verus role (KT-15 and KT-17;
      [verification.md §15](docs/verification.md#15-keyboard-tools)).
      Rewritten 2026-12-19 in `kyubi-ui`'s `conflict_tests.rs` from
      ui-and-keyboard.md and GPUI itself, with real `gpui::Keymap`s for
      its second oracle (`a915d7b94` to `481ec7cd2`); all 12 tests pass
      on the body proved again (`efe7fda6b`). Done 2026-12-23: twelve
      planted faults, the planned misreadings and slips among them, were
      put into the proved body one at a time, and each fails two tests
      or more. What a larger sample of real keymaps would find is in the
      item on the fourth audit.

- [x] A profile view: who somebody is
      ([D440, D441](docs/architecture.md#decision-records),
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#profile)). Done
      2026-12-22: a tab or a split with a person's picture, banner,
      names, status, pronouns, biography, time, role, verification,
      devices with what each can read, and the rooms both are in; opened
      by a click on a sender's avatar or name, from the menus, and with
      `u` and `shift-u`. `kyubi-core::person` (component 111, PV-1 to
      PV-17) is proved. Automation protocol 51. Tested: `kyubi-matrix`'s
      `account/person.rs` and `tests/person.rs`, `kyubi-ui`'s
      `view_tests/person.rs` and `session_tests.rs`; and looked at in
      the running app against a test homeserver, in both appearances and
      after a restart.

- [x] The conflict findings' test after the amendment of 2026-12-19, by
      neither Verus role (KT-15 and KT-17;
      [verification.md §15](docs/verification.md#15-keyboard-tools)).
      Rewritten 2026-12-19 in `kyubi-ui`'s `conflict_tests.rs` from
      ui-and-keyboard.md and GPUI itself, with real `gpui::Keymap`s for
      its second oracle (`a915d7b94` to `481ec7cd2`); all 12 tests pass
      on the body proved again (`efe7fda6b`). Done 2026-12-23: twelve
      planted faults, the planned misreadings and slips among them, were
      put into the proved body one at a time, and each fails two tests
      or more. What a larger sample of real keymaps would find is in the
      item on the fourth audit.

- [x] Hear of every message of a burst. *Problem:* in a room that no
      panel shows, only the newest of several messages that arrive
      between two sync answers reached kyubi (bug B376,
      [bug ledger](docs/bug-ledger.md)), so a mention before it raised
      no notification and was not in the inbox. *Done 2026-12-23*
      ([D432](docs/architecture.md#decision-records)): where the server
      says that a room's part was cut short, the account asks for the
      room's older messages, one room at a time. Whether to ask, when to
      stop and what was missed is `kyubi_core::notify` (NT-27 to NT-29,
      verified); the asking is `kyubi_matrix::account::missed`.
      *Checked:* Verus; the mock homeserver tests in
      `crates/kyubi-matrix/tests/notify.rs`; bursts sent to the running
      app on a local tuwunel.

- [x] The profiles' property test (PF-1 to PF-15, component 92;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)).
      Done 2026-12-22: `kyubi-ui`'s `profiles_tests.rs`, written from
      D134, D240, D241 and configuration.md without the specification.
      Its 13 tests pass on the proved bodies; on the frozen spec's stubs
      12 fail, and the one that only bounds a delay passes.

- [x] A profile switcher in the title bar
      ([D134, D240, D241, D242](docs/architecture.md#decision-records),
      [plan](docs/plans/profile-switcher.md)). Done 2026-12-22. Launch
      activates one profile (`--profile`, `application.start_profile`,
      or the one last shown); the chip in the title bar opens the
      switcher, which shows, makes, renames and disconnects profiles; an
      account moves to another profile without a new login. Each has its
      action, key and palette entry (`kyubi-ui`
      `workspace/palette_tests.rs`). Evidence: `kyubi-matrix`'s
      `restore::an_inactive_profiles_account_connects_nowhere`,
      `only_the_activated_profiles_accounts_are_read_and_started` and
      `a_moved_account_starts_in_its_new_profile_alone`; the tests of
      `workspace::stage_tests`; the rules proved as component 92; and a
      live run with two accounts in two profiles on the seeded
      homeserver, on Linux. Not looked at yet: the live app on Windows
      and macOS.

- [x] An open that leaves focus where it is, for a panel the app opens
      without the user's action
      ([accounts-and-crypto.md, Verification](docs/accounts-and-crypto.md#verification)).
      The design opens an account's verification panel, in the
      background, when a request arrives; `kyubi_core::layout::open`
      always focuses for `Target`, and focus moves only on the user's
      action, so the panel leaves a notice instead. For the
      verus-specifier: an `OpenKind` (or a separate edit) whose inputs
      are the workspace, the context's facts and where the account's
      panels are, and whose property is that the focused panel and group
      are unchanged and the new panel is in a group of the centre. Done
      when it verifies and the panel opens through it on an arriving
      request.

      Specified on 2026-12-12 by the verus-specifier (M6 task 1B),
      proved the same day by the verus-prover (M6 task 2A), and not yet
      called: LT-47, `Layout::open_background`
      ([verification.md §1](docs/verification.md#1-workspace-and-layout-tree)),
      a separate edit in the new `layout::background`, in the
      frozen-spec commit "Freeze the spec of an open that leaves focus
      (LT-47)". It takes the facts, the registry's rows and the window's
      profile (LT-44), leaves the focused group, the focused panel, the
      zoom and the focus history as they are, and makes its panel as a
      tab of the centre's most recently focused group that is not
      activated, or in the place of a start panel that is not focused.
      It refuses a focused start panel's group with `NoPlace`. "Where
      the account's panels are" is not an input.

      The owner confirmed the readings on 2026-12-12
      ([Q251](docs/open-questions.md#for-the-user)): where the panel
      lands, that a focused start panel refuses the open (so a request
      that arrives while the user is on the start panel still gets the
      notice and no panel), and that the edit is an undo step stand as
      specified. How the view draws attention to a new tab that is out
      of sight is still open there.

      Done by the verus-prover (plan task 2A, 2026-12-12): the body of
      `open_background` and the proofs of its three lemmas, against the
      frozen spec; the gate on `kyubi-core` has no error, and Verus
      rejected every planned mutant (ledger entry "Workspace and layout
      tree (an open that leaves focus)").

      Changed on 2026-12-12 by the verus-specifier (plan task 4S2) for
      D79: LT-52, in the commit "Freeze the spec change of a background
      open's profile (LT-52)". `open_background(facts, homes)` takes no
      profile and asks the workspace's own (LT-48), like the other
      checked edits. The body changed in one token and the specifier's
      focused run of `layout::background` gave 16 verified and 0
      errors; the planned mutants (ledger entry "Workspace and layout
      tree (a background open reads the workspace's profile)") are not
      run. Done by the verus-prover (plan task 4P2, 2026-12-13): its
      focused run gave the same count, the gate on `kyubi-core` has no
      error in this module, and nothing needed changing; the ledger
      entry now says verified. The mutants are not run (D84).

      Open for the shell (plan task 12B): an arriving verification
      request asks `open_background` with the registry's rows, which no
      call of `kyubi-ui` passes yet (the item on profiles above), and
      leaves the notice on a refusal. The workspace is made with its
      window's profile (LT-48); the call hands none. No unconfirmed
      reading is built in by the call beyond those Q251 confirmed.

      Done by plan task 5T3 (2026-12-13), by neither Verus role
      ([D77](docs/architecture.md#decision-records)): the independent
      test in `kyubi-ui`'s layout tests, `tests/layout/background.rs`,
      its expected arrangements written from
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#where-an-open-lands),
      [accounts-and-crypto.md](docs/accounts-and-crypto.md#verification),
      this item and the answer to Q251, not from the specification
      functions: hand-drawn workspaces for each case of LT-47 (the tab
      after the active one of the focused group, the centre's most
      recent group with focus in a dock, a zoom, a start panel out of
      focus replaced, a focused one refusing, an open context left as it
      is, the open as an undo step and an open after an undo emptying
      the redo stack); LT-52 in a workspace of each profile with the
      test's own rows; and sixty random runs of a user's edits with a
      background open after each, which leaves focus, the focused panel,
      the zoom and the focus history (every group's `previous_group`) as
      they were and lands where the test's own record of focus says.
      Checked 2026-12-13 against the proved body and against the frozen
      spec's stub, in a scratch crate on `kyubi-core` alone: it passes
      on the one and fails on the other. Left out, as neither the design
      nor the item says them: which refusal wins when two apply, an open
      of a start panel's facts, a spent panel counter, and the links
      that named a replaced start panel.

      Done (2026-12-22): `Workspace::open_verification_behind` asks
      `open_background` with the accounts and their profiles when a
      request arrives, and leaves the notice where the core refuses or
      the new tab is not on screen. View tests
      `an_arriving_request_opens_the_panel_behind_the_room` and
      `an_arriving_request_takes_an_unfocused_start_panels_place`. How a
      tab out of sight draws attention beyond the notice and the
      navigator's banner stays open in Q251 (5).

- [x] A file in a message to several rooms
      ([D132, D232](docs/architecture.md#decision-records),
      [Q410](docs/open-questions.md#for-the-user)). Done 2026-12-23:
      *Send to several rooms…* in the attachment dialog opens the picker
      with the reviewed file and its caption; each room gets its own
      upload through its account's client, under its own
      `AttachmentPermit` and that room's settings
      ([ui-and-keyboard.md](docs/ui-and-keyboard.md#sending-to-several-rooms)).
      Tested in `kyubi-matrix`'s `actor_timelines` (a room and a thread,
      and a room that refuses) and `broadcast` (a failed upload leaves
      nothing), in `workspace::view_tests::broadcast` with two accounts,
      and against a homeserver in `kyubi-e2e`'s `gui` test, which sends
      a picture to rooms of two fixture accounts after the question and
      finds it in both as a peer.

- [x] The form for a new account asks how it connects, and logs in
      through the browser
      ([D310, D311](docs/architecture.md#decision-records)). Done
      2026-12-22: the form offers each policy the core allows with its
      address and warnings, logs in by password, single sign-on or
      OAuth, asks before OAuth, copies the login page's address and
      takes the final one back, warns of a user who is already here, and
      stops a login. An add that fails signs its device out and removes
      its files (component 98, AA-1 to AA-11, proved). Tested:
      `it::adding` in `kyubi-matrix` against `MatrixMockServer`,
      `tor_login` in `kyubi-e2e` against a stand-in for `kyubi-tor`, the
      view tests in `add_account_tests.rs`, and by eye in the running
      app on Linux against a stand-in homeserver. Not tested against a
      real OAuth server or over the real Tor network.

- [x] The app starts `kyubi-tor` when an account needs it
      ([D312](docs/architecture.md#decision-records)). Done 2026-12-22:
      `kyubi_matrix::account::tor_service`, `network.tor.bridges`,
      `privacy.timing.startup_delay_max_secs` as the gates' bound, the
      status in the login form, "Restart Tor", and a bridge report to a
      running account (AS-11). Tested: `tor_login` in `kyubi-e2e` and
      `the_bridges_setting_resolves` in `kyubi`.

- [x] **The timeline's paging keys wait for the layout, and its
      two-account test under a zoom**
      ([verification.md §36](docs/verification.md#36-timeline-list),
      TL-15 and reading 44). A paging key pressed while the list's
      record is stale waits for the next layout since 2026-12-22
      (`view_tests::paging::a_paging_key_waits_for_the_layout`). Done
      2026-12-23, with the zoom the shell now draws (B277): two
      accounts' panels shown again by undoing a zoom ask one after the
      other (`two_accounts_out_of_a_zoom_ask_one_after_the_other`).

- [x] **The timeline list's property tests follow the amended TL-11,
      TL-19 and TL-20** (audit C-1 and C-2). Done 2026-12-23 in
      `kyubi-matrix`'s `tests/timeline_list.rs`, by neither Verus role
      (D77): the older rows' watch over rows the selection may not rest
      on (there since 2026-12-20), what every answer in a run says of
      stepping again, and the newer rows' watch counted from the end in
      the same way. The count itself is
      [Q370](docs/open-questions.md#for-the-user)'s.

- [x] The layout in the shell, what the audit found (audit batches
      [L1](docs/audits/2026-12-16-core-specs/L1.md) and
      [L2](docs/audits/2026-12-16-core-specs/L2.md)). L2-4: `render`
      asks `dock_extents`, so an auto-hide dock and one the window has
      no room for lie over the centre's edge, a zoomed group is drawn
      alone over the whole width, and a collapsed group is a strip
      (B277). L1-15 and L1-16 are the core's since 2026-12-22 (D330,
      B272, B273). L1-23: a chosen tab is brought to the front before
      its group is focused, so back goes to where the user was (B278);
      its other half went with D99, by which a preview that gets the
      focus stays one. Done 2026-12-23: six view tests in `kyubi-ui`'s
      `extents_tests`, of which six planted faults each failed one. Two
      edits run as one, found with it, are an item of their own.

- [x] The image preview's property test (PI-1 to PI-6, PI-8 and PI-9),
      by neither Verus role (D77). `kyubi-matrix`'s
      `tests/preview_rules.rs` was the prover's. Done 2026-12-23: a
      reference written from plans/media.md alone, as a list of what is
      tried in turn, is asked for every image beside the old one, and
      the expected values of the other tests were read against the plan
      and section 82's prose as the rule is since its second freeze.

- [x] The timeline filter's second check for a `Hidden` entry of a type
      another module registers (EF-1 as changed 2026-12-19 for audit
      finding G-1), by neither Verus role (D77). Done 2026-12-23 in
      `kyubi-matrix`'s `tests/filter.rs`
      (`a_type_a_module_only_reads_changes_nothing`): every table of up
      to three entries under every gate and every change of the gates,
      from features-and-mscs.md.

- [x] The test of the key pool's own-answer rules by neither Verus role
      (KS-30, KS-32, KS-33, KS-37 and KS-43 to KS-45 as specified
      2026-12-19). Done 2026-12-23 in `kyubi-matrix`'s
      `tests/pool_own_answer.rs`: seven tests over every answer of the
      own client, from accounts-and-crypto.md, D114, the audit's K-2 and
      K-3 and verification.md §3's sentences. They pass on the proved
      bodies, and 18 planted faults are caught.

- [x] The test of what cannot be read (SR-23, SR-24), by neither Verus
      role (D77). Done 2026-12-23 in `kyubi-settings`'
      `tests/unread_any_value.rs`: every row of configuration.md's table
      broken in each of its ways, for every registered setting at once,
      against the same files holding each value and none; and what the
      section says is not unreadable. They pass on the proved bodies
      with the store's caller, and seven planted faults are caught.

- [x] The emoji presentation's property test (EP-1 to EP-6 and EP-8).
      Done 2026-12-23 in `kyubi-ui`'s `emoji/presentation_tests.rs`,
      written from D133's sentences without reading the specification
      functions: 40 samples alone and in pairs under every setting, on
      all four platforms, as text and as a reaction key; every character
      with `Emoji=Yes` before 18 marks; and random texts. The first try
      let one planted fault of ten through (`U+E007F` read as no tag),
      so the ends of both ranges of marks were added; it and two more at
      the ranges' ends are caught. `emoji-test.txt` itself was not
      reachable, so its sequences stand as one or more samples of each
      kind.

- [x] Shell tests for HS-9, the new HS-8 and a code's class list
      (component 16, amended 2026-12-19). The class lists were done on
      2026-12-19 (`061f3c0c9`). Done 2026-12-23 in
      `workspace/rich_rows.rs`: a spoiler inside, round and within up to
      200 levels of five elements, and round blocks of every kind,
      through html5ever, reads "(spoiler)" where the row's label, the
      snapshot and the `>` quote take their text; and fourteen bodies
      with nothing to show count as none, where a rule or an `mxc://`
      image does not.

- [x] Second checks of five proved parts, by neither Verus role (D77),
      each written from the design's sentences. Done 2026-12-23 in
      `kyubi-ui`'s tests (`layout_props`): the row readers (RD-2 to
      RD-6, `core/row_readers.rs`), the identifier escapes (IE-1 to
      IE-6, `core/id_escapes.rs`), the settings search (SE-1 to SE-7,
      `core/settings_search.rs`), opening in place (LT-57,
      `layout/in_place.rs`), and a restored session's focus and the
      docks under a zoom (LT-37, LT-23, `layout/restored.rs`). All agree
      with the proved bodies; nine planted faults are caught.

- [x] Property tests for LR-10 to LR-12 of the log redactor (no match is
      cut, encoded aliases, `Authorization` spellings;
      [verification.md §6](docs/verification.md#6-log-redactor)), by
      neither Verus role (D77). Done 2026-12-23 in
      `crates/kyubi/src/logs/whole_match_tests.rs`: the audit's inputs,
      an encoded alias with each of the 84 bytes ruma writes raw, the
      header in 15 spellings and as a header map, JSON and quoted text
      print it, and some 18,000 short and 20,000 long values against
      matches worked out with the standard library. Five planted faults
      are caught, among them a span that never grows and one that grows
      once.

- [x] Property tests for `jump` as amended for back (LT-35,
      [D205](docs/architecture.md#decision-records)), written from D205
      and ui-and-keyboard.md's row by neither Verus role (D77). Done
      2026-12-23 in `kyubi-ui/tests/layout/jumps.rs`: twelve workspaces
      drawn by hand, and random runs beside the test's own jump list.
      Ten of the thirteen fail when back always goes one entry back and
      six when no preview gives its place, the two rules of the body
      before D205.

- [x] State what an edit that makes a panel leaves of the centre's tree
      (audit of LT-35, 2026-12-22, finding 3). Done 2026-12-23 with what
      a layout edit leaves alone: `made_post`, `open_create_post` and
      `preview_taken_post` all state `placed`, which now fixes every
      node of the tree but the tabs of the group the panel lands in, and
      for a split the new group, its weight and the split that holds it.
      Audited and proved with that change; tested by hand-drawn
      workspaces in `kyubi-ui/tests/layout/frames.rs`.

- [x] Hide spoilers in search results. Done 2026-12-23 (B442): a message
      that may hold a spoiler is searched and shown as the sanitizer
      reads its formatted body, with "[Spoiler]" for each, so what it
      hides is neither shown nor found. The HTML parser moved to
      `kyubi-matrix` for it. Tested for a message, a caption and an
      edit: `account::search::tests::a_result_never_gives_a_spoiler`.

- [x] A status bar that says where you are, what just happened and how
      each account is (the owner's request, 2026-12-22;
      [D420](docs/architecture.md#decision-records),
      [The status bar](docs/ui-and-keyboard.md#the-status-bar)). Done
      2026-12-22: every part is a button, messages leave after 6 to 20
      seconds and failures stay, an account speaks up only with
      something to say, and a right click hides the keys, the accounts
      or the bar. Rules in `kyubi_core::status_bar`, proved. Tested:
      `view_tests/status_bar.rs`; looked at in the running app in light
      and dark, from 500 to 2400 pixels, and with the server gone.

- [x] Message search, room info, paging keys and the first unread
      message ([D360 to D362](docs/architecture.md#decision-records),
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#search)). Done
      2026-12-22: a search of a room or of every room of an account over
      the messages its encrypted event cache holds, with nothing new
      stored and tantivy gone; a view that says what a room is;
      `ctrl-d`, `ctrl-u`, `pagedown` and `pageup` in timelines and event
      panels; and `g u`. `kyubi-core::message_search` (component 103,
      MS-1 to MS-11) is proved. Automation protocol 43. Tested:
      `kyubi-matrix`'s `tests/search.rs`, `account/search_tests.rs` and
      `account/unread_tests.rs`, and `kyubi-ui`'s `view_tests::search`,
      `unread` and `paging`; and looked at in the running app against a
      test homeserver, in both appearances.

- [x] Timed mutes, quiet hours and "Did this notify?"
      ([D340 to D342](docs/architecture.md#decision-records), proposed;
      [Quiet](docs/ui-and-keyboard.md#quiet)). Done 2026-12-22: a room
      or an account can be muted for a while on this machine, quiet
      hours are settings with days, and one command says why a message
      did or did not notify and leads to the setting. Decided by
      `kyubi-core::quiet` (component 101, verified). Tested:
      `workspace/quiet_tests.rs`, `kyubi-matrix`'s `tests/quiet.rs` and
      `tests/notify.rs`, and tried in the running app on Linux over a
      local fixture server. To take it out again: the three `quiet`
      modules and the calls of them, with the settings
      `notifications.quiet_*`. Left: the independent test (below
      "Verified core") and whether a mention gets through (Q640).

- [x] Hand-drawn refusals of the layout edits. Done 2026-12-22:
      `kyubi-ui`'s `tests/layout/refusals.rs`, 20 cases with the errors
      taken from
      [Edit operations](docs/ui-and-keyboard.md#edit-operations): for
      each edit one call it must carry out and one it must refuse, and
      for LT-36 the calls with nothing to do, after which `redo` is as
      it was. They run in CI's test job. Their author had read the
      specification, which D77 would rather not; the ledger says so.

- [x] Named layouts: open a preset or a saved layout, save the workspace
      as one, and reset to `classic`
      ([Layout presets and saved layouts](docs/ui-and-keyboard.md#layout-presets-and-saved-layouts),
      [D480](docs/architecture.md#decision-records)). Presets and the
      reset were built 2026-12-12, the rest done 2026-12-23. A profile
      keeps up to 100 layouts under a name, sealed in its entry of
      `session/windows.enc`, each with its rooms or as the arrangement
      alone; a list of them (`workspace/layout_list.rs`) opens, saves,
      renames, replaces and deletes by key and by mouse; the workspace
      the last one replaced comes back as "previous", drafts and member
      lists with it; an account that leaves the profile leaves every
      layout at once. What a name may be is component 116's (SV-1 to
      SV-6, proved). Tested: `workspace::saved_layouts_tests` (keys
      alone, the mouse alone, each refusal, a room that was left, an
      account that leaves or lives in another profile, a layout from a
      later build, the file round trip), `saved_layout_name_tests` (the
      second check of component 116), `layout_swap_tests` (what waits
      while another layout opens) and the `session_file` fuzz target.

- [x] The property test of forwarding (ME-11 and ME-12, component 93;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      written 2026-12-22 by an agent that wrote neither the spec nor the
      proof and read neither (D77), from
      [D252](docs/architecture.md#decision-records) and the prose of
      section 93, in `kyubi-ui`'s `message_edit_tests.rs`: all sixteen
      inputs of `forwarded_as`, all forty of `place_forward`, and the
      two together. Checked: its five tests pass on the proved bodies
      and all five fail on the frozen spec's stubs (`0ffb607c`).

- [x] The property test of what holds a room's sends back (ME-10,
      component 93;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      written 2026-12-22 by the same agent (D77), from
      [D251](docs/architecture.md#decision-records) and the prose of
      section 93, in `kyubi-matrix`'s `tests/held_by.rs`: every list of
      up to six requests, every place of the one that failed and one
      past the end, with the queue on and off. Checked: its three tests
      pass on the proved body, and all three fail on a body that answers
      only `Nothing`, only `Unknown` or the first of the list. The
      frozen spec had no stub of `held_by`.

- [x] Forward a message to several rooms at once
      ([D235](docs/architecture.md#decision-records)). Done 2026-12-23:
      the list a message is forwarded from has a tick box for each room
      (`tab`, or a click), and sends to the ticked ones by the rules of
      a broadcast (`kyubi-ui` `workspace/forward.rs`, `broadcast.rs`). A
      file is reviewed once, for all of them. One room is forwarded to
      as before. Tested: 10 view tests in
      `view_tests/forward_several.rs` and the actor's send of a text
      that says how it is read, in `kyubi-matrix`.

- [x] Forward a message to another room
      ([D252](docs/architecture.md#decision-records)). Done 2026-12-22:
      `g f`, a message's menu and the palette ask for a room of any
      account in the window; a text then waits in that room's composer
      and a file in its attachment review, for the user to send
      (`kyubi-ui` `workspace/forward.rs`). What is forwarded and whether
      the room can take it are ME-11 and ME-12, proved. The copy names
      neither the room nor the sender. Tested: 18 view tests in
      `view_tests/forward.rs`, reviewed by the `shell-reviewer` (B209).
      The upload itself is the attachment review's, tested with it.
      Left: messages the key pool opened, open above.

- [x] What editing and deleting messages left out: a failed message can
      be sent again, and a moderator can give a reason
      ([D251](docs/architecture.md#decision-records)). Done 2026-12-22:
      a bar over the composer names what failed and holds back the
      room's sends, with "Send again" (`g a`) and a way to give it up
      (`g x`), also in the message's menu and the palette (`kyubi-ui`
      `workspace/unsent.rs`, `kyubi-matrix` `account/held.rs`); the
      question before deleting somebody else's message has a field for a
      reason. Tested: `it::message_edits` against the mock homeserver,
      with refused requests and lost connections, and five view tests in
      `view_tests/message_edit.rs`, at 50 seeds.

- [x] Edit and delete messages
      ([D250](docs/architecture.md#decision-records)), which the design
      had promised since the first keymap. Done 2026-12-22: `e`, `up` in
      an empty composer and the message's menu edit; `shift-d`, `delete`
      and the menu delete after a question; in rooms and in threads
      (`kyubi-ui` `workspace/message_edit.rs`). An edit takes the
      send-as permit by value (`kyubi-matrix` `account/edits.rs`), which
      was the open item "Message edits take the send-as permit".
      Automation protocol 46 shows an open edit and the question.
      Tested: `view_tests/message_edit.rs` (17 tests, 50 seeds),
      `it::message_edits` against the mock homeserver, which holds that
      nothing leaves for a message the account may not change or for a
      command meant for another account.

- [x] The property test of message edits and deletions (ME-1 to ME-8,
      component 93;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      written 2026-12-22 by the implementer of the composer's edits, by
      neither Verus role (D77), from the bullets of
      [D250](docs/architecture.md#decision-records), in `kyubi-ui`'s
      `message_edit_tests.rs`. Checked: its six tests pass on the proved
      bodies and all six fail on the frozen spec's stubs.

- [x] Message edits and deletions, component 93 (ME-1 to ME-10;
      [verification.md §93](docs/verification.md#93-message-edits-and-deletions),
      [D250](docs/architecture.md#decision-records)). Done 2026-12-22:
      `kyubi-core::message_edit` says which message may be edited, from
      which text an edit starts, what becomes of the draft it puts
      aside, what sending it does and what may be deleted. The spec was
      frozen in `119a2eed` and audited (D89) without a change to a
      contract; the seven bodies and the two open lemmas are proved
      (ledger entry "Message edits and deletions, verified"). Checked:
      `check-verus` 51114545528, `kyubi-core` with `--no-cheating`,
      5,534 verified, 0 errors. The independent test is open under
      *Verified core*.

- [x] Links, spoilers and `details` act in thread panels and the event
      panel ([D382](docs/architecture.md#decision-records)). Done
      2026-12-22: the three `timeline::` actions act on the focused
      panel's selected message or the one clicked, in whichever panel
      shows it (`workspace/focused_row.rs`), under that panel's account
      and its policy; each panel has its own revealed rows, open blocks
      and link question. Snapshots say so on thread and event models
      (automation protocol 41). Tested: `view_tests::panel_links`, four
      tests, a `tor` account's panels beside a direct account's and a
      policy that turned strict among them. Checked on screen on
      2026-12-22 through `kyubi-ctl`, by key and by mouse, in a thread
      panel and an event panel.

- [x] A room added to a space keeps its own home space unless the user
      asks ([D81, D381](docs/architecture.md#decision-records), RL-21
      and RL-22, proved 2026-12-12; bug B320). Done 2026-12-22: the
      account's actor sends `m.space.child` itself, and `m.space.parent`
      only where the add dialog's box is ticked (`x`,
      `spaces::ToggleHomeSpace`) and the core's permit names it; it asks
      the core again before it sends, and a removal sends
      `m.space.child` alone. Q146's removal part stays open. Tested:
      `kyubi-matrix`'s `space_edits` (one event, two, or none; a level
      that dropped; a room added again keeps its order; levels that were
      not read) and `space_parent.rs`, which now covers Q285's readings
      (1) and (3); `kyubi-ui`'s `view_tests::spaces`; `kyubi-e2e`'s
      `spaces`. The SDK's `add_child_to_space`, whose read of the room's
      levels made that end-to-end test fail now and then (2026-12-13),
      is no longer called. Checked on screen on 2026-12-22: the box by
      `x` and by a click, and the added room listed. The picker leaves
      the space itself out (bug B326).

- [x] A poll whose answers did not load asks again when sync returns
      (Q179, [D80, D381](docs/architecture.md#decision-records), PL-26
      to PL-28). Done 2026-12-22: the actor steps each room's watches
      when its sync comes back after it was offline, and asks for the
      votes again after a seeded wait of at most 30 seconds (log event
      `account.poll_return_waiting`). Tested: `kyubi-matrix`'s `polls`
      (two tests) and `poll_return.rs`, which now covers Q286's
      readings; `kyubi-e2e`'s
      `outage::a_failed_poll_is_asked_for_again_after_an_outage`, which
      fails without the actor's step.

- [x] Rooms the navigator and the space browser show wrongly (audit
      batch [RL](docs/audits/2026-12-16-core-specs/RL.md)). Done
      2026-12-22: RL-6 (bug B321), the tabs keep their space lists until
      the SDK's replacement is whole; RL-5 (B323), a removed account
      leaves the browser's marks; RL-8 (B322), power levels that cannot
      be read offer no edit; RL-1 was done before. Each has a test (the
      bugs' entries name them).

- [x] A thread list asked for in a room the actor does not know (bug
      B324). Done 2026-12-22: the actor reports the list as failed, the
      waiting move is dropped with its notice, and the next press asks
      again. Tested: `kyubi-matrix`'s
      `threads::an_unknown_rooms_list_fails` and `kyubi-ui`'s
      `view_tests::threads::a_list_that_fails_at_once_drops_the_waiting_move`
      and `a_press_after_a_refused_list_asks_again`.

- [x] Labels that need data the models lack: the time in a timeline
      row's label ("sender, time, text"), which `TimelineRow` does not
      carry, and the unread count in a room entry's, which the navigator
      model does not carry. Done when both are in the labels and the GUI
      tier reads them. Built 2026-12-13 (M6 task 11B): `TimelineRow`
      carries `time` (the event's `origin_server_ts`) and `RoomEntry`
      the room's unread messages and notifications beside its mentions;
      `kyubi_ui::workspace::labels` formats the time in the local zone
      (`YYYY-MM-DD HH:MM`, left out when no calendar holds it) and the
      entry's badge through the core's `room_badge` without threads; the
      snapshot (protocol 21) carries `time` on rows and `unread`,
      `count` and `mentions` on room entries. Tested by `labels::tests`
      (the wording, two zones, times past the calendar) and
      `view_tests::labels` (the snapshot's times and badges, and each
      entry's label from its own counts); not yet run. Built 2026-12-14
      (M6 task 16C): the GUI tier reads both labels from GPUI's tree
      (`kyubi-e2e/tests/gui.rs`, `entry_and_row_labels`, in
      `with_the_notifier_the_content_levels_and_do_not_disturb_hold_and_labels_read`):
      once account 1's `archive` entry counts something unread, its
      label is "archive, N unread, M mentions, as ..." with the
      snapshot's badge, and the row of the last message reads "sender,
      time, text", the time's minute agreeing with the snapshot's `time`
      up to a quarter-hour zone offset (the test reads no zone). Passed
      in CI run 49186555229 (2026-12-14), gui-linux and gui-windows.
      Done 2026-12-22: a module row's label, a poll's among them, and
      that of a row whose module is off are written by the same function
      as a message's (`labels::row_head`), so they say the time too, and
      a count reads "1 mention" and leaves none out.

- [x] The accessibility contract held in process, over every view
      ([Q75](docs/open-questions.md#settled-by-a-test-or-prototype)):
      the live-window test covers roles, labels and IDs, but runs only
      under `just e2e`. Done 2026-12-22, without gpui-base's
      `test_support`, which `cargo deny` refuses: gpui 0.3.0's test
      window gives GPUI's own tree. `kyubi-ui`'s
      `workspace/contract_tests.rs` judges every frame each view test
      draws, and each step of the workspace walk
      ([testing-and-automation.md §4](docs/testing-and-automation.md#4-gpui-view-tests)).
      Its first run found B341, and the walk B342
      ([bug-ledger.md](docs/bug-ledger.md)). Checked: `kyubi-ui`'s tests
      and 300 walks of another seed in the cloud container. What the
      dump does not carry, the `accessibility_id`s, stays with the
      live-window test.

- [x] Saving received files, and the media viewer
      ([D300, D301](docs/architecture.md#decision-records),
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#files-in-messages)).
      Done 2026-12-22: `media::Save` fetches a message's file, offers
      the name `kyubi_core::attachment::saved_name` answers in the
      system's save dialog, and writes it whole and marked as coming
      from the internet; `media::Open` shows an image in an overlay that
      steps, zooms, moves and saves, by keys and by the mouse. This
      closes the items "The saved-file name in a 'Save as' dialog" and
      "The media viewer and saving media", but for a save's progress in
      the background tasks view, which has an item of its own ("What the
      media viewer and saving leave out"). Proved: AT-33 to AT-39 and
      RF-1 to RF-11. Tested: `kyubi-ui`'s `view_tests/media.rs` (a view
      test opens an image, steps to the next, and saves one),
      `view_place.rs` and `tests/core/received.rs`; `kyubi-matrix`'s
      `it::downloads`; `kyubi-platform`'s `received.rs`; `kyubi-media`'s
      `tests/saved.rs`.

- [x] Invitations are answered, and rooms left, by mouse and by keyboard
      ([D280 and D281](docs/architecture.md#decision-records),
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#invitations-and-leaving)).
      Done 2026-12-22: an invited room's panel is its invitation, with
      buttons, keys, menu entries and palette rows to accept, decline or
      withdraw; leaving asks first and says what is lost; invitations to
      spaces are listed (RL-24). The rule is `kyubi_core::membership`
      (JL-1 to JL-7, verified), and no leave follows a room's
      `predecessor` (B220). Tested: `kyubi-matrix`'s `membership` tests
      against the mock homeserver, `kyubi-ui`'s
      `workspace/membership_tests.rs`, and `kyubi-e2e`'s `membership`
      tests against tuwunel. Left: the independent tests of component 95
      and the report upstream, each an item of its own, and
      [Q580](docs/open-questions.md#for-the-user), whether an invitation
      notifies.

- [x] A message that could not be sent goes out by itself (bug B39,
      [D320](docs/architecture.md#decision-records), proposed). Done
      2026-12-22: matrix-sdk switches a room's send queue off after a
      recoverable error and leaves the rest to its caller. The core says
      when it is switched on again (`kyubi_core::send_queue`, "Kept
      sends" in [verification.md](docs/verification.md), verified): with
      each step of the account into `Syncing`, and after a growing delay
      of its own (1–2 s up to 30–60 s) where a send fails while the
      account syncs. The account's actor does it
      (`account/actor/resend.rs`). What an earlier run left unsent goes
      once this run's room list is complete. Tested: `kyubi-matrix`'s
      `send_queue` (from D320, by neither Verus role), and `kyubi-e2e`'s
      `outage` module, which cuts the network and sees each message sent
      once, in order. Whether a server's own `retry_after` should be
      honoured is [Q621](docs/open-questions.md#for-the-user). The row
      "Tor helper killed mid-request" of testing-and-automation.md still
      has no test of its own.

- [x] The known privacy bugs of the audits
      ([K](docs/audits/2026-12-16-core-specs/K.md),
      [S](docs/audits/2026-12-16-core-specs/S.md),
      [M](docs/audits/2026-12-16-core-specs/M.md),
      [N](docs/audits/2026-12-16-core-specs/N.md) N-3,
      [P](docs/audits/2026-12-16-core-specs/P.md),
      [D](docs/audits/2026-12-16-core-specs/D.md) D-2; bugs B57 and B260
      to B269, whose entries name the tests). Done 2026-12-22: every
      settings lookup says its room and whether it is for a thread, so a
      room set to private receipts gets no public one and `[thread]`
      blocks apply; the key pool's question comes before the send-as
      question; a pooled sticker or poll keeps its row; a result that
      arrives after the pool was turned off is not shown (K-1 has its
      test); a second vote no longer loses the first; an alias a joined
      room claims is asked of the homeserver when its link is followed;
      "Remove account" warns where key backup is off; on Linux a
      notification's body is escaped
      ([D321](docs/architecture.md#decision-records), NT-26, verified)
      and a merged one is not posted beside the first; own accounts that
      have not started count as own; and a thread's rule covers replies
      of every type. K-7 and K-8 had been fixed with the pool's
      own-answer rules (KS-44): the ask reads what the row's own account
      decrypted. Open above: P-7.

- [x] Turning `network.require_tor` on ends connections that do not use
      Tor (bug B266). Done 2026-12-22: once the setting resolves to
      `true` for a profile, its `direct` and `proxy` accounts stop at
      once, by the core's answer (NP-4), and a login into it is refused
      or, under way, ended
      ([D322](docs/architecture.md#decision-records), proposed); the
      status line says why. Turning it off waits for a restart, which
      the settings editor says. Tested: `kyubi-ui`'s
      `view_tests/require_tor.rs`, `kyubi-matrix`'s `restore` and
      `kyubi-e2e`'s `outage`, with a stop during a request.

- [x] The end-to-end tests
      `e2ee::sas_verification_between_a_peer_device_and_kyubi_ends_trusted`
      and
      `e2ee::a_second_device_verified_by_the_first_reads_old_messages`
      timed out at times "waiting for the incoming request", which
      stopped three landings (jobs 156837694474, 157146473802 and
      157849612959, [check-ledger.md](docs/check-ledger.md)). The cause,
      shown from a local run's log on 2026-12-22: matrix-sdk drops a
      request whose sending device it has not stored yet
      ([Q247](docs/open-questions.md#waiting-on-upstream)). Both tests
      now ask again when nothing has arrived after 40 seconds. On
      2026-12-22, against a local tuwunel on Linux with fourteen runs at
      a time, 360 runs of the first and 200 of the second all passed;
      two of each had lost their first request.

- [x] Copies refused to automation outside a fixture session
      ([D156](docs/architecture.md#decision-records), Q440). Done
      2026-12-22: `kyubi_ui::clipboard::withhold`, which the endpoint
      sets around `do`, `keys` and `type`, and which the plain copy, the
      secret clipboard and the text fields' copy and cut ask. Tested:
      `copy_tests` in `kyubi-automation`, `view_tests/copies.rs`.

- [x] Pictures are sent by default
      ([D290](docs/architecture.md#decision-records)). Done 2026-12-22:
      a JPEG, PNG, WebP or GIF picture is decoded, turned upright,
      converted to sRGB, shrunk in premultiplied alpha to
      `privacy.attachments.max_dimension`, cleared of colours nobody can
      see, and written as JPEG at `privacy.attachments.jpeg_quality` or
      as lossless WebP (`kyubi_media::process`), as the core's
      `scaled_size`, `clear_hidden`, `image_encoding` and `encoded_as`
      say (AT-20 to AT-23, AT-32; component 96, WR-1 to WR-8). The
      output goes through the keep list and the independent parser like
      a stranger's file. The event declares `size`, `w` and `h` of the
      bytes uploaded. An item whose parser reads only part of it (HEIC,
      AVIF, PDF, ZIP) says so (audit AT-4), and a confirmation counts
      only for findings on the screen (AT-2). The dialog shows the
      picture as it is sent, its dimensions and each choice as a button
      with its key; a picture on the clipboard and a dropped file open
      it; closing its panel discards the item. It takes in the items on
      the size and format of a re-encoded image, on straight alpha, on
      the declared size and on the independent test. Tested:
      `kyubi-media`'s `tests/written.rs` and `tests/reencode.rs` (by
      neither Verus role, D77), `pipeline.rs` and `corpus.rs`,
      `kyubi-matrix`'s `it::attachments`, `kyubi-ui`'s
      `view_tests::attaching`; looked at in the running app.

- [x] A sender's avatar spans the two lines every message has (the
      owner's request, 2026-12-21): `timeline_view::SENDER_AVATAR` is
      the head's line, the gap and one body line (about 41 design
      pixels, from 28), its top on the head's and its bottom on the
      first body line's, at every text size. The mockup's `.msg-avatar`
      shows the same. Tested:
      `timeline_look::a_sender_s_avatar_spans_the_head_and_the_first_body_line`
      at rem 16 and 20.

- [x] A quick switcher behind `secondary-k`
      ([D370](docs/architecture.md#decision-records),
      [ui-and-keyboard.md, Quick switcher](docs/ui-and-keyboard.md#quick-switcher)).
      Done 2026-12-22: `switcher::Open` lists the rooms and spaces of
      every account, the open panels and the views in the palette's
      list, in the order the core gives
      (`kyubi_core::switcher::switcher_order`, component 104), bound to
      `secondary-k` in every preset, in the palette and in
      `kyubi-ctl do`. The new-tab panel takes its entries from the same
      source. Tested: `view_tests::switcher` types `secondary-k` in a
      composer, filters and opens a room of the second account, and
      covers the order, `#` and `@`, the modifiers by key and by click,
      spaces, panels and views, and that no label or ID names a Matrix
      identifier; `switcher_order_tests` checks the order against one
      written apart.

- [x] The five specifications that hid live bugs
      ([second look](docs/audits/2026-12-19-fable-second-look.md)). Done
      2026-12-22, specified, audited, proved and with their shell
      callers: a media preview setting that is no text, or cannot be
      read, is `off` (SR-19, B61;
      [Q630](docs/open-questions.md#for-the-user) asks whether the
      second is right); one event ID in two rooms is two notifications
      (NT-4, B63), and the core picks the names a title takes (NT-25);
      the automation gate compares homeservers by scheme, host and port
      (AG-1, B64); the status line's text leaves under a reveal permit
      (AG-8, B58); and a harness file in a root with another registry
      refuses the start and changes nothing (ST-18, B65). Tested: the
      regression tests the bug ledger names for each. The random checks
      it asks for stand in the item after "The settings resolver's
      second check".

- [x] Markdown in the composer
      ([D180](docs/architecture.md#decision-records)). Done 2026-12-21:
      messages, replies and thread replies are read as Markdown
      (`kyubi_matrix::markdown`, `comrak`) and sent with a
      `formatted_body` written from what the verified sanitizer keeps;
      `||spoiler||`, `-#` and `__underline__` are read; a hidden text
      never stands in `body`; both composers colour the draft as it is
      typed (`workspace/composer_marks.rs`); `composer.markdown` (room
      scope, on) turns it off. Tested: `markdown::tests` (examples, and
      properties over generated drafts: no hidden text in `body`, no
      word lost, marks on character boundaries), the fuzz target
      `composer_markdown`, the actor's reading of the setting
      (`it::send_as`), the requests a started account makes for a
      message, a reply and a thread reply (`it::actor_timelines`), a
      message between two accounts (`kyubi-e2e`'s `send_as`), a round
      trip through the timeline's parser and sanitizer
      (`rich_text_tests`), and
      `view_tests::composer::markdown_is_coloured_as_it_is_typed`. Both
      composers grow with the draft up to ten lines
      (`a_composer_grows_with_its_draft`).

- [x] One place that a click opens into
      ([D200](docs/architecture.md#decision-records),
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#for-newcomers-and-power-users-alike)).
      *Problem:* after a click on a room in the navigator the letters
      typed next are the navigator's commands, not a message, and
      settings, the account manager and the other views open as kept
      tabs (`OpenKind::Target` in `workspace.rs`), so a tab bar appears
      (read in the code, 2026-12-22, not run). *Intended outcome:* a
      click on a room focuses its composer, whether the click opened the
      room or it was open already, and a double click ends there too;
      `p`, `enter`, a click on a message and what keeps a preview stay
      as D99 has them. Views opened by a click take the preview's place
      (proposed in D200). *Done when* view tests, with the mouse and
      typed text alone, click a room that is not open and one that is
      and find the text in the right composer each time; click through
      three rooms and then the settings without writing and find one
      panel in the centre and no tab bar; and find `p` still leaving
      focus in the navigator and sending no receipt. *Done 2026-12-22*
      (D205, LT-35 as amended): each of these is a test in
      `workspace/open_by_mouse_tests.rs`, by clicks and typed text, with
      the mouse's side buttons and the start panel's buttons beside
      them.

- [x] Messages by mouse
      ([D206, D207](docs/architecture.md#decision-records); from "What
      the mouse cannot do yet"). Done 2026-12-22: a message shows its
      buttons under the pointer; the timeline, the rooms, the members
      and the other lists have scroll bars that a drag moves; and a drag
      over a message's text selects it for `ctrl-c`, `y` and the menu.
      Tested with the mouse alone in `workspace/mouse_tests.rs`, and
      tried with a real pointer in the app on Linux CI.

- [x] The message search's property test (MS-1 to MS-10;
      [verification.md](docs/verification.md#property-tests-in-the-shell),
      D77). Done 2026-12-22:
      `crates/kyubi-matrix/tests/message_search_rules.rs`, against the
      standard library's own `split`, `contains`, `starts_with` and
      sort, and the shell's three obligations in
      `account/search_tests.rs`. Every test of the core fails on the
      frozen spec's stubs and passes on the proved bodies.

- [x] The copied text's property test (PC-1 to PC-7;
      [verification.md](docs/verification.md#property-tests-in-the-shell),
      D77). Done 2026-12-22: `crates/kyubi-ui/src/copied_tests.rs`,
      against a reference that paints the text character by character.
      Fails on the frozen spec's stub and passes on the proved body.

- [x] A command palette of commands that do something
      ([D165](docs/architecture.md#decision-records),
      [B115](docs/bug-ledger.md)). Done 2026-12-21: `kyubi-ui`'s
      `palette/catalogue.rs` gives each command a title, a group and the
      place it works in; `workspace/commands.rs` leaves out what would
      change nothing; the list scrolls; "Open settings", accounts,
      spaces, tabs, docks, layouts and theme modes are offered by name.
      It takes in the item on preset entries for actions with arguments,
      built 2026-12-12, whose list of unreachable actions
      `workspace::palette_tests` now holds for every preset. Tested:
      `palette_tests` runs every entry offered from ten places in the
      app. What it does not do is under
      [Command palette](docs/ui-and-keyboard.md#command-palette).

- [x] The log viewer as a table of unredacted records
      ([D155](docs/architecture.md#decision-records),
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#logviewer)). Done
      2026-12-21: six columns that sort by a press on their header or by
      `log::SortBy`, `SortNextColumn` and `ReverseSort`, in an order the
      core decides (component 58, LO-1 to LO-8, proved); values and
      account IDs drawn in the clear, but for a value holding a
      credential (LR-13, proved); `log::CopySelected` unredacted and
      marked, `log::CopySelectedRedacted` redacted and plain,
      `log::SelectAll` and `log::SelectTo`; a bottom dock nobody has
      sized gets 16 lines. Automation protocol 35. Tested:
      `view_tests/log_view.rs`, `log_order_tests.rs`,
      `logs/holds_secret_tests.rs` and `logs.rs`.

- [x] Context menus (the owner, 2026-12-18 and 2026-12-21;
      [D161](docs/architecture.md#decision-records),
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#context-menus)). Done
      2026-12-21: a right click on a message, a room, a space's tab, an
      account, a panel's tab or header, a member or a dock opens a menu
      of its actions with their keys (`workspace/context_menu.rs`);
      `shift-f10`, the menu key and `.` open it for what is selected,
      and `context_menu::Open` for any subject. Tested in
      `workspace/context_menu_tests.rs`: menus of rooms, messages, tabs,
      docks, accounts and members by click, by key or by the action, an
      entry of each but the last two run, a subject that is gone, the
      focus given back, and the menu kept in the window. A space's tab
      has no test of its own.

- [x] Dividers and docks' edges dragged by the mouse
      ([D161](docs/architecture.md#decision-records)). Done 2026-12-21
      in `workspace/dividers.rs`: each move of the pointer makes one
      `resize` or `resize_dock` edit, and a dock's drag stops before a
      dock would yield. Tested in `context_menu_tests.rs`
      (`a_divider_is_dragged`, `a_docks_edge_is_dragged`,
      `a_dragged_dock_does_not_yield`). The member list beside a
      timeline is not resized: its width is no part of the layout.

- [x] The docks' property test (DK-1 to DK-4;
      [verification.md](docs/verification.md#property-tests-in-the-shell),
      [D160](docs/architecture.md#decision-records)). Done 2026-12-21,
      by the session that wrote the shell's side and neither Verus role
      (D77): `sidebar_tests::a_docks_group_is_answered_by_its_dock`
      takes 1,000 random runs of the shell's edits from both built-in
      layouts and compares each group's answer with the region whose
      tree it is found in; `context_menu_tests` holds what a dock
      refuses, in the bottom dock and the navigator's, with one tab,
      several, zoomed and auto-hidden, and what still works there. Not
      run against the frozen spec's stub.

- [x] The interface zoom and keys in button tooltips
      ([D170](docs/architecture.md#decision-records)). Done 2026-12-21:
      `app::ZoomIn`, `ZoomOut` and `ResetZoom` on `secondary-+`,
      `secondary--` and `secondary-0` in every preset step
      `appearance.zoom` through the core's `zoom_after` (ZM-1 to ZM-6)
      and write it to the profile; the views' sizes are in text units
      (`theme::scaled`), which the zoom sets; pictures are resized for
      the size they are drawn at (D143); `Workspace::key_tip` ends a
      button's tooltip with its key. Tested: `workspace::zoom_tests`
      (each preset's keys, the composer, the ends, a zoom the command
      line holds, parts twice as large at 200 %, a tooltip's key, a key
      bound later), `tests/core/interface_zoom.rs` (the property test
      ZM-1 to ZM-5 asked for, which fails on the spec's stub), and
      `keymap::tests`.

- [x] Read receipts as avatars and who is typing
      ([D185, D186](docs/architecture.md#decision-records)). Done
      2026-12-21: rooms and threads draw the avatars of those who have
      read up to a row under its time, in a column every row keeps free,
      and a timeline names the people typing above its composer.
      `kyubi-core::readers` (component 78, RD-2 to RD-7) says who stands
      where and is proved; automation protocol 38 has both numbers.
      Tested: `kyubi-matrix`'s `tests/readers.rs` (one place a person, a
      changed name, the sorting by thread, typing until the timeline
      closes) and `kyubi-ui`'s `view_tests::readers`, `row_readers` and
      `typing` (the column under the time at two widths, no row or
      composer moved, no user ID said). The independent test of the core
      is open under *Verified core*, and the "New messages" line is
      [Q470](docs/open-questions.md#for-the-user).

- [x] A message's `details` collapsed until opened
      ([D139](docs/architecture.md#decision-records)). Done 2026-12-21:
      `rich_rows.rs` records where each block stands among a message's
      `details` and draws a summary line with a chevron, the blocks
      inside only while it is open, and "Details" for a `details` with
      no summary; `timeline::ToggleDetails` (`g d`, or a click on a
      summary) opens and closes one block or all; the snapshot's row
      says `rich.details` (automation protocol 32); thread and event
      panels draw every block open. Tested: `rich_rows::tests` (a
      summary folds what follows it, a missing summary is labelled and
      nesting is kept, white space between the tags draws nothing) and
      `view_tests::rich::details_open_and_close`, with the whole
      `kyubi-ui` library suite, in a cloud checkout on Linux. Not yet
      looked at in the running app.

- [x] Avatars and thumbnails drawn one pixel to one device pixel
      ([D143](docs/architecture.md#decision-records), B92). Done
      2026-12-21: avatars of people, rooms, spaces and accounts and a
      module's `media_thumbnail` are painted by `kyubi-ui`'s
      `picture::pictured`, a canvas that counts its device pixels
      (`device_px::device_span`, with Kani harnesses built in
      `kyubi-media`) and hands GPUI a picture resized to exactly them by
      `kyubi_media::sized::cover` (Catmull-Rom, premultiplied alpha);
      `avatar_png` shrinks in premultiplied alpha too; a thumbnail is
      decoded by `kyubi_media::sized::picture` off the main thread.
      Tested: `kyubi-media`'s `sized::tests` (an even tone from thin
      lines, no dark fringe, exact sizes), `kyubi-ui`'s `picture::tests`
      (sizes made once, BGRA, a thumbnail decoded when drawn),
      `device_px::tests`, and the navigator's avatar test with a real
      PNG.

- [x] A row's notes as icons before its time, and the time last
      ([D138](docs/architecture.md#decision-records)). Done 2026-12-21:
      every row head drawn through `row_frame` (timeline, thread and
      event panels; messages, undecryptable and hidden rows, module and
      fallback rows) ends with the time; the shield, edited, pinned, the
      key pool's and the send state are icons before it
      (`workspace/row_notes.rs`; new `key`, `pencil` and `clock` icons),
      each a `Status` labelled with its kind, its whole text in its
      tooltip with an identifier escaped and in the monospace face; the
      key is drawn in the warning colour; `timeline::ShowRowNotes`
      (`g n`) says the selected row's notes in the status line. The
      mockup shows the same. Tested: `workspace::view_tests::row_notes`
      (the time ends nine row kinds' heads in one column at two widths;
      each note's icon and tooltip text; the snapshot and the status
      line hold no identifier), `row_notes::tests`, and
      `timeline_look`'s baseline test with the time last.

- [x] Formatted bodies laid out as HTML lays them out, highlighted code,
      and a fuller source panel
      ([D136](docs/architecture.md#decision-records), B90). Done
      2026-12-21: white space between tags no longer draws as empty
      lines (`html.rs` collapses it outside `pre` and `code`, the
      renderer drops it at a block's edges); a line of `sub` (a `-#`
      line) is small text; a code block naming a language is highlighted
      (`kyubi_ui::syntax`, `syntect` and `two-face`); the source panel
      draws its JSON in the monospace face, highlighted, and shows an
      encrypted row's `m.room.encrypted` event from the homeserver
      (`Command::FetchSentEvent`); media captions, thread panels and the
      event panel draw formatted bodies. Tested: `html::tests`,
      `syntax::tests` and `workspace::rich_rows::tests` (line breaks,
      trimming, code blocks, small text, captions),
      `workspace::view_tests::source` (an encrypted row asks once and
      shows both events; a plain row asks nothing), `actor_timelines`
      (`a_row_s_sent_event_is_asked_of_the_homeserver`), and the whole
      `kyubi-ui` library suite, in a cloud checkout on Linux on
      2026-12-21. Not yet looked at in the running app.

- [x] Identity colours on every element that names an account, room or
      space ([D116](docs/architecture.md#decision-records),
      [Hashed colours](docs/ui-and-keyboard.md#hashed-colours),
      [the mockup](docs/design/mockups/workspace.html), `?hc=1`).
      Decided ([D117](docs/architecture.md#decision-records) answers
      Q393 and Q394). Done when each element of D116 takes its identity
      colour behind its own setting with D116's defaults; the seed
      carries D116's point (hue, relative lightness and chroma) and the
      core's choice of colour is specified and proved for it; themes
      carry anchors and bounds, and the core expands them in integers
      with D117's `ensures` proved; the focused panel's border takes its
      room's colour (D117); round avatars carry no ring; and view tests
      cover each setting on and off. Built 2026-12-20 (phase 1, the
      shell): the 26 switches `appearance.identity_colours.<element>`
      with D116's defaults and `appearance.focus_border` (`kyubi-ui`
      `workspace/identity.rs`, wired into the rails, the room tree and
      its head, the tabs, the title bar, the composer and the timeline's
      names, avatars and @-mention pills), a ring on the chosen space,
      the space's avatar at the tree's head, and both in the semantic
      snapshot
      ([ui-and-keyboard.md](docs/ui-and-keyboard.md#hashed-colours)).
      Tests: `view_tests/identity.rs` draws each tile, bar and ring
      element with its switch alone on and with every switch but its
      own, checks the text elements through their switch, the defaults
      and the snapshot, the focused frame under each `focus_border`, and
      a person's avatar without a border; `theme.rs` checks the hashed
      colours on the background and the raised surface too. Left (phase
      2, the verified core, D15, D71, D89): the seed's relative
      lightness and chroma (`kyubi-matrix`'s `avatars::seed` gives a
      whole degree today), the nearest-colour rule widened for them
      (component 42, UC-1 to UC-6), themes' anchors and gap bound, the
      integer OKLab expansion with D117's `ensures`, the user's
      expansion switch, and the two choices phase 1 makes in the shell
      that are the core's under D15: the focused frame's colour by
      `focus_border` and the shown room, and an element's colour by its
      switch and seed. Specified and frozen 2026-12-20 (phase 2's spec,
      D71, not proved; ledger entry "Identity colours"):
      [verification.md §42](docs/verification.md#42-user-colours) UC-7
      to UC-13 (`kyubi_core::identity::identity_colour` over a
      `Palette`, the seed's point, the score, the reduction to
      `user_colour`, `focus_frame` and `element_paint`) and the new
      [§47](docs/verification.md#47-palette-expansion) PX-1 to PX-8
      (`kyubi_core::palette::expand_palette`). Left after the proof, for
      the shell: `avatars::seed` sends `hue + 360 * byte`, the hue as
      today and the byte the digest's ninth (UC-7); themes carry anchors
      and an `Expansion` (allowed, bands of 70,000 and 50,000, gap
      40,000, in millionths), the loader calls `expand_palette` with the
      theme's `ThemeColours` and the user's switch, and `Palette::new`
      on the result with the number of anchors (a palette that did not
      grow takes the nearest hue, UC-10); the expanded palette is cached
      per anchors, surfaces, `Expansion` and switch, and not rebuilt on
      every `Tokens::for_mode` call (a debug build runs the expansion
      about ten times slower than a release one), and its time at theme
      load is measured on CI; a seed is never put in a log, a snapshot,
      an accessible label or a `Debug` (UC-7); `Tokens::hashed` calls
      `identity_colour`; `group_frame` calls `focus_frame` and
      `Workspace::identity` and `fallback_tile` call `element_paint`.
      Readings put to the owner and answered (D120):
      [Q396](docs/open-questions.md#for-the-user). The new functions are
      in `kyubi-core::identity`, apart from `theme.rs`, because the
      proved `lemma_uc3_turning_the_channels_turns_the_hue` failed when
      they sat in that module (docs/check-ledger.md, 2026-12-20): a
      proof that adds a lemma to `theme.rs` (UC-10 needs
      `spec_user_colour` and `spec_hue_distance` unfolded) rechecks it.
      For the prover: `lemma_px1_the_primaries_in_values` needs values
      of the closed `rich_text::spec_linear`, and
      `lemma_uc7_the_seed_in_values` and
      `lemma_uc7_the_seed_counts_by_its_remainder` (whose unexpanded
      case goes through `spec_user_colour`) the closed
      `theme::spec_seed_hue`, each as a lemma exported from its proved
      module. Proved 2026-12-20 (ledger entry "Identity colours,
      verified"; `bc68b9f78`, `check-verus` 50664010155, 5,127 verified
      and 0 errors with `--no-cheating`): every exec body and lemma of
      UC-7 to UC-13 and PX-1 to PX-8, with lemmas added to `theme.rs`
      and `rich_text.rs` and
      `lemma_uc3_turning_the_channels_turns_the_hue` still verifying.
      None of `Palette::new`, `identity_colour`, `focus_frame`,
      `element_paint` and `expand_palette` has a `requires`. Shell built
      2026-12-20 (D120 records the owner's answers): `avatars::seed`
      sends `hue + 360 * byte`; the built-in themes carry eight anchors
      (every third of their 24 `hashed_colors`) and
      `kyubi_ui::theme::EXPANSION`; `Tokens::with_expansion` grows the
      palette once per process for each theme and switch
      (`appearance.expand_palette`, on by default) and `Tokens::hashed`
      calls `identity_colour`; `group_frame` calls `focus_frame`, and
      `Workspace::identity`, `account_identity`, `room_identity` and
      `fallback_tile` call `element_paint`; the theme files in
      `docs/design/themes/` carry `anchors` and `[hashed.expansion]`.
      Tests: `theme.rs` holds every colour, grown or not, to 4.5:1 on
      eight backgrounds, the anchors to one place per hue in both
      themes, and every seed of a grown palette to within 25 degrees of
      its hue (22.7 and 20.6 at most in the audit's model), with 76 and
      80 colours; `kyubi-matrix` pins the seed's layout. Left: the
      mutation pass (D84), the property tests below, and timing the
      growth at theme load on CI (a debug build pays it once per process
      for each theme and switch). Done 2026-12-20: landed as `ba809a3c7`
      (the frozen spec), `b2d85970d` (the proof and D120) and
      `9887d4dd3` (the shell), each through `just land` with CI whole,
      and installed; the mutation pass (D84) rejected 38 of 38 planned
      mutants (`77b0938ea`, ledger entry "Identity colours, the mutation
      pass"). What is left is in "Identity colours: follow-ups" and
      "Property tests of identity colours".

- [x] Every room is listed (RL-1 of audit batch
      [RL](docs/audits/2026-12-16-core-specs/RL.md); bug B80 in
      [bug-ledger.md](docs/bug-ledger.md)). Done 2026-12-20: both of the
      actor's room-list views stopped at the 200 most recent rooms,
      since nothing asked matrix-sdk-ui for another page, so a larger
      account's quiet rooms were on no tab, the room picker did not find
      them, and the navigator's tree drew a quiet space with most of its
      children and subspaces missing. The views now take a page no list
      fills (`WHOLE_LIST` in `kyubi-matrix::account::actor`). The T0
      test `room_list_whole::every_room_is_listed_past_one_page`, 240
      busy rooms beside a quieter space, subspace and their rooms, waits
      for the whole list, the pinned tab and the space's children to
      name every room; it passes on CI with the change and fails with a
      page of 200 (`on-ci` run 50660029589).

- [x] Fable's second look at the high-stakes specs of the one-time audit
      ([D89](docs/architecture.md#decision-records)). Done 2026-12-19:
      eleven `verus-auditor` agents on Fable 5.2 read the fourteen
      high-stakes components (2, 3, 5, 6, 7, 9, 10, 13, 17, 19, 20, 23,
      24 and 25; for 2, 3 and 6 the parts no Fable audit of that day had
      covered), read only. The record is
      [audits/2026-12-19-fable-second-look.md](docs/audits/2026-12-19-fable-second-look.md),
      with the reports beside it, and the ledger's entry "2026-12-19,
      Fable's second look at the high-stakes specifications, not a proof
      attempt" names it. Of 68 findings, 4 are WRONG, all in the shell
      (bugs B57, B58, B60 and B61); 14 WEAK, in "Specifications that
      Fable's second look found weak", three of them live (bugs B63 to
      B65); 26 DOUBT, in Q382 to Q392 and in that day's additions to
      Q159, Q259, Q261, Q265, Q332, Q335 and Q336; and 24 NOTE,
      corrected in the commit that filed the record or in "Smaller
      findings of Fable's second look", the shell's items, two bugs
      (B59, B62) and Q332, Q338 and Q340. No proved statement of these
      components departs from the design.

- [x] A settings file in TOML could panic the parser instead of being
      reported as a syntax error (bug B17 in
      [bug-ledger.md](docs/bug-ledger.md), 2026-12-19). The nightly fuzz
      runs 49709356962 (2026-12-16, on `6720f32c9`, not `62a688f1` as
      this item first said) and 50436711571 (2026-12-19, on `fb79c1978`)
      stopped in toml_edit 0.25.21's `parser/document.rs` ("setting a
      key should set a suffix" or "prefix"): an inline table whose
      dotted key runs to the recursion limit with no value, then a table
      header (`x = { a.a…a, b }` with 81 parts, then `[c]`). The owner
      reported it upstream as
      [toml-rs/toml#1273](https://github.com/toml-rs/toml/issues/1273)
      on 2026-12-16;
      [toml-rs/toml#1274](https://github.com/toml-rs/toml/pull/1274)
      fixed it (merged 2026-12-17 as `b8ed94d1b0ef`), released in
      toml_edit 0.25.22+spec-1.1.0 the same day, so no report is owed.
      0.25.22 is pinned in the root and `fuzz/` lockfiles (`66d7be1bd`,
      the publish-age cooldown waived for it). It returns an error for
      the input, not a document that lost the header's key:
      toml_parser's recursion guard reports an error whenever it drops a
      key, and `Document::parse` returns any error it reported. Both
      crash inputs, rebuilt byte for byte from the runs' logs, and the
      80- and 81-part inputs are seeds of `settings_toml`.
      `kyubi-settings`'s `tests/it/toml.rs` asserts that
      `kyubi_settings::toml::parse` and `store::parse` refuse each with
      toml_edit's own error, and that a header after a long dotted key
      keeps its key: on-ci run 50467121139, 112 passed. D113 turns any
      later panic of a reader's parser library into a syntax error over
      the file (`jsonc::guarded`, with its unit tests). Fuzzing the
      branch, on-ci run 50467124222: `settings_toml` 900 s (3,899,859
      runs, the usual nightly time), `settings_jsonc` and
      `settings_yaml` 300 s each, no crash. Check run 50468129457
      passed.

- [x] The new-tab panel (`secondary-t`, 2026-12-18,
      [D104, D105, D112](docs/architecture.md#decision-records)). A view
      of its own (`ViewKind::NewTab`, role `Other`), not the start
      panel: `workspace::NewTab` (`secondary-t` in the kyubi preset, the
      palette, the start panel's leads, `kyubi-ctl do`) adds one after a
      centre group's active tab, or where an open from a dock panel
      lands; both split keys of every preset put one in the new group.
      It lists every live account's rooms and the views no panel shows,
      filtered by the core's rank, and opens the choice in its place
      through `open_in_place` (LT-57: specified, audited twice, proved,
      4458 verified and 0 errors in check-verus run 50413849431).
      Snapshot `PanelModel::NewTab` (automation protocol 30), with rooms
      by account position and key. Reviewed by the shell-reviewer (D90;
      bugs B12 to B14, fixed). A saved new-tab panel is restored as one,
      with a context of its own (B15,
      `a_restored_new_tab_is_a_new_tab_of_its_own`). Tests:
      `view_tests::new_tab` (a room and the settings opened in place, a
      split's new tab making a second view, the selected entry opening
      under its own account with that account alone asked, a reopened
      new tab's filter focused),
      `secondary_t_opens_a_new_tab_in_the_kyubi_preset` and the protocol
      schema (protocol 30), in on-ci run 50422464826 (432 passed); the
      accessibility tier, on-ci run 50422469309 (3 passed); check run
      50422453577 and check-verus run 50422453583 passed. Left: threads
      and recent contexts (the item "What the new-tab panel does not
      list yet"), the property tests of `open_in_place` and the mutation
      pass (D84).

- [x] Kani on the code no proof covers (the owner, 2026-12-18; done
      2026-12-19; [D105, D109](docs/architecture.md#decision-records),
      [testing-and-automation.md §9](docs/testing-and-automation.md#9-bounded-model-checking-with-kani)).
      Kani 0.68.0 runs as `kani.yml` on Linux CI, nightly and on
      `workflow_dispatch` for one crate or one harness, never on the
      development machine (`just kani` prints `SKIPPED` there). 17
      harnesses: `kyubi-media`'s sniffing, JPEG and GIF part walks, WebP
      frame chunks and avatar `fit`; `kyubi-net`'s bootstrap percentage;
      `kyubi-settings`' number conversions. Condition sets got an
      exhaustive unit test instead. Each harness passed alone in trial
      runs 50413457337, 50418075626, 50419978863 and 50423750258, and
      the whole suite in one job in 21 min 38 s (run 50423750258). No
      bug found. What stays uncovered, and why, is in §9: `strip` itself
      (fuzzed), `frame_chunks`' `Bytes`, GIFs of 18 bytes and more, and
      the GPUI and accessibility crates. The failed trials are in
      [check-ledger.md](docs/check-ledger.md). D109 and an `AGENTS.md`
      rule have agents add a harness to qualifying shell code in the
      same change; the rust skill's Kani section says how.

- [x] A log viewer (2026-12-19, [plan](docs/plans/log-viewer.md), Q358
      to Q361 answered as
      [D108](docs/architecture.md#decision-records)).
      `workspace::OpenLog` opens the `Log` panel in the bottom dock the
      first time: the ring's records as their outline, filtered by a
      query the core decides, with values of named fields revealed for
      that panel alone, outline JSONL copies (marked on the clipboard
      when a value goes with them) and `log.filter` set for the running
      session. The done condition's test,
      `view_tests::log_view::a_range_of_two_records_copies_as_two_outline_lines`,
      passed with the other log view tests in `on-ci.yml` run
      50420472811. The shell-reviewer's findings (D90) are answered in
      `0afbd3356`. What is left is the open item "What the log viewer
      left open".

- [x] The log viewer's filter in the core (2026-12-19,
      [verification.md, 46](docs/verification.md#46-the-log-viewers-query)).
      `kyubi_core::log_filter` (LV-1 to LV-16) specified, audited and
      amended (D89), and proved with 0 errors (check-verus run
      50419087576; `just verify` run 50416784284); the viewer's view
      tests filter through it (run 50420472811). Q365's readings stay
      with the owner.

- [x] The log viewer's query: its second check (2026-12-19,
      [verification.md, 46](docs/verification.md#46-the-log-viewers-query),
      [D77](docs/architecture.md#decision-records)). `kyubi-ui`'s
      `log_filter_tests.rs`, by neither Verus role, names the LV IDs
      each test exercises; it passed against the proved core in run
      50420472811, and verification.md's row "The log viewer's query"
      says what it covers.

- [x] One hashed palette for people, rooms, spaces and profiles (the
      owner, 2026-12-18; done 2026-12-18,
      [D106](docs/architecture.md#decision-records)). The theme's
      `user_colors` is `hashed_colors` in a `[hashed]` table, and
      `Tokens::users` and `Tokens::user` are `Tokens::hashed`
      (`crates/kyubi-ui/src/theme.rs`); the core's `user_colour`,
      unchanged, picks by a seed, and a room's or a space's fallback
      avatar is its initials in `background` on that colour, as a
      person's (`workspace/avatars.rs`), where it was `link` on
      `surface_raised`. The view test
      `fallback_avatars_take_the_hashed_colour_of_their_seed`
      (`workspace/view_tests/navigator.rs`) gives a room, a subspace and
      a space seeds far apart and finds each avatar painted with the
      colour the core picks for it: passed on CI with all 366 `kyubi-ui`
      tests, `on-ci.yml` run 50405445507, with `ci` run 50405440765 and
      `a11y-linux` run 50405440830 on the same commit. The theme TOMLs
      in `docs/design/themes/`, ui-and-keyboard.md ("Hashed colours",
      the old anchor kept), the design documents, the plans and
      verification.md section 42 use the new name. Left: the diagnostic
      for a theme file with the old key joined the runtime-theming item,
      since no theme-file loader exists; the profile switcher's colour
      waits on its own item (Q347).

- [x] Audit the dependencies against a written acceptance rule (the
      owner, 2026-12-18; done 2026-12-18). The owner's leaning: accept a
      dependency with unsafe or C code beneath it when it is large,
      actively maintained and itself audited (matrix-rust-sdk is the
      case), and replace a small or unmaintained crate with kyubi's own
      verified, pure-Rust code. Done: the rule is in
      [dependencies.md](docs/dependencies.md#acceptance-rule) as
      proposed, with thresholds for maintenance, size, maintainers,
      audits, unsafe and FFI, and advisories, and
      [Q363](docs/open-questions.md#for-the-user) asks the owner to
      accept or adjust it. Every locked crate of both workspaces (1,191
      root, 528 `tor/`) is sorted by it in
      [research/2026-12-18-dependency-audit.md](docs/research/2026-12-18-dependency-audit.md),
      direct dependencies in full and transitive ones by parent, from
      the crates.io API and index, the locked source, cargo-deny 0.22.2
      against a fresh RustSec database (also with `unmaintained` and
      `unsound` at `"all"`) and cargo-vet 0.10.3 with the nine audit
      sets of its registry, run in a scratch copy. The summary is in
      [dependencies.md](docs/dependencies.md#the-audit-of-2026-12-18),
      the candidates are the items after the Kani item in
      [Testing and automation](#testing-and-automation), and the
      verified-crate survey is
      [research/2026-12-18-verified-rust-crates.md](docs/research/2026-12-18-verified-rust-crates.md).
      Nothing compiled; no dependency changed.

- [x] The composer as D104 has it (2026-12-18,
      [D92, D104](docs/architecture.md#decision-records)). The user-ID
      chip is gone from `render_composer`
      (`crates/kyubi-ui/src/workspace/timeline_view.rs`). The actor
      hands a direct room's other user IDs to the window as text to draw
      only (`RoomEntry::direct_with`, from the room's direct targets,
      sorted, an email left out), and `composer_hint` names up to three,
      then "and N more", in place of the room's address; a direct room
      whose people are not known keeps its address. View tests
      `timeline_look::a_direct_room_s_hint_names_its_people` and
      `timeline_look::a_draft_has_no_user_id_before_it` pass
      (`on-ci.yml` run 50395031791).

- [x] Timelines use their panel's whole width (2026-12-18,
      [D104](docs/architecture.md#decision-records)). `MEASURE` is gone
      from `row_frame` and the row buttons, and the 760 px cap from the
      adopted mockup (`docs/design/mockups/workspace.html`); the Suzuri
      proposal's own mockup under `docs/design/proposals/` stays as the
      proposal's record. View test
      `timeline_look::a_long_message_wraps_at_its_panel_s_width` finds a
      row ending at the panel's edge at 1600 and 1000 px and the
      narrower panel wrapping into more lines (`on-ci.yml` run
      50395031791).

- [x] A timeline's selection shows only while the timeline has focus
      (the owner, 2026-12-18). The workspace reads at each frame whether
      the focused panel's own handle holds GPUI's focus
      (`Workspace::selection_shown`); the rows of timeline, thread and
      event panels draw their selected row (background, edge, buttons)
      only then, keep the selection otherwise, and keep `aria-selected`
      and the active descendant. The snapshot says so
      (`selection_shown`; automation protocol 28; `selection-shown` in
      `kyubi-ctl view`). View test
      `timeline_look::the_selection_shows_only_while_the_list_has_the_keys`
      moves the keys to the composer, back with `escape`, to the
      navigator and back (`on-ci.yml` run 50395031791).

- [x] Tabs lead with the room's avatar (2026-12-18,
      [docs/design/README.md](docs/design/README.md), the D92 section).
      A room's tab draws the room's 16 px avatar, or its initials, and
      the account's 13 px avatar after it only where the group's tabs
      are of more than one account (`Workspace::tab_avatars` in
      `crates/kyubi-ui/src/workspace/chrome.rs`). View test
      `timeline_look::tabs_lead_with_their_room_s_avatar` (`on-ci.yml`
      run 50395031791).

- [x] A second panel on a room resets the first one's list: not a bug
      (2026-12-18). The actor's resend is a reset, a batch that replaces
      the list, and `timeline_batch` already reads each list's place
      before such a batch and puts it back after
      (`TimelineLists::anchor` and `restore`, built for rebuilt
      timelines); the resent rows keep their keys. View test
      `timeline_look::a_second_panel_on_a_room_keeps_the_first_one_s_place`
      scrolls a room back, splits it, sends the reset and finds the
      first list at the same row and offset (`on-ci.yml` run
      50395031791). Not looked at in the live app.

- [x] The digit chords and `secondary-p` of D104 (2026-12-18,
      [D104, D105](docs/architecture.md#decision-records),
      [Q344](docs/open-questions.md#for-the-user)). In the `kyubi`
      preset only (`crates/kyubi-ui/src/keymap.rs`): `secondary-1..9`
      show that space tab (`navigator::ShowNthTab`), `alt-1..9` open
      that room of the shown space as the navigator's preview
      (`navigator::OpenNthRoom`), `alt-shift-1..9` bring that tab of the
      focused group forward (`tab_group::ActivateTab`), and
      `secondary-shift-1..9` focus that centre group
      (`workspace::FocusGroup`, which the vim-like and standard presets
      keep on `secondary-1..9`); `secondary-p` opens the palette, and
      `ctrl-p` in its input stays the previous entry. Each action takes
      its place as an argument for `kyubi-ctl do` and has palette
      entries for 1 to 9. A shifted chord is bound twice, as written and
      as a US layout types it (`alt-!`), as read in the pinned GPUI
      source
      ([gpui.md, Shifted digits](docs/implementation/gpui.md#shifted-digits),
      Q344). Which room row is the n-th is the core's `nth_room` (NV-6,
      NV-7), specified, audited (no wrong or weak finding; the shell's
      wait for rooms was replaced by a refusal) and proved: 4454
      verified, 0 errors, `check-verus` run 50405249765. Tests: the
      keymap tests `the_kyubi_preset_has_the_digit_chords_of_d104`,
      `a_shifted_digit_chord_matches_as_written_and_as_typed` and
      `ctrl_p_in_the_palettes_input_is_the_previous_entry`, and the view
      tests `the_digit_chords_choose_a_space_a_room_a_tab_and_a_group`
      and `a_room_chord_without_a_navigator_is_refused`, with the drift
      test, passed on CI, run 50406912307 (20 of 20). Open: what the
      chords count stays Q344's interim reading; other layouts on Linux
      and macOS, and AZERTY on Windows, stay open there; the n-th room's
      independent test is its own item.

- [x] Bring the documents up to date with the repository (the owner,
      2026-12-18; done 2026-12-18). [docs/milestones.md](docs/milestones.md)
      said "M1 is next" while M6 was under way. It now gives each
      milestone's state with its dates and evidence, checked against the
      code, this Done list, the verification ledger and `git log`: M0
      done 2026-11-29, M1 and M2 2026-11-30, M3 2026-12-01, M4 2026-12-02
      and M5 2026-12-03, each with its commits, Done items and what it
      left as open items; M6 under way since 2026-12-03, each deliverable
      with its state and the open items that remain, and its exit
      condition not met. The goals of M0 to M5 are left to the file's
      history. The document-level status lines of architecture.md,
      accounts-and-crypto.md, configuration.md, dependencies.md,
      privacy-and-security.md, testing-and-automation.md,
      ui-and-keyboard.md, verification.md and the gpui, matrix-sdk and
      rust companions still said "design only", "no code exists" or
      "empty library"; each now says what is built, dated 2026-12-18.
      Also corrected: testing-and-automation.md's layer table and `just
      fmt` row (every command exists but `just kani`), kyubi-ctl.md's
      list of what is left (the ref parse and the local release check
      are done), docs/README.md's line for milestones.md, and a dated
      note on Q50 that release builds have run since 2026-12-03 with
      plain `cargo build --release`. Not changed: the in-body "not
      built" notes, which are dated and specific; the research records;
      and accepted D-records (D34's "`--set` is planned" stays as
      written; the flag is built, TODO.md Done).

- [x] A subspace's avatar lines up in the room tree (2026-12-18,
      [Q345](docs/open-questions.md#for-the-user),
      [D105](docs/architecture.md#decision-records)). The chevron and
      its gap pushed a subspace's avatar 19 px right of a room's at the
      same depth, while depth indents by 14 px. Every row of the tree
      now has a 12 px chevron column, empty for a room
      (`crates/kyubi-ui/src/workspace/navigator_view.rs`). The view test
      `every_avatar_of_one_depth_lines_up`
      (`workspace/view_tests/navigator.rs`) measures each avatar's x
      through a debug selector and finds every avatar of one depth at
      one x and a child's one 14 px step right of its subspace's: passed
      on CI, run 50388672923, with the navigator's other view tests.

- [x] Windows tells every account to try its sync again on a resume and
      on a network change (2026-12-19, bug B2's remainder;
      [D111](docs/architecture.md#decision-records), proposed). Reviewed
      by the shell-reviewer (D90); its findings are answered in D111,
      bug B11 and the open item "The platform's wake hooks beyond
      Windows", which keeps Linux, macOS and the limits.
      `kyubi-platform`'s `watch_wakes` registers
      `RegisterSuspendResumeNotification` (only `PBT_APMRESUMEAUTOMATIC`
      is a resume, D88) and, looked up at run time,
      `NotifyNetworkConnectivityHintChange`; the app passes each report
      to `kyubi_matrix::account::wake::wake_all`, which sends every
      running account `Command::Wake`, and each actor draws its own 0–5
      s delay (SY-4, SY-8; D11). Evidence: on-ci run 50428470108
      (Windows, 29 of 29) and 50428474113 (Linux, 17 of 17), 2026-12-19:
      `kyubi-platform`'s `wake` tests (registration, an initial
      connectivity hint reaching the sink on Windows, the pinned
      literal, the run-time lookup), `kyubi-matrix`'s `account::wake`
      and pinned log events, and `kyubi-e2e`'s
      `outage::a_reported_resume_and_network_change_bring_an_offline_account_back`,
      where a reported resume and a network change each bring an offline
      account back within seconds of a two-minute delay.

- [x] Accounts come back after a lost network or a sleep, and a network
      outage is shown as an error (2026-12-18, bug B2;
      [D107](docs/architecture.md#decision-records), proposed;
      [verification.md §45](docs/verification.md#45-sync-restarts);
      audit batches [V](docs/audits/2026-12-16-core-specs/V.md), V-4,
      and [P](docs/audits/2026-12-16-core-specs/P.md), P-1). Reviewed by
      the shell-reviewer (D90); its finding B4 is fixed. The actor
      starts the same `SyncService` again after a delay from
      `kyubi_core::sync_restart` (SY-1 to SY-10, verified 2026-12-18
      with AS-5 as amended and AS-16): a window from 1–2 s that doubles
      per failure to 30–60 s, drawn from a seed of the account's own,
      never giving up ([Q364](docs/open-questions.md#for-the-user) asks
      whether it should); a wake (`Command::Wake`) arms one within 0–5
      s. An `Error` whose cause is a failed transport (a reqwest error
      before any answer: the request not sent, its connection closed
      first, or a timeout) is reported as `Offline`; only a sync
      response, not the service's `Running`, brings the account back to
      `Syncing`; offline mode stays unused (D73). A restart reuses the
      account's one client and route (D6). Evidence: `kyubi-e2e`'s
      `tests/outage.rs` cuts an account's network at the harness relay
      and restores it, and sees `Offline`, failed restarts that leave it
      offline, and `Syncing` in the same actor; a refused sync shows
      `Error` and comes back; a wake comes back before its delay; a
      signed-out account sends no sync again; after a long outage the
      next one starts from the shortest delay. `kyubi-matrix`'s
      `sync_restart`, `account_state` and `account_edges` modules test
      the rules from D107's prose; all 40 passed on CI run 50417835498
      (on-ci, Linux, 2026-12-19), and Verus verified `kyubi-core` with 0
      errors on run 50409947275. Left in other items: the platform's
      hooks (above) and the restore that failed for another reason
      ("Timed delays in the shell").

- [x] The navigator's sidebar (2026-12-17,
      [D94](docs/architecture.md#decision-records),
      [verification.md, 43](docs/verification.md#43-the-navigators-sidebar)).
      `Layout::sidebar` and `Layout::sidebar_answer` (SB-1 to SB-7) are
      specified, audited and proved, the shell asks them before each
      edit that could end the sidebar, and `workspace/sidebar_tests.rs`
      checks what the proof leaves out, by neither Verus role (D77).

- [x] Work compiles on CI and lands one feature at a time
      ([D93](docs/architecture.md#decision-records)). Chosen by the
      owner on 2026-12-17 and built the same day: `quick.yml` and
      `quick-verus.yml` check a pushed working branch on Linux alone;
      `on-ci.yml` runs any command on request; `just land` has CI check
      the very commit that becomes master; documentation alone compiles
      nothing; `app.yml` and `just app-install` put the landed app among
      the user's applications; `just attention` lists what the nightly
      runs, CodeQL and the security alerts found. Checked: `just
      land-test` (landing, locks, conflicts, installing and rolling back,
      against made-up answers from GitHub), `just quick-plan-test`, and a
      full run of `ci.yml` in its new form (run 49998423702: every job
      passed, trial jobs included, `gate` after 13.8 minutes with several
      caches missing). The quick check took 93 s.
      After landing (23399c8f): `on-ci.yml` on Linux and Windows (runs
      50005338968 and 50005344495), and `just ctl-fetch` of the Windows
      build.

- [x] The Suzuri design language
      ([D91](docs/architecture.md#decision-records),
      [design-language.md](docs/design-language.md#the-language-kyubi-uses)).
      Chosen by the owner on 2026-12-16, which answers Q117 and Q116,
      and built the same day for its looks and its navigation: the two
      themes' values under the design record's token names, with
      `on_accent` and `user_colors` added; bundled typefaces and icons;
      the window bar, tabs and status line; the navigator with accounts
      along the top, spaces down the left and a folding tree with a
      filter; the timeline's rows, header and composer; a member sidebar
      in each timeline panel; avatars of accounts, spaces, senders and
      members through the account's own client, after the core's
      `media_loads`; and `appearance.mode`, which nothing read. Which
      rows the tree has, what a reveal shows and which colour a sender
      gets are the core's (`kyubi_core::room_tree`,
      `kyubi_core::theme::user_colour`), each tested by neither Verus
      role (`tests/core/room_tree.rs`, `tests/core/user_colours.rs` of
      `kyubi-ui`). Checked by the core's contrast validator over both
      themes (`kyubi-ui`'s `theme::tests`), view tests of the tree,
      filter, reveal, avatars, sidebar and theme setting
      (`workspace/view_tests/navigator.rs`), and a live fixture session
      in both themes, whose screenshots are the README's. What the
      proposal has and this does not is open under "Design language".

- [x] A burst of session changes ended the task that saves refreshed
      tokens. matrix-sdk's session channel holds one change; when a
      second arrived before the first was read, the account actor took
      the receiver's `Lagged` error for the end of the channel, so no
      later refreshed token was written, which signs the account out at
      a later start, and a rejected token was never reported (found
      2026-12-16 by the audit of the verified core's specs). Fixed
      2026-12-16: a lag writes the session as it is now, and the task
      keeps listening (`account/actor/session.rs`). The task now also
      ends only after the write it is in and a change that still waits:
      before, stopping the actor left a write running, which could put
      back the session of an account that was just removed, and dropped
      a token refreshed as kyubi quit (found by the review of D90).
      Tests:
      `changes_in_quick_succession_lose_neither_a_token_nor_a_rejection`,
      `an_end_waits_for_the_write_and_for_the_change_behind_it` and
      `a_stop_waits_for_the_session_being_written`, the last through an
      actor whose server refreshes its token.

- [x] The "require Tor" setting was never read. `network.require_tor`
      could be set, and Tails and Whonix set it, but the shell gave the
      core's `policy_check` and `route` a constant `false`, so `direct`
      and `proxy` accounts connected all the same (found 2026-12-16 by
      the audit of the verified core's specs; NP-4 and EG-7 were proved,
      and their input was wrong). Fixed 2026-12-16: the executable
      resolves the setting at start, derived value included, and the
      account manager builds every client with it. A refused account
      sends nothing, and the status line says why. Tests:
      `np4_build_client_reads_require_tor_from_its_setting`,
      `require_tor_keeps_direct_accounts_from_starting_or_being_added`,
      `the_require_tor_setting_resolves`,
      `tails_requires_tor_of_the_account_manager`,
      `an_account_refused_for_tor_says_why` and
      `require_tor_says_it_waits_for_a_restart`. A change takes effect
      at the next start of kyubi; the open item "Turning
      `network.require_tor` on leaves connected accounts connected"
      holds the rest.

- [x] A copy that failed is reported as made. `timeline::CopySource`
      (`workspace/source.rs`), `timeline::CopyPermalink` and the copy of
      a link (`workspace/link_opener.rs`) call GPUI's
      `write_to_clipboard`, which returns nothing, and then say "Source
      copied", "Permalink copied" or "Link copied" whatever happened. On
      Windows the call fails while a window of another program holds the
      clipboard open: GPUI logs "Failed to open clipboard" and leaves
      the clipboard as it was, so the user pastes what was there before.
      Seen 2026-12-15 (M6 task 25A) in a live session with the clipboard
      held by another process, and the likely cause of the `log`-bridge
      error of 2026-12-14 ("The rest of the module UI"). Intended
      outcome: each of the three says a copy was made only when it was,
      and otherwise that it was not, as the verification panel does for
      the recovery key ("Not copied: ..."). Not a change of the three
      call sites alone: kyubi needs a plain copy that answers a result,
      which `secret_clipboard`'s Win32 code already does for a marked
      one (`ClipboardError::Os`), behind a clipboard a view test can
      replace. Proposed, not decided: build it with the item
      "`privacy.clipboard.mark_messages` read when message text is
      copied", which moves the copy of message text to the same code.
      Whether a refused copy is tried again before it is reported is not
      decided either. Done when a view test whose clipboard refuses
      shows the failure for each of the three, one whose clipboard takes
      the text shows the success, and a live session on Windows with the
      clipboard held open by a window of another process says the copy
      was not made (a process that opens it without a window did not
      make GPUI's copy fail, 2026-12-15). Built 2026-12-15 (M6 task
      25B), without that item, which is held: `kyubi_ui::clipboard`
      answers whether the copy was made, what each platform can tell is
      in
      [privacy-and-security.md, Clipboard](docs/privacy-and-security.md#clipboard)
      (on Wayland nothing, and the status line then claims nothing), and
      `view_tests::copies` shows the three answers for each of the three
      copies. A refused copy is not tried again. Checked in a live
      session on Windows the same day (a local `just automation-build`,
      scenario `default`), with a window of another process holding the
      clipboard open: `timeline::CopySource` and `link::Copy` answered
      "Source not copied: the clipboard could not be used" and "Link not
      copied: ...", a screenshot showed "Permalink not copied: ...", and
      the clipboard's sequence number did not move; with the clipboard
      free the number moved for each of the three, the clipboard held
      the session's text, and screenshots showed "Permalink copied" and
      "Link copied". Not checked live: macOS, X11 and Wayland, whose
      code only CI compiles. Whether a refused copy is tried again is an
      item of its own under Accessibility.

- [x] `kyubi-matrix`'s
      `actor_timelines::a_rebuilt_timeline_reads_the_store_and_asks_the_homeserver_nothing`
      (19C's Q47 test, landed 61b2499e) timed out in CI (2026-12-14):
      run 49373059800 (`ci/t19d`, tip 78650712), first attempt, job
      151950833965, `test (ubuntu-26.04)`, panicked at
      `actor_timelines.rs:265` after 60 s, "the room is listed:
      Elapsed", the actor never having listed the room. Cause, found
      2026-12-14 (M6 task 20C): `Account::start` answered the first
      sliding-sync request with the room once (`mock_once`) and every
      later one with nothing new, but matrix-sdk-ui 0.20.0's
      `SyncService` runs two connections against that endpoint, the room
      list's (`conn_id` `room-list`) and the encryption sync's
      (`encryption`), started together. When the encryption sync's
      request came first it took the room, and a connection with no
      lists or room subscriptions drops the rooms it is given
      (matrix-sdk 0.20.0, `SlidingSync::must_process_rooms_response`),
      so the room list never saw it. Fixed in the test: one responder
      (`Syncs`) gives the room to the first request whose body names the
      room list's connection, and nothing new to every other. Checked
      locally on Windows: both `actor_timelines` tests passed 30 stress
      iterations of 30 (`cargo nextest run --stress-count 30`, 375 s);
      with the responder changed to give the room to the encryption sync
      alone, the test failed as in CI, at "the room is listed: Elapsed"
      after 60 s (a negative control, not committed). The other test
      that shares this setup,
      `actor_timelines::a_closed_timeline_leaves_the_room_subscriptions`,
      failed the same way in run 49399327588 (`ci/q319`, tip eec035b9, a
      documentation-only change based before this fix), job
      152044493715, at the same wait after 60 s: the race is in
      `Account::start`, which both tests call, and the fix and the
      stress run above cover both.

- [x] Q88's open half (from Accessibility): whether UIA Invoke reaches
      an `on_click` through GPUI's fallback (a synthesized mouse click
      at the node's centre) in a minimized window. Done when a control
      is invocable in AccessKit's sense (clickable, with no selected,
      toggled or expanded state), and the `a11y` tier presses it. Built
      2026-12-07 (M6 R11-C): the start panel's "Open accounts" button
      (`kyubi.panel.start.<p>.accounts`, an `on_click` that dispatches
      `workspace::OpenAccountManager` and no accessibility Click
      handler), which the Invoke test (`kyubi-e2e/tests/a11y.rs`,
      `invoke_reaches_an_on_click_in_a_minimized_window`) presses
      through the OS tree and then waits for an account manager in the
      snapshot. Done 2026-12-14 (M6 task 18C): ci.yml's `gui-windows`
      job runs the `a11y` tier after the gui tier, and in CI run
      49297622598 the Invoke test passed there: Invoke reached the
      `on_click` in the minimized window, so the button needs no
      accessibility Click handler (the window's being minimized at the
      press is inferred from the contract test's window in the same job,
      which was reported minimized). A local run of the tier's tests on
      Windows 11 passed it too, with the window not minimized there.
      Q88's answer is recorded.

- [x] Masked inputs: the verification panel's recovery-key field. The
      verification panel's recovery-key field (2026-12-07) is masked and
      sets `InputAccessibility::with_value_exposed(false)`, and the
      contract test (`kyubi-e2e/tests/a11y.rs`) checks that a node
      labelled "Recovery key" has no value and no text runs; no tier
      opens the field in a live window yet. Done when each such field is
      masked and unexposed and the contract test has read each one in a
      live window. Built 2026-12-13 (M6 task 8A), not yet run: the T1b
      tier's `recovery_key_field` (`kyubi-e2e/tests/gui.rs`) opens
      account 1's field with `verification::EnterRecoveryKey`, types
      placeholder text into it, finds one node labelled "Recovery key"
      in GPUI's tree and holds the tree to the contract (no value, no
      text runs), on Windows reads no value from the OS tree's
      `.recovery_entry`, and cancels without submitting.

      Done 2026-12-14 (M6 task 18A), for the one masked field that
      exists: in master's CI run 49284749689 (3269dba1) the `gui-linux`
      and `gui-windows` jobs passed
      `gui::two_accounts_send_read_and_pool_keys_in_their_own_panels`,
      which runs `recovery_key_field` on every run. The invite dialog's
      user ID field (`workspace/invites.rs`) publishes no value too, but
      is not masked: an identifier is not a secret. The login and
      account-manager fields, which do not exist yet, are the open item
      "Masked inputs for login and the account manager".

- [x] Accessibility Click handlers on the other elements with a selected
      state: member list items, pinned-list entries, the space browser's
      rows and leave list, thread panel rows, thread list entries and
      event panel rows; and a send-state `Status` on thread panel rows.
      Each needs an absolute select action like `timeline::SelectRow`.
      None of these views is open when the contract test runs, so its
      selected-state rule does not reach them yet. Done when each has a
      handler and the GUI tier runs the contract check with each view
      open.

      Built 2026-12-13 (M6 task 8A), not yet run: every one has its
      handler (`a11y::select_handler`) and an absolute select with no
      default binding, `members::Select`, `timeline::SelectPinned`,
      `space_browser::Select` and `SelectLeaveRoom`, `thread::SelectRow`,
      `thread_list::Select` and `event::SelectRow`, each with its line in
      the drift test's exceptions (`workspace/drift_tests.rs`). Only
      the members view's and the pinned list's lines name the relative
      moves it checks; the space browser's and thread views' moves are
      the modules' actions, which its test binary does not link, and
      `event::SelectRow` has none; thread
      panel rows carry the send-state `Status` (`.row.<k>.send`). View
      tests: `a_listed_member_is_selected_by_key`
      (`view_tests/members.rs`),
      `thread_rows_and_entries_are_selected_by_key`
      (`view_tests/threads.rs`),
      `pinned_entries_and_event_rows_are_selected_by_key`
      (`view_tests/selects.rs`) and the space browser's expansion test
      (`view_tests/spaces.rs`). The GUI tier (`kyubi-e2e/tests/gui.rs`,
      `contract_with_view`) runs the contract with the thread panel, the
      thread list, the space browser, its leave question, the members
      view, the pinned-events list and the event panel open
      (`pins_and_the_event_panel` opens it), and on Windows presses a
      member row through the OS tree (`kyubi-ctl a11y press`). Built
      2026-12-13 (M6 task 11B), not yet run: the event panel's `selected` in the automation protocol (20), and its
      relative moves `event::SelectNextRow`, `SelectPrevRow`,
      `SelectOldestRow` and `SelectNewestRow`, which its exception line
      now names
      (`view_tests::focused::the_keys_move_the_selection_and_page_through_the_watch`).

      Done 2026-12-14 (M6 task 18A): in master's CI run 49284749689
      (3269dba1), both `test` jobs (ubuntu-26.04 and windows-2025)
      passed `kyubi-ui`'s view tests `a_listed_member_is_selected_by_key`,
      `thread_rows_and_entries_are_selected_by_key`,
      `pinned_entries_and_event_rows_are_selected_by_key`,
      `a_subspace_shown_in_place_draws_its_rows_one_level_deeper` (the
      space browser's, which dispatches `space_browser::Select` and
      `SelectLeaveRoom`) and
      `focused::the_keys_move_the_selection_and_page_through_the_watch`,
      and the drift test
      `every_kyubi_action_is_documented_buildable_and_reachable`; the
      `gui-linux` and `gui-windows` jobs passed
      `gui::two_accounts_send_read_and_pool_keys_in_their_own_panels`,
      which runs `contract_with_view` with each of the seven views open
      on every run, and on Windows `pressing_a_member_selects_it`. No
      test reads the thread rows' send-state `Status` (`.row.<k>.send`)
      by name; the done condition does not ask for one.

- [x] Write property sections for the decisions listed in
      [verification.md](docs/verification.md#decisions-without-a-section-yet),
      roughly 30 of them. Each needs its owning design document read
      first, then numbered properties written in its component's
      section. Written 2026-12-07 and off the list: timeline selection,
      the `VectorDiff` splices and the back-pagination trigger
      ([§36](docs/verification.md#36-timeline-list), TL-1 to TL-14;
      specified, with the selection's proofs open). Written 2026-12-07
      by the round-3 specifier run and off the list, each specified with
      proofs open: mention ranges and the order of `escape` (SL-6 to
      SL-11), theme contrast (component 37, where "account badge shapes"
      was closed without a specification, since the design has none),
      and the keymap conflict findings (KT-12 to KT-18); with them
      nothing of ui-and-keyboard.md's table is left on the list. Done
      when the list is empty.

      Done 2026-12-14 (M6 task 18A), read at 3269dba1: the list gives
      "none" for each of its three source documents
      (accounts-and-crypto.md, privacy-and-security.md and
      features-and-mscs.md, each since 2026-12-07), and its closing
      paragraph says nothing of ui-and-keyboard.md's table is on it since
      2026-12-07. The latest decisions to land, AT-20 to AT-23 and AT-32,
      went into component 17 on 2026-12-12 and 2026-12-13.

- [x] A custom event end to end: a T0 test that sends an unknown
      message-like type through `MatrixMockServer`, sees it admitted by
      the actor's filter and drawn by a test module's renderer, then
      with the module's flag off drawn by the fallback. The pieces are
      tested apart (`kyubi-matrix` `tests/filter.rs`, `kyubi-ui`
      `features::tests`). *Written, 2026-12-13 (M6 task 12A), not yet
      run locally (CI runs it):* `features::tests`'
      `a_custom_event_reaches_its_renderer_and_then_the_fallback` syncs
      a note of the test module's type (`org.example.kyubi_test.note`,
      compiled into `kyubi-ui`'s test binary only, so no default names a
      kyubi type on the wire, D23) through `MatrixMockServer` into a
      live timeline built under `filter::compose` with the claim set of
      the modules the gate resolves, flag on and off, converts the items
      with `rows::row`, and draws the rows in a window: the module's
      renderer with the flag on, the fallback from `body` with it off.
      The timeline is built in the test as the actor builds one, not
      through `Command::OpenTimeline`, since no actor-over-mock-server
      harness exists. Done when the T0 test passes.

      Done 2026-12-14 (M6 task 18A): master's CI run 49284749689
      (3269dba1) passed
      `features::tests::a_custom_event_reaches_its_renderer_and_then_the_fallback`
      in both `test` jobs (ubuntu-26.04 and windows-2025).

- [x] `kyubi-ctl fixture login`'s matches, for the verus-specifier (M6
      R7-A, 2026-12-07). `fixture_login` decides in the shell which
      listed account is the user's from an earlier login (the snapshot's
      account whose `id` is the recorded `acct-id` and whose state is
      not `removed`), and whether the new account syncs
      (`state == "syncing"`), over plain data (D15). Inputs: the
      snapshot's accounts (ref, `id`, state) and the recorded `acct-id`;
      wanted property: the answer is an account of that `id` in a state
      other than `removed`, or none, beside CT-6's `account_in_state`.
      Done when `kyubi_core::ctl` decides both and `fixture_login` asks
      it.

      Specified on 2026-12-12 by the verus-specifier (M6 task 1B),
      proved the same day by the verus-prover (M6 task 2A), and not yet
      asked: CT-13, `login_known`, and CT-14, `login_made`
      ([verification.md](docs/verification.md#35-kyubi-ctls-decisions)),
      in the frozen-spec commit "Freeze the spec of fixture login's
      matches (CT-13, CT-14)". Both take the snapshot's accounts as
      `LoginSeen` (`id` and state) and answer a place in the list; the
      ref is read from the snapshot at that place.

      Done by the verus-prover (plan task 2A, 2026-12-12): the bodies of
      `login_known` and `login_made` and the proofs of their four
      lemmas, against the frozen spec; the gate on `kyubi-core` has no
      error in `ctl`, and Verus rejected every planned mutant (ledger
      entry "kyubi-ctl's decisions (fixture login's matches)").

      Open for the shell (plan task 3C): `fixture_login` asks
      `login_known` once, of a snapshot read after the app settled, and
      `login_made` of every snapshot it polls after the request, with
      the number of accounts of the snapshot `login_known` was asked of,
      as "When `fixture login` asks" says there; its own comparisons go.

      Done by plan task 5T3 (2026-12-13), by neither Verus role
      ([D77](docs/architecture.md#decision-records)): the independent
      test in `kyubi-ctl`'s `tests/decisions.rs`, its expected values
      written from
      [testing-and-automation.md](docs/testing-and-automation.md#test-account-control),
      this item and the comparisons `fixture_login` makes today, and not
      from the specification functions:
      `ct13_a_second_login_finds_the_users_account_unless_removed`,
      every list of up to three accounts of two `acct-id`s and the
      states `removed`, `starting` and `syncing`, against the recorded
      id, the other id and no record, by a search of the standard
      library; and `ct14_the_login_is_made_when_the_new_account_syncs`,
      the same lists against every count from 0 to 4; each with cases by
      hand. Checked 2026-12-13 against the proved body and against the
      frozen spec's stub, in a scratch crate on `kyubi-core` alone: it
      passes on the one and fails on the other.

      Asked since 2026-12-14 (plan task 18D): `fixture_login` in
      `kyubi-ctl`'s `main.rs` asks `login_known` once, of the snapshot
      read after the app settled, with the `acct-id` recorded for the
      user in this root, and `login_made` of every snapshot it polls
      after the request, with that snapshot's number of accounts; each
      is given the snapshot's accounts in its order (`login_seen`), and
      the ref is read at the place answered. Its own comparisons are
      gone. Checked: `just quick` (clippy-root) and `cargo test -p
      kyubi-ctl` (39 passed, Windows 11 locally, `ct13_` and `ct14_`
      among them). Only the e2e tier and `just dev-run` run
      `fixture login` against an app: no in-process test reaches it.

- [x] The release-artifact check's local run (from "The automation
      endpoint and `kyubi-ctl`", now under Done). `just release-check`
      passes in CI on Linux and Windows (release-check.yml runs
      47748442497 and 48941235629) but has never run locally: it needs
      `cargo build --release -p kyubi`, which M6 did not build for want
      of disk
      ([testing-and-automation.md](docs/testing-and-automation.md#gating-dev-builds-only)).
      Done when it has run locally once with its result recorded, or
      testing-and-automation.md says the CI run stands for it.

      Tried 2026-12-14 (M6 task 17B) on Windows, from an empty target
      with 20 GB free, while two other agents built beside it. The
      graph check and its nine controls passed twice. The release build
      did not finish either time, and neither stop was in the code. The
      first run (all jobs, 03:13 to 03:41 UTC) failed for want of
      memory: rustc and cl.exe died with 0xC000012D (the commit limit)
      and 0xC0000409, and cl.exe reported a header that exists on disk
      as missing, while aws-lc-sys was compiling. The second
      (`CARGO_BUILD_JOBS=2`, resuming on the first's output, 03:43 to
      05:43 UTC) was still compiling when the agent's two-hour limit on
      a background command stopped it. The release target reached
      3.7 GB without a binary and was deleted, so the binary scan has
      still not run locally. A rerun can take
      its positive control from `just ctl-fetch` ("`just ctl-fetch`
      end to end", under Done since 2026-12-14)
      instead of a local automation build, as long as the sentinel is
      unchanged since the fetched commit. It needs the machine to
      itself, or at least no other build beside it.

      Ran 2026-12-14 on Windows (M6), from master e45d51b7 with no other
      build on the machine, 10:43 to 11:35 UTC, all jobs: `just
      release-check` exited 0. The graph check and its nine controls
      passed; `cargo build --release -p kyubi` finished (736 crates
      compiled, release target 4.4 GB, `kyubi.exe` 119 MB); "release
      binary lacks the sentinel" passed, and its positive control passed
      against the automation build `just ctl-fetch c08a4849` installed
      (ci.yml run 49254966064; the sentinel is unchanged since). The
      local release binary holds the building user's cargo home and
      checkout paths as panic locations: see "Build paths in a release
      binary" under Testing and automation.

- [x] `just ctl-fetch` end to end (from "CI as the gate before master",
      now under Done). `scripts/ctl-fetch.sh` was tested from a local
      directory only (`--from <dir>`, 2026-12-06); the download of
      `gui-windows`'s artifact `automation-windows-<sha>` from a CI run
      has not run
      ([CI-built binaries for live sessions](docs/testing-and-automation.md#ci-built-binaries-for-live-sessions)).
      Done when `just ctl-fetch <commit>` has downloaded a CI run's
      artifact, checked it against its sidecar and installed it, and
      `just e2e-up --fetched` and a launch ran from it, recorded in that
      section.

      Ran 2026-12-14 (M6 task 17B), on Windows: `just ctl-fetch
      88049232` downloaded `automation-windows-<sha>` from ci.yml run
      49199613632 (master `88049232`, a push, success) in about a
      minute, the binary's SHA-256 matched its `kyubi.build-id` sidecar,
      and the four files and `fetched` were installed in
      `target/kyubi-ctl/bin/dev/`. `just e2e-up --fetched` then started
      and seeded the harness with the fetched seeder (`default`, 4
      users, 10 rooms). The script and recipe need no change. The launch
      failed: `kyubi-ctl --fixture default launch`, with
      `--window minimized` and `background`, and the fetched `kyubi.exe`
      run directly on an empty root, each exit at once with "could not
      open the window: Creating DirectX renderer". The cause:
      gpui-pre-windows 0.3.14, built with `debug_assertions`, compiles
      its HLSL shaders at run time from
      `env!("CARGO_MANIFEST_DIR")/src/shaders.hlsl`
      (`src/directx_renderer.rs`, `build_shader_blob`), so the CI binary
      looks for the shader source under the runner's cargo registry
      path, which no other machine has. A diagnostic copy with that path
      rewritten byte for byte to the local cargo home ran until it was
      stopped after 15 seconds, where the unpatched binary exits at
      once. Every automation build has `debug_assertions` (the
      `kyubi-automation` compile guard; `automation-opt` too), so no CI
      automation build of Windows can open a window elsewhere, and the
      2026-12-06 `--from` test passed only because it installed a build
      made on the same machine. What remains is a change to ci.yml or
      the Cargo profiles, outside the script: for instance shaders
      compiled at build time for `gpui-pre-windows` alone (a per-package
      profile override, unchecked whether it reaches the build script,
      which compiles them only without `debug_assertions`), or a CI
      cargo home at a path the fetch can recreate. Neither is decided.

      Fixed in the profiles on 2026-12-14 (M6 task 17D,
      [D86](docs/architecture.md#decision-records), proposed): the root
      `Cargo.toml` builds `gpui-pre-windows` without debug assertions
      under `dev` and `automation-opt`. Cargo 1.100 applies a
      named-package override to the package's build script as well
      (`src/workspace/profiles.rs`, `merge_toml_overrides`), so the
      shaders are compiled with `fxc.exe` at build time and embedded.
      What remains is the done condition, from a CI run of that commit.

      Done 2026-12-14 (M6 17D), with D86's profile setting: commit
      bf38376e, pushed to `ci/t17d-shaders`, passed every job of ci.yml
      run 49238794224, `gui-windows` included. `just ctl-fetch bf38376e`
      downloaded `automation-windows-<sha>` from that run, matched the
      binary's SHA-256 to its sidecar and installed the files and
      `fetched` in `target/kyubi-ctl/bin/dev/`. The fetched `kyubi.exe`
      holds neither the string `shaders.hlsl` nor an import of
      `D3DCompileFromFile`, where run 49199613632's binary holds both.
      `just e2e-up --fetched` seeded the harness (`default`, 4 users, 10
      rooms), and the fetched `kyubi-ctl.exe --instance t17d --fixture
      default launch` started the app, which stayed up, answered
      `snapshot` and wrote a 1200x780 screenshot of its rendered window
      before `shutdown`. A local dev automation build of the same commit
      showed the same in its binary, opened its window on the `empty`
      fixture, and was deleted.

- [x] A live run of `kyubi-ctl peer verify` (from "The automation
      endpoint and `kyubi-ctl`", now under Done).
      `peer <role> verify <room> [<other role>]` (built 2026-12-07,
      through `kyubi_e2e_peer::verify`) has run only as library code
      inside the T1a test
      `e2ee::a_peer_user_asks_kyubi_to_verify_in_the_room_they_share`,
      never as `kyubi-ctl` against kyubi's verification panel
      ([kyubi-ctl.md](docs/implementation/kyubi-ctl.md)). Done when a
      live session or a gui-tier test has the peer verify with kyubi
      through the panel, and kyubi-ctl.md's row no longer says "untested
      live". Built 2026-12-13 (M6 14C): the gui-tier test
      `gui::verification_with_a_peer_user_runs_through_the_panels_named_actions`
      runs `kyubi-ctl peer peer-a verify chat` in the background against
      the panel. It passed on Linux in CI run 49183117027 (`gui-linux`,
      44 s). On Windows in the same run, the `kyubi-ctl` process died
      with "thread 'main' has overflowed its stack" once kyubi started
      SAS, and kyubi's flow went to `cancelled`. `peer` runs its call
      under `block_on` of a current-thread runtime on the main thread
      (`crates/kyubi-ctl/src/peer.rs`), whose stack is 1 MiB on Windows,
      and the verify path's future is the only one that overflows it
      (the other `peer` verbs pass in the Windows gui job). The test
      returns at once on Windows until that is fixed. Left: the overflow
      (for instance run the call on a thread with a larger stack, or box
      the verify future), the test's Windows gate, and kyubi-ctl.md's
      row. Done when the test passes in both gui jobs and the row no
      longer says "untested live". Done 2026-12-14 (M6 17A): `kyubi-ctl`
      runs each peer call's work on a thread of its own with an 8 MiB
      stack (`on_peer_thread` in `crates/kyubi-ctl/src/peer.rs`). What
      was seen: on Windows' 1 MiB main thread the debug build's
      `peer verify` died with a stack overflow once SAS started, and
      `peer send` into an encrypted room did too, right after the new
      `peer cross-sign` (CI run 49202663666, exit 0xC00000FD); on the 8
      MiB thread both passed. That matrix-sdk's futures on those paths
      are the deep part is inferred, not traced. 14C's Windows gate is
      gone. Two gui tests run `kyubi-ctl peer verify` against the panel:
      14C's, where the app asks, and
      `gui::with_the_verification_panel_a_peers_request_is_accepted_and_its_emoji_compared`,
      where the peer asks and the panel accepts. Both passed in CI run
      49207666917 on `gui-linux` (job 151379741204) and `gui-windows`
      (job 151379741140, and again on the job's rerun, 151385646503,
      which was needed for an unrelated known flake); the second also
      passed `gui-linux` in run 49202663666. kyubi-ctl.md's row no
      longer says "untested live".

- [x] The MSC4268 history tests wait 60 s for a decryption a to-device
      message can hold up (2026-12-13). CI run 49177882196
      (`ci/t14b-rebuild`, commit 9a67ce46), first attempt: the `e2e` job
      (151283526662) failed
      `e2ee::msc4268_failed_share_offers_retry_and_invite_without_history`
      at "the retried invite's history to decrypt", after its whole
      `STEP` (60 s); the rerun of the failed jobs (attempt 2, job
      151290045605) passed it in 24.1 s. The change under test carries
      rows' keys across a rebuilt timeline and leaves the rows and diffs
      the test reads unchanged. Likely cause, read from matrix-sdk
      0.20.0's source and not traced: the invitee imports the history's
      keys on joining only if the inviter's `m.room_key_bundle`
      to-device message has already come (`Client::finish_join_room`);
      otherwise `BundleReceiverTask` imports them when it comes
      (`encryption/tasks.rs`), and to-device events come with sliding
      sync's long poll, the delay `TO_DEVICE_STEP` (150 s) allows for
      elsewhere. Both MSC4268 tests in `kyubi-e2e/tests/e2ee.rs` wait
      only `STEP` for the history after the join. Done when those waits
      take `TO_DEVICE_STEP` with that reason (or a traced run shows
      another cause, fixed), and the test has passed repeated `e2e`
      jobs. Changed 2026-12-13 (M6 14C, "Give the MSC4268 tests' history
      waits the to-device time"): the reading holds in the locked source
      (`Client::finish_join_room` in `client/mod.rs` imports a bundle at
      the join only if one was received;
      `BundleReceiverTask::listen_task` accepts a late one). Both waits
      take `TO_DEVICE_STEP`, with that reason in a comment. Both tests
      passed in the `e2e` jobs of CI runs 49183117027 (the failure-path
      test in 23.2 s, the other in 12.8 s), 49186104737 and 49187757454
      (21.8 s and 11.6 s), all on `ci/t14c-e2ee`.

- [x] Q108's prototype: one composer draft shared between two panels'
      GPUI inputs without losing IME state
      ([Q108](docs/open-questions.md#settled-by-a-test-or-prototype)).
      There was no item for it until M6 15B, which built it on
      2026-12-14: `crates/kyubi-ui/tests/shared_draft.rs`, six GPUI
      tests of two gpui-base 0.11.0 textareas over one draft, driven
      through `EntityInputHandler` as an IME drives them. They passed on
      Linux and Windows in CI run 49196868310 (`just test` and the
      50-seed `just test-ui`). The answer is recorded in Q108 and
      ui-and-keyboard.md; building the shared draft is the open item
      under Workspace.

- [x] Q11 with Orca, now
      [Q131](docs/open-questions.md#settled-by-a-test-or-prototype): a
      Linux build of kyubi in a desktop session with Orca (the harness's
      WSLg session or a CI job), stepping the timeline with `j` and `k`
      and with Orca's flat review. VoiceOver is
      [Q127](docs/open-questions.md#settled-by-a-test-or-prototype).
      Done 2026-12-14 (M6 15B) in CI, nothing installed locally: the
      `orca-linux` workflow (`.github/scripts/orca-linux.sh`) runs Orca
      50.3 with its debug log over the automation build on the `rooms`
      scenario's `history` room, under Xvfb with openbox. Run
      49193519406: Orca spoke the newly selected row after each of 15
      `k`/`j` steps, judged by the script against the snapshot's
      selected row, and its flat review, driven through Orca's D-Bus
      remote controller, reached nothing below the window frame (the
      open item under Accessibility). Recorded in Q131 and Q11. The
      first run, 49192278924, ended `control-silent` because Orca does
      not flush its debug file; the script now opens it line-buffered.

- [x] A T1b instance of a seeded user after the first cannot send
      encrypted (2026-12-06). The first instance that logs a seeded user
      in (`kyubi-a`, `kyubi-b`) bootstraps its cross-signing identity
      and keeps the private keys in its own data root; every later
      instance on the same seed is a device that identity never signed,
      and `IdentityBasedStrategy` refuses to encrypt from it (the cause
      of the failure in Done below). The gui tier hides it by order: the
      key-pool test sorts first and is the only one that logs `kyubi-b`
      in. Seeding each kyubi user's identity with a recovery key in the
      fixture, and recovering in each instance's `fixture login`, would
      let tests log a seeded user in more than once; the owner chose
      this on 2026-12-06. Done when two gui tests that each log
      `kyubi-b` in and send encrypted pass in either order. Built
      2026-12-07 (M6 S6a): the seeder bootstraps `kyubi-a`'s and
      `kyubi-b`'s identities and sets up recovery from their seeding
      sessions (`Peer::enable_recovery`), and the fixture keeps the
      recovery keys; `kyubi-ctl fixture login` recovers each instance's
      device with the key through the new action
      `account_manager::Recover` (the actor's `Command::Recover`; the
      snapshot's account `recovery`, automation protocol 9) and answers
      only once it has recovered. The kyubi-ctl gui test now sends
      encrypted too, in the new seeded room `cellar` (`peer-b` alone;
      the test invites `kyubi-b`, as the key-pool test does with
      `vault`, so no other test's room list changes), and both gui tests
      that log `kyubi-b` in assert that

      `fixture login` recovered. The gui tier runs its tests in name
      order, so CI runs the kyubi-ctl test second, the order that
      failed before, and in that order both passed on Linux and Windows
      (master `d6af243`'s CI run 47752327392, 2026-12-07; `gui-linux` gates since). Left: the other
      order, which needs a run with the key-pool test alone after the
      kyubi-ctl test (`just e2e --tier gui` with a filter, or a live
      session). Built 2026-12-13 (M6 task 11C): the tier `gui-order`
      (`just e2e --tier gui-order`) seeds a server of its own and runs
      the kyubi-ctl test, then the key-pool test alone, as two nextest
      runs, and `gui-linux` runs it after the gui tier. The key-pool test
      now selects `general` by name: after the kyubi-ctl test `kyubi-b`'s
      pinned tab lists `cellar` too.

      Done 2026-12-13 (M6 task 11C). In ci.yml run 49146223911
      (`ci/t11c-t1b` at `3f2f6d16`; every job passed), `gui-linux` ran
      the gui tier in name order (`RAN tier=gui tests=4`, the key-pool
      test first) and then `gui-order`: `RAN tier=gui-order-ctl tests=1`
      with the kyubi-ctl test, then `RAN tier=gui-order-pool tests=1`
      with the key-pool test alone on the same server. Both tests log
      `kyubi-b` in and send encrypted, and passed in either order, again in run 49149509979 (`79030732`) with the key-pool test's pinned-tab check exact.

- [x] Secret copies on macOS and Linux
      ([privacy-and-security.md, Clipboard](docs/privacy-and-security.md#clipboard)).
      `kyubi_ui::secret_clipboard` marked a copy on Windows only (Q40,
      2026-12-07) and refused it elsewhere. Built 2026-12-13 (M6 task
      16A): `org.nspasteboard.ConcealedType` and `TransientType` on
      macOS (`secret_clipboard/macos.rs`), and
      `x-kde-passwordManagerHint` (`secret`) on X11 (`linux/x11.rs`) and
      on Wayland through `ext-data-control-v1` or
      `wlr-data-control-unstable-v1` (`linux/wayland.rs`), on the
      display GPUI is connected to. Done 2026-12-13: the read-back test
      (`secret_clipboard::readback_tests`, ignored by default, run by
      name in CI) passed on every platform at commit cb8f7866. Linux: ci
      run 49159951445's `test (ubuntu-26.04)` job, under Xvfb with
      `xclip` and under a headless sway with `wl-paste` (also run
      49157613729, job 151218833540). macOS: ci-macos run 49159952528,
      job 151226279660, with `osascript` and `pbpaste`. Each listed the
      marker types and the text from another program, read the text (and
      on Linux `secret`) back, saw the clear empty the clipboard, and
      saw a later copy by another program survive a clear. Not covered:
      sway offered both data-control protocols and the copy took `ext`,
      so the `wlr` fallback has not run; ci-macos's `lint` job (clippy)
      found no runner in any of three runs, so the macOS module has been
      compiled with warnings denied but not linted by clippy.
      Unconfirmed readings: that a manager polling macOS's change count
      never sees the text before the markers (written first); that
      destroying a Wayland source empties the selection on KDE's
      compositor, as on wlroots; and that GNOME's Mutter offers no
      data-control protocol, so a GNOME Wayland session refuses the
      copy.

- [x] The tor tier in CI (from "CI as the gate before master", now under
      Done). CI's `e2e` job skips the tor tier
      (`SKIPPED tier=tor reason=no-tor-runtime`):
      `e2e/harness/install-tor.sh` installs its pinned package on a
      Debian 13 runtime only, so the runner has no tor runtime the tier
      finds
      ([testing-and-automation.md](docs/testing-and-automation.md#commands-ci-and-the-pre-commit-gate)),
      and Tor changes run the tier locally on Windows. Install the
      runtime in the job, or record in testing-and-automation.md why the
      tier stays local. Done when the `e2e` job's log has
      `RAN tier=tor`, or the reason it has not is recorded there. Built
      2026-12-13 (M6 12C): `install-tor.sh` pins tor per distribution,
      adding Ubuntu 26.04's own build (`0.4.9.11-0ubuntu0.26.04.1`,
      `resolute-updates`) for CI's runners
      ([dependencies.md](docs/dependencies.md#harness-programs)); the
      `e2e` job caches `tor/`'s target, fails unless the mock, real,
      leak and tor tiers each print `RAN`, and uploads the harness's
      logs on a failure. Done 2026-12-13: CI run 49123342927
      (`ci/t8a12c`, the e2e job, tip f2310b89 carrying these commits)
      printed `RAN tier=tor tests=2` with both tests passed
      (`tor_account_logs_in_through_the_helper_via_an_exit`,
      `tor_account_logs_in_to_an_onion_homeserver`).

- [x] Continuous integration with the jobs and operating systems in
      [testing-and-automation.md](docs/testing-and-automation.md#commands-ci-and-the-pre-commit-gate)
      and [verification.md](docs/verification.md). Built (M0):
      `.github/workflows/ci.yml` (fmt, lint, test and deny, verify and
      erasure, with pinned actions and the Verus zip's SHA-256). First
      run (2026-12-02, on 281c3d8, once the owner added the GitHub
      remote): fmt and verify passed; lint, test and e2e failed, for
      four causes fixed in 2aad216 (clippy's `unnecessary_wraps` on
      Unix, the wire test's offline `cargo metadata`, `e2e.sh`'s count
      under coloured output, and rust-cache saving the Windows target
      directory); the macOS jobs were never acquired by a hosted runner
      (GitHub's internal error under macOS arm64 capacity limits). Later
      the same day the Linux lint job caught a rustdoc link to a
      Windows-only function (fixed in 17c0997), and the run on 17c0997
      passed everywhere except macOS, whose jobs were turned away again.
      The owner made the repository public (standard runners are then
      free) and moved macOS out of the per-push run: `ci.yml` runs on
      Linux and Windows and a newer push cancels an older run, and
      `ci-macos.yml` runs macOS lint and test nightly and by hand,
      opening or updating a `ci-macos` issue when the nightly run fails.
      Left: a first passing nightly macOS run; the Linux system packages
      in `.github/scripts/linux-deps.sh` checked against
      gpui-component's CI. Done when a run passes everywhere it is meant
      to. Closed 2026-12-07 (M6 R1-B), each run read with `gh run view`
      that day: ci.yml passed every job on Linux and Windows on master
      `d6af243` (run 47752327392), and the scheduled `ci-macos` run
      47749294372 on master `b6bf963` passed lint and test, the first
      passing nightly macOS run. `.github/scripts/linux-deps.sh` was
      checked against gpui-component v0.11.0's `script/install-linux.sh`
      (at `e97fe43`, the tag kyubi pins): its extra libraries serve what
      kyubi does not build (the webview, ALSA, OpenSSL; zstd-sys builds
      its own), so nothing was added, and the script's header records
      the comparison.

- [x] Desktop notifications: what is left. Built 2026-12-05
      ([D62](docs/architecture.md#decision-records)): each account's
      actor registers matrix-sdk's notification handler before its sync
      starts (`kyubi_matrix::account::notify`) and reports every event
      the push rules flag as plain facts (`AccountEvent::Notification`):
      the room's key, whether the room is encrypted (an unknown state
      counts as encrypted), whether the actions notify and highlight,
      the sender's name and the text, the event and the sender in a
      profile-wide interner (`ProfileIds`, one per profile from the
      account manager, never logged), the users of the profile's local
      accounts, the settings resolved for the (account, room) through
      the room-scope lookups (D54; a setting that cannot be read reports
      nothing, `account.notification_skipped`), and for a reply in a
      thread, while the threads module is active for the account, the
      room's `threads.notify` and the thread's subscription from the
      local store. `notifications.content`, `images`, `show_account` and
      `from_own_accounts` are registered in `kyubi-settings`. Each
      window's notifier (`kyubi-ui/src/workspace/notifier.rs`) asks
      `kyubi_core::notify::decide_notification`, posts a `Show`,
      replaces the event's notification on a `Merge` (one tag an event,
      named by interned numbers) and keeps the record, through GPUI's
      `show_system_notification`. `kyubi_ui::notify::init` sets the
      process's identity, routes an activated notification to its window
      as `notifications::Open` (also `space o n`, the latest), and
      clears kyubi's toast history on Windows on exit and after a
      settings write leaves `notifications.enabled` off. Tests:
      `kyubi-matrix`'s `notify::facts::` (mock server: a flagged
      message's facts, the settings from the route and none reported
      when one is unreadable, one profile numbering an event once for
      two accounts) and `kyubi-ui`'s `workspace::notifier::tests`
      against GPUI's recording platform (nothing posted for a muted
      account, an own-account sender, a thread reply `threads.notify`
      does not let through, notifications off or a quiet push rule; an
      event two accounts receive posted once and then merged naming
      both; no message text for an encrypted room at any level). Left:
      the backlog beyond the first sync. Nothing an account's first sync
      of a session delivers is reported since 2026-12-05: the task
      passes each flagged event and each state of the room list to the
      core's `NotifySession::step`
      ([verification.md §10](docs/verification.md#10-notification-decision),
      NT-10), tested by `kyubi-matrix`'s
      `notify::facts::nothing_from_the_first_sync_is_reported`. With
      sliding sync the room list fills over several responses, and an
      old event of a room that first arrives later was still reported.
      Built 2026-12-06 (run F8,
      [D65](docs/architecture.md#decision-records), NT-16): the session
      starts with the wall clock's time, the task passes each flagged
      event's `origin_server_ts`, and the core's step reports no event
      older than the start. Specified 2026-12-07
      ([D69](docs/architecture.md#decision-records), the answer to
      [Q153](docs/open-questions.md#for-the-user)): the step holds an
      event back only when it is more than five minutes older than the
      start (`spec_not_too_old`, `START_ALLOWANCE_MS`), in the
      frozen-spec commit "Freeze the spec of NT-16 for D69". The actor's
      call is unchanged, so the shell has nothing to do. Verus accepted
      the changed rule with its body and both lemmas as committed,
      without a hint, and the verus-prover's gate run of 2026-12-07
      confirmed `NotifySession::step`, `not_too_old`,
      `lemma_nt16_nothing_more_than_five_minutes_older` and
      `lemma_nt16_a_session_reports` (3,097 verified, 0 errors; its line
      is in the ledger entry "Notification decision (the session-start
      rule allows five minutes)"). Left for CI: the two tests changed
      with the rule have not run with matrix-sdk built
      (`notify::nt16_only_an_event_more_than_five_minutes_older_is_held_back`,
      which passed against the core alone in a scratch crate, and the
      mock-server test
      `notify::facts::an_event_more_than_five_minutes_older_than_the_session_is_not_reported`,
      which has not run at all). In `just e2e` the homeserver's clock is
      the WSL distribution's: where it runs more than five minutes
      behind Windows', a peer's fresh message is held back and the T1b
      step `notifications_withheld` fails. Not seen: measured once on
      2026-12-06, the two clocks were within a second of each other. A
      check of the two clocks before the gui tier would say so in place
      of a failed step; dropping a record when its notification is
      dismissed or expires: GPUI 0.3.14 reports neither (read again
      2026-12-05 in `gpui-pre-windows` 0.3.14's
      `system_notifications.rs`, which handles `Activated` alone), so
      records are kept for the window's life; what a
      `notifications.muted` that cannot be read means was decided in the
      shell (2026-12-06): the actor reports nothing for the event, as
      NT-12 does for the other settings, and the window counts the
      account as not muted in the badge total and says so in the status
      line. Both are the core's since 2026-12-06 (run F8, NT-20): the
      actor passes what the read gave to `muted_as_read` and the window
      to `muted_for_badge`, so a failed read never shows a notification
      and never hides a highlight; a timed "do not disturb"
      (`notifications::DoNotDisturb { minutes }`, configuration.md):
      whether it still holds at a given time is the core's `dnd_holds`
      since 2026-12-06 (run F8, NT-17). Built 2026-12-07 (M6 S6a): the
      action takes an optional `minutes`; without it, it toggles the
      untimed one as before (`space n d`), and with it it sets the
      session toggle of `notifications.enabled` for that long from now,
      replacing whatever was set. Its times are milliseconds on GPUI's
      executor clock (`BackgroundExecutor::now`, monotonic, and moved by
      tests), from an origin the process sets on first use; the
      process-wide `DndState` keeps what was set beside the session
      layer. `dnd_holds` is asked by the toggle (a timed one that would
      not hold even now, of no minutes, is refused), by the snapshot's
      `notifications.do_not_disturb`, and by a process-wide task that
      asks again every 10 s while a timed one is set and ends the
      session toggle once it no longer holds; the shell keeps no end
      time and computes no wait. Test: `kyubi-ui`'s
      `workspace::view_tests::a_timed_do_not_disturb_ends_by_itself`
      (four of five minutes in it holds; past them the core says it does
      not and the timer ends the toggle; no minutes refused; the untimed
      one holds a day later and ends when turned off). Left: an event
      that arrives in the last tick after the end (up to 10 s) is still
      silenced, because the actors read the session toggle, not
      `dnd_holds`; the status line says nothing when a timed one ends;
      and the T1b step below. Built 2026-12-05 (M6 S-wire4) is the
      untimed toggle: `notifications::DoNotDisturb` (`space n d`) sets
      the session toggle of `notifications.enabled` to off, which every
      context then reads, or ends it (`Store::session_toggle` tells
      which); the snapshot's `notifications.do_not_disturb` says whether
      it is on. The core's separate `do_not_disturb` input stays
      `false`. That it silences is read from the code, not tested: the
      actor's notify path asks the room-scope lookup for every event,
      and the store puts the session layer in every context's stack
      (`Store::stack`, read 2026-12-05). Left: a T1b step that turns it
      on, has a peer send, and sees `notifications.withheld` stay where
      it was; the taskbar badge: GPUI 0.3.14 has no badge or
      overlay-icon API (no match in the `gpui-pre` platform crates,
      2026-12-05). Built 2026-12-05 (M6 S-wire4): the window title shows
      the core's `badge_total` as `(N) Kyubi`, over each account's
      rooms' unread highlights (`RoomEntry::highlights`, the SDK's
      client-side `num_unread_mentions`), and the snapshot's
      `notifications.badge` gives it. Each account's sum over its rooms
      was a saturating sum in the shell (`notifier.rs`,
      `account_counts`); it is the core's `account_counts` since
      2026-12-06 (run F8, NT-18), with the proof that the total is the
      sum over every unmuted account's rooms. Test:
      `workspace::notifier::tests::the_title_shows_the_unmuted_highlights`.
      Left: hovering a total, or the account manager, breaking it down
      by account; whether the room list re-sends a room when only its
      counts change was inferred from matrix-sdk-ui, not tested;
      `ToastNotification.ExpiresOnReboot` stays unset (D62's recorded
      gap), and `notifications.images` has no path: `SystemNotification`
      has no image field; an invite (stripped state) is not reported,
      which is the core's NT-14 since 2026-12-05; whether an invite
      should notify is the owner's to say; the T1b tier seeing a
      notification's content through `kyubi-ctl`. Built 2026-12-06 (M6
      S5c): the notifier keeps the latest decided notification's title
      and body (the core's `posted_text`), posted or withheld, and the
      snapshot's `notifications.latest_title` and `latest_body` give
      them, redacted like row text; the T1b step
      `notifications_withheld` checks that the peer's reply notifies at
      the default `generic` level naming the account and not the text.
      Left: a step at the `sender` and `full` levels, and every
      notification rather than the latest; Built 2026-12-05 (M6 S-wire4,
      [D64](docs/architecture.md#decision-records), proposed): an
      automation session withholds every notification. `kyubi_ui::init`
      takes a `notify::Delivery`; `kyubi` passes `Withheld` exactly when
      the automation endpoint was admitted, so the process sets no
      identity (nothing is written under
      `HKCU\Software\Classes\AppUserModelId`), posts no toast and clears
      no history, while the notifier still asks the core and keeps its
      records. The snapshot's `notifications` gives the delivery and the
      counts posted and withheld. Tests: `kyubi-ui`'s
      `workspace::notifier::tests::an_automation_session_posts_nothing`
      (GPUI's recording platform sees nothing) and the T1b step
      `notifications_withheld` in `kyubi-e2e/tests/gui.rs` (a peer's
      reply counted as withheld, none posted). A registry entry an
      earlier automation session wrote stays until someone removes it.
      Which delivery a session chooses, and that a process which never
      chose one withholds, are the core's since 2026-12-06 (run F8,
      NT-19): `kyubi` asks `delivery_for` through
      `Delivery::for_session`, and `kyubi_ui::notify` asks `delivery_of`
      before every post. Built 2026-12-06 (M6 S5c,
      [D66](docs/architecture.md#decision-records)): an account's mute
      is the account-scope setting `notifications.muted`
      (`kyubi-settings`, default `false`). The actor asks for it with
      the other notification settings of each event's (account, room)
      and passes it to `settings_as_read`, so a muted account's events
      are silent (NT-1); the window reads it with each account's marker
      (`AccountModel::muted`) and passes it to `badge_total` (NT-5).
      Tests: `kyubi-matrix`'s
      `notify::facts::a_muted_account_posts_nothing` (mock server: the
      setting through the room-scope route to the facts and the core's
      `Silent(Muted)`; an unreadable or missing value reports nothing)
      and `kyubi-ui`'s
      `workspace::notifier::tests::a_muted_account_adds_nothing_to_the_badge`
      (an account's own layer mutes it alone, and the total leaves it
      out). Done when Q147 is answered (it is, 2026-12-06: D65, built),
      the badge and title show `badge_total`, and the T1b tier sees a
      notification. Closed 2026-12-07 (M6 R1-B), its condition met in CI
      on master `d6af243` (run 47752327392, read with `gh run view` that
      day):
      `workspace::notifier::tests::the_title_shows_the_unmuted_highlights`,
      `a_muted_account_adds_nothing_to_the_badge` and
      `an_automation_session_posts_nothing` passed on Linux and Windows,
      and the T1b step `notifications_withheld`, which
      `gui::two_accounts_send_read_and_pool_keys_in_their_own_panels`
      runs on every platform, passed in `gui-linux` and `gui-windows`.
      The two NT-16 tests left for CI
      (`notify::nt16_only_an_event_more_than_five_minutes_older_is_held_back`
      and
      `notify::facts::an_event_more_than_five_minutes_older_than_the_session_is_not_reported`)
      passed there on both too. What is left is the open item "Desktop
      notifications, what the closed item left".

- [x] `just quick` in the shared `target/quick` can answer one
      worktree's check from another worktree's build
      ([D72](docs/architecture.md#decision-records),
      [testing-and-automation.md](docs/testing-and-automation.md#what-an-agent-runs-before-committing)).
      Seen three times on 2026-12-07 by the verus-specifier's run, in a
      worktree beside another agent's, both building into the main
      checkout's `target/quick`. First, `just quick` passed on a commit
      whose `pub` constant clippy refuses (`unreachable_pub`): its
      clippy stage waited for the build directory's lock and then
      finished without a `Checking kyubi-core` line, and the lint showed
      at the next change of the crate. Second, a gate run that followed
      a clippy stage exited 0 and printed no `verification results` line
      while a lemma of the tree failed; with a core source touched right
      before the gate, the same tree gave the failure. Third, clippy
      stopped in `crates/kyubi-ctl/tests/ctl.rs`, which the change did
      not touch, on a field of `kyubi_automation_proto::AccountSnapshot`
      that this worktree's source does not have and the other worktree's
      does (E0063): the test was compiled against the other worktree's
      build of the crate. The cause is inferred from the third, not read
      in cargo's source: in one target directory cargo does not tell the
      two worktrees' crates apart, and takes a crate as fresh when the
      build there is newer than this worktree's files, whoever built it.
      Two runs in build directories of their own, with this worktree
      alone, agree with that: the gate run right after clippy, without a
      touch, verified and printed its result, and clippy over the whole
      root workspace passed where the shared directory had given E0063.
      A touch of a source right before a stage gets that crate built
      from this worktree and does nothing for the crates a change leaves
      alone. So a green `just quick` in a worktree is no evidence while
      another worktree builds into the same directory, and its gate can
      pass without verifying. CI is not affected. Intended outcome: each
      worktree's `just quick` reads only its own sources, for instance
      through a build directory per worktree (`KYUBI_QUICK_TARGET` names
      one today; a cold run was measured at 25 minutes and 3.2 GB), or
      the checks say when they were answered from a build they did not
      make. Done when two worktrees that differ in a crate only one of
      them changed each get their own result, with a test that shows it,
      and AGENTS.md and testing-and-automation.md say what was chosen.
      Shipped 2026-12-07 (M6 R1-B): each worktree's `just quick` builds
      into its own `target/quick`, which `scripts/quick-target.sh` names
      (`KYUBI_QUICK_TARGET` still overrides), and sweeps it first once a
      day; `just sweep` visits every worktree's `target/quick`. The test
      is `just quick-target-test` (`scripts/quick-target-test.sh`), run
      by CI's verify jobs on Linux and Windows: in a throwaway
      repository with two worktrees, one of which adds a clippy warning
      to the one crate, a shared directory gives the other worktree that
      warning (the control, which confirms the inferred cause above),
      and the resolver's directory per worktree gives each its own
      result. The owner answered
      [Q156](docs/open-questions.md#for-the-user) the same day: a
      directory per worktree, seeded. A new worktree's first
      `just quick` copies the main checkout's units of every crate that
      is not a workspace member and none of the members'
      (`scripts/quick-seed.py`); the test checks that a seeded directory
      keeps a dependency fresh and still reports each worktree's own
      warning. Run here on 2026-12-07: it passed; with the old resolver
      (the main checkout's `target/quick`) it failed, and with a seed
      that also copied the members' units it failed. Recorded, with the
      measurements, in AGENTS.md and
      [testing-and-automation.md](docs/testing-and-automation.md#one-target-directory-per-worktree).

- [x] Wire the send-as check into every send path. The timeline panel's
  sends are checked since 2026-12-05: `kyubi_core::send::send_check`
  ([verification.md §9](docs/verification.md#9-sending-account-checks),
  SA-4 to SA-8) is asked by the actor's `kyubi_matrix::account::send_as`
  for `Command::SendText`, `SendReply` and `React`, which carry the
  composer's or panel's `acct-id` (`SendAs`) and, for a reply or
  reaction, the (`acct-id`, room) of the panel its row was selected in
  (`Target`, kept with the reply target from when it is set). The actor
  passes its own `acct-id`, whether the SDK says the room is joined, the
  room-scope `composer.confirm_send` (registered in `kyubi-settings`,
  default `never`; an unreadable value refuses with
  `SendError::SettingUnread`, and an actor without a settings route uses
  the default) and whether it has let a confirmed send through this
  session. `send_text` and `act_on_row` take the `SendPermit` by value
  and are the only callers of `Timeline::send`, `send_reply` and
  `toggle_reaction`. `ConfirmSend` keeps the send in the panel behind a
  dialog naming the account (`send_as::Confirm`, `send_as::Cancel`,
  [ui-and-keyboard.md](docs/ui-and-keyboard.md#timeline)), and the draft
  stays until the message is queued. Tests: `kyubi-matrix`'s `send_as::`
  (mock server: another account, an unjoined room and both kinds of
  cross-context relation refused; `always` and `first-in-session` as
  SA-6 says; an unreadable setting refuses) and the T1a test
  `send_as::a_send_goes_only_as_its_own_account_and_after_the_confirmation`.
  Built 2026-12-05 as well: the thread panel's reply
  (`ThreadCommand::Send`) and the poll sends (`PollCommand::Create`,
  `Respond`, `End`) carry the panel's `acct-id` and, for a thread reply,
  a response or an end, the panel's context as the relation's; the actor
  asks the same check before handing them to the thread or poll path,
  whose senders take the `SendPermit` by value, and a send that reaches
  either path without one is refused (`ThreadError::NoPermit`,
  `PollError::NoPermit`). A thread panel keeps its draft until the reply
  is queued and asks for the confirmation as the timeline does
  (`ThreadPanel && send_confirming && !Input`,
  `kyubi.panel.thread.<p>.send_confirm`, the snapshot's `send_as` with
  `thread_reply`). `send_as::Cancel` keeps a waiting reply's target.
  Tests: `kyubi-matrix`'s `polls::poll_sends_take_the_send_as_permit`
  (another account and another context refused, no permit refused,
  nothing sent) and `threads::an_unknown_thread_is_refused` (a reply
  without a permit refused, one with a permit for a thread not open
  refused as `NotOpen`), with the e2e `polls` and `threads` tests
  carrying the new fields. Left:
  - a poll send that `composer.confirm_send` asks about: built
    2026-12-05 (M6 S-wire4). The polls module keeps the actor's answer;
    on `ConfirmSend` it hands the view host a `HeldSend`
    (`kyubi_feature_api::host::hold_send`, a new `ViewHost` method), and
    the timeline panel holds it behind the same dialog as its own sends
    (`PendingSend::Module`, snapshot `send_as` naming `poll`,
    `poll_response` or `poll_end`). `send_as::Confirm` has the module
    send it again carrying the confirmation for the panel's account;
    `send_as::Cancel` drops it. Test: `kyubi-feature-polls`'s
    `confirm::a_poll_send_waits_for_the_confirmation_and_goes_out_confirmed`
    (each poll action held in its panel, then sent once more with the
    confirmation and not held again). A send that fails after the
    confirmation is told in the status line ("Poll not sent: ...",
    `host::tell`, since 2026-12-06), tested 2026-12-07 (M6 R1-C) by
    `confirm::a_poll_send_that_fails_after_the_confirmation_is_told`;
  - edits are not built; when they are, they take a permit too (the open
    item "Message edits take the send-as permit" under Verified core);
  - a `kyubi-ui` view test of the confirmation dialogs (the draft kept,
    `send_as::Confirm` resending with the confirmation, `Cancel`
    dropping it and keeping a reply's target), for the timeline and the
    thread panel. The timeline's is built (2026-12-05, M6 S-wire4):
    `workspace::view_tests::the_send_as_dialog_holds_a_message_until_it_is_answered`
    runs a whole workspace on GPUI's test platform with a fake account
    whose actor asks before every send, and checks the dialog in the
    snapshot, `Confirm` sending again confirmed for the panel's account
    and `Cancel` sending nothing. Built 2026-12-07 (M6 R1-C):
    `workspace::view_tests::the_send_as_dialog_keeps_the_draft_and_the_reply_target`
    (a reply typed in the composer waits with its draft kept, `Cancel`
    keeps the draft and sets the target again, `Confirm` sends it
    confirmed and clears the draft; the same for a thread panel's reply
    behind its own dialog). Compiled under `just quick`; CI's test job
    is its first run.

  Done when no send reaches the SDK without a permit, with the thread
  and poll sends covered by a test like the timeline's, and a confirmed
  poll send possible.

- [x] The composer's slash commands
      ([Composer slash commands](docs/features-and-mscs.md#composer-slash-commands)).
      The `/name rest` split and the `//` escape are built and verified
      (2026-12-05): `kyubi_core::composer::split_draft` over the draft's
      bytes (SL-1 to SL-5). Built in the shell on 2026-12-05
      (`kyubi-ui`'s `workspace/slash.rs`): a timeline panel's composer
      asks it before it sends, sends an `Escaped` draft from its second
      byte, looks a `Command`'s name up among `Modules::commands`, and
      dispatches the action its `parse` returns from the composer, with
      the "not available in this room" hint for a module inactive for
      the panel's (account, room) and a refusal for an unknown or empty
      name or bad arguments; a dispatched command clears the draft, a
      refused one keeps it. Built 2026-12-07 (M6 R1-C): the thread
      panel's composer (`send_in_thread`) asks the same way, so a
      command runs on the thread panel's module handlers; and a queued
      message or thread reply clears an escaped draft too
      (`slash::sent_from`; the composer was compared with the text sent,
      `/x` for a `//x` draft, and so was never cleared). Evidence:
      `kyubi-ui`'s
      `workspace::view_tests::a_slash_command_runs_from_either_composer`
      (a test module's `/probe` dispatched from the timeline's and the
      thread panel's composer, reaching each panel's handler with its
      room and the view host's place; bad arguments, an unknown name and
      an inactive module refused with the draft kept; `//` drafts sent
      from their second byte and cleared) and `workspace::slash::tests`.
      Compiled under `just quick`; CI's test job is its first run.

- [x] The poll dialog's state in the automation snapshot, and a T1b step
      that drafts and sends a poll through `kyubi-ctl` (M6 S5c,
      2026-12-06). A timeline panel's snapshot gives its open poll
      dialog (`poll`: the question's length, the answers' count, hidden
      results and the selections allowed), and the T1b step
      `poll_dialog` opens it with `polls::Create` and no question
      through the real module, types the question and two answers
      through the dialog's actions, sends it, and sees the dialog close
      and the account's own poll row arrive. The module's handler and
      the dialog now meet in a test, beside the view test's stand-in.
      The same commit puts a failed row's reason (`failure`) and the
      pinned mark (`pinned`) in the protocol's row.

- [x] The encrypted poll round
      ([Q48](docs/open-questions.md#settled-by-a-test-or-prototype); M6
      S5c, 2026-12-06). Why the peer's poll start never decrypted for
      kyubi: kyubi receives under `CrossSignedOrLegacy` and shares under
      `IdentityBasedStrategy` (MSC4153, accounts-and-crypto.md), and the
      fresh test peer had no cross-signing identity, so its device was
      an `UnsignedDevice` on a session that is not legacy (refused,
      matrix-sdk-crypto 0.20.0 `check_sender_trust_requirement`) and
      kyubi withheld its own room keys from it (`Unverified`). The test
      setup was fixed, not kyubi's trust policy: the peer bootstraps
      cross-signing, and kyubi is a user the round registers, whose
      login bootstraps its own identity. `polls.rs`'s round runs in a
      plain and an encrypted room (`RoomKind`); in the encrypted one
      kyubi first sends a text the peer decrypts, then the round votes,
      ends and creates a poll, and the poll row's source is encrypted
      while its JSON is the poll start itself. Evidence: the T1a tests
      `polls::a_poll_is_tallied_voted_on_and_ended` and
      `polls::an_encrypted_poll_is_tallied_voted_on_and_ended`, passed
      on 2026-12-06 against the live harness; Q48 is answered in
      open-questions.md.

- [x] A poll vote or end from a thread panel that
      `composer.confirm_send` asks about is held, not dropped (M6 S5c,
      2026-12-06). The view host's `hold_module_send` takes a thread
      panel as well as a timeline panel: the thread panel's own
      confirmation (`send_as::Confirm`, `send_as::Cancel`, its
      `AlertDialog` `kyubi.panel.thread.<p>.send_confirm`) holds the
      module's `HeldSend` beside its own reply, `send_as::Confirm` has
      the module send it again confirmed, and the snapshot's `send_as`
      names the module's kind (`poll_response`, `poll_end`). Evidence:
      `kyubi-ui`'s
      `workspace::view_tests::a_thread_panel_holds_a_modules_send_until_it_is_answered`
      (held, confirmed once and sent again; held again and cancelled,
      not sent).

- [x] An encrypted send failed after another session left devices behind
      (T1b, 2026-12-06; found in M6 S5b, explained in S5c). The cause is
      not a device left logged in but the identity the earlier session
      made: the kyubi-ctl T1b test's instance was the first to log
      `kyubi-b` in, so it bootstrapped `kyubi-b`'s cross-signing
      identity and kept its private keys, and the key-pool test's
      instance was a second device that identity never signed. Under
      `IdentityBasedStrategy` (`encryption.send_to`'s default)
      matrix-sdk 0.20.0 refuses to encrypt from such a device
      (`SessionRecipientCollectionError::SendingFromUnverifiedDevice`,
      which the send queue reports as
      `QueueWedgeError::CrossVerificationRequired`), whether or not the
      first device logged out. accounts-and-crypto.md (Cross-signing
      bootstrap) already gives the product answer: the account shows its
      device unverified until it is verified, recovered or reset. Kyubi
      now says why the row was not sent: `SendState::Failed` carries a
      `SendFailure` (`kyubi-matrix`'s `rows.rs`, from the SDK's
      `QueueWedgeError`), and the row's label reads "not sent: this
      device is not verified: verify it with another device or the
      recovery key". Evidence: the T1a test
      `e2ee::a_second_device_that_is_not_verified_says_why_its_send_fails`
      (a fresh user logged in twice; the second device is reported
      unverified and its encrypted send fails with
      `SendFailure::UnverifiedDevice` while the first device's sends),
      passed on 2026-12-06 against the live harness. What is left for
      the harness is the open item "A T1b instance of a seeded user
      after the first cannot send encrypted".

- [x] The polls module's first-release items (M6 S5a, 2026-12-06): the
      create dialog, key bindings for `polls::Vote` and `polls::End`,
      voting for more than one answer, a poll row's accessible label and
      poll rows in thread timelines. Built: `parse_start` and
      `core_inputs` moved to `kyubi_matrix::account::poll_start`, and
      the actor's `Respond` takes the toggled answer (`AnswerRef`, by ID
      or by number), reads the account's counted answers from the core's
      `tally` over the relations it holds and sends the core's
      `next_ballot` (refused as `NotLoaded` until the poll's back-fill
      has ended, and as `Ballot(..)` where the core sends nothing);
      `polls::Vote` and `polls::End` take an optional row and act on the
      panel's selection, in a thread panel on its thread
      (`kyubi_feature_api::host::PanelPlace` through the view host's new
      `place`), with bindings `space v 1` to `space v 9` and `space v e`
      in `(Timeline || ThreadPanel) && !Input`; a refusal is told in the
      status line (`host::tell`); the renderer's vote button toggles
      ("Take back your vote for …"); a renderer may give its row's label
      (`RendererRegistry::register_labelled`), and the polls module
      gives `PollView::label`; thread timelines attach poll relations
      and a thread panel draws module rows as the timeline does; and the
      palette's "Create poll" opens the poll dialog
      (`HostRequest::OpenPollDialog`,
      `kyubi-ui/src/workspace/poll_dialog.rs`), which asks
      `check_poll_draft` before it dispatches `polls::Create` with the
      draft. Evidence: `kyubi-matrix`'s
      `polls::a_toggle_sends_the_cores_next_ballot`,
      `one_selection_is_replaced`, `a_refused_toggle_sends_nothing` and
      `a_vote_waits_for_the_relations` (mock server);
      `kyubi-feature-polls`'
      `confirm::actions_without_a_row_act_on_the_selection` and
      `view::the_row_label_is_the_polls`; `kyubi-ui`'s
      `workspace::view_tests::the_poll_dialog_drafts_and_sends_a_poll`;
      the T1a tests `polls::a_poll_is_tallied_voted_on_and_ended` (now
      voting for both answers of a poll of two selections) and
      `polls::a_poll_in_a_thread_is_tallied_and_takes_a_vote`, both run
      on 2026-12-06 against a live tuwunel (`just e2e-up`). What is
      left, the encrypted round among it, is the open item "The polls
      module, what is left after 2026-12-06".

- [x] The test layers in
      [testing-and-automation.md](docs/testing-and-automation.md) as
      `just` recipes (M6, 2026-12-06). Each layer runs from one command:
      unit, property and integration tests and the pinned log event
      names in `just test`; the GPUI view tests in `kyubi-ui` and the
      feature crates in `just test` and alone in `just test-ui`; insta
      snapshot tests (the generated settings schemas, `formatted_body`
      rendering, the automation protocol's schema) checked by
      `just test` through
      `cargo insta test --check --unreferenced=reject`, with
      `just snapshots` for review; and `just fuzz` for the `fuzz/`
      workspace's `matrix_uri`, `formatted_body` and `socks_feed`
      targets, each run for 60 seconds on Windows on 2026-12-06 with no
      finding
      ([Q94](docs/open-questions.md#settled-by-a-test-or-prototype)
      answered). Fuzzing stays out of `just check`, in its own recipe
      and `.github/workflows/fuzz.yml`. What the layers still lack is
      open under Testing and automation.

- [x] A fuzz target on `kyubi_socks::handshake::Handshake::feed` (M6,
      2026-12-06;
      [verification.md](docs/verification.md#property-tests-in-the-shell)).
      `fuzz/fuzz_targets/socks_feed.rs` drives it as the helper's bridge
      does, seeded with the four handshakes reqwest recorded, and
      asserts SX-8's bounds and that no handshake connects without the
      registered credentials. Its first run (60 seconds, 17,131 inputs,
      Windows) found nothing.

- [x] EG-6 and SR-15 tightened for D48 (no calls on `proxy` accounts,
      from [Q19](docs/open-questions.md#for-the-user); M6, 2026-12-05).
      `kyubi-core::egress::route` gives a `proxy` account no UDP permit
      at all (`proxy_udp` denies every UDP request, and `bypasses_proxy`
      is set only for a request the operating system carries out), and
      `kyubi-core::settings::derived_policy` pins `features.calls =
      false` for `proxy` as for `tor` and `tor-external`. Both verify
      under `just verify` (ledger entry "Network decisions and the
      settings resolver (D48)"). Shell: no caller asked for a `proxy`
      UDP permit; `kyubi-settings`' `tests/resolve.rs` gained
      `derived_policy_keeps_calls_off_behind_a_proxy`.

- [x] The next unread thread and the thread tab in `kyubi-core` (M6,
      2026-12-04). `kyubi-core::thread_rules::next_unread` (TH-13)
      answers which thread `threads::NextUnread` and `PrevUnread` go to:
      the nearest in that direction, wrapping, whose mark is `Unread` or
      `Mention`, never the selected one, and none when no other thread
      has such a mark. `kyubi-core::layout::Layout::open_thread_tab`
      (LT-43, [D60](docs/architecture.md#decision-records)) opens a
      thread as a tab of its timeline's own group, in place of the
      timeline's earlier thread tab. Both verified under `just verify`
      (ledger entry "Thread rules (the next unread thread) and the
      layout's thread tab"). Wired: the thread list's `n` and `shift-n`,
      and `threads.open_in = "tab"` with the new setting
      `threads.tab_replaces`. What is left is under "Threads: the rest
      of the module".

- [x] The gate glue and the M6 C9 shell decisions moved into
      `kyubi-core` (M6, 2026-12-04; D15, D18). Nine small decisions that
      `kyubi-ui/src/features.rs` and the account actor made over plain
      data are core functions now, each with its property in
      [verification.md](docs/verification.md): in `kyubi-core::gate`
      (GT-8 to GT-13) `flag_value` (a flag that is not read as `true` is
      off, for the account's flags and a room's), `room_ready` (a room
      is evaluated once its server facts, room facts and room settings
      have all arrived), `SettingsMemo` (a room watch asks the settings
      store after every change of the room's inputs or the settings
      generation, and never twice for the same), `gate_change` (services
      start and stop with the account-level resolution, and
      `on_gate_changed` hears of every change), `ready_step` (`on_ready`
      runs once) and `refresh_due` (the server facts are read again when
      sync recovers); in `kyubi-core::renderer` `unsupported_events`
      (RN-11: the room's `timeline.unsupported_events` when it was read,
      else the account's); in `kyubi-core::timeline`
      `refills_first_screen` (EF-10: the first screen is filled again
      exactly after a batch with a clear or a reset). All verified
      (ledger entry "Gate wiring, the room's unsupported-events setting
      and the timeline refill"). The shell calls each:
      `FeatureState::{resolve_account, resolve_room, maybe_ready,
      unsupported_events}`, `flags_for` and `room_flags` in `kyubi-ui`,
      and `resets_list`, the sync-state task and
      `SettingsWatch::resolve` in `kyubi-matrix`. One behaviour changed:
      a module without services is no longer sent `StopServices` when it
      stops being active (it had nothing to stop). Evidence: `just
      verify`; `kyubi-ui`'s `features::tests`
      (`unsupported_events_follow_the_rooms_value`,
      `only_a_flag_read_as_true_is_on`,
      `flag_gate_palette_and_services`); `kyubi-matrix`'s
      `a_limited_sync_resets_the_list_and_a_refill_restores_it`.

- [x] Rewrite verification.md §14 for the navigator
      ([D38](docs/architecture.md#decision-records), 2026-12-01; M6,
      2026-12-04). Section 14 states the navigator's properties over one
      account's lists, and `kyubi-core::room_list` proves them: the tab
      order (RL-10), the pinned tab's and a space tab's rooms (RL-11,
      RL-12), a tab's entries (RL-13), the tab kept when the account's
      spaces change (RL-14), and the space-edit offer with its
      `SpaceEditPermit` (RL-7, RL-15). RL-2, RL-4, RL-5 and RL-9 are
      withdrawn as superseded by D38, and RL-1, RL-3 and RL-6 wait for
      the proposed all-accounts view. Evidence: the ledger entry "Room
      list" and the tests `room_list::` in `kyubi-matrix`. The shell's
      calls are the item "The navigator's lists from the core", done
      since 2026-12-13, and whether invited rooms are listed is
      [Q137](docs/open-questions.md#for-the-user).

- [x] Room-scope settings lookups through the account actor (M6,
      2026-12-04; [D54](docs/architecture.md#decision-records), Q128;
      also closes the feature-module item "Room-scope module settings").
      A room watch names every module flag and
      `timeline.unsupported_events`; the actor reads the room's ID,
      condition facts and space edges from its client
      (`kyubi_matrix::account::room_settings`), sends them on the lookup
      route the `kyubi` binary serves on the window's thread
      (`Settings::room_values`, through the store and the core's
      resolver), and reports the values by `RoomKey`
      (`AccountEvent::RoomSettings`) when the watch starts, when the
      room's inputs change, and after `RefreshRoomSettings`, which a
      settings write sends. `kyubi-ui` evaluates a room only once its
      facts and its settings both arrived. No room ID reaches
      `kyubi-ui`. Evidence: `kyubi-ui`
      `features::tests::a_rooms_own_flag_value_takes_effect` and
      `unsupported_events_follow_the_rooms_value`; `kyubi-settings`
      `room_values_take_the_rooms_own_table`; the T1a
      `room_settings::a_rooms_own_flag_value_comes_back_by_room_key`,
      where the real actor and a real store answer one room's own table.
      Not measured: reading the space graph walks every joined space on
      each sync that touches a room, for each watched room; expected to
      be cheap at the first release's sizes.

- [x] The automation endpoint "lost its pipe" after a timed-out
      `kyubi-ctl wait text` (Windows, found and investigated
      2026-12-04). The calls that answered `NoInstance` with "the
      system cannot find the path specified" never reached the pipe: os
      error 3 is kyubi-ctl's `read_dir` of `<root>/automation` failing.
      A pipe with no instance answers os error 2, and a `NoInstance`
      from the pipe deletes the discovery file, which survived. The
      calls named another root than the one `launch` used: another
      `--fixture` or `--instance`, a relative `--data-root` from another
      directory, or a `kyubi-ctl` built in another worktree. The
      session's commands were not kept, so which of these is not known.
      Shipped: a call on a root where nothing was launched says so and
      lists the roots beside it that have a discovery file (`kyubi-ctl`
      `ctl::a_root_never_launched_names_the_roots_that_were`); the
      endpoint's accept loop is a function of its own that pauses after
      a failed accept instead of spinning, tested with clients that
      leave early, one of them abandoning a request mid-answer
      (`kyubi-automation`
      `endpoint_tests::clients_that_leave_early_leave_the_endpoint_answering`;
      it passes on the old loop too, so it guards against a regression
      and reproduces nothing); and the T1b test checks that a `wait
      text` that times out is followed by a `wait idle` that answers
      (`gui.rs`).

- [x] An open timeline lost its earlier rows after a burst of events
      (found by the polls T1a test, 2026-12-04, when the poll row went
      and two rows were left). matrix-sdk 0.20.0's event cache keeps
      only a room's last chunk after a limited sync with a gap
      (`shrink_to_last_reloaded_chunk`), the live timeline is reset to
      that chunk, and the actor paginated only when it opened a
      timeline. The forwarding task now fills the first screen again
      (`FIRST_SCREEN` events back) whenever a batch of the SDK's diffs
      resets the list (`resets_list`), logged as
      `account.timeline_refilled`. Evidence: `kyubi-matrix`
      `timeline::a_limited_sync_resets_the_list_and_a_refill_restores_it`
      reproduces the shrink on `MatrixMockServer` as a reset and shows
      the refill bringing the rows back without resetting the list
      again.

- [x] Q11 with NVDA (M6, 2026-12-03). NVDA 2026.3.2 announced every row
      `j` and `k` selected, sender then text, and the OS tree held only
      the rows inside the list's overdraw (50 of 92 loaded), so NVDA's
      own navigation reaches only those. Evidence: the Q11 entry in
      [open-questions.md](docs/open-questions.md#settled-by-a-test-or-prototype).

- [x] Q89 (M6, 2026-12-03): `a11y-linux.yml` printed
      `Q89-RESULT populated`, and the a11y tier passed on Linux (run
      47195747630 on db2f80c) after the window was launched shown and
      the endpoint's socket path made to fit `sun_path` (99fcb87).
      Recorded in
      [open-questions.md](docs/open-questions.md#settled-by-a-test-or-prototype).

- [x] The polls module (M6, 2026-12-03; MSC3381;
      [features-and-mscs.md](docs/features-and-mscs.md#limits-of-the-module-path)).
      `kyubi-feature-polls` declares the gate (client-only, `Accepted`,
      homeserver only), `features.polls` on by default (D49), the start
      under both names as an item with renderers for the SDK's poll
      content and the stable `m.poll.start`, and responses and ends as
      aggregations; it converts a row into `kyubi_core::poll`'s inputs
      and draws the core's `tally`, `may_end` and `results_visible` with
      the widget kit, with `polls::Vote`, `polls::End` and
      `polls::Create` as named actions that send the names
      `identifier_use` chooses. The account actor
      (`kyubi_matrix::account::polls`) keeps every poll's related events
      for rooms the module's hook marks active: back-filled from
      `/relations`, added from sync, redactions dropped, each end's
      `can_redact` from the power levels and re-published when they
      change; it refuses an end the core's `may_end` refuses. Evidence:
      the module's tests (conversion, the MSC3381 cases, gate across
      tiers and policies, registration, hook, a property test against
      ruma's `compile_unstable_poll_results`), the actor's
      `MatrixMockServer` tests (`crates/kyubi-matrix/tests/polls.rs`),
      and the T1a test `polls::a_poll_is_tallied_voted_on_and_ended`
      against tuwunel. What is left is in the open polls items above.

- [x] The feature modules' verified decisions, wired (M6, 2026-12-03;
      [features-and-mscs.md](docs/features-and-mscs.md#the-featuremodule-trait)).
      Startup: `kyubi` runs `Modules::check` before the window opens,
      which passes module IDs, item and aggregation event-type names
      with their kinds, action names and renderer keys to the core's
      `check_registry` and carries out `outcome` (RG-1 to RG-8): a
      refusal names every clash and stops `kyubi`; a release build's
      first-wins drops the later registrations, a duplicate module
      whole, and logs `features.duplicate`. Timeline filter: the UI
      computes each open timeline's claim set (`Modules::claim_set`,
      EF-1 to EF-9) and sends it in `OpenTimeline`; the actor builds
      `default_event_filter || admits` around it
      (`kyubi_matrix::account::filter`) and rebuilds the timeline, with
      new row keys, when a gate change alters the room's active modules;
      a room no timeline panel shows is unwatched and forgotten.
      Renderers: `TimelineRow` carries the event's source (original and
      latest-edit JSON, encryption, shield) and what the fallback reads;
      `kyubi_feature_api::dispatch` asks `renderer_key`, `render_with`
      (again after a parse failure) and `fallback_row` (RN-1 to RN-9);
      the timeline draws the chosen renderer with the widget kit
      (`kyubi-ui/src/widgets.rs`) or the fallback's row, under the new
      setting `timeline.unsupported_events`. View source (`g s`, `g c`)
      shows and copies a selected row's source. Module key fragments are
      bound whatever the flag, so a flag change needs no rebinding, and
      which-key lists only available actions. An account's settings
      editor marks a closed module's settings "inactive here". Evidence:
      `kyubi-feature-api` `tests/it/registry.rs` (clean, debug refusal,
      first-wins, a module dropped whole, a renderer clash refused in
      every build); `kyubi-matrix` `tests/filter.rs` (the deny table
      pinned to ruma-events 0.36.0's message-like types and the locked
      version, facts, the three terms, fallback extraction); `kyubi-ui`
      `features::tests` (claim set by gate, the test module's renderer
      chosen through the core and its row falling back with the flag
      off, a parse failure's note, drawing in a window, the reopen and
      unwatch). What is left is in the open items above.

- [x] The key-pool coordinator's row bookkeeping into the core (M5,
      2026-12-03; [D15](docs/architecture.md#decision-records),
      [accounts-and-crypto.md](docs/accounts-and-crypto.md#the-local-key-pool)).
      The verus-prover wrote KS-37 to KS-40 (ledger entry "Key-pool
      policy (the coordinator's bookkeeping)"), and
      `kyubi_matrix::key_pool` now calls them in place of its own
      versions. Each member keeps an `ActorRecord`, fed `SeatTaken` in
      `attach`, `TokenRejected` in `token_rejected` and `Stopped` in
      `Seat::leave`; its `state()` builds the `PoolMember`, and the pool
      carries out the step's orders in field order, keeping the rows
      `rows_kept_at_stop` names over every row it took (KS-39, KS-40).
      `set_enabled` asks `pool_switch` with the profile's last read, and
      on `TurnedOn` asks again the rows `turned_on_targets` names
      (KS-38); `retry_profile` is gone. `ask_row` runs a `RowAsk`,
      recording each answer and taking the next step under one lock
      (KS-37). `Forward::report` reports every undecryptable row and the
      asker converts one without a Megolm session, or one the event
      cache does not hold as undecryptable, to `UtdReason::Other` before
      `pool_eligible`. The actor now stops sync, then stops and awaits
      its session task, then aborts and awaits its other tasks, before
      `Seat::leave`: before, a token rejection reported while sync
      stopped was noted after the stop and the account's next actor
      started as `TokenRejected`, and the asker could add a row after
      its requester left. Evidence: four unit tests in
      `kyubi-matrix/src/key_pool.rs` (a rejection before the seat kept
      until the stop, a stopped requester losing exactly its own rows, a
      rejected token reverting a row, turning the pool on); `just check`
      exit 0; a full `just e2e` on 2026-12-03 exited 0 with
      `RAN tier=real tests=15` (the three key-pool tests, the MSC4268
      and SAS tests among them), `RAN tier=gui tests=1`
      (`two_accounts_send_read_and_pool_keys_in_their_own_panels`), and
      the mock, leak and tor tiers.

- [x] The key pool's remaining shell choices, into the core (M5,
      2026-12-02; [D15](docs/architecture.md#decision-records),
      [accounts-and-crypto.md](docs/accounts-and-crypto.md#the-local-key-pool)).
      The verus-prover wrote the coordinator's seven choices as KS-30 to
      KS-36 (ledger entry "Key-pool policy (the coordinator's
      decisions)"), and the shell now calls them in place of its own
      versions. `kyubi_matrix::key_pool`: the asker keeps a `SeenRows`
      (KS-30); each profile's setting is stored as an `EnabledRead` and
      read through `pool_enabled` (KS-34), and turning it on asks every
      pending row of the profile again of all its candidates; every
      entry is `PoolMember::new` of `Running`, `TokenRejected` or
      `Stopped` (KS-36); each row keeps its `PoolResult` and whether the
      account's own client still holds it as undecryptable, and
      `row_pending` decides which rows wait (KS-33); `keeps_result`
      decides which results stay (KS-32); `retry_all` names the rows a
      starting candidate, or one whose key stream lagged, is asked for
      (KS-31). The account actor tells the pool of an own decryption and
      of a rejected token, and `rows::row` and `act_on_row` take
      `row_standing` and `row_provenance` with the item's state at call
      time. `kyubi-ui` passes `EnabledRead::Value` or `Failed`, filters
      the selection with `selectable` (KS-35; ui-and-keyboard.md now
      says membership and state rows are skipped too), and asks
      `row_provenance` before `needs_confirmation`. Evidence: a full
      `just e2e` on 2026-12-02 exited 0 with `RAN tier=real tests=15`,
      the three key-pool tests, the MSC4268 and SAS tests and
      `invite_into_an_unknown_room_keeps_nothing` among them, and
      `RAN tier=gui tests=1`
      (`two_accounts_send_read_and_pool_keys_in_their_own_panels`, badge
      and confirmation). No test drives a rejected token or an own
      decryption after a pooled one; those paths rest on reading.

- [x] Verification steps and invites through the core (M5, 2026-12-02;
      [Verification](docs/accounts-and-crypto.md#verification),
      [When the history share fails](docs/accounts-and-crypto.md#when-the-history-share-fails-q70)).
      Shipped: the account actor asks the verified
      `kyubi_core::key_verification` (`flow_step`, then `permits`; KV-1
      to KV-8) before `AcceptVerification`, `StartSas`, `AcceptSas`,
      `ConfirmSas` and `CancelVerification`, and answers a refused
      command with `CryptoError::NotAllowed` without calling the SDK.
      `RequestVerification` makes a new flow, so it has no step to ask.
      The actor also keeps `kyubi_core::invite`'s `PendingInvites` in
      place of its own map of failed invites, and carries out what
      `step` answers (IV-1 to IV-10): one `Outcome` for each `Send`,
      also when the room or the user is no longer known, and the new
      `CryptoError::OutOfInviteKeys` for `OutOfKeys`. Evidence: the T1a
      tests in `crates/kyubi-e2e/tests/e2ee.rs`.
      `sas_verification_between_a_peer_device_and_kyubi_ends_trusted`
      checks the refusals at `Requested`, `SasStarted` and `SasDone`.
      `msc4268_failed_share_offers_retry_and_invite_without_history`
      checks that a sent invite and a key never issued are unknown.
      `just e2e --tier real` on 2026-12-02 gave
      `RAN tier=real tests=14`. A first run had failed one test,
      `a_second_device_recovers_and_reads_old_messages_from_the_backup`,
      which timed out on an ordinary message send while every test of
      the run took about twice its usual time; the rerun passed all 14.
      The refusal tests run only in the real tier, not under
      `just check`. Left elsewhere: the panel that asks `allowed`
      (Encryption in the UI, above) and the own-accounts check before a
      request.

- [x] The local key pool between accounts of one profile (M5,
      2026-12-02; [D46](docs/architecture.md#decision-records),
      [accounts-and-crypto.md](docs/accounts-and-crypto.md#the-local-key-pool)).
      Shipped: the coordinator `kyubi_matrix::key_pool`, which carries
      out the verified policy (`pool_eligible`, `candidates`, `permit`,
      `show_pooled`, `needs_confirmation`, `retry_targets`; KS-17 to
      KS-29), with `decrypt_for` the one caller of `Room::decrypt_event`
      (clippy.toml, the inventory test's sanctioned sites); timeline
      rows with `RowContent::Undecryptable` and their pool mark, re-sent
      by the one task that forwards each open timeline; the actor's
      `SendReply` and `React`, which refuse an unconfirmed action on a
      pooled row; `ClientSpec::receive_from`, and the backup strategy
      taken from the core's `download_plan`; in `kyubi-ui`, the
      shared-key badge, the trust notice, row selection, and reply,
      quote and react with the confirmation (`timeline::Reply`, `Quote`,
      `React`, `pooled_row::Continue`, `OpenInDecrypter`, `Cancel`), all
      in the semantic snapshot; `key_pool.enabled` registered, resolved
      per profile and passed to the pool; the withdrawn `key_share`
      group removed, its tests' uses moved to a test-registered
      `grants.share_with` and worked example 4 to `key_pool.enabled`;
      `clippy.toml`'s export and import reasons; the D12 wording in
      `timing.rs` and `kyubi-matrix`'s description; `kyubi-ctl peer`
      `invite` and `join`, and the seeded room `vault`. Row keys are now
      per room: matrix-sdk-ui numbers each timeline's items from 0, so
      two open timelines of one account shared keys. Evidence: T1a
      `key_pool_decrypts_for_another_account_of_the_profile`,
      `key_pool_hides_what_the_requesters_trust_setting_refuses` (Q10)
      and `key_pool_asks_again_when_another_account_receives_the_key`
      (Q34) in `crates/kyubi-e2e/tests/e2ee.rs`; T1b
      `two_accounts_send_read_and_pool_keys_in_their_own_panels` in
      `gui.rs`, which asserts the badge in the snapshot. A full
      `just e2e` on 2026-12-02 exited 0 with `RAN tier=real tests=14`,
      the three among them, and `RAN tier=gui tests=1`. Left elsewhere:
      the per-row backup fetch and the invite-without-history action in
      the UI (open items above), the core's share of the coordinator's
      remaining choices, and `encryption.receive_from` as a setting.

- [x] Verification with another user in a DM (M5, 2026-12-02). The actor
      serves `RequestVerification`: it fetches the user's identity and
      calls `UserIdentity::request_verification`, which sends the
      request in their DM room, and it answers with the flow. It also
      serves `IdentityStatus`, the stored view of the user's identity.
      While an in-room flow runs, the actor subscribes to its DM room,
      because the room list carries only each room's latest event.
      Without the subscription, one of two runs stalled after kyubi
      confirmed: the peer's SAS never finished, which points to kyubi
      missing the peer's MAC *[inferred]*. A request that the
      subscription delivers again keeps its flow. `RoomEntry` gained
      `direct`. A new inventory row covers the egress (row 42 in
      privacy-and-security.md). Evidence: the T1a test
      `sas_verification_between_two_users_verifies_both_identities` in
      `crates/kyubi-e2e/tests/e2ee.rs`. Each side's view of the other's
      identity ends verified, and kyubi's device is trusted by the peer,
      against tuwunel v2.1.0. The test runs in a DM room the two users
      already share (Q124), and its SAS steps allow 150 seconds (Q125).

- [x] Encryption at the account actor, milestone M5 without the key pool
      (2026-12-02). `build_client` passes `with_encryption_settings`
      (cross-signing and backups enabled at login; `OneShot` for both
      values of the new setting `encryption.backup_download`, whose
      per-row fetch is open above), and `login_password` lets the SDK's
      encryption setup finish on the onboarding client before dropping
      it (inventory row 2). The actor (`kyubi_matrix::account::crypto`)
      takes incoming verification requests and serves
      `AcceptVerification`, `StartSas`, `AcceptSas`, `ConfirmSas`,
      `CancelVerification`, `EnableRecovery`, `Recover`, `Join`,
      `Invite` (always with history), `RetryInvite` and
      `InviteWithoutHistory` (Q70), and streams the verification,
      recovery, backup and own-device states. Evidence: the T1a tests in
      `crates/kyubi-e2e/tests/e2ee.rs`,
      `sas_verification_between_a_peer_device_and_kyubi_ends_trusted`,
      `a_second_device_recovers_and_reads_old_messages_from_the_backup`,
      `msc4268_invite_shares_history_with_the_invitee` and
      `msc4268_failed_share_offers_retry_and_invite_without_history`,
      passing against tuwunel v2.1.0; `just leak-test` 5 of 5 clean runs
      and the injected leak caught. The UI, the per-row fetch, DM
      verification and Q123 are open above.

- [x] Keep the build directory from growing without bound (2026-12-02).
      `target/debug` had reached 43 GB, with 2 GB free on drive C. The
      causes: copies of each unit for every feature set a `-p` selection
      gives, a second dependency tree under the `automation-dev`
      profile, one test executable per integration-test file, and
      nothing ever deleted. The owner agreed to three changes, all
      shipped: `just sweep` (`scripts/sweep.py`, run first by
      `just check`), which keeps each unit's most recently used copy and
      anything used within 72 hours, counting access times, and drops a
      profile nothing has used, all under cargo's lock (tested both
      ways); one test binary per crate, `tests/it/main.rs` (46 test
      binaries to 24 in the root workspace, 4 to 3 in `tor/`, same 179
      and 20 tests); and automation builds under `dev`, copied to
      `target/kyubi-ctl/bin/<profile>/` by
      `e2e/harness/automation-build.sh`, replacing the `automation-dev`
      profile
      ([testing-and-automation.md](docs/testing-and-automation.md#gating-dev-builds-only)).
      Measured before and after a full `just check` plus `just e2e`
      (both exit 0, gui tier included): `target/` 43.8 GB to 38.5 GB,
      `target/automation-dev/` 7.1 GB to gone, `tor/target/` 6.0 GB
      unchanged; `target/debug` grew from 36.2 to 37.9 GB with the
      automation build's feature-specific units and the merged test
      binaries, and the superseded test binaries leave with the sweep
      once unused for 72 hours. Not done: feature unification, which
      would remove most of the remaining copies:
      `resolver.feature-unification` is unstable on cargo 1.100 (RFC
      3692), and a `cargo-hakari` workspace-hack needs the tool
      installed, which waits on the owner. Changed 2026-12-04: the sweep
      counts modification times only. Something outside cargo on the
      development machine reads every file under `target/` within the
      hour, so counting access times kept everything; drive C filled to
      0 bytes during M6 and a sweep by modification time freed 33.5 GB.

- [x] The `kyubi-tor` helper with per-account SOCKS credentials, and a
      matrix-sdk client logging in through it, including an onion
      homeserver (Q14) (M4, 2026-12-01). Shipped: the helper
      (`tor/kyubi-tor`: protocol v1 with `add_client`'s slot kind, one
      `isolated_client()` per slot behind the verified `kyubi-socks`
      handshake, bootstrap events, `remove_client` closing a slot's
      streams); the supervisor and connect gate in `kyubi_net::tor` and
      `kyubi_net::ConnectGate`, driven by `restart_step`; `kyubi-matrix`
      taking a `tor` account's slots, port and gate from a
      `kyubi_net::tor::TorLease`, the throwaway slot for the login and
      its own slot after; `kyubi-socks`'s property tests with handshakes
      recorded from reqwest; the leak harness's `tor` run through the
      real supervisor with the fake helper; and the end-to-end `tor`
      tier on a private chutney network (D44, D45). Evidence:
      `cargo nextest run -p kyubi-tor` in `tor/`,
      `a_closed_gate_opens_no_connection` in
      `crates/kyubi-net/src/gate.rs`, the supervisor's restart and
      give-up tests with the fake helper in
      `crates/kyubi-e2e/tests/supervisor.rs`, `just leak-test`, and
      `just e2e`, whose run of 2026-12-02 printed
      `RAN tier=tor tests=2`; the one `tor-live` run of 2026-12-02
      printed `RAN tier=tor-live tests=1` (Q14). What is left is the
      open item "The `kyubi-tor` helper and its supervisor, what is left
      after M4".

- [x] IPv4-only `direct` clients
      ([D43](docs/architecture.md#decision-records), M4, 2026-12-01).
      `network.direct.ipv4_only` is registered (application scope,
      default `false`); `kyubi` resolves it at startup and refuses to
      start if it does not resolve; `Manager::with_ipv4_only` and
      `ClientSpec::ipv4_only` pass it to the core's `route` (EG-15); and
      `make_http_client` binds an `Ipv4` permit's client to `0.0.0.0`.
      Evidence: `crates/kyubi-net/tests/family.rs` (the bound client
      refuses `[::1]` and reaches `localhost` over IPv4 only; the
      unbound control reaches `[::1]`) and
      `the_ipv4_only_setting_resolves` in `crates/kyubi/src/main.rs`.
      What is left is the open item above.

- [x] The network-leak harness for D16 and D20, in-process tier (M4,
      2026-12-01). `just leak-test` (`e2e/harness/leak.sh`, and the
      `leak` tier of `just e2e`) runs `crates/kyubi-e2e/tests/leak.rs`:
      `kyubi-leak-probe` logs in, syncs and uploads through kyubi's own
      constructors in a child process with hostile proxy variables set
      by `Command::env`, watched by a recording fake SOCKS5 server, a
      plain listener, an environment-proxy listener and a tripwire
      resolver on Tor clients. Runs: `direct`, two `tor-external`
      accounts, `tor` with the fake helper `kyubi-fake-tor`, every URL
      shape, SOCKS down, and one run with an injected direct request.
      The run of 2026-12-01 printed `verdict=FAIL` for the injected run
      ("plain-listener saw 1 direct connection(s)"), 5 of 5 clean runs
      `PASS`, and `RAN tier=leak tests=6`. What is left is the open item
      "The network-leak harness beyond its in-process tier".

- [x] A `--set <key>=<value>` launch flag that overrides any setting for
      one run (M3, 2026-12-01;
      [D34](docs/architecture.md#decision-records)). `kyubi --set`
      repeats and fills the store's command-line layer (SR-22),
      `--log-filter` is its shorthand, nothing writes it back, and the
      settings editor shows such a value's origin as `command-line`,
      with "overridden by command-line" on the scope it beats. Evidence:
      `crates/kyubi/src/main.rs`'s unit tests, `tests/resolve.rs` in
      kyubi-settings, and `rows_show_values_origins_and_indicators` in
      `crates/kyubi-ui/src/settings_editor.rs`.

- [x] The settings editor's first form (M3, 2026-12-01): a panel per
      context (D11), opened by `workspace::OpenSettings` (`secondary-,`,
      `space o s`), listing every registered setting with its value,
      origin and indicators from `inspect`, editing and resetting in the
      application, profile or account file through `Settings::write`,
      showing `WriteError`s and D40's YAML notice, with roles, labels
      and accessibility IDs on every control and a `settings` model in
      the semantic snapshot. Evidence: the view's unit tests in
      `crates/kyubi-ui/src/settings_editor.rs`, and the GUI tier, which
      edits through the editor with `kyubi-ctl`, checks that the
      application file changed by exactly one value and that the account
      file holds the tag, sees a four-character tag come back from
      `Settings::write` as its `WriteError` with the file unchanged, and
      reads the resolved values, their origins, the refusal of
      `log.filter` in an account file and the tag on the rail from the
      snapshot. What is left is the open item above.

- [x] The `auto` account marker colour as a core decision (M3,
      2026-12-01). `kyubi_core::markers::marker_colour` is proved (MK-1,
      ledger entry "Account markers and selection moves"), and
      `kyubi-ui` draws each marker's swatch from the theme's eight
      account tokens at the position it gives, or at the palette name
      `accounts.marker_color` pins, beside `accounts.marker_tag` or the
      label, both read through the settings store. The navigator's three
      selection moves call `kyubi_core::navigator::move_selection` (NV-1
      to NV-5). Evidence: `Marker::new`'s and `move_in`'s unit tests in
      `kyubi-ui`, and the GUI tier, whose rail shows colours 0 and 1 for
      the two fixture accounts. The theme values are provisional until
      Q117 chooses a design language. The shell passes the registry's
      `order` value, which is the account's position while no account
      can be removed; the open item on removing accounts covers the
      rest.

- [x] `kyubi config check` in the binary (M3, 2026-12-01).
      `kyubi [--data-root <dir>] config check [--format json]
      [--scope <scope>]` loads the store from the configuration
      directory `kyubi_core::dirs::choose_root` picks, without the GUI,
      accounts or network, prints `file:line:column: severity[code]:
      message` lines or JSON, and exits 1 on an error and 2 on a usage
      error. Evidence: `crates/kyubi/tests/config.rs` runs the built
      binary on a file with an error. The rest of `kyubi config` is its
      own open item above.

- [x] YAML edits from the UI under D40 (M3, 2026-12-01). kyubi's own
      editor, `kyubi_settings::yaml::edit`, writes each value's text,
      bounds values with yaml-edit's lexer, deletes exactly a removed
      entry's lines, writes `{}` where a kept container would read as
      null, and refuses edits through anchors, aliases and merge keys
      and files with further documents. Evidence:
      `yaml_edits_keep_meaning_and_comments` (256 cases, `just test`;
      run 8 times in a row without a failure, and it caught a mutation
      that dropped the `{}` and one that ignored the file's indentation
      unit) and the fixed cases in
      `crates/kyubi-settings/tests/it/yaml_d40.rs`
      ([configuration.md](docs/configuration.md#property-tests-and-the-yaml-fallback)).

- [x] Lossless edit adapters for JSONC, TOML and YAML with the property
      test from [configuration.md](docs/configuration.md) (M3,
      2026-12-01). JSONC and TOML: readers into a spanned tree,
      normalisation, the scope answer, schema validation and per-key
      checks with diagnostics (`kyubi_settings::read`), and lossless
      editors (`kyubi_settings::{jsonc, toml}`), tested by
      `jsonc_edits_are_lossless` and `toml_edits_are_lossless` (256
      cases each, `just test`). YAML: Q8 answered no; yaml-edit 0.3.6
      re-indents replaced block sequences, so YAML is read-only, with
      the serde-saphyr reader in `kyubi_settings::yaml` and the failing
      outputs pinned by the `yaml_edit_*` tests
      ([research/yaml-lossless-editing.md](docs/research/yaml-lossless-editing.md)).
      Q118 asks what follows for yaml-edit and
      `settings.new_file_format`.

- [x] An account actor against a local homeserver (M2, 2026-11-30):
      password login, simplified sliding sync, a room list and a
      timeline streamed into GPUI, built through kyubi's own
      constructors (`kyubi_net::make_http_client`,
      `kyubi_matrix::account::build_client`) and reached only through
      `AccountHandle`. Evidence: the T1a tests
      `kyubi_actor_logs_in_sends_and_a_peer_reads_it` and
      `a_peer_message_reaches_kyubis_timeline_rows` against tuwunel
      v2.1.0 (`just e2e`), the T0 tests in
      `crates/kyubi-matrix/tests/account.rs`, and the live `kyubi-ctl`
      run in which the window showed the room list, the timeline and the
      messages. Synapse and continuwuity are an open item above.

- [x] `kyubi logs`, the log outline (D22), M2, 2026-11-30. `kyubi`'s own
      layer redacts every string through `kyubi_core::redact` (tags: a
      keyed BLAKE3 hash under a startup key, D33), drops a dependency
      event's file-and-line name, and stores records in the ring buffer
      (`kyubi_ui::logs`); the filter comes from
      `kyubi_core::logs::choose_filter` (`--log-filter`, `RUST_LOG` in
      development builds, or `log.filter`'s default
      `warn,kyubi=info`). `kyubi logs <file> [--show FIELD]` prints the
      outline of a JSON Lines file, and `kyubi-ctl logs [--since]
      [--show]` that of the running app's ring. Evidence: the unit tests
      in `crates/kyubi/src/logs.rs` (values redacted before storage, no
      value in the outline, `--show` shows one field), the pinned list
      and source walk in `crates/kyubi-matrix/tests/log_events.rs`, and
      `kyubi-ctl logs` in the live run. Left with the settings work:
      writing log files (`privacy.logs.to_file`), and checking emitted
      fields against their declarations for every event.

- [x] `kyubi-ctl launch` hangs a capturing pipe on Windows (M2,
      2026-11-30). `$(kyubi-ctl launch)` returned only when kyubi
      exited, because the app inherited every inheritable handle of
      `kyubi-ctl`, the caller's stdout pipe included: reproduced on the
      old tree, where the capture returned after 275 s, when the app was
      shut down. `kyubi_platform::spawn_detached` now starts the app
      with `CreateProcessW` and a `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` of
      exactly its three stdio handles (D35). Evidence: from Git Bash,
      `$(kyubi-ctl launch)` returned in 7.7 s including the app's start,
      and through a pipe end-of-file came 0.3 s after the JSON line;
      from pwsh, `$out = & kyubi-ctl launch` and `$(& kyubi-ctl launch)`
      returned in 4.6 s and 3.6 s; each time the app kept running.
      `crates/kyubi-platform/tests/spawn.rs` checks the mechanism in
      `just test`, with a control case that shows
      `std::process::Command` holding the pipe for the grandchild's
      life.

- [x] The workspace layout (regions, layout trees and links, D17) in
      `kyubi-core::layout`, with the properties in
      [verification.md](docs/verification.md) §1 (M1, 2026-11-30). Every
      operation §1 names verifies under `--no-cheating` and
      `-V check-api-safety`, LT-0 to LT-42, as stated or under the
      readings recorded after LT-42: `just verify` reports 985 verified,
      0 errors for `kyubi-core`, with no trusted assumption added. The
      `kyubi-ui` property test (`tests/layout_props.rs`) drives it with
      random edit sequences. Five ledger entries record the attempt, the
      last headed "2026-11-30, Workspace and layout tree (rects and
      transfer), verified". The shell drives the edits through actions,
      including the `workspace::Open*` actions through `open`, checked
      live with `kyubi-ctl` (split, move into the left dock, tab merge,
      opens).

- [x] A GPUI shell (M1, 2026-11-30): one window with the workspace's
      regions reconciled from the core's layout into docks, splits, tab
      groups and panels, the command palette ranked by
      `kyubi_core::keys::rank`, the which-key overlay from
      `kyubi_core::keys::which_key`, the vim-like default keymap (D28)
      and the theme following the OS through
      `kyubi_core::appearance::resolve`. Evidence: `kyubi-ctl`
      screenshots of the live window on Windows 11 (the classic layout,
      a split, a move into the left dock and a tab merge, the palette
      filtering "spl", the which-key overlay after `ctrl-w`), the
      snapshot reporting `"appearance":"dark"` from the OS, and
      `just check`.

- [x] Create the Cargo workspace from the crate map (milestone M0,
      2026-11-29). Shipped: the root workspace under `crates/` with
      every crate as an empty library declaring its planned
      dependencies, `tor/` as the second workspace (D5),
      `rust-toolchain.toml` (1.100.0), `rustfmt.toml`, the workspace
      lint block in both manifests, `clippy.toml` and its full copy in
      `tor/`, `.cargo/config.toml` with the publish-age cooldown,
      `deny.toml` (D21, D27, Q57), REUSE compliance (`REUSE.toml`,
      `LICENSES/`, SPDX headers, `just reuse`), the vendored
      `gpui_tokio` with its Apache-2.0 notice and origin, and the lint
      canary. Evidence: `just check` exits 0 on Windows and runs the
      format check, clippy and rustdoc with warnings denied, cargo-deny
      and nextest on both workspaces; the answers to Q52 to Q57 in
      [open-questions.md](docs/open-questions.md).

- [x] Add the Verus toolchain to the workspace (M0, 2026-11-29).
      Shipped: `kyubi-core` and `kyubi-socks` with `verify = true`,
      `trusted_crates = ["vstd"]`, the exact `vstd` pin and an empty
      `src/trusted.rs`; `just verify` runs `cargo verus verify` with
      `--no-cheating`, `-V check-api-safety` and
      `--fwd-verus-args-to roots` on both; `just erasure` builds both
      with plain cargo. Evidence: both verify (0 obligations, no
      component yet) and build; the answers to Q13, Q50, Q51, Q55 and
      Q56.

- [x] Choose which GPL and AGPL GPUI code to adopt (D21, Q110). The
      owner chose option A on 2026-11-29, recorded as D24: stay on
      gpui-component and adapt which-key, picker, keymap schema
      generation and fuzzy ranking from Zed, with Huddle as a rich-text
      reference. Evidence:
      [research/gpl-zed-crates.md](docs/research/gpl-zed-crates.md).

- [x] Install the development toolchain (Q3), 2026-11-29: Rust 1.100.0,
      Verus 0.2026.11.22.1ce6a59 (zip hash checked, a minimal proof
      verified), cargo-deny, cargo-nextest, cargo-vet, verusfmt and the
      VS 2022 Build Tools (a Rust program builds and links). A scratch
      `vstd` crate builds with plain cargo and verifies with
      `cargo verus verify` (Q13, Q51).

- [x] Prove the core components specified for M6 on 2026-12-03: gate
      evaluation (component 8, GT-1 to GT-7), the poll tally (26, PL-1
      to PL-12), the thread rules (27, TH-1 to TH-12) and space
      hierarchy paging (28, SH-1 to SH-4). Verified on 2026-12-03
      against the specifications frozen in "M6 F1 specs", with no
      `spec fn`, `requires` or `ensures` of that commit changed:
      `just verify` gives 2,106 verified, 0 errors in `kyubi-core`.
      Evidence: the four ledger entries of that date in
      [verification-ledger.md](docs/verification-ledger.md). The shell
      does not call the four modules yet; wiring them is the feature
      modules' work in M6.

- [x] Specify and prove the core decisions of the feature registries for
      M6, and widen the thread fallback to mentions on the owner's
      decision of 2026-12-03: the registry's duplicate check (component
      29, RG-1 to RG-8), terms 2 and 3 of the timeline filter with the
      claim set and the protocol deny table (30, EF-1 to EF-9), the
      renderer key, the choice between a renderer and the fallback and
      the fallback's row (31, RN-1 to RN-9), and TH-2 and TH-10 of the
      thread rules (27). Verified on 2026-12-03 against the
      specifications frozen in "M6 F2 specs" (`415e046`), with no
      `spec fn`, `requires` or `ensures` of that commit changed:
      `just verify` gives 2,169 verified, 0 errors in `kyubi-core` and
      124 in `kyubi-socks`. Evidence: the four ledger entries of that
      task in [verification-ledger.md](docs/verification-ledger.md). The
      shell does not call the three new modules yet, and the test that
      pins the deny table against ruma is not written; both are the
      feature modules' work in M6.

- [x] The accessibility pass and its out-of-process checks (M6,
      2026-12-03). Every view in `kyubi-ui` has its roles, labels,
      states and `accessibility_id`s per
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#accessibility), which
      lists the roles, the IDs added to the scheme and the selected rows
      as active descendants. `kyubi-ctl a11y` is built: `dump` through
      the endpoint's `a11y_dump`, and `find`, `press`, `focus` and
      `set-value` through xa11y, scoped to the app's process ID and
      refused outside a fixture automation session. Evidence: the `a11y`
      tier of `just e2e` (`crates/kyubi-e2e/tests/a11y.rs`, the contract
      test and the Q88 smoke test, both passing on Windows 11), the
      composer and row checks in the GUI tier
      (`crates/kyubi-e2e/tests/gui.rs`), and
      `.github/workflows/a11y-linux.yml` for Linux, not yet run. Q87 is
      answered and Q88 partly (Invoke reaching `on_click` is open) in
      [open-questions.md](docs/open-questions.md); the open items are
      under Accessibility.

- [x] Poll text that leaves the machine. The end event's required
      fallback is the English constant
      `kyubi_matrix::account::polls::END_TEXT`, which belongs in the
      core's one table of generated text
      ([privacy-and-security.md](docs/privacy-and-security.md#file-names-bodies-and-generated-text);
      `Generated::PollFallback` in verification.md §17), which does not
      exist yet. A new unstable poll is sent with no
      `org.matrix.msc1767.text`, which ruma writes as `null`. If other
      matrix-rust-sdk clients send a fallback made of the question and
      the answers (recalled of Element X, not checked), the null may
      single kyubi out among them (D23). Needs the owner's choice
      between the two, then the core table. Done 2026-12-04 (M6 F4c).
      The item waited on the owner's choice; the F4c task's brief made
      it (send the fallback), which overrides that wait. Checked first:
      matrix-sdk-ffi's `PollData::fallback_text` at the tag
      `matrix-sdk-0.20.0` builds the question and a line `N. answer` an
      answer, and MSC3381's own examples have that shape.
      `kyubi_core::attachment::generated_text` is the table (AT-5,
      verified; ledger entry "Attachment decisions"), and the actor's
      `create` and `end` call it for both identifier sets; `END_TEXT` is
      gone. Evidence: `polls::` in `crates/kyubi-matrix/tests/polls.rs`
      (the wire text of a stable and an unstable start and of an end,
      and the table against the bindings' fold written out again). Left
      for the owner: whether the end's text should match what Element X
      sends, which the SDK's source does not show (the bindings take it
      from the application).

- [x] Attachment decisions (component 17, M6 F4c, 2026-12-04): the
      neutral outbound name, `body` and `filename`, the table of
      generated text and the attachment permit, in
      `kyubi-core::attachment`. AT-1 to AT-8 verified under
      `just verify`. Evidence: the ledger entry "Attachment decisions"
      in [verification-ledger.md](docs/verification-ledger.md), and the
      tests `attachment::` in `kyubi-media` and `polls::` in
      `kyubi-matrix`. The callers that do not exist yet are an open item
      under Verified core.

- [x] The account state after a rejected token, in the core (component
      18, M6 F4c, 2026-12-04): `kyubi_core::account_state` with
      `after_unknown_token`. AS-1 to AS-3 verified under `just verify`.
      Evidence: the ledger entry "Account state" and the test
      `account_state::` in `kyubi-matrix`. The actor's call is left, in
      the item "The account actor's next steps".

- [x] Device names (component 5, M6 F4c, 2026-12-04): the generator over
      two word lists and the typed-name checker, in
      `kyubi-core::device_name`. DN-1 to DN-8 verified under
      `just verify`. Evidence: the ledger entry "Device-name generator"
      and the tests `device_name::` in `kyubi-matrix`, which hold all
      65,536 names to the word lists under review. The rename view is an
      open item under Verified core, and the owner's review of the lists
      is under Decisions waiting on the user.

- [x] The rich-text sanitizer (component 16, M6 F4c, 2026-12-04):
      `kyubi_core::rich_text::sanitize` over flat token lists, proved
      equal to one specification function. HS-1, HS-2 and HS-4 to HS-8
      verified under `just verify`, and of HS-3 the half that refuses a
      `matrix:` target as a link. Evidence: the ledger entry "Rich-text
      sanitizer" in
      [verification-ledger.md](docs/verification-ledger.md) and the
      tests `rich_text_tests::` in `kyubi-ui`. Left open: HS-3's other
      half, listed with the identifier parsers under Verified core, and
      the parser and renderer, listed with the callers there.

- [x] The reveal decision of the automation endpoint, in the core
      (component 19, M6 F5b, 2026-12-05): `kyubi_core::dirs::may_reveal`
      answers each request that would show a snapshot's text, a named
      log value, the window's pixels or the OS accessibility tree in
      clear with a `RevealPermit` for that one thing, only in a fixture
      session (a development build, an override root, a harness file
      with a non-empty allowlist that holds the homeserver of every
      account the session holds now). AG-5 to AG-8 verified under
      `just verify`. `kyubi-automation`'s converters take the permit
      where they took a flag (`shown`, `convert`, `convert_model`,
      `convert_node`, `outline_fields`, `rasterize`). Evidence: the
      ledger entry "The reveal permit and the idle settle rule" in
      [verification-ledger.md](docs/verification-ledger.md), and the
      tests `reveal::` in `kyubi-automation`. Not covered: the
      OS-channel `a11y` subcommands read the tree in `kyubi-ctl`, which
      a permit cannot reach, so they act on a flag the endpoint derives
      from one
      ([verification.md §19](docs/verification.md#19-data-root-and-the-automation-gate),
      **Not proved**).

- [x] The settle rule, in the core (component 33, M6 F5b, 2026-12-05):
      `kyubi_core::settle::Settle` takes each answer to an `idle` poll
      with its time and says whether the app has settled: nothing busy,
      and both revisions equal at two observations at least the quiet
      period apart. IS-1 to IS-6 verified under `just verify`.
      `kyubi-ctl`'s `settle::until_idle` feeds it, and its own rule is
      gone. Evidence: the same ledger entry, and the tests
      `settle::tests::` in `kyubi-ctl`.

- [x] The ballot a toggle sends and whether a drafted poll can be sent,
      in the core (component 26, M6 F5b, 2026-12-05):
      `kyubi_core::poll::next_ballot` and `check_poll_draft`. PL-13 to
      PL-17 verified under `just verify`. The account actor asks
      `check_poll_draft` before it builds a poll start
      (`kyubi_matrix::account::polls::create`). Evidence: the ledger
      entry "Poll ballots and drafts" in
      [verification-ledger.md](docs/verification-ledger.md), the tests
      `ballot::` in `kyubi-feature-polls` (a property test against a
      model and against the tally) and `polls::a_poll_needs_an_answer`
      and `polls::a_draft_the_core_refuses_is_not_sent` in
      `kyubi-matrix`. The toggle's caller is an open item under Feature
      modules ("Voting for more than one answer").

- [x] Whether a gate change means an open timeline is built again, in
      the core (component 30, M6 F5b, 2026-12-05):
      `kyubi_core::timeline::rebuild_due`, EF-11, verified under
      `just verify`. `kyubi-ui`'s feature state asks it, through
      `Modules::rebuild_due`, where it compared the lists of active
      modules. Evidence: the ledger entry "The timeline's rebuild rule
      and the registry's command and binding keys" in
      [verification-ledger.md](docs/verification-ledger.md), and
      `kyubi-feature-api`'s test
      `a_timeline_is_rebuilt_only_when_its_filter_would_answer_differently`.

- [x] Slash commands and default bindings as keys of the startup
      duplicate check (component 29, M6 F5b, 2026-12-05):
      `KeyKind::Command` and `KeyKind::Binding`, with a binding's key
      context in `RegistryKey::context`. RG-11 verified under
      `just verify`, with RG-1 to RG-8 again. `Modules::check` passes
      both and drops a duplicate in a release build. Evidence: the same
      ledger entry, and `kyubi-feature-api`'s tests
      `a_command_or_binding_registered_twice_is_reported_like_an_action`
      and `one_keystroke_in_two_contexts_is_no_clash`. The core's own
      commands and bindings are an open item under Feature modules.

- [x] The announcement decision, in the core (component 34, M6 F5b,
      2026-12-05): `kyubi_core::announce`, a step over the focused
      panel's context, the events and the clock. AN-1 to AN-8 verified
      under `just verify`, the two-second limit over any run of steps.
      Evidence: the ledger entry "Announcements" in
      [verification-ledger.md](docs/verification-ledger.md), and the
      tests `announce_tests::` in `kyubi-ui`. The element that calls it
      is an open item under Accessibility.

- [x] The flag consistency check and the egress declaration check at
      startup ([Flag tier](docs/features-and-mscs.md#flag-tier),
      [Egress needs](docs/features-and-mscs.md#egress-needs); M6
      S-wire3, 2026-12-05). `kyubi_core::registry::check_declaration`
      (RG-9, RG-10) is asked for every linked module at startup:
      `kyubi_feature_api::declaration::declaration_of` converts a
      module's `Gate` and its `features.<id>` flag's metadata (the
      switch is `ModuleFlag` when it names the module's own flag key; a
      module with no flag reads as on by default and `replace`, which is
      the core's `flag_as_read` since 2026-12-05, RG-12), and
      `Modules::check_declarations`, which `kyubi`'s `features::modules`
      calls before the duplicate check, refuses to start naming each
      faulty module and its broken rules. The five modules on master are
      sound. Evidence: the tests `declaration::` in `kyubi-feature-api`,
      whose test modules break every rule between them.

- [x] Attachment decoding names its format (M6 R4-A, 2026-12-07).
      `gpui-pre` and `gpui-pre-windows` turn on `image`'s `exr`, `tiff`,
      `dds`, `hdr`, `bmp`, `ico`, `pnm`, `qoi`, `tga`, `ff` and `rayon`
      features, so `kyubi-media`'s `default-features = false` does not
      limit which decoders exist (Q52, 2026-11-29). Built: kyubi sniffs
      the type from the bytes (`kyubi_media::sniff`), and
      `kyubi_media::decode::ImageFormat` has the four raster formats of
      the allow-list, each constructing its own codec's decoder
      (`JpegDecoder`, `PngDecoder`, `GifDecoder`, `WebPDecoder`) under
      `Limits`; nothing in `src/` calls `load_from_memory`,
      `guess_format` or `with_guessed_format`. A type without an entry
      has no `ImageFormat`, so no decoder runs, and its parse counts as
      failed, which the action refuses
      ([Q186](docs/open-questions.md#for-the-user)). Evidence:
      `pipeline::a_tiff_file_is_refused_and_never_decoded` in
      `kyubi-media`'s tests feeds a TIFF that `image::guess_format`
      itself recognises, and sees no allow-list entry, each of the four
      decoders refuse it and the processing step refuse it with the
      strip setting on and off. Compiled and linted by `just quick`; it
      runs in CI, not run here.

- [x] A length bound for MB-1, MB-2 and KT-17, for the verus-specifier.
      Three lemmas of the round-3 specs take a `Seq` without a bound on
      its length and turn a place `i: int` into a `usize` (`i as usize`,
      which Verus encodes as `clip(usize, i)`), so a clause of each
      cannot hold for a list longer than `usize::MAX`, and the gate
      fails on them: `lemma_mb1_the_filter_keeps_exactly_its_matches`
      (its first clause, from `shown` to the filter),
      `lemma_mb2_the_list_is_a_permutation_of_what_the_filter_keeps`
      (the length under the empty filter), and
      `lemma_kt17_a_binding_no_view_handles_is_found` (its first clause:
      the site reads `place as usize`, the clause's `handled` reads
      `place`). A counterexample of MB-1: `usize::MAX + 2` members whose
      names all match but the last's; the list then holds every `usize`
      place, so it holds the last place `as usize` while the last member
      does not match. The verus-prover found them on 2026-12-07 and left
      them failing with their full `ensures`
      ([verification ledger](docs/verification-ledger.md), the entries
      "Member order and filter" and "Keyboard tools (keymap conflict
      findings)"). Tested amendment: in the `requires` of the two MB
      lemmas `members.len() <= usize::MAX`, and in that of KT-17's
      `bindings.len() <= usize::MAX`; with it `members` and
      `keys::conflicts` verified with no error outside the crate, in
      runs whose change was undone. The exec functions take slices,
      which a `usize` counts, so the bound costs their callers nothing.
      Once it is in, the `i <= usize::MAX` test in the proof of MB-1 and
      the three comments that name this item can go. Done when the
      specifier has decided the amendment and the gate passes with the
      three lemmas.

      Shipped 2026-12-07 (M6, the review of R4-B): the verus-specifier
      took the amendment as tested, `members.len() <= usize::MAX` in the
      `requires` of the lemmas of MB-1 and MB-2 and
      `bindings.len() <= usize::MAX` in that of the lemma of KT-17,
      after Verus had proved each counterexample in a copy of the
      sources. No specification function, no `ensures` and no exec
      function changed. Evidence: the gate in `just quick` gave 3,424
      verified and 0 errors; the ledger entries "Member order and
      filter" and "Keyboard tools (keymap conflict findings)" in
      [verification-ledger.md](docs/verification-ledger.md), both now
      verified, whose Spec review fields give the reason and the
      wordings not taken; and the statements of MB-1, MB-2 and KT-17 in
      [verification.md](docs/verification.md). The `i <= usize::MAX`
      test and the three comments went in the commit after the
      amendment's, and the gate gave the same figures.

- [x] The core's own slash commands and default bindings in the startup
      check. Since 2026-12-05 `Modules::check` passes every module's
      slash commands and default bindings to the core's check
      (`KeyKind::Command`, and `KeyKind::Binding` with the binding's key
      context, RG-11), and a duplicate is reported like an action.
      `kyubi-feature-api` does not see `kyubi-ui`'s keymap or the
      composer's own commands (there are none yet), so a module's clash
      with one of the core's is not found
      ([verification.md §29](docs/verification.md#29-registry-duplicates),
      **Not proved**). Bindings are compared as text: two spellings of
      one keystroke, or two predicates that match one panel, are keymap
      conflict findings, which fold into component 15 (specified
      2026-12-07 as KT-12 to KT-18, where a module's binding against a
      default's at one depth of one stack is a clash and an error;
      Verified core, "The keymap's conflict findings"). Whether a
      release build should refuse a command clash, as the design's
      "startup error" can be read, is the owner's. Done when the core's
      defaults are passed first and a module that binds one of them
      again is reported.

      Shipped 2026-12-07 (M6 R6-B): `Modules::check` takes the core's
      own as `CoreDefaults` (slash command names, and (context,
      keystrokes) pairs as the default keymap writes them) and passes
      them to `check_registry` ahead of every module's registration, so
      each is the first of its key and a module that registers one again
      is the registration reported: a debug build refuses to start, a
      release build drops the module's, keeps the core's and logs
      `features.duplicate` (`outcome`, RG-6). The core's own are never
      dropped, and a duplicate among them is reported like any other.
      `kyubi-ui`'s `features::core_defaults` gives the composer's own
      commands (none yet) and the default bindings of the preset in
      force, taken from the one table the keymap is bound from; `kyubi`
      passes them at startup. Bindings are still compared as text; other
      spellings and overlapping predicates are left to the conflict
      checker (Verified core, "The keymap's conflict findings"). Should
      the owner want a release build to refuse a clash with the core,
      that changes the core's `outcome` (RG-6), a specification change
      for the verus-specifier, not the shell's. Evidence:
      `kyubi-feature-api`'s
      `registry::a_module_that_registers_a_core_default_again_is_reported`
      (refused in a debug build; in a release build, whatever order the
      modules link in, the module's command and binding are dropped and
      its other binding kept) and
      `registry::a_core_duplicate_drops_nothing_of_the_modules`,
      `kyubi-ui`'s `keymap::tests::each_presets_defaults_pass_the_startup_check`,
      and `kyubi`'s `features::tests::the_linked_modules_pass_the_startup_check`,
      now over both presets. Compiled under `just quick`; CI's test job
      is their first run.

- [x] Attachment names and the permit (M6 R5-A, 2026-12-07;
      [verification.md §17](docs/verification.md#17-attachment-decisions)).
      Built: `kyubi_media::Prepared`, the processed item whose handle
      the permit names; the actor's `Command::PrepareAttachment` and
      `Command::SendAttachment`; the one upload,
      `kyubi_matrix::account::attachments::upload`, which takes the
      send-as permit, the `AttachmentPermit` and the item by value and
      sends the name, `body` and `filename` the permit carries
      (inventory row 46, with its D16 review); and `kyubi-ui`'s review
      dialog (`workspace/attachment_review.rs`), opened by
      `composer::Attach` (`secondary-u`), which shows the values of
      `outbound_name` and `body_and_filename`, with its actions, key
      bindings, accessibility IDs and snapshot (protocol 13). Evidence,
      each first run by CI: `kyubi-e2e`'s
      `no_upload_path_lacks_the_attachment_permit` with clippy's
      `disallowed-methods` on every SDK upload and attachment method (no
      upload path lacks the permit); `kyubi-media`'s `tests/corpus.rs`,
      20 files written by ffmpeg, ExifTool and Python's zipfile, through
      the real parsers; `kyubi-matrix`'s `attachments::` against a mock
      server; `kyubi-ui`'s
      `view_tests::the_review_dialog_shows_the_cores_names_and_sends_the_choice`
      and `a_failed_parse_is_not_sent`. What is left is the item
      "Attachments: what is left".

- [x] `AccountHooks::on_removed` is never called, because no account can
      be removed yet. Done when account removal calls it for every
      module.

      Shipped 2026-12-07 (M6 R6-A): when an account's removal run
      finishes, `kyubi-ui`'s `FeatureState::account_removed` calls
      `on_removed` once for every registered module, active for the
      account or not, and drops the account's gate state; a run that
      stops at a failed step calls none. Evidence: the view test
      `a_removed_account_leaves_its_slot_and_every_module_hears_once`
      in `crates/kyubi-ui/src/workspace/removal_tests.rs`, with two
      modules, each heard once (run by CI). Passed again on Linux and
      Windows in ci.yml run 48952110096 (`ci/stack3` at `321f51c`, whose
      tree master `3391457` carries; every job passed, 2026-12-12). The
      open copy of this item, left under Feature modules, was removed on
      2026-12-12.

- [x] Removing the registry entry of an account whose actor fails to
      start (from "Kyubi's state at rest", above).

      Shipped 2026-12-07 (M6 R6-A): `Manager::add` deletes the entry it
      wrote, through `AccountBook::remove`, when `actor::start_with`
      fails, takes the account out of the key pool, and logs
      `account.start_failed` with whether the entry went. The store key,
      session and directories stay ("Removing an account", above).
      Evidence: `AccountBook::remove` in
      `crates/kyubi-matrix/tests/removal_effects.rs`
      (`removing_an_entry_keeps_the_others`); the failed start itself has
      no test, as no mock makes `start_with` fail.

- [x] The periodic server-facts refresh
      ([When the gate is re-evaluated](docs/features-and-mscs.md#when-the-gate-is-re-evaluated)).
      Missing: the period, which the design does not name, and a random
      seed per actor for the phase, which `kyubi_core::timing::delay_in`
      turns into a delay (D11). Done when each actor refreshes on its
      own phase and a test shows two accounts' phases differ.

      Shipped 2026-12-07 (M6 R10-B): `actor::Options::facts_timer` gives
      each actor a `FactsTimer`, a seed and a period; the actor's loop
      reads the server facts again `kyubi_core::timing::phase_in(seed,
      period)` seconds after it started and once a period after that
      (`tokio::time::interval_at`, a late tick delays the next ones
      rather than bunching them). The period is `SERVER_FACTS_PERIOD`,
      one day, a suggestion that
      [Q235](docs/open-questions.md#for-the-user) leaves to the owner.
      The account manager draws the seed for that account and that
      timer: at login from the OS (`FactsTimer::draw`; a failed draw is
      `AddError::Seed`), and at restore as the second of each starting
      account's two seeds, after its start delay's (a failed draw stops
      the account, as for the start seed). Evidence, run by CI only
      (`just quick` runs no test): `kyubi-matrix`'s
      `facts::each_account_reads_its_server_facts_again_at_its_own_phase`
      (two actors started together on a 6 s period with seeds whose
      phases are 1 s and 4 s; each one's timer reading, seen as a changed
      `/capabilities` answer, comes no sooner than its phase and less
      than 2.5 s past it), and the restore tests in
      `crates/kyubi-matrix/tests/restore.rs`, which now hand two seeds
      an account.

- [x] The owner's 2026-12-03 answers that change verified components:
      KS-35's `selectable` admits rows a module or the generic fallback
      draws ([D55](docs/architecture.md#decision-records), Q129), and
      KS-24's `needs_confirmation` has pin, unpin and report
      `RowAction`s that ask first on a pooled row
      ([D56](docs/architecture.md#decision-records), Q130). Built
      2026-12-04: `RowKind::{Module, Fallback, Undrawn}` and
      `RowAction::{Pin, Unpin, Report}` in `kyubi-core::key_pool`, and
      `kyubi-core::renderer::fallback_kind` (RN-10), which says that the
      fallback's hidden row is a row nothing draws; all verified (ledger
      entry "Key-pool policy (D55 and D56) and the fallback row's
      kind"). The timeline panel's selection and drawing go through
      `row_actions::row_kind` and the core's `selectable`, so `j`/`k`
      and view source reach poll rows and fallback rows (`kyubi-ui` test
      `the_selection_reaches_module_and_fallback_rows`). The actor's own
      refusals are gone: `PinCommand::{Pin, Unpin}` and `ReportCommand`
      carry `confirmed`, which the actor passes to the core's
      `needs_confirmation` (`kyubi_matrix::account::{pins, reporting}`),
      and the timeline panel's pooled-row confirmation carries pin,
      unpin and report as it carries reply (`row_actions::Act`). Left:
      the actor's refusal of an unconfirmed pin, unpin or report of a
      pooled row is tested by cases added to the T1a test
      `e2ee::key_pool_decrypts_for_another_account_of_the_profile`,
      which passed in CI's real tier (master `d6af243`'s CI run
      47752327392, 2026-12-07), so that half of the condition holds; and
      the owner's answer to [Q138](docs/open-questions.md#for-the-user)
      on the unpin and the report of a sender. Built 2026-12-07 (M6
      R1-C): a test drives the panel's confirmation for a pin, an unpin
      and a report, `kyubi-ui`'s
      `workspace::view_tests::pin_unpin_and_report_on_a_pooled_row_ask_first`
      (compiled under `just quick`; CI's test job is its first run).
      `polls::Vote` and `polls::End` given no row act on the panel's
      selected row, in a thread panel on its thread, through the view
      host's `place` (since 2026-12-06): `kyubi-feature-polls`'s
      `confirm::actions_without_a_row_act_on_the_selection`, and the
      host's answer for a timeline's selection and a thread panel's
      thread in `kyubi-ui`'s
      `workspace::view_tests::a_slash_command_runs_from_either_composer`.
      Done when the T1a case has passed and a test drives the
      confirmation.

      Done 2026-12-12 (M6 R0), both halves of the done condition checked
      in CI. The T1a case
      `e2ee::key_pool_decrypts_for_another_account_of_the_profile`
      passed in master `d6af243`'s run 47752327392 (2026-12-07) and
      again in the `e2e` job of ci.yml run 48952110096 (`ci/stack3` at
      `321f51c`, whose tree master `3391457` carries; every job passed,
      2026-12-12). The view test
      `workspace::view_tests::pin_unpin_and_report_on_a_pooled_row_ask_first`
      passed in that run's `test` jobs on Linux and Windows.
      [Q138](docs/open-questions.md#for-the-user) stays open, under
      "Answer the user-owned questions" in Decisions waiting on the
      user.

- [x] The accounts batch (M6 R4-C), specified on 2026-12-07 by the
  verus-specifier, one frozen-spec commit for each part: the account
  state's other edges (AS-9 to AS-15), account removal (ST-13 to ST-17),
  cross-verifying own accounts (KV-9 to KV-12), profiles in the layout
  (LT-44 to LT-46) and the marker position (MK-2 and MK-3). What the
  verus-prover is to prove, and what the shell is to call, is in the
  item of each part: "The account actor's next steps", "Removing an
  account, and the marker colour after it", "Cross-verifying own
  accounts, off by default" and "Profiles hold accounts". Done when the
  gate passes on every part, each ledger entry has its prover's line and
  outcome, and each function has its caller or an open item of its own.

  State at the tip of the five commits (2026-12-07): the gate on
  `kyubi-core` gives 3,328 verified and 20 errors, where it gave 3,259
  and 0 before the batch. The errors are the body obligations of 19
  items (Verus counts one loop apart from its function): two of AS-15,
  one of ST-14, two of KV-9 and KV-10, nine of LT-44 to LT-46 and five
  of MK-2 and MK-3. None is a well-formedness, trigger or API-safety
  error. `kyubi-socks` verifies, and clippy and the erasure builds pass.
  Two parts stand apart. The nine of LT-44 to LT-46 are used by nothing
  else in the crate, so the rest can be proved and landed without them.
  The five of MK-2 and MK-3 wait on the owner's answer to
  [Q191](docs/open-questions.md#for-the-user). The batch added no
  `AccountState` variant and changed no signature a shell crate calls,
  so it builds without a shell change; `Layout::transfer`, which no
  shell crate called, is private to the crate now. The readings the
  owner is to confirm are gathered in the item "Review what the M6 R4-C
  specifications read" under "Decisions waiting on the user".

  Proved 2026-12-07 by the verus-prover (M6 R5-C), without changing a
  specification function, a `requires` or an `ensures`: the two lemmas
  of AS-15, the one of ST-14 and the two loops of KV-9 and KV-10, so the
  account state's edges, the removal and cross-verification are
  verified. The gate on `kyubi-core`, with these proofs and the markers'
  in the tree, gave 3,342 verified and 9 errors, the nine items of the
  layout's profiles. The marker position (MK-2, MK-3) was proved in a
  commit of its own, and the nine items of the layout's profiles (LT-44
  to LT-46) in a third, after which the gate gave 3,356 verified and 0
  errors, and `kyubi-socks` 124 and 0. Left: CI's run on the pushed
  commits, then this item moves to Done; the shell's part of each is in
  the part's own item.

  Done 2026-12-12 (M6 R0). The proofs are on master (`9da4fa1`,
  `28c8d6a` and `5f56c6b`); the ledger entries of AS-9 to AS-15, ST-13
  to ST-17, KV-9 to KV-12, LT-44 to LT-46 and MK-2 and MK-3 have their
  prover's lines; and the `verify` jobs passed on Linux and Windows in
  ci.yml run 48952110096 (`ci/stack3` at `321f51c`, whose tree master
  `3391457` carries; every job passed, 2026-12-12). The shell's part of
  each is open in the part's own item: "The account actor's next steps",
  "Removing an account, and the marker colour after it",
  "Cross-verifying own accounts, off by default" and "Profiles hold
  accounts".

- [x] The rest of "one a11y action per user-facing action" and "truthful
      state" (ui-and-keyboard.md, Accessibility). Built 2026-12-07 (M6
      R2-C), not yet run:
      - `Status` nodes for sync and send state: a timeline panel's
      `.sync` ("Account 1: syncing") in its heading line, the
      navigator's `.sync` for the browsed account, and a pending or
      failed row's `.row.<k>.send`; the labels keep the state too. -
      `aria_keyshortcuts` from the binding in force
      (`kyubi_ui::a11y::shortcut`, read from the element's panel):
      rail markers (`1` to `9`), the copy-source button and palette
      entries, which had shown action names through
      `keystroke_text_for`. - Accessibility Click handlers (UIA
      `Select`) on tabs, rail markers, space tabs, room entries,
      timeline rows, settings rows and scope tabs. Each dispatches
      `tab_group::ActivatePanel`, then `navigator::BrowseAccount`,
      `navigator::ShowTab`, `navigator::Select`,
      `timeline::SelectRow`, `settings_editor::Select` or
      `settings_editor::SetTarget`. The new actions take arguments and
      have no default binding, as `settings_editor::Select` has none.
      View tests: `kyubi-ui` `workspace/select_tests.rs` (compiled,
      not run here). - The contract test (`a11y::contract`, both
      tiers) checks that every node with a selected state has Click
      and that no shortcut is an action's name; the `a11y` tier checks
      palette shortcuts against `kyubi-ctl actions` and presses a
      setting; the GUI tier checks the sync `Status` nodes and the
      rail markers' shortcuts, and presses a rail marker and a space
      tab of the unfocused navigator. A row's handler is reached by
      AT-SPI's `click` only: UIA gives an `Article` no SelectionItem
      or Invoke ([Q165](docs/open-questions.md#for-the-user)). Left:
      green runs of the `a11y` tier and of `gui-linux` and
      `gui-windows`, and of `just test-ui` for the view tests. Which
      bound elements carry a shortcut is listed by hand in
      `select.rs`'s `FrameKeys`; the contract test cannot tell an
      unbound action from a missing shortcut on an element other than
      a palette entry or a rail marker.

      Done 2026-12-12 (M6 R0): every run its "Left" names is green. In
      ci.yml run 48952110096 (`ci/stack3` at `321f51c`, whose tree
      master `3391457` carries; every job passed, 2026-12-12),
      `gui-linux` and `gui-windows` passed
      `gui::two_accounts_send_read_and_pool_keys_in_their_own_panels`,
      which runs the GUI tier's checks of this item
      (`accessibility_contract` in `kyubi-e2e/tests/gui.rs`, and
      `selecting_through_the_os_tree` on Windows), and the `test` jobs
      on Linux and Windows passed the `kyubi-ui` view tests that `just
      test-ui` runs, `workspace::select_tests` among them. a11y-linux
      run 48952110097 (the same commit) and master `3391457`'s run
      48954330319 passed
      `a11y::every_view_meets_the_accessibility_contract`. The hand-kept
      `FrameKeys` list is a recorded limit, not open work.

- [x] Widen the contract test. The 2026-12-03 patch was never run and
      was lost; it was rewritten on 2026-12-07 (M6 R2-C), not yet run.
      The `a11y` tier's contract test (`kyubi-e2e/tests/a11y.rs`) now
      reads which-key's hints while `space` is pending, and checks that
      after `settings_editor::SelectNext` the dump's
      `active_descendant_focus` is the node of the setting the snapshot
      reports selected (matched by element name, `setting-<p>-<i>`). The
      GUI tier (`gui.rs`, `accessibility_contract`) runs the same check,
      `a11y::contract`, over two timelines, the navigator with entries
      and the composers, after counting them in the tree; CI's
      `gui-linux` job now starts the AT-SPI bus for it. Left: a green
      run of the `a11y` tier (a11y-linux.yml, or by hand on Windows) and
      of `gui-linux` and `gui-windows`, and the active-descendant result
      it prints (`active_descendant_focus is ...`). Until then the
      active-descendant wiring is unverified: the only dump read, on
      2026-12-03, had `active_descendant_focus: null`, with no selection
      made.

      Done 2026-12-12 (M6 R0). a11y-linux run 48952110097 (`ci/stack3`
      at `321f51c`, the tree of master `3391457`), master `3391457`'s
      run 48954330319 and master `3152547`'s run 48941235509 passed
      `a11y::every_view_meets_the_accessibility_contract`. That test
      fails when there is no active descendant after
      `settings_editor::SelectNext` or when it names another setting
      than the selected one
      (`active_descendant_is_the_selected_setting`,
      `kyubi-e2e/tests/a11y.rs`), so the wiring held. nextest prints a
      test's output only when it fails, so the printed
      `active_descendant_focus is ...` line is not in the log: the
      passing test is the evidence. The GUI tier's run of the same check
      passed in `gui-linux` and `gui-windows` of ci.yml run 48952110096.

- [x] CI as the gate before master
      ([D72](docs/architecture.md#decision-records),
      [testing-and-automation.md](docs/testing-and-automation.md#ci-as-the-gate)).
      Built locally on 2026-12-06 and not yet run: ci.yml and the
      path-filtered workflows on `ci/**`, the `gate` job, the gui tier
      under Xvfb in the `gui-linux` job, the `gui-windows` job (the
      Windows automation build as an artifact, then the gui tier in
      WSL2), `just quick` (measured), `just ctl-fetch` and
      `just e2e-up --fetched` (tested from a local directory only), and
      AGENTS.md's landing steps. The session that built them could not
      push. The changes to `gui.rs` (window mode, screenshots by
      platform) and to `fixture reset` (relaunching in the noted window
      mode) are compiled but have not run on any platform.

      Run since 2026-12-07 (checked with `gh run view` that day): the
      first `ci/*` run, 47721849142 on `ci/ci-gate`, passed every job,
      and its commit `a3a1ab2` landed on master (run 47725510267,
      green); `ci/s6a` and `ci/prove9` landed the same way, `ci/prove9`
      after one failed run (47748643840: two `unused_qualifications`
      warnings in `kyubi-ui`'s view tests failed every build job, fixed
      in `d6af243`). Every job of master `d6af243`'s run 47752327392
      passed, both gui jobs included, so `gui.rs`'s window modes and
      `fixture reset` have run on Linux and Windows. `gui-linux` passed
      on every run whose build compiled, which answered
      [Q100](docs/open-questions.md#settled-by-a-test-or-prototype), and
      it is in `gate`'s `needs` since 2026-12-07 (M6 R1-B). `gui-windows`
      passed on the same runs (six). The rulesets API returns an empty
      list and master has no branch protection (2026-12-07).

      Left: the Windows gui trial's result (keep it and add it to
      `gate`'s `needs`, or drop the tier and keep the build), which
      waits on the owner; CI's `e2e` job skips the tor tier for want of
      a tor runtime (`no-tor-runtime`), so install it there or say why
      not; `just ctl-fetch` end to end against a real artifact; the
      four-push probe of a ruleset on a throwaway branch, then the
      master ruleset turned on or the reason it stays off recorded. Done
      when a commit has landed through a `ci/*` branch with every run
      green and the ruleset's state is recorded with its evidence.

      Done 2026-12-12 (M6 R0). The done condition holds: commits land
      through `ci/*` with every run green (since 2026-12-07; under D76
      the run before origin/master, such as ci.yml run 48952110096 on
      `ci/stack3` for master `3391457`, every job green on 2026-12-12),
      and the ruleset's state is recorded with its evidence in
      [testing-and-automation.md](docs/testing-and-automation.md#ci-as-the-gate)
      (never turned on; under squash merges it would need the check
      matched some other way). What "Left" names is open in items of its
      own: "Keep the trial `gui-windows` job or drop it" and "Whether
      master gets a ruleset" (Decisions waiting on the user),
      and "The tor tier in CI" and "`just ctl-fetch` end to end"
      (Workspace).

- [x] The automation endpoint and `kyubi-ctl` (D25, D26). Built (M1 to
      M3): `kyubi-automation` serves `hello`, `actions`, `do`, `keys`,
      `snapshot`, `screenshot` and `shutdown` on an owner-only named
      pipe behind the core's gate (AG-1 to AG-4), with the owner-only
      ACL from `kyubi-platform` (D35); `kyubi-ctl` has those subcommands
      plus `launch` (`--fixture`, `--fixture-file`, `--window`),
      `fixture login`, `peer send|wait`, `type`, `wait idle|text` and
      `logs` (`--since`, `--show`); the snapshot carries the view models
      (navigator, timeline rows with their account label, draft length,
      accounts), with text redacted to a length marker unless
      `--unredacted` in a fixture automation session. `do` and
      `screenshot` draw a frame first, because GPUI routes actions and
      rasterizes from the last frame drawn (found 2026-11-30). Built in
      M6 (2026-12-03): `--data-root`; session recordings under
      `target/kyubi-ctl/sessions/` and `replay` (volatile fields
      ignored); `find`; `snapshot --format aria` and `--panel`; the
      stale-build check (`just automation-build` writes a SHA-256
      sidecar, `launch` notes it in the root, and every later call adds
      `stale_build: true` when they differ, rather than comparing
      `hello`'s `build_id`, which is the same for every build); the idle
      engine (the app answers `idle` after drawing a frame, and
      `kyubi-ctl`'s settle rule waits for busy 0 and both revisions
      still for the quiet period; `do`, `keys` and `type` settle through
      it, with `--no-settle`, `--timeout` and `SettleTimeout`, in place
      of the fixed 150 ms); `fixture load` (a check of the seeded
      scenario, not a seeder) and `fixture reset`; peer state (session
      and crypto store per peer in `<root>/peers/<role>/` under a lock,
      `Busy`) and `peer react`; the Unix peer-credential check
      (`peer_creds().euid()` against the owner of the 0700 automation
      directory, under `cfg(unix)`, with a test only Linux CI compiles);
      `screenshot` refused outside a fixture automation session; the
      [app-automation skill](.agents/skills/app-automation/SKILL.md) and
      its companion [kyubi-ctl.md](docs/implementation/kyubi-ctl.md).
      Tested: `crates/kyubi-ctl/tests/ctl.rs` runs the binary against a
      fake endpoint (usage errors, `--data-root`, ASCII output, `aria`,
      `find`, `--panel`, recording and `replay`, `stale_build`), and the
      settle rule has unit tests. Run once by hand against the live,
      minimized window on the `empty` fixture (2026-12-03): `do` with
      and without `--no-settle`, `keys`, `wait idle`, `snapshot --format
      aria` and `--panel`, `find`, `screenshot`, `fixture reset`, and a
      `replay` of that session's recording against the reset instance,
      whose 11 steps all matched. Built in M6 (2026-12-06, protocol
      7): `{revision, frame}` on every
      answer from the app; `actions` with argument schemas, bindings,
      `available`, `--available`, `--filter` and a name; `do --panel`;
      `snapshot --root`, `--depth` and `--only tree|layout|focus`;
      `wait gone|focus|layout|action|account|revision`; `--pid`,
      `KYUBI_DATA_ROOT` and the bare scan with `AmbiguousInstance`;
      `just ctl` and `just dev-run`. Tested: `tests/ctl.rs` against the
      fake endpoint, and two T1b tests in `kyubi-e2e/tests/gui.rs` that
      launch a dev build against the harness, open `general`, send a
      message and read it back with `kyubi-ctl` alone, with `fixture
      load`, `peer send`, `peer react`, the peer store, every new
      subcommand, and on `empty` a `replay` against a reset instance.
      Left: `fixture load` as a seeder (only the `default` scenario
      exists, and the registration token it would need is in the
      fixture file `just e2e-up` writes, so the check it is now covers
      the one scenario); `fixture remove` against the live window (built
      2026-12-07 and tested against a fake endpoint, `tests/ctl.rs`); a
      live run of `peer verify` (built 2026-12-07, R8-A, as
      `peer <role> verify <room> [<other role>]`, through
      `kyubi_e2e_peer::verify`) against the verification panel, which
      waits for CI's automation build of the commit (R18-A); the
      release-artifact check's local binary scan, which needs
      `cargo build --release -p kyubi`, not run in M6 for want of disk
      beside the other builds. Its CI run passed on 2026-12-07
      (release-check.yml run 47748442497 on master `b6bf963`, Linux
      and Windows): the release graph holds no dev crate or feature,
      the release binary lacks the sentinel, and the automation
      binary, the positive control, has it. The bare scan's liveness
      asks the
      endpoint for `hello`, until the single-instance lock is designed.
      The decisions `kyubi-ctl` makes over plain data are the core's by
      D15. Specified 2026-12-07 as `kyubi-core::ctl`
      ([verification.md §35](docs/verification.md#35-kyubi-ctls-decisions),
      CT-1 to CT-11), in the frozen-spec commit "Freeze the spec of
      kyubi-ctl's decisions": where a call's root comes from
      (`root_source`), which discovery file of a root it uses under
      `--pid` (`discovery_choice`), what the scan chooses
      (`scan_choice`: one live root, `NoInstance` or
      `AmbiguousInstance`), the `wait` conditions (`text_present`,
      `text_gone`, `focus_matches`, `account_in_state`,
      `revision_reached`, `text_contains`, `action_available`) and the
      open dialogs with `blocking` (`open_dialogs`). `kyubi-ctl` calls
      each of them since 2026-12-07.

      Proved 2026-12-07 by the verus-prover, without changing a
      specification: the thirteen functions the frozen spec left
      failing (`discovery_choice`, `scan_choice`, `text_present`,
      `names_account`, `account_in_state`, `occurs_at`,
      `text_contains`, `action_available`, `open_dialogs` and the
      lemmas of CT-2, CT-3, CT-8 and CT-10), with the twelve Verus
      accepted as committed confirmed by the same gate run (3,097
      verified, 0 errors; ledger entry "kyubi-ctl's decisions",
      verified).

      Wired in the shell on 2026-12-07 (`kyubi-ctl`'s `main.rs` and
      `view.rs`): `resolve_root` reports the flags, whether the
      subcommand is `launch` and the variable (unset, empty or a value)
      to `root_source` and takes the path of the source it answers, with
      the two refusals as usage errors (the `launch` arm of `run` no
      longer refuses `--data-root` itself; clap still refuses
      `--data-root` beside `--fixture` or `--instance` before the core
      is asked); `discover` passes every discovery file it read, as
      (pid, started_at), to `discovery_choice` and takes the one it
      names; `scan_roots` sorts the roots, reports each as
      `NoDiscovery`, `Silent` or `Answered` to `scan_choice` and uses,
      or names as candidates, the roots it answers; each arm of `wait`
      passes what it read to its function (every string of the
      unredacted snapshot; the focus with the view of the panel of the
      focused number and the ref as parsed, by the parse `find_panel`
      uses; the accounts' refs and states with the argument as given;
      the revision; the layout part's ARIA text and the pattern, both in
      lower case; the action list); and `focus_part` passes the tree's
      nodes in document order, each with whether a panel's node stands
      above it, to `open_dialogs` and prints the dialogs it names and
      its `blocking`. None of these arms and functions compares for
      itself. `tests/decisions.rs` (ten tests) and `tests/ctl.rs`
      (seventeen) passed in CI on Linux and Windows (master `d6af243`'s CI run 47752327392, 2026-12-07).
      Since 2026-12-07 (M6 R5-B) the fake endpoint of `tests/ctl.rs`
      can serve the timeline with its send-as confirmation open, and
      `the_focus_part_names_an_open_dialog_and_blocks` checks that the
      focus part names that dialog with its panel's ref, role and name
      and gives `blocking: true`; first run by CI.

      Found 2026-12-07 while wiring the above: `find_panel` (`view.rs`)
      still decides whether a full ref's view is the view of the panel
      of its number, when `do --panel` and `snapshot --panel` resolve a
      ref (the tree and the focus part look the focused panel up by its
      bare number, which names no view). It is CT-5's view rule without
      the focus. Specified 2026-12-07 by the verus-specifier as
      `kyubi_core::ctl::find_panel`
      ([verification.md §35](docs/verification.md#35-kyubi-ctls-decisions),
      CT-12), in the frozen-spec commit "Freeze the spec of find_panel
      (CT-12)": it takes the layout's panels as `PanelSeen` (number and
      view) in the snapshot's order and the ref's number and named view
      as parsed (EX-5, [Q155](docs/open-questions.md#for-the-user)), and
      answers the place of the first panel of that number when the ref
      names no view or names that panel's view, and otherwise none.

      Proved 2026-12-07 by the verus-prover, without changing a
      specification: the private `panel_numbered`, `find_panel` and
      `lemma_ct12_a_ref_finds_the_panel_of_its_number_and_view`, with
      `view_allows` and
      `lemma_ct12_the_focus_matches_a_ref_that_finds_the_focused_panel`
      confirmed as committed (ledger entry "kyubi-ctl's decisions (the
      panel a ref names)", verified; the gate gave 3,168 verified, 0
      errors).

      Wired in the shell on 2026-12-07 (M6 R5-B): `kyubi-ctl`'s
      `find_panel` lists the layout's panels (`layout_panels`, region by
      region and each tree depth first, the order `panel_by_id` walks
      them) as `PanelSeen`s, passes them with the parts
      `panel_ref_parts` gives to the core's `find_panel`, takes the
      panel at the place answered and keeps no comparison of its own.
      `tests/decisions.rs` has the test of the rule (`ct12_`), and
      `tests/ctl.rs`'s `snapshot --panel` and `do --panel` tests run the
      wired lookup, a full ref with another view refused included; both
      first run by CI with this change.

      Left in `kyubi-ctl` and not specified: the parse of a ref (EX-5),
      the lower-casing before `wait layout` (EX-3), the names `empty`
      and `default` for what a call does not give, which answer each
      `wait` condition reads (the unredacted snapshot for `text` and
      `gone`), and the polling loop's timeout. Whether the ref's parse
      is the core's is [Q155](docs/open-questions.md#for-the-user).

      The two `kyubi-core` decisions the shell held or borrowed, the
      reveal decision and the settle rule, are in the core since
      2026-12-05 (under Done).
      Done when an agent can launch a dev build against the harness,
      open a room, send a message and read it back with `kyubi-ctl`
      alone, and the release-artifact check proves the endpoint is
      absent from release builds. Both halves hold in CI since
      2026-12-07: the gui test
      `gui::with_kyubi_ctl_alone_a_room_is_opened_and_a_message_read_back`
      passed on Linux and Windows (master `d6af243`, run 47752327392)
      and release-check.yml passed (run 47748442497). The item stays
      open for what is left above, which later M6 tasks own.

      Done 2026-12-12 (M6 R0). Both halves of the done condition hold,
      again on 2026-12-12: in ci.yml run 48952110096 (`ci/stack3` at
      `321f51c`, whose tree master `3391457` carries; every job passed),
      `gui::with_kyubi_ctl_alone_a_room_is_opened_and_a_message_read_back`
      passed in `gui-linux` and `gui-windows`, and release-check.yml run
      48941235629 (master `3152547`) passed. What "Left" names is open
      elsewhere: `fixture remove` against the live window in "Removing
      an account, and the marker colour after it"; "`kyubi-ctl fixture
      load` as a seeder", "A live run of `kyubi-ctl peer verify`", "The
      release-artifact check's local run", "The parse of a `kyubi-ctl`
      ref" (Q155) and "kyubi's single-instance lock on `<data>`" under
      Testing and automation. The rest of what `kyubi-ctl` decides
      outside the core (EX-3's lower-casing, the names `empty` and
      `default`, which answer each `wait` reads, the polling's interval
      and timeout) is recorded under "Not proved" in [verification.md
      §35](docs/verification.md#35-kyubi-ctls-decisions), not open work.

- [x] The privacy-and-security batch of that list (M6 R2-B), specified on
  2026-12-07 by the verus-specifier, one frozen-spec commit for each
  part. Each part says what the verus-prover is to prove, without
  changing a specification function, a `requires` or an `ensures` (loop
  invariants, `decreases` clauses, proof bodies and private helpers
  change none), and what the shell is to call. Done when the gate passes
  on every part, each ledger entry has its prover's line and outcome,
  and each function has its caller or an open item of its own.

  State at the tip of the six commits (2026-12-07): the gate on
  `kyubi-core` gives 3,136 verified and 27 errors, where it gave 3,097
  and 0 before the batch. The errors are the body obligations of the 22
  items the parts below name (Verus counts a loop apart from its
  function), none of them a well-formedness, trigger or API-safety
  error. `kyubi-socks` verifies, and clippy and the erasure builds pass.
  The readings the owner is to confirm are gathered in the item "Review
  what the M6 R2-B specifications read" under "Decisions waiting on the
  user".

  Proved 2026-12-07 by the verus-prover (M6 R3-B), without changing a
  specification function, a `requires` or an `ensures`: every item the
  parts below leave to it, so ST-11, ST-12, ID-15, EG-21, EG-22 and
  AT-10, AT-13, AT-15, AT-17, AT-18 and AT-19 are proved, and ID-11
  again under ID-15's encoding. The gate on `kyubi-core`, run in the
  prover's worktree, gave 3,207 verified and 27 errors at the tip of the
  six commits and 3,259 verified and 0 errors with the proofs. The
  figures above most likely come from a base without CT-12, RL-20 and
  the timeline list, whose specifications and proofs take master from
  3,097 to 3,168 verified: the batch adds 39 to either base (inferred
  from the counts, not checked by a run on that base). What is left is
  the shell's part of each, below.

  - The Unix mode
    ([verification.md §20](docs/verification.md#20-storage-decisions),
    ST-11 and ST-12; ledger entry "Storage decisions (the Unix mode)";
    commit "Freeze the spec of ST-11 and ST-12").
    - For the verus-prover: `mode_acceptable`,
      `lemma_st11_only_the_owner_gets_in` and
      `lemma_st12_only_six_bits_are_read` in `kyubi-core::storage` fail,
      each on a postcondition that relates two masks of one number.
      `mode_refusals` verifies as committed. Proved 2026-12-07, through
      a private lemma of `bit_vector` assertions about the masks.
    - For the shell: the startup check of
      [File permissions](docs/privacy-and-security.md#file-permissions)
      is not built. On Unix it reads `st_mode` of `<config>`, `<data>`,
      `<cache>` and each store's directory, asks `mode_acceptable`,
      refuses to open the store when the answer is no and says why from
      `mode_refusals`; the shell compares no bit itself. The test
      `st11_` in `kyubi-matrix`'s `tests/storage.rs` runs first in CI.
      Whether the check also reads the owner is
      [Q159](docs/open-questions.md#for-the-user).
  - The `matrix:` writer's encoding
    ([verification.md §4](docs/verification.md#4-matrix-identifier-and-uri-parsers),
    ID-15; ledger entry "Matrix identifier and URI parsers (the
    `matrix:` writer takes ruma's encoding)"; commit "Freeze the spec of
    ID-15").
    - For the verus-prover: `lemma_id15_format_writes_what_ruma_writes`
      in `kyubi-core::ids::uri` fails, on its body alone. `format`, its
      helpers and `lemma_id11_uri_round_trip` verify as committed, under
      the specifier's renaming of the round trip's private helpers from
      the old encoder to `to_encode`; run the gate, and trim what the
      renaming left that the proofs do not need. Proved 2026-12-07: the
      lemma, with one extensional assertion for each shape of the text
      (the two actions share one). Trimmed: the wrapper
      `lemma_encoded_has_no_stops` (its callers call
      `lemma_to_encode_bytes`), an assertion that repeated
      `lemma_read_via_item`'s postcondition, and two unused bindings and
      a `match` in `lemma_format_shape`.
    - For the shell: nothing calls `format` yet. A `matrix:` URI kyubi
      writes, when something does, comes from `format` alone. The tests
      `id15_` in `kyubi-matrix`'s `tests/matrix_to.rs` compare it with
      ruma's `MatrixUri` and run first in CI.
  - Detection as an input of the account policy
    ([verification.md §13](docs/verification.md#account-policy-and-accepted-urls),
    NP-9; ledger entry "Network decisions (detection as an input of the
    account policy)"; commit "Freeze the spec of NP-9").
    - For the verus-prover: nothing fails. `policy_check`,
      `env_in_force`, `lemma_np9_detection_off_is_a_plain_system` and
      `lemma_sr15_tor_is_required_on_the_system_in_force` verify as
      committed; run the gate and add the prover's line. Done
      2026-12-07: the gate confirmed them, and the ledger entry has the
      prover's line.
    - For the shell: built 2026-12-07 (M6 R4-A). The binary resolves
      `network.tor.detect_environment` of the application scope at
      startup (`resolved_detect_environment` in `kyubi`'s `main.rs`,
      which refuses the start when it does not resolve, as for
      `network.direct.ipv4_only`), the account manager takes it through
      `with_detect_environment`, and `ClientSpec::detect_environment`
      carries it to the one `policy_check` call in
      `kyubi_matrix::account`. Tested, by CI's run of the commit:
      `np9_build_client_reads_detection_from_its_setting` in
      `kyubi-matrix`'s `tests/account.rs` (a `tor` account on Tails
      refused as Tor over Tor with detection on, and admitted with it
      off, failing only for want of its Tor lease) and
      `the_detect_environment_setting_resolves` in `main.rs`; the tests
      `np9_` in `tests/policy.rs` run first. Left: onboarding is to ask
      `env_in_force` before it prefills a new `tor-external` account's
      endpoint or preselects a policy, and no onboarding form exists
      yet. Done when it does and a view test shows the Tails
      preselection made with detection on and not with it off.
  - Isolated slots, ICE servers, previews and media
    ([verification.md §13](docs/verification.md#isolated-slots), EG-21
    to EG-24; ledger entry "Network decisions (isolated slots, ICE
    servers, previews and media)"; commit "Freeze the spec of EG-21 to
    EG-24").
    - For the verus-prover: seven items of `kyubi-core::egress` fail,
      each on body obligations alone (a loop with a `decreases` and no
      invariant, lemmas with empty bodies): `isolated_slot`,
      `lemma_eg21_the_slot_of_an_account_and_a_host`,
      `lemma_eg21_a_slot_serves_one_account_and_one_host` and
      `lemma_eg21_an_opened_slot_is_reused` in `egress/slots.rs`;
      `ice_kept`, `lemma_eg22_only_tls_and_tcp_relays_are_kept` and
      `lemma_eg22_the_kept_uris_are_those_that_pass` in `egress/ice.rs`.
      `slot_serves`, `ice_keeps`, and all of `egress/media.rs`
      (`preview_requested`, `media_loads` and the lemmas of EG-23 and
      EG-24) verify as committed. Proved 2026-12-07: both loops got
      invariants, and the lemmas private helpers by induction over the
      list's first `count` items.
    - For the shell, isolated slots (`kyubi-net`): the route
      `Tor(PerDestination)` is refused as not wired. When it is built,
      `kyubi-net` keeps one list of the isolated slots it has opened or
      is opening, asks `isolated_slot` before every request under such a
      permit and acts on the answer before any await: on `Open` it adds
      the entry at once, with the ID and credentials it drew, and
      registers the slot as `per_destination`; on `Reuse` it takes the
      slot of that ID; a request on a slot still being registered waits
      and fails when the registration fails or the slot is gone, and
      never goes out on another slot; an entry leaves the list when its
      registration failed and when the view that needed it closes. Done
      when a test shows two requests for one pair made together on one
      slot, a second host on another, and a failed registration that
      leaves no entry.
    - For the shell, ICE servers: no calls module exists
      ([Calls](docs/privacy-and-security.md#calls)). One that is written
      splits each ICE server URI into its scheme and `transport` value,
      asks `ice_kept` and hands libwebrtc the URIs at the places it
      names and no other.
    - For the shell, previews and media (`kyubi-matrix`, `kyubi-ui`):
      nothing requests a URL preview, and media is fetched without
      asking. The one call site of `Media::get_media_preview` asks
      `preview_requested` first, with what reading
      `privacy.url_previews.server` gave and the room's encryption state
      as the SDK reports it. Every fetch of a media item or an avatar
      asks `media_loads` first, with what reading
      `privacy.media.autoload` gave, the two homeserver settings as
      SR-19 resolves them, the room's join rule, the account's
      membership of the room the item is shown in and whether the user
      clicked the item. Done when a view test shows an invite's avatar
      and a room preview's media waiting for a click under the default,
      and a T1a test shows no `/preview_url` request in an encrypted
      room with the setting on.
    - The tests `eg21_` and `eg22_` in `kyubi-net`'s `tests/slots.rs`
      and `eg23_` and `eg24_` in `kyubi-matrix`'s `tests/media.rs` run
      first in CI. Whether media of other servers, and items of no room,
      should load is [Q160](docs/open-questions.md#for-the-user).
  - The attachment processing step
    ([verification.md §17](docs/verification.md#17-attachment-decisions),
    AT-9 to AT-17; ledger entry "Attachment decisions (the processing
    step)"; commit "Freeze the spec of AT-9 to AT-17").
    - For the verus-prover: seven items of `kyubi-core::attachment`
      fail, each on body obligations alone:
      `lemma_at10_an_unprocessed_item_gets_the_permits_answer` in
      `attachment/action.rs`; `starts_with`, `kept_places`,
      `lemma_at15_nothing_after_the_end_is_written` and
      `lemma_at13_only_the_alpha_and_animation_flags_stay` in
      `attachment/keep.rs`; `orientation_exif` and
      `orientation_of_block` in `attachment/orient.rs`. The other
      functions and lemmas of the three files verify as committed.
      Proved 2026-12-07: loop invariants, private helpers for AT-15 by
      induction, `bit_vector` assertions for AT-13, and a witness among
      the findings for AT-10.
    - For the shell (`kyubi-media`): built 2026-12-07 (M6 R4-A), as
      `kyubi_media::process`, with the tests in `tests/pipeline.rs`,
      which run in CI. What it does, against the paragraph below: it
      sniffs, parses with the real parsers into an `Inventory`
      (`src/inventory.rs`), asks `attachment_action` and does what it
      answers. `Strip` of a JPEG, PNG, WebP or GIF image lists the
      file's parts in order (kyubi's own JPEG and GIF walks, img-parts'
      PNG and WebP chunks, the chunks inside each `ANMF` frame), asks
      the four verdicts, `kept_places` and `webp_flags`, and inserts
      `orientation_block`'s block through img-parts; `Strip` of audio
      removes the tags `lofty` reads. The re-parse of what it wrote is
      the inventory handed on, and leaves out exactly an EXIF block
      `orientation_of_block` recognises. A part a keep list drops is a
      finding of the item as given
      ([Q187](docs/open-questions.md#for-the-user)), and a type with no
      parser counts as failed
      ([Q186](docs/open-questions.md#for-the-user)). Tested:
      `a_stripped_jpeg_with_an_orientation_passes_the_permit` (the
      clause below), and PNG, animated GIF, WebP, audio, text, WebM, PDF
      and ZIP items. Left: `ReEncode` decodes, orients and converts to
      sRGB (`decode::prepare`) and stopped there until D290 (Done,
      "Pictures are sent by default"). `ReEncode` of HEIC or AVIF and
      `Strip` of video return `MediaError::FfmpegNotBuilt` (the HEIC and
      AVIF item under Workspace). The corpus test of section 17's row
      runs through the real parsers since 2026-12-07 (M6 R5-A,
      `tests/corpus.rs`): 20 files that ffmpeg, ExifTool and Python's
      zipfile wrote with made-up metadata (`scripts/media-corpus.sh`),
      first run by CI. `kyubi_media::Prepared` is the processed item the
      send permit's `item` names: only a run of the step builds one, so
      the inventory the permit reads and the bytes uploaded come from
      the same run. As specified: the processing step sniffs an item,
      parses it into an `Inventory` and asks `attachment_action`, then
      does what it answers and nothing else. For `Strip` of an image it
      lists the file's parts in order, asks `jpeg_verdict`,
      `png_verdict`, `webp_verdict` (also of the chunks inside an
      animation frame) or `gif_verdict` for each, asks `kept_places`
      which to write, and for a WebP file writes the `VP8X` flags
      `webp_flags` gives. For `ReEncode` it applies the transform
      `orientation_transform` names; for `Strip` it inserts the block
      `orientation_block` gives, when it gives one. The independent
      re-parse leaves an EXIF block that `orientation_of_block`
      recognises out of the inventory it hands `attachment_permit`, and
      lists every other as a finding. It compares no marker, chunk type,
      flag or tag value itself. Done when the corpus test of section
      17's row runs through the real parsers and a test shows a stripped
      JPEG with an orientation passing the permit with no finding.
    - For the verus-specifier, found while writing these: two decisions
      of the image pipeline have no core function. The size an image is
      scaled to, from its width and height,
      `privacy.attachments.max_dimension` and whether original quality
      was asked for, with the rounding; and whether the output is JPEG
      or PNG, from whether the image has alpha. Both are specified and
      asked since 2026-12-22 (D290).
    - The tests of `kyubi-media`'s `tests/processing.rs` run first in
      CI. Three readings of the action are
      [Q161](docs/open-questions.md#for-the-user).
  - The saved-file name
    ([verification.md §17](docs/verification.md#17-attachment-decisions),
    AT-18 and AT-19; ledger entry "Attachment decisions (the saved-file
    name)"; commit "Freeze the spec of AT-18 and AT-19").
    - For the verus-prover: four items of
      `kyubi-core::attachment::saved` fail, each on body obligations
      alone: `trimmed_len`, `saved_name`,
      `lemma_at18_the_extension_is_the_sniffed_types` and
      `lemma_at19_never_a_name_the_shell_interprets`.
      `shell_interpreted` verifies as committed. vstd's
      `encode_utf8_concat` gives the bytes of an appended extension.
      Proved 2026-12-07, by the cases the specifier read: every answer
      ends in a full stop and an allow-list extension or in `.bin`,
      whose last two bytes end none of the six extensions. `network`
      gained a crate-private lemma, `lemma_ends_folded`, that states
      `ends_folded`'s definition for proofs outside `network`, which do
      not see its body.
    - For the shell: no "Save as" exists. When it does, the save dialog
      pre-fills what `saved_name` answers for the type sniffed from the
      file's bytes and the name the event carries, and the shell
      compares no extension itself. The tests of `kyubi-media`'s
      `tests/saved.rs` run first in CI. Which further extensions the
      shell interprets, and whether the rest of the name is cleaned, are
      [Q162](docs/open-questions.md#for-the-user).

  Done 2026-12-12 (M6 R0). The gate passes on every part: the proofs are
  `6e4cd32`, and the `verify` jobs passed on Linux and Windows in ci.yml
  run 48952110096 (`ci/stack3` at `321f51c`, whose tree master `3391457`
  carries; every job passed, 2026-12-12). Each ledger entry has its
  prover's line, and each function has its caller or an open item of its
  own. NP-9's `policy_check` and the processing step are called
  (`kyubi-matrix`'s account client, `kyubi_media::process`), and the
  `st11_`, `id15_`, `np9_`, `eg21_` to `eg24_` tests and `kyubi-media`'s
  `processing::` and `saved::` tests passed in that run. Open in items
  of their own under Verified core: "The Unix startup check of file
  modes", "Previews and media ask the core first", "Isolated slots for
  the per-destination Tor route", "ICE servers from `ice_kept`", "The
  saved-file name in a "Save as" dialog", "Onboarding asks
  `env_in_force`" and "The size and format of a re-encoded image, for
  the verus-specifier" (done, "Pictures are sent by default").
  `format`'s caller (ID-15) is open in "Matrix links in the shell".

- [x] Verification requested by another user in a DM
      ([Verification](docs/accounts-and-crypto.md#verification)). The
      T1a test covers kyubi as the requester only. The actor's handler
      for an incoming in-room request, and the reuse of a request that
      the room subscription delivers again, run in no test. Written
      2026-12-07 (R8-A), its first CI run pending:
      `a_peer_user_asks_kyubi_to_verify_in_the_room_they_share` in
      `kyubi-e2e/tests/e2ee.rs`: a peer user asks in the direct room the
      two share and starts SAS, through `kyubi_e2e_peer::verify` (the
      code of `kyubi-ctl peer verify`), and kyubi accepts both through
      the actor and confirms. It checks the device trust on both sides,
      not the identities yet. Done when a T1a test has a peer user
      request verification in a DM it shares with kyubi, kyubi accepts
      through the actor, and both identities end verified with one flow.
      CI, 2026-12-07: the test passed in its first two runs (`ci/r8a`
      run 47914476125 and master `0a129d9`), then timed out at its
      150-second step waiting for the peer's request twice, on master
      `7169c62` (run 47929876229) and on `ci/stack2` (run 47927032527),
      and passed when each failed job was run again. So it is flaky; the
      late in-room events (open item) are the likely cause (inferred,
      not traced). *2026-12-12 (M6 1A):* it failed the same way on
      master `3152547` (run 48941235591). The whole 150 seconds went by
      at the first step, so the request was lost, not late. A traced run
      showed why (Q247, and its open item): the request was the peer's
      first event in the room and came with a new room key, and kyubi's
      sync brought the event before the key, so it did not decrypt and
      the SDK never handed it to the verification machine. The test now
      has the peer set up cross-signing first; kyubi opens the room and
      sends, which fetches the peer's keys; and the peer sends a message
      that kyubi shows decrypted, all before the peer asks. It now also
      waits for both identities to end verified. With the room open
      before the flow, the flow's subscription is no longer new, so the
      redelivery of a request that a new subscription causes is no
      longer sure to run in this test. *Done 2026-12-12 (M6 1A):* CI run
      48958250914 on `ci/flake-1a`, whose commit has the change's tree,
      passed its `e2e` job three times in a row (jobs 150581198157,
      150586579132 and 150588104046), the test taking 33.2, 64.3 and
      32.9 seconds and ending with both identities verified on both
      sides; every other job and `gate` passed each time. The test
      follows one flow id from the request to `SasDone`; that no second
      flow appears when a request comes again is left to the redelivery
      item. An earlier version without the peer's sync of kyubi's
      message passed three times too (run 48954771577) but failed once
      in a diagnostic run (Q247).

- [x] `e2ee::a_second_device_recovers_and_reads_old_messages_from_the_backup`
      timed out once (reported 2026-12-04, in a `just e2e --tier real`
      run) waiting for the second device to be cross-signed. Not
      reproduced on 2026-12-04: it passed nine times, once in a full
      `just e2e --tier real`, five times alone (6.8 to 11.9 s) and three
      times with the whole T1a set running in parallel (9.3 to 11.4 s),
      on one Windows machine against the WSL tuwunel. Another agent's
      `just e2e --tier real` was running when the reported timeout
      happened, so that run shared the machine and maybe the harness.
      The cause, from matrix-sdk 0.20.0's source: the account's
      `VerificationState` becomes `Verified` only in
      `update_state_after_keys_query`, after a `/keys/query` response
      that lists the user's own devices (`encryption/mod.rs`), and after
      `recover()` signs the device that query waits for the next sync to
      report the device-list change, which comes with sliding sync's
      long poll, the delay `TO_DEVICE_STEP` (150 s) already allows for.
      The step waits only `STEP` (60 s). Two fixes, not yet chosen: give
      the step `TO_DEVICE_STEP`, with that reason; or have the actor ask
      `Encryption::request_user_identity` for its own user after a
      successful `Recover`, one `/keys/query` to the account's own
      homeserver (egress row 1), so the device shows as cross-signed at
      once in the app too. Done when one is in and the test has passed
      repeated runs under load. *2026-12-12 (M6 1A):* the first is in.
      The step waits `TO_DEVICE_STEP`, and the test says why. The actor
      route was left because `actor.rs` was held by another task.
      *Done 2026-12-12 (M6 1A):* repeated runs under load: the test
      passed in all six `e2e` jobs of runs 48954771577 and 48958250914
      on `ci/flake-1a` (three attempts each), in 6.6 to 7.5 seconds,
      each job running the whole T1a set.

- [x] The parse of a `kyubi-ctl` ref (from "The automation endpoint and
      `kyubi-ctl`", now under Done). `kyubi-ctl` splits a panel ref into
      its number and view itself, under EX-5, and passes them parsed to
      the core's `find_panel` (CT-12) and `focus_matches` (CT-5)
      ([verification.md §35](docs/verification.md#35-kyubi-ctls-decisions)).
      Whether the parse is the core's is
      [Q155](docs/open-questions.md#for-the-user). Done when Q155 is
      answered and, if the core is to parse, `kyubi-ctl` calls it and
      keeps no parse of its own. Closed 2026-12-12: the owner answered
      Q155 that the parse stays in `kyubi-ctl` (EX-5), a development
      tool's own text, so nothing changes; the core keeps `find_panel`
      and `focus_matches` over the parsed ref.

- [x] `privacy.clipboard.secret_clear_secs` and
      `privacy.clipboard.mark_messages` as registered settings
      ([privacy-and-security.md, Defaults](docs/privacy-and-security.md#defaults)).
      Done 2026-12-12 (M6 task 2C): both are in `kyubi-settings`'s
      `groups.rs` as the group `privacy.clipboard`, with their scopes
      (`application` and `room`), `replace`, and `mark_messages`' safety
      order `true` ⊑ `false`; the registry tests check the keys,
      defaults, scopes, merge kinds and the order, and the schema
      snapshots carry them. The verification panel's clear step reads
      `secret_clear_secs` at each copy for its timer and notice (view
      test `the_secret_clear_step_reads_its_setting`: with 5 set, not
      cleared at 4 seconds, cleared at 5; type-checked by clippy, first
      run by CI, as it links GPUI). Reading `mark_messages` is the open
      item "`privacy.clipboard.mark_messages` read when message text is
      copied".

- [x] `encryption.receive_from` as a registered setting
      ([accounts-and-crypto.md](docs/accounts-and-crypto.md#settings-fixed-when-the-client-is-built)).
      Done 2026-12-12 (M6 task 2C): registered in `kyubi-settings`'s
      `encryption` group with max scope `account`, `tighten-only` and
      the safety order `cross-signed`, `cross-signed-or-legacy`,
      `any-device` (registry tests; schema snapshots; resolver test
      `receive_from_resolves_per_account_and_only_tightens`, which also
      shows an application `cross-signed` clamping an account's
      `any-device`). `main.rs`'s `restore_inputs` resolves it in each
      registry account's own context into `ClientSettings::receive_from`
      (test
      `the_restore_resolves_receive_from_in_each_accounts_own_context`),
      and a new login takes the window's value through
      `Manager::with_receive_from`. The restore builds the client from
      that value, and the actor takes its seat in the key pool with the
      value read back from the built client's `decryption_settings()`:
      the test `a_restored_account_is_built_with_its_own_receive_from`
      restores an account added with the default as `cross-signed` and
      reads the pool's record (`KeyPool::receive_from`), and
      `build_client_takes_the_specs_receive_from` shows each value
      reaching the client's `decryption_settings()`. The registry and
      resolver tests ran locally; the three tests linking matrix-sdk are
      type-checked by clippy and first run by CI. Restarting the actor
      on a change is the open item "A changed `encryption.receive_from`
      restarts the account's actor".

- [x] The navigator's lists from the core.
  [verification.md §14](docs/verification.md#14-room-list) is rewritten
  for the navigator and `kyubi_core::room_list` is verified (2026-12-04,
  RL-7, RL-8, RL-10 to RL-15), tested from
  `kyubi-matrix/tests/room_list.rs`. Built 2026-12-05: the actor's
  `tab_filter` is one closure that converts each room to `RoomFacts`
  (its key from `Keys`, `left` when the SDK says `Left` or `Banned`, as
  its non-left filter reads it, `is_space` from the room) and asks
  `tab_lists` with the `SpaceFilter`s converted to `SpaceList`s
  (`top_level` is `level == 0`) when the tab or the space graph changes;
  `kyubi-ui`'s `Workspace::nav_tabs` asks `nav_tabs` over the browsed
  account's space keys. Also built 2026-12-05: when the browsed
  account's spaces change, `kyubi-ui`'s `workspace/nav_tab.rs` asks the
  core's `kept_tab_after` (RL-16) with the tab browsed, the kinds of the
  batch's changes and the spaces once the batch is applied, and browses
  the pinned tab when the answer names it. matrix-sdk-ui 0.20.0 replaces
  the joined spaces with a `clear` and an `append` under one lock
  (`spaces/mod.rs`, `update_space_state_if_needed`), and its batched
  stream can be polled between the two; the core answers a batch that
  ends in a clear with `Wait`, so the navigator keeps its tab while the
  spaces are briefly empty. Tests: `kyubi-matrix`'s `room_list::rl16_`
  and `kyubi-ui`'s `nav_tab::tests`. Left:
  - between the two batches the tab strip, which draws `nav_tabs` of the
    mirrored list, shows the pinned tab alone for a frame while the
    navigator stays on its space's tab. Specified 2026-12-07 by the
    verus-specifier as `kyubi_core::room_list::strip_after`
    ([verification.md §14](docs/verification.md#14-room-list), RL-20),
    in the frozen-spec commit "Freeze the spec of the tab strip over
    batches (RL-20)": from the kinds of a batch it answers `Hold` (the
    strip goes on showing the spaces it showed) exactly when
    `kept_tab_after` answers `Wait`, and `Show` (the strip shows the
    account's spaces as they are) otherwise. Nothing of RL-16 changed,
    and `nav_tab.rs` builds as it was.

    Proved 2026-12-07 by the verus-prover:
    `lemma_rl20_a_cleared_list_would_show_the_pinned_tab_alone`, with
    one assertion, and `strip_after` and the other two lemmas
    (`lemma_rl20_the_tab_browsed_is_on_the_strip`,
    `lemma_rl20_the_strip_holds_through_a_split_replacement`) confirmed
    as committed (ledger entry "Room list (the tab strip over batches)",
    verified; the gate gave 3,168 verified, 0 errors).

    Built in the shell on 2026-12-07 (M6 R5-B): each `AccountModel`
    keeps the spaces its strip shows (`strip`, key and name) beside its
    mirror `spaces`, both empty at first, and `AccountModel::apply`
    steps it on every batch of that account's spaces, browsed or not: on
    `Show` it takes the mirror as the batch left it, on `Hold` it keeps
    what it has. `Workspace::nav_tabs` (and so `step_tab`, `select.rs`
    and `space_browser.rs`), the navigator's snapshot (`tabs` and their
    names) and the drawn strip read `strip`; `tab_to_browse` still
    passes the mirror to `kept_tab_after`. The view test
    `workspace::view_tests::the_tab_strip_holds_through_a_replacement_in_two_batches`
    feeds a clear and an append in two batches through
    `AccountModel::apply` and `spaces_changed` and checks the snapshot's
    `tabs` (keys, names, selection) between and after them; it and
    `kyubi-matrix`'s `room_list::rl20_` tests are first run by CI.

  - a check of the live navigator through `kyubi-ctl` (the item "A space
    left other than from a space browser" under "Spaces: the rest of the
    module"). Built 2026-12-13 (M6 R6-C): the T1b step
    `space_left_elsewhere` in
    `gui::two_accounts_send_read_and_pool_keys_in_their_own_panels`
    browses account 2 on its `team` tab, has `kyubi-b` leave `team` from
    another device (`kyubi-ctl peer kyubi-b leave team`, a verb added
    for it, which logs that device out as `join` does), and waits until
    the navigator browses the pinned tab, the only one left, listing
    `planning`. Passed on Linux and Windows in CI run 49087813935 on
    `ci/t6c` (tip `4a0cff52`, landed as `f9cfa793`), 2026-12-13.

  Not planned until decided: the all-accounts rail item of
  [D38](docs/architecture.md#decision-records), proposed, with the
  coverage and per-account counts of RL-1 and RL-3 and the space union
  of RL-6, which section 14 lists as waiting; and unread counts on room
  entries, which `RoomEntry` does not carry. Done when the tab strip
  holds through a replacement and the live check passes.

  Done 2026-12-13: the tab strip's view test and `kyubi-matrix`'s
  `room_list::rl20_` tests pass in CI's test job, and the live check
  `space_left_elsewhere` passed in the GUI jobs on Linux and Windows,
  all in CI run 49087813935 on `ci/t6c` (tip `4a0cff52`, landed as
  `f9cfa793`). What is not planned until decided is tracked in the open
  items "Labels that need data the models lack" (unread counts on room
  entries) and "Reconcile the multi-account navigator with free split
  panels" (D38's all-accounts rail).

- [x] Reporting: the rest of the module
  ([Reporting](docs/features-and-mscs.md#reporting)). Built 2026-12-03:
  `kyubi-feature-reporting` (gate `Tiered` on v1.1, flag,
  `reporting::ReportRoom`, `ReportEvent` and `ReportUser` with bindings
  `space r r`, `space r e` and `space r u`), the actor's
  `kyubi_matrix::account::reporting` (room and event reports through the
  SDK, user reports as ruma's `report_user`, ruma choosing the stable or
  unstable path, `M_UNRECOGNIZED` refreshing the server facts), the
  report dialog in the timeline panel
  (`kyubi-ui/src/workspace/reporting.rs`), and egress inventory row 43,
  with mock-server tests and a T1a test. Done when each item below is
  built with its test, or recorded as not planned. Left:
  - Reporting a pooled row asks first
    ([D56](docs/architecture.md#decision-records)). Built 2026-12-04:
    the panel asks before it opens the report dialog, and the actor asks
    the core's `needs_confirmation` (KS-24) again. Tested 2026-12-07 (M6
    R1-C):
    `workspace::view_tests::pin_unpin_and_report_on_a_pooled_row_ask_first`
    (the report of a pooled row asks before its dialog opens, and the
    report sent from the dialog carries the confirmation). It passes in
    CI's test job (among others in CI run 49087813935 on `ci/t6c` (tip
    `4a0cff52`, landed as `f9cfa793`)).
  - Reporting from a member list, and reporting a room the account has
    not joined from a room directory entry. Built 2026-12-07 (M6 S6a,
    the owner's decision of 2026-12-06 that M6 builds a member list
    view): `reporting::ReportUser` in the members view (`space r u` in
    `Members && !Input`, palette `Timeline || Members`) opens the report
    dialog in the members panel for its selected member
    (`kyubi.panel.members.<p>.report`, the model's `report`), and the
    actor reports the member by its interned key
    (`reporting::Subject::Member`, the user ID from the interner;
    `ReportError::NoSuchMember` for a key it never made). Tests:
    `kyubi-matrix`'s `reporting::a_member_is_reported_by_key`,
    `kyubi-ui`'s
    `workspace::view_tests::the_members_view_lists_the_room_and_reports_a_member`
    and `kyubi-feature-reporting`'s module test (the binding); the
    members view itself is the item "The members view" below. Left: a
    T1b step that reports a member through `kyubi-ctl`. Built 2026-12-13
    (M6 R6-C): the T1b step `report_from_timeline_and_members` in
    `gui::two_accounts_send_read_and_pool_keys_in_their_own_panels`:
    `peer-a` invites `kyubi-a` to the seeded `hall` (`peer-a` and
    `peer-b`, a moderator at level 50), `timeline::OpenMembers` lists it
    with the account once and the moderator, and `space r u` on another
    member opens the members view's report dialog for that member; the
    homeserver takes the report (the first `account.report_*` record
    after it is `account.report_sent`). Passed on Linux and Windows in
    CI run 49087813935 on `ci/t6c` (tip `4a0cff52`, landed as
    `f9cfa793`), 2026-12-13. Built 2026-12-06 (M6 S5c):
    `reporting::ReportRoom` in the navigator, which is the room list in
    this build (`space r r` in `Navigator && !Input`), reports the
    selected room through the browsed account, an invited room included
    since the navigator lists invites (Q137); the dialog is the
    navigator's (`kyubi.panel.navigator.<p>.report`, the snapshot's
    `report`). Tests: `kyubi-ui`'s
    `workspace::view_tests::the_navigator_reports_its_selected_room`,
    `kyubi-feature-reporting`'s module test (the binding), and the T1b
    step `report_from_navigator` in
    `gui::two_accounts_send_read_and_pool_keys_in_their_own_panels`.
  - Whether `features.reporting` may be turned off at all was
    [Q151](docs/open-questions.md#for-the-user) (2026-12-06), answered
    by the owner the same day: the flag stays an ordinary module flag,
    as built (on by default, merge kind `replace`, so a user or a space
    layer can turn it off). Nothing is left of it.
  - A T1b test that reports from a timeline panel through `kyubi-ctl`
    (the navigator's is built, above). The dialog's view test is built
    (2026-12-06, M6 S5a):
    `workspace::view_tests::the_report_dialog_sends_through_the_panels_account`
    (the reason sent through the panel's account, the notice, the dialog
    closed; a cancelled one sends nothing). Built 2026-12-13 (M6 R6-C):
    in the same step `report_from_timeline_and_members`, `space r e` on
    `peer-a`'s row in account 1's `hall` timeline opens the timeline's
    report dialog for that row, and the homeserver takes the report.
    `report_from_navigator` now also waits for the first report outcome
    after its own report, so an earlier report's outcome answers for
    none of them. Passed on Linux and Windows in CI run 49087813935 on
    `ci/t6c` (tip `4a0cff52`, landed as `f9cfa793`), 2026-12-13.

  Done 2026-12-13: every part above is built with its test, recorded as
  answered or not needed, and the tests passed in CI run 49087813935 on
  `ci/t6c` (tip `4a0cff52`, landed as `f9cfa793`), the GUI jobs on Linux
  and Windows included. A room the account has not joined is reported
  from the navigator, which lists invites (Q137); this build has no room
  directory view.

- [x] `kyubi-ctl fixture load` as a seeder (from "The automation
      endpoint and `kyubi-ctl`", now under Done).
      `fixture load <scenario>` checks the seeded scenario and lists its
      users and rooms; it seeds nothing, where
      [testing-and-automation.md](docs/testing-and-automation.md#test-account-control)
      has it seed the running harness or check that `just e2e-up` did.
      Only the `default` scenario exists, which `just e2e-up` seeds, and
      the registration token a seeder needs is in the fixture file
      `just e2e-up` writes. It waits on a second scenario
      (`e2e/scenarios/*.toml`, in "The end-to-end harness"). Done when
      `fixture load` seeds a scenario `just e2e-up` did not, with a
      test. Built 2026-12-13 (M6 12C): `fixture load <scenario> --seed`
      seeds `e2e/scenarios/<scenario>.toml` on the homeserver the
      fixture file names, with its registration token, under a new run
      ID, and writes the new fixture over the old one; without `--seed`
      it checks as before, so the choice is the caller's flag and no
      core decision (D15). The T1a test
      `scenarios::fixture_load_seeds_the_rooms_scenario_beside_the_running_one`
      seeds `rooms` beside the `default` stack and checks, through
      `kyubi-a`'s own client, the direct room in its `m.direct`, the
      encrypted rooms, the 500 messages and the pending invite, and that
      the answer names users and rooms by alias only; it passed in a
      local run of the real tier on Windows on 2026-12-13 (32 of 32).

- [x] CodeQL advanced setup's first runs
  ([testing-and-automation.md](docs/testing-and-automation.md#ci-matrix)).
  `.github/workflows/codeql.yml` and `.github/codeql/codeql-config.yml`
  were committed on 2026-12-07 without having run. Before the first push
  that carries them, default setup must be switched off, or the analyze
  step's upload is refused. Done when a run on master has passed for all
  three languages; the scanned-file list on the code scanning tool
  status page (or the uploaded SARIF) holds no file under the ignored
  paths; default setup's configuration, which stops running and keeps
  its alerts open, has been deleted from master, so the alerts in the
  ignored paths have closed; and alert 1 (`rust/access-invalid-pointer`
  in `kyubi-platform`'s ACL reader, whose entry reads were
  bounds-checked on 2026-12-07) is closed, or the reason it stays open
  is recorded here.

  Done 2026-12-13 (M6 task 15C), read through `gh run` and the code
  scanning REST endpoints that day (the record is in
  [testing-and-automation.md](docs/testing-and-automation.md#ci-matrix)).
  Default setup reads `not-configured`, and the workflow's runs on
  master pass for Actions, Python and Rust (run 49131938732 on
  `65d516ae`, among others). Its Rust job scanned 333 of 333 files, and
  `65d516ae` holds 479 `.rs` files, 146 of them under the ignored paths.
  That is a check by count, since the tool status page's file list is
  not served by the API; the latest analyses' SARIF names only files
  under `src/`, though it names only files with results. The alerts in
  the ignored paths closed without the deletion: each has one instance
  on master, under the workflow's `analysis_key`, `fixed` at the
  workflow's first Rust analysis (2026-12-07T12:25:50Z), and each was
  also dismissed as used in tests. So deleting default setup's
  configuration, whose 45 analyses are still listed on master, would
  close no alert; it is the owner's choice, made in the web interface,
  and needs nothing from the repository. Alert 1 is closed: dismissed as
  a false positive by the owner on 2026-12-07 and fixed at 11:40:25Z
  that day, when `52d9e0d3` moved the read to line 344, where alert 17
  (the same rule) was dismissed as a false positive too. Not part of
  this item: on 2026-12-13 alerts 18 to 20 (`rust/cleartext-logging` in
  `kyubi-ui`'s `src/contrast_tests.rs`, open since 2026-12-07) and 21
  (`rust/access-invalid-pointer` in `kyubi-platform`'s `src/unix.rs`,
  open since 2026-12-13) were open on master.

- [x] verify-heavy on Windows. CI's first run of `just verify-heavy`
  (2026-12-07, run 47910437402) checked kyubi-matrix's and kyubi-tor's
  island crates under the Verus driver on Linux, and on Windows stopped
  in kyubi-matrix with "Option 'edition' given more than once". CI's
  verify job ran `verify-heavy` on Linux only from then until
  2026-12-13. The cause, read in the pinned sources and reproduced on
  2026-12-13 (M6 task 15C;
  [verus.md](docs/implementation/verus.md#the-rustc-argument-file-on-windows-2026-12-13)):
  cargo 1.100's build-dir layout gives the driver one `-L dependency=`
  per dependency, 39,171 characters for kyubi-matrix, past Windows'
  32,767, so cargo passes the arguments in an `@` file; the driver adds
  `--edition 2021` when no unexpanded argument starts with `--edition`,
  and rustc then finds two. Cargo's private
  `__CARGO_TEMPORARY_BUILD_DIR_NEW_LAYOUT_OPT_OUT=1` shortens the
  command line (kyubi-core's gate passed with it locally). The upstream
  report is written in verus.md and not filed: filing it is the owner's
  decision. Done when the Windows job runs `verify-heavy` and passes,
  through the shorter command line or a Verus release that reads the
  argument file, or when the owner has filed the report and verus.md
  records it. Built 2026-12-13 (M6 task 15C): `just verify-heavy` sets
  the opt-out on Windows, building into target directories of its own,
  and CI's Windows verify job runs it again.

  Done 2026-12-13 (M6 task 15C): CI's Windows verify job first ran it on
  2026-12-13 (run 49147685512, job 151187089699, on `72d707c0`, a
  `ci/t15c-ci` push): `kyubi-matrix` and `kyubi-tor` each read 0
  verified and 0 errors, and the step passed in 7 min 13 s with no
  argument-file error. The recipe does not trace its Windows branch; the
  step checking `kyubi-core` and every other dependency again, as in a
  new target directory, shows it ran. The Linux job passed
  `verify-heavy` in the same run. What stays open, the private variable
  and the unfiled upstream report, is the item "verify-heavy's Windows
  workaround rests on a private cargo variable" above.

- [x] A ledger of unexpected check failures (the owner, 2026-12-18). The
  verification ledger records proof attempts; nothing records when a
  test, a property test, a fuzzer or a type check failed against the
  agent's expectation, or what the failure revealed, though several
  items here each note one such failure. Intended outcome: a ledger
  beside [verification-ledger.md](docs/verification-ledger.md) with a
  short entry per unexpected failure (check, kind, what it caught: a
  real bug, a wrong test, a flake, an environment fault), an AGENTS.md
  rule that agents add one in the commit that deals with it, and a
  periodic summary of which checks prevent bugs. Done when the ledger
  and its rule exist (AGENTS.md stays under its byte limit) and the
  first entries are in.

  Done 2026-12-18: [docs/check-ledger.md](docs/check-ledger.md) with
  three entries backfilled from failures this file recorded, D105, and
  the AGENTS.md rule (AGENTS.md at 20,539 bytes). The periodic summary
  of which checks prevent bugs waits until there are entries to sum.

- [x] A ledger of bugs found (the owner, 2026-12-18). Beside the failure
  ledger: each bug found in kyubi, however it was found (a check, an
  audit, the owner in the app), with the check that would have caught it
  earlier, so that the choice of checks rests on evidence. The
  verification ledger's field for exec bugs a failed proof exposed, and
  the audits' "what it has caught so far", are the nearest records
  today. Done when the ledger, its AGENTS.md rule and the bugs of this
  file's open items since 2026-12-18 are in it.

  Done 2026-12-18: [docs/bug-ledger.md](docs/bug-ledger.md) with B1
  (backfilled) and B2 and B3 (the open items of 2026-12-18 with a bug's
  cause: no sync after a lost network, the timeline's hover), D105, and
  the AGENTS.md rule.

- [x] The announcer's caller passes AN-9's inputs
      ([verification.md §34](docs/verification.md#34-announcements),
      AN-9 as restated for audit P-2 and amended after four audits).
      `kyubi-ui`'s `announcer::added_rows` converts the mirror's rows
      before the batch to `HeldRow { key, origin, divider }`, the diffs
      by `accounts::list_diff`, the carried rows to `CarriedRow` with
      their diff's place and key, and the actor's `carried` pairs to
      `KeyMove`s, variant for variant (the specifier's reading: no
      indexing, so D109's Kani harness does not apply). Done when a view
      or T1b test shows a message announced while an own message is
      failed and a remote event is shown, a known message moved by
      deduplication not announced, and a sync repeating older events
      after removing the held one announcing none of them, and the
      frozen spec is proved.

      Done 2026-12-19: `8d80c4c4a`, with `6665e0601` and `6eda60d1e`.
      `workspace::announcer::tests` has
      `a_message_ahead_of_a_failed_echo_is_heard`,
      `a_known_message_moved_by_deduplication_is_not_heard` and
      `a_sync_repeating_older_events_is_not_heard`, passing with the rest
      of the 18 AN-9 tests in run 50464825887; the frozen spec of
      `aadc30e22` proved in `5772afd0f` (gate run 50466712244). Fixes B29
      and B46 to B48.

- [x] AN-9's shell test after its restatement (P-2), for neither Verus
      role (D77). `an9_history_is_never_announced` and
      `an9_a_new_message_is_heard_and_history_is_not` in
      `crates/kyubi-ui/src/announce_tests.rs` held the rule as it was
      (no insert heard) and built `CarriedRow` with fields the restated
      spec no longer has. Expected answers from ui-and-keyboard.md (Live
      regions) and matrix-sdk-ui 0.20.0's placement of an event. Done
      when the tests pass on the proved body.

      Done 2026-12-19: the AN-9 shell task, neither Verus role, rewrote
      the AN-9 tests of `announce_tests.rs` with the conversion
      (`8d80c4c4a`, `6665e0601`), `an9_a_row_is_heard_once` and
      `an9_a_repeated_sync_is_not_heard_again` among them; with
      `workspace::announcer::tests`, 18 tests pass in run 50464825887
      against the body of `85e0dc4e7`, which the trims to `5772afd0f`
      changed in proof hints only. The row "Announcements" of
      verification.md's *Property tests in the shell* stays partial for
      AN-9.

- [x] **The timeline panel reads its rows on screen from its list's latest
  layout, steps when what it draws changes, and spreads requests of
  several accounts (TL-11, TL-15, TL-18, TL-19; readings 38 to 44).**
  Problem: `PageWatch::step` takes the mirror's rows and the first row
  on screen as the list drew it
  ([verification.md, Timeline list](docs/verification.md#36-timeline-list)).
  `kyubi-ui` passes a place kept from the latest scroll event, drops it
  after a batch, steps one panel, never steps after `again` (C-3), and
  never steps when a layout alone changes the screen. Outcome, in
  `crates/kyubi-ui/src/workspace/timeline_list.rs` and, for its
  top-aligned list, `workspace/focused.rs`:
  - each row element records its place and its bounds when the list
    prepaints it (for example a `canvas` child; `gpui-pre` 0.3.14, not
    run). `PanelList` keeps the frame's record, the last prepaint pass
    only (an autoscroll request breaks a pass off and starts another,
    list.rs 1309-1375);
  - the rows on screen are the recorded rows whose bounds meet
    `ListState::viewport_bounds()`. This leaves out a focused row off
    screen (list.rs 1239-1261). The lowest and highest of them give
    `first_visible` and `Screen { first, end }`, both `None` while the
    rows have changed since the record;
  - after each layout whose rows on screen or rows differ from the
    panel's previous step (its first layout included), the panel steps,
    deferred out of the draw. A move steps at once. After `answered`
    returns `true`, every panel in `panels_of(account, room)` steps;
  - the requests one frame's steps ask of more than one account go out
    by `fan_out_schedule`, a fresh OS seed per account, bounds
    `FAN_OUT_MIN_GAP` to 5 s until
    [Q378](docs/open-questions.md#for-the-user) is answered;
  - `j`, `k` and the paging keys pressed while the record is stale wait
    for the next layout, then call `move_selection` or `page_selection`
    with its screen;
  - `step_paging` passes `&rows` as `move_row` passes them.

  Done when view tests show:
  - twelve messages that fit ask after their first layout;
  - a second, taller panel on one timeline with six messages above its
    screen asks once;
  - with two panels on one timeline, rows first and then the answer, the
    panel at the top asks again;
  - two accounts' panels shown again by undoing a zoom ask one after the
    other, with a gap;
  - `j` pressed in the frame after a batch selects the oldest row on
    screen;
  - a focused row scrolled off screen is not counted.

  It lands with the frozen spec's proof. Rests on readings 33, 39 and 42
  (Q370, Q378).

  Done 2026-12-19: `513c8cd3f` (the rows on screen from the latest
  prepaint, the steps after a layout, a move and `answered`'s `again`,
  the fan-out, `j` and `k` waiting while stale, and the six view tests
  in `view_tests/paging.rs`), `6366dec00` (the record's revision
  compared first, which fixed B49, and a changed batch notifies),
  `65ae7ea50` (the taller panel by `Taller` and `Equalize`; the
  two-account test collapses both groups and restores them in one edit,
  since the shell draws no zoom), `858cc4363` (the fan-out's gaps
  `FAN_OUT_MIN_GAP_MS = 1_000` to `FAN_OUT_MAX_GAP_MS = 5_000`, B52) and
  `525197234` (the two-account test holds the gap to at least one
  second). Run 50465105043: `kyubi-matrix` 18 of 18, `kyubi-ui` 131 of
  131. Two parts moved to the item "The timeline's paging keys wait for
      the layout, and its two-account test under a zoom": the paging
      keys, which have no actions yet (Q272), and the zoom form of the
      two-account test.

- [x] Prove the thread place
      ([D330](docs/architecture.md#decision-records); LT-16, LT-30 and
      LT-43 as amended; ledger entry of 2026-12-22, "Workspace and
      layout tree (the thread place, tab mode without replacing, and
      link repair's wording)"). *Problem:* the specification is frozen
      and three bodies in `kyubi-core::layout`'s `open.rs` do not meet
      it: `create_plan_op` keeps the old target, `open_settle` makes no
      link and `thread_tab_op` ignores `replaces`. Until they do, `t`
      sets no thread place and `threads.tab_replaces` off does nothing,
      since the shell only calls the core, so this does not land without
      its proof. *Done when* the D89 audit is answered, the three bodies
      are proved, the whole crate passes under `--no-cheating`, the
      mutants planned in the entry are run, and B272 and B273 are
      closed.

      Done 2026-12-22: 5,944 verified and 0 errors under
      `--no-cheating`, 0 findings of `verus-api-check.py`. The audit's
      answers, the mutants run and the one private contract that had to
      change are in the ledger entry.

- [x] Hand-drawn thread places, in `kyubi-ui`, written by neither Verus
      role ([D77](docs/architecture.md#decision-records)), from
      ui-and-keyboard.md's "Threads beside their timeline" and D330 and
      not from the specification functions, as the layout row of
      [verification.md](docs/verification.md#property-tests-in-the-shell)
      describes: the arrangement, the focus and the links written out
      for a timeline's first and next thread beside another
      conversation, in a group too small to split, in a dock with and
      without a thread place, with the thread open already and with the
      open refused; one undo after each; `open_thread_tab` with
      `replaces` off in the centre, in a dock and with the thread open;
      and a closed group whose link has two groups to choose from, the
      nearest not the last in reading order. *Done when* the tests exist
      and pass on the proved body, and those for B272 and B273 fail on
      the frozen one.

      Done 2026-12-22: `tests/layout/thread_places.rs`, 14 cases, by the
      agent that answered the audit and had read the specification, so a
      weaker check than D77 asks. On the bodies as frozen, 7 fail, those
      for B272 and B273 among them.

- [x] Prove what a layout edit leaves alone, for the verus-prover
      (findings L1-3, L1-8 to L1-12, L2-1 and L2-10, bugs B274 and
      B275). Specified on 2026-12-22, audited
      ([D89](docs/architecture.md#decision-records)) and amended on
      2026-12-23 (ledger entry "Workspace and layout tree (what an edit
      leaves alone)", which names the seven functions whose obligations
      fail as frozen). No body is thought wrong. Done when all of
      `kyubi-core` verifies under `--no-cheating` with the contracts as
      frozen, or as changed with a reason in the entry, and the wrong
      bodies planned there have been run, by an agent in neither Verus
      role, and are refused.

      Done 2026-12-23: 5,994 verified and 0 errors under
      `--no-cheating`, 0 findings of `verus-api-check.py`; the mutants
      run and those not run are in the ledger entry.

- [x] Hand-drawn tests of what a layout edit leaves alone, in
      `kyubi-ui`, written by neither Verus role
      ([D77](docs/architecture.md#decision-records)), from
      ui-and-keyboard.md's
      [Edit operations](docs/ui-and-keyboard.md#edit-operations) and not
      from the specification functions: the weights, the order of the
      children, the tabs and active tabs, the docks, the zoom, the marks
      and the focus history written out before and after `split`,
      `split_out`, `open` beside a group on each side, `move`,
      `move_group`, `merge`, `close` of the zoomed group and of another,
      `close_account`, `prune` and `shape_only`. Among them the audit's
      inputs: 3,000 and 7,000 split beside the second; 2,000, 3,000 and
      5,000 with the third merged into the second; a hidden bottom dock
      through a move and a merge; 7,000 and 3,000 through `shape_only`.
      Owed among them for two bugs: B274, the right dock's last panel
      closed with a hidden left dock next in the focus history, through
      `close`, `close_group`, `close_account` and a load that drops
      panels, and with no other group in the history; and B275, `merge`
      and `merge_previous` of a group whose second tab is in front, into
      a group with several tabs, into one with the start panel, and of a
      group that holds the start panel. And the order: two rooms alone
      in two centre groups through `shape_only`, by the numbers of the
      start panels. Done when the tests run in CI's test job.

      Done 2026-12-23: `tests/layout/frames.rs`, 19 cases, by the agent
      that answered the audit and had read the specification, so a weaker
      check than D77 asks.

- [x] Tests for the specifications repaired on 2026-12-22 (the ledger
      entry "Keep lists, SOCKS acceptance, the rename dialog and removal
      runs"). Verus checks them against their author's reading alone
      (D77). Written by neither Verus role, from the design documents
      and not from the specification functions: (1) the rename dialog
      (`NameDialog`,
      [verification.md §5](docs/verification.md#5-device-name-generator),
      DN-14 to DN-16) in `kyubi-matrix`'s `tests/typed_name.rs`: random
      runs of its steps against a model written from
      privacy-and-security.md's sentences (a name goes out only after
      the warning, a flagged one only when the user confirmed that very
      name), with late flags of another dialog's account and text among
      them; fixed walks through the dialog are there since 2026-12-22,
      by the shell's author. (2) SOCKS acceptance (SX-12, §7) in
      `kyubi-tor`'s `tests/socks_properties.rs`: random handshakes of
      RFC 1928 and RFC 1929 with 1 to 255 methods, names, passwords and
      domain names of any bytes and lengths, 1 and 255 among them, and
      all three address types, each ending in `Connect` with its host
      and port. The four recorded handshakes are the only accepted ones
      today. (3) The keep lists (AT-12 to AT-14, §17) in `kyubi-media`'s
      `tests/processing.rs`: every chunk type the PNG and WebP
      registries name and random others, and every GIF introducer and
      label, dropped unless privacy-and-security.md lists them; today's
      test samples a few. Done when the three exist and pass on the
      proved bodies.

      Done 2026-12-23: the three tests are written and pass, by an agent
      that had read the specifications, so a weaker check than D77 asks;
      four planted faults are caught. The ledger entry names them.
