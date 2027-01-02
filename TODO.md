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
    the strip setting is off or nothing can convert it.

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
      GPUI it pins (upstream wait `gpui-component-1-1`). -
      **On screen.** A bundled COLRv0 face drawn in colour on macOS
      and Linux (D133's condition) is read in the sources, not seen;
      an automation screenshot on each settles it. Done when the
      citations name 0.3.0 or a dated earlier read, the 1.1.0 bump has
      landed, and the screenshots are recorded.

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
      takes `rsa` 0.10 (upstream wait `arti-rsa`; 0.49.0 does not, read
      2026-12-23) and the alert closes, or the alert is dismissed.

- [ ] A `deny.toml` skip list for duplicate crate versions, one entry
      per duplicate with its reason. The first lockfiles have about 110
      ([dependencies.md](docs/dependencies.md#the-first-lockfiles));
      `just deny` shows errors only until then, and `just deny-dups`
      lists them. Done when `cargo deny check bans` prints no
      `duplicate` warning that the skip list does not explain.

- [ ] Give the player's two C files damaged files in CI
      ([B1312](docs/bug-ledger.md)). *Problem:* `c/player.c` and
      `c/still.c` are the code of ours that a hostile file reaches
      first, and only a run by hand gave them damaged ones.
      *Intended outcome:* a nightly job builds both with FFmpeg under
      the address and undefined-behaviour sanitizers and gives them
      changed copies of `crates/kyubi-player/tests/files`. Done when it
      runs, and finds B1312 with its repair taken out.

- [ ] Take the policy out of the steps for a file
      ([D855](docs/architecture.md#decision-records)). *Problem:*
      `kyubi_matrix::account::attachments::settings` still takes the
      account's network policy, which decides nothing since no step runs
      a program of the user's. It stayed so that features that were
      waiting to land with calls of their own still compiled. For the
      same reason [configuration.md](docs/configuration.md) still has
      the row of `privacy.attachments.ffmpeg_path`, a setting that is
      gone (D852). *Intended outcome:* two arguments and no such row.
      Done when no caller passes a policy.

- [ ] Try HEIC pictures that phones wrote
      ([D856](docs/architecture.md#decision-records)). *Problem:* the
      decoder was tried with files that `heif-enc` and `avifenc` wrote,
      and with none of a phone, whose files have dozens of tiles, a
      profile of their colours and further pictures inside.
      *Intended outcome:* photos of an iPhone, a Samsung and a Pixel,
      taken for this and holding nothing of anybody's, show and are sent
      as their own gallery shows them. Done when each was, on Linux and
      Windows.

- [ ] Remove what an encoder writes between a video's pictures
      ([D855](docs/architecture.md#decision-records)). *Problem:* H.264
      and HEVC allow messages beside the pictures (SEI). x264 and x265
      write their version and settings there, and some camcorders the
      time and the place. A cleaned video keeps them.
      *Intended outcome:* messages of user data without a registered
      owner (payload type 5) are written over in place, in the samples
      and in `hvcC`, and those that carry captions or HDR stay. Whether
      a video then still has to ask is the owner's to say (D80). Done
      when a file by x264, one by x265 and one with a camcorder's
      message come out without them and play as before.

- [ ] The chord-only `standard` keymap preset
      ([D28, D50](docs/architecture.md#decision-records)). Built, with a
      test that each listed chord runs its action and that the palette
      reaches the rest. The modules' `space` sequences left it on
      2026-12-25, and their other bare keys stay
      ([D564](docs/architecture.md#decision-records)), as do the
      `ctrl-w` sequences ([Q203](docs/open-questions.md#for-the-user)).
      Left: a preset changed in a running session takes effect at the
      next start. Done when a changed preset is bound at once or the
      editor says that it waits.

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

- [ ] The navigator's selection when a room moves
      ([D824](docs/architecture.md#decision-records), NV-9). A room that
      moves to another space is in no list for a moment, since the
      rooms, the spaces and their children are told one after the other,
      or since the space's admin removes it before adding it elsewhere.
      The selection then goes to the row that takes its place and stays
      there. It should go back when the room is listed again, unless the
      user chose another meanwhile. While the navigator has the focus
      and new messages move the selected row out of sight, the list
      should scroll after it, as it does for the open room with
      `interface.navigator.follow_open_room` on. Done when the core says
      both and a view test covers each.

- [ ] The tests of the row a selection keeps and of the open room (NV-8
      to NV-13,
      [verification.md, 22](docs/verification.md#22-account-markers-and-selection-moves),
      [D77](docs/architecture.md#decision-records)). The independent
      check of `row_of`, `kept_row` and `follow` of
      `kyubi_core::navigator`, for neither Verus role, from D453 and
      D824 alone: every list of up to five rows of three rooms under two
      subspaces, before and after a change, and every run of up to four
      frames in which the setting, the open room, the filter and the
      list change. Done when the test is in `kyubi-ui`, passes on CI and
      has its row in verification.md's *Property tests in the shell*.

- [ ] The test of a space's row (NL-8, NL-9,
      [verification.md, 117](docs/verification.md#117-notification-levels),
      [D77](docs/architecture.md#decision-records)). The independent
      check of `kyubi_core::levels::space_row`, for neither Verus role,
      from D454 alone: every fold, level and kind of latest message of a
      space over up to three things under it with random marks, one of
      them the space again. Done when the test is in `kyubi-ui`, passes
      on CI and has its row in verification.md's
      *Property tests in the shell*.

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
      [ui-and-keyboard.md, Quick switcher](docs/ui-and-keyboard.md#quick-switcher)):
      threads that no panel shows, which the window can offer since the
      room's sidebar loads a room's threads (D610, 2026-12-23); and a
      room open in another window, marked "open in window N", whose
      `enter` focuses that window. Done when a view test goes to a
      thread and to a room of a second window by name.

- [ ] What the new-tab panel does not list yet
      ([D112](docs/architecture.md#decision-records)): threads, which
      the window can offer since the room's sidebar loads a room's
      threads (D610, 2026-12-23); and the start panel's recent contexts,
      once the start panel draws them. Done when a view test opens a
      thread from a new-tab panel and the start panel lists what the
      new-tab panel lists.

- [ ] An independent test of how a profile is renamed and deleted
      ([D243, D244](docs/architecture.md#decision-records), PF-17 to
      PF-24). *Problem:* the rules are proved, but nobody apart from
      their authors has tested whether the specification says what the
      design does, and the 30 planned mutants were rejected on the
      specifier's trial copy only. *Intended outcome:* the property
      tests and the mutation pass that component 92's first rules had
      (`profiles_tests.rs`). *Done when* both are in and the mutants are
      listed in [docs/verification.md](docs/verification.md).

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

  Done when each is built with its view test or turned down. The
  proposal is the upstream wait `sdk-custom-reactions`.

- [ ] What the message search and the room info view leave out
      ([D360 to D362](docs/architecture.md#decision-records), built
      2026-12-22). Proposed, each on its own:
  - a search of all accounts comes back with the layout as one of its
    own account (D892);
  - messages only the key pool can decrypt (D46), which a search counts
    as not decrypted, and stable polls (`m.poll.start`), which it does
    not read;
  - the paging keys in the list of messages found, and in the source
    panel;
  - a session on real accounts, which the automation endpoint refuses to
    start on (AG-1, AG-2; D156): its snapshot and its accessibility tree
    would give how many messages a search found with the words redacted,
    so guesses typed one letter after another would tell what they say.
    The same holds for the member list's filter;
  - the line "New messages" and the buttons to the newest message, the
    next mention and back in a thread panel and in an event panel, which
    a room's timeline has
    ([D520, D521](docs/architecture.md#decision-records)). A thread has
    a receipt of its own to open at. Done when both panels have what
    `view_tests/reading.rs` asks of a room;
  - what a feature module sends (a poll, for one) does not bring the
    view to the end, as a message, a picture and a sticker do (D521).
    Done when it does, asked through one function of the workspace;
  - a line above what came in while the computer slept with the room at
    its end. The rows come in as if they had just been written, and the
    room follows them (D520 waits for the first sync answers only at the
    start). Done when a room that was at its end before a resume stands
    at its first new message after it;
  - changing a room's avatar, where the account may. Its name and topic
    are in the Manage view (D471), which room info has a button to.

- [ ] A slow read receipt holds an account's other commands back.
      *Problem:* the actor (`kyubi-matrix`'s `account/actor.rs`) waits
      for the homeserver's answer to a read receipt or typing notice
      before it takes the next command, so with a homeserver that hangs,
      opening a room holds up the next click for as long as the request
      may take (seen in the running app on 2026-12-23; B706 fixed it for
      replied-to messages alone). *Intended outcome:* no command waits
      for the answer to one it does not depend on, and receipts keep
      their order. *Done when* a test leaves each such request
      unanswered and the next command still acts, and a stop still ends
      the request (D322).

- [ ] A mute waits behind what its account is doing. The account's actor
      takes one command at a time, and opening a room, joining one or
      preparing an attachment waits for the homeserver, so a mute set
      meanwhile is kept only afterwards (found by reading the code,
      2026-12-22; the wait was not measured). Intended: commands that
      only touch what is stored do not wait for the network. Done when a
      test with a slow homeserver sees a mute kept while a room opens.

- [ ] Drop the former setting keys before the first release
      ([D1191](docs/architecture.md#decision-records)). Kyubi still
      reads the keys that settings had before 2027-01-01, for the files
      of whoever ran it from source. Done when `RENAMED` is empty, the
      files of that time are rewritten, what is sealed for accounts and
      rooms among them, and a test shows that a file which requires Tor
      by the former key doesn't connect without Tor in silence.

- [ ] The window bar in a very narrow window. The field in the middle
      gives way down to 60 px (B1544), and the mark, the profile's
      button, the buttons for back and forward and the icon buttons give
      way to nothing. So in a window of some 320 px, or wider where
      Kyubi draws the window's own buttons, the last of them lie past
      its edge, the one that closes the window too. Decide what goes
      first, for instance back and forward and then the profile's name.
      Done when a view test finds every button that is drawn inside the
      window from 320 px on, with the window's own buttons and a second
      profile.

## Design language

- [ ] Draw the bundled emoji faces in colour on macOS and Linux
      ([D133](docs/architecture.md#decision-records)). D133 was built on
      gpui-pre 0.3.14, which took colour on macOS only from Apple Color
      Emoji and on Linux only from a face named `NotoColorEmoji`, so
      `kyubi_ui::emoji::platform` says bundled faces are drawn in colour
      on Windows only, and `appearance.icons.emoji`'s `twemoji` and
      `openmoji` (and `noto` and `blobmoji`, D212) draw as `system`
      elsewhere. gpui 0.3.0 (D137) reads colour from the font's tables:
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
      requires `=0.1.3` (upstream wait `gpui-unicode-properties`; GPUI's
      main branch no longer does, read 2026-12-23). Done when the crate
      is at 0.1.5 or later and
      `emoji::tests::the_newest_emoji_are_emoji` passes without the
      list.

- [ ] Decide on switchable icon themes
      ([D210](docs/architecture.md#decision-records)). The owner raised
      them on 2026-12-21 and chose Lucide as the default on 2026-12-22.
      `appearance.icons.emoji` switches the emoji face; icons have one
      set, whose thickness `appearance.icons.stroke` sets
      ([D600](docs/architecture.md#decision-records)). Since 2026-12-26
      a theme can bring icons of its own (D887), so a second set could
      be a bundled theme.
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
      of text site and each `appearance.icons.emoji` value, and reads
      from the shaped glyphs that a sequence with emoji presentation
      comes from a colour face and one with text presentation from the
      text face. Done when it runs in every `kyubi-ui` run on each OS.

- [ ] The second check of where threads open (LT-16, LT-20, LT-30 and
      LT-35 as amended for
      [D615](docs/architecture.md#decision-records)). *Problem:* the
      hand-drawn workspaces in `thread_places.rs` were written by the
      author of the specification. *Intended outcome:* tests in
      `kyubi-ui` by neither Verus role (D77), written from
      ui-and-keyboard.md's "Threads beside their timeline", with random
      runs of opens and jumps against the test's own model, and the
      mutation pass (D84). *Done when* both are in
      docs/verification-ledger.md.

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

      - two people with one name in a room told apart on the line under
        the room's name, which names the sender since 2026-12-23
        ([D452](docs/architecture.md#decision-records)), if the owner
        misses it there;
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
      sizes, 16 to 256 px, made by `scripts/make-icons.py`) as icon
      resource 1, which `gpui-pre-windows` loads for the window and the
      taskbar. Left: the `.icns` and the mascots on the start panel.
      *2026-12-21:* the mark is now the nine-stroke mark, and the `.ico`
      takes its sizes up to 48 px from `kyubi-icon-small.png`
      ([D129](docs/architecture.md#decision-records)); the `.icns`
      should do the same. *2026-12-23:* the Linux menu's PNGs, 16 to 512
      px, are in `packaging/linux/icons/` and go with the AppImage and
      `just app-install`
      ([D800](docs/architecture.md#decision-records)).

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
      face; (3) settled 2026-12-26: a chosen code font is used without a
      check, and the theme editor says what it has to tell apart
      ([D1009](docs/architecture.md#decision-records)); (4) a room alias
      may hold characters outside ASCII, whose look-alikes in other
      scripts no face tells apart
      ([Q397](docs/open-questions.md#for-the-user)); (5) see the sender
      line drawn in a screenshot on CI at a narrow width, where the view
      tests' text system gives every glyph one width. Done when (1)
      carries no ID into a label or snapshot and draws it in the code
      font, Q397 is answered and built (answered 2026-12-20 as D124;
      built with the item "Identifier escapes, component 48"), and (5)
      is recorded with its date.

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
  ([D430 to D439](docs/architecture.md#decision-records), built
  2026-12-22 and 2026-12-23). Each of these is missing, not broken; done
  when each is built or refused with its reason in the design documents.
  - An unread reply in a thread from before the start, a mention too, in
    a room whose main timeline is read and whose counts say nothing: the
    look ends at the receipt there, or is not made
    ([D434](docs/architecture.md#decision-records)). That is every
    encrypted room, and one that is not encrypted where the homeserver
    does not count or what it counts does not fit the room's level
    ([IB-15](docs/verification.md#110-the-inbox)). matrix-sdk 0.20.1
    lists a room's threads only after a request.
  - A message edited after it arrived keeps its first text in the inbox.
  - "Next unread" opens the room, not its first unread message.
  - The tab of requests to join has no ticks: several people are
    answered at once in the members view of their room alone
    ([D1080](docs/architecture.md#decision-records)).
  - "Did this notify?" (D342) does not answer for a message selected in
    the inbox.
  - A ban that is lifted while kyubi is closed is not heard of where the
    homeserver does not send the room again (Tuwunel, tried 2026-12-26):
    the entry still says banned, and "Join again" stays away. An
    invitation, or a join by address, gets the user back in
    ([D438](docs/architecture.md#decision-records)).
  - A ban from a room one was never in is not listed on Tuwunel, which
    says nothing of it in the sync kyubi has (2.1.0, tried 2026-12-26;
    [D439](docs/architecture.md#decision-records)).
  - A message of the user's own that somebody else deleted is not listed
    where this computer has no copy of the message, nor one that was
    deleted while kyubi was closed further back than the look through
    its room goes. A deleted edit counts as a message, and a deleted
    reply in a thread is looked for in its room, since the copy that is
    left says neither. Deletions for one reason that are found after a
    later one for another stand one by one, since each is compared with
    the room's newest entry alone (IB-36; seen in the running app on
    2026-12-27, for what was deleted before the start)
    ([D1081](docs/architecture.md#decision-records)).
  - Being removed or banned is told in whichever words the homeserver
    gives. Rooms left from another device while kyubi was closed are
    told as "no longer in this room" by a homeserver that does not know
    `format=event` (specification v1.16)
    ([D438](docs/architecture.md#decision-records)).
  - The test of `kyubi_core::inbox` that does not come from its
    specification, by neither Verus role
    ([D77](docs/architecture.md#decision-records)); what it covers is in
    [verification.md](docs/verification.md#property-tests-in-the-shell),
    the row "The inbox", which since 2026-12-26 also asks for IB-26 to
    IB-40 and the third tab
    ([D438, D439, D742, D1080, D1081](docs/architecture.md#decision-records)).

- [ ] **See the native looks on real screens** (D1220 to D1225). Every
      part of
      [the plan for native looks](docs/plans/native-platform-looks.md)
      that is built was tested in view tests and, where it says so,
      looked at in pictures of a virtual display. Done when somebody has
      used Kyubi with the themes Fluent on Windows 11, macOS on macOS,
      Adwaita on GNOME and Breeze on KDE Plasma, each in light, dark and
      high contrast, with one room and with a split, and what was wrong
      is mended or listed here. The accent colour, the materials, the
      window's buttons and the title bar are what most needs a real
      screen.

- [ ] **Menus in windows of their own on macOS and Wayland** (D1225,
      proposed). `labs.native_menus` does nothing there. GPUI 0.3.0 has
      an anchored pop-up window on Wayland alone, and on macOS a panel
      that takes no activation. Done when each draws the menu with the
      system's blur behind it and its own corners, takes no keys, and
      ends with the main window's attention, or when a dated note says
      why it can't.

- [ ] **Glass behind the navigator alone on macOS**
      ([plan, §4.3](docs/plans/native-platform-looks.md#43-kyubi-ui-nativeview-glass-acrylic-popups-chrome-and-cards),
      proposed). The theme `macos` asks for `liquid-glass` and gets the
      blur of the whole window. Done when a native view draws it under
      the navigator, and is gone while Reduce Transparency is on.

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
      [Q314](docs/open-questions.md#waiting-on-upstream), upstream wait
      `accesskit-splitter`). Since 2026-12-14 the contract test expects
      that refusal on Windows (both steps refused with that HRESULT, the
      weights unchanged) and fails once a step goes through; Linux still
      asserts the move. In CI run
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

- [ ] What a `do` answers: the two readings only the owner can confirm
      ([Q331](docs/open-questions.md#for-the-user)). Built and proved as
      today's behaviour (`kyubi_core::action_answer`, AG-9 to AG-12): an
      action that made an edit and also left a refusal answers
      `dispatched`, and a status text is a refusal when it starts with
      `Refused`. Done when the answers are recorded and the code and the
      three tests that pin today's readings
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

- [ ] The live-region announcer: what is left. Messages, failed sends
      and a lost Tor connection are announced (`workspace/announcer.rs`,
      AN-1 to AN-11). Left is the owner's word on what section 34 of
      [verification.md](docs/verification.md#34-announcements) reads: a
      sender without a display name is named by their user ID, as the
      row does; messages that waited for a room the focus left are
      dropped; assertive announcements are not rate-limited; and typing
      is never announced. Done when each is confirmed or changed.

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
      report to GPUI and this waits for its next release (upstream wait
      `gpui-root-bounds`). That Orca clips by an unhelpful rectangle
      could still be reported to Orca; that is the owner's to send. Done
      when the `orca-linux` workflow's flat review speaks timeline rows,
      with a pin that carries the fix.

## Verified core

- [ ] The property tests of pasted and copied formatting (PM-1 to PM-5,
      component 223; FC-1 to FC-12, component 224;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      in `kyubi-ui`, by neither Verus role and by somebody who has not
      read the specification functions of `kyubi-core::rich_paste` and
      `kyubi-core::formatted_copy` (D77), written from
      [D1330 and D1331](docs/architecture.md#decision-records) and the
      prose of sections 223 and 224, as their two rows there describe.
      Done when they fail on the frozen specs' stub bodies and pass on
      the proved ones.

- [ ] The property test of the settings outline (OU-1 to OU-6, component
      195;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      in `kyubi-ui`, by neither Verus role and by somebody who has not
      read the specification functions of `kyubi-core::settings_outline`
      (D77), written from
      [D1192, D661](docs/architecture.md#decision-records) and the prose
      of section 195: every list of up to four sections over three
      areas, with every set of folds, against the standard library. Done
      when it fails on the frozen spec's stub bodies and passes on the
      proved ones.

- [ ] The test of how a room is drawn (RL-25 and RL-26, component 14;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell),
      the row of the room list), in `kyubi-matrix`, by neither Verus
      role and by somebody who has not read the specification functions
      of `kyubi-core::room_list` (D77), written from
      [D1380](docs/architecture.md#decision-records): `room_face` over
      none, one, two and the greatest number of user IDs and of other
      members, with no picture, one and another for the room and for the
      person. Done when it fails on the frozen spec's stub body and
      passes on the proved one.

- [ ] The wish to choose a profile, component 225 (CP-1 to CP-5;
      [verification.md §225](docs/verification.md#225-the-wish-to-choose-a-profile),
      [D1340](docs/architecture.md#decision-records)). Specified,
      audited ([D89](docs/architecture.md#decision-records)) and proved
      on 2027-01-01; `just verus kyubi-core` passed that day. Left: the
      mutants planned in its ledger entry, and the pass's own, by an
      agent that is neither its specifier nor its prover
      ([D84](docs/architecture.md#decision-records)). Done when every
      mutant is rejected or explained.

- [ ] The property test of the wish to choose a profile (CP-1 to CP-5,
      component 225), as the row of that name in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      describes it, in `kyubi-ui` and `kyubi`, by neither Verus role and
      by somebody who has not read the specification functions of
      `kyubi-core::choose_profile`
      ([D77](docs/architecture.md#decision-records)). Done when it fails
      on the frozen spec's stub bodies and passes on the proved ones.

- [ ] The property test of the poll form (PO-1 to PO-9, component 181;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      in `kyubi-ui`, by neither Verus role and by somebody who has not
      read the specification functions of `kyubi-core::poll::form`
      (D77), written from [D1050](docs/architecture.md#decision-records)
      and the prose of section 181: random runs of all the calls, with
      blank and other texts, against a plain list of texts, up to and
      past 20 rows, with each answer asked for after each call; every
      poll that has a question and an answer passed by
      `check_poll_draft`; and the worked cases of the readings. Done
      when it fails on the frozen spec's stub bodies and passes on the
      proved ones.

- [ ] The test of the operating system in a condition block (SR-2, SR-7,
      SR-13, SR-14, SR-18 and SR-27, component 2;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell),
      the row of that name). Built 2026-12-23 in `kyubi-settings`, from
      [D530](docs/architecture.md#decision-records) and
      configuration.md: `tests/random_stacks.rs` draws a system and
      blocks for each, and `tests/systems.rs` has the cases of a write.
      Left: its author also wrote the shell and had read `settings`'
      specification functions, so somebody who has not (D77) goes
      through the oracle, and it is run on the frozen spec's stub
      bodies, where it must fail.

- [ ] The test of the operating system in `when` (KW-1 to KW-5,
      component 120; the row "The operating system in `when`" of the
      same table). Built 2026-12-23 in `kyubi-ui`
      (`keymap/user/tests.rs`), from
      [D531](docs/architecture.md#decision-records) and
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#user-keymap-files):
      conditions drawn at random are asked of GPUI's own matcher, as
      they were written on contexts that carry the system, and as what
      is left of them on contexts that do not. `os=macosx` is an error
      of its entry on every system. Left: its author also wrote the
      shell and had read `keys::when`'s specification functions, so
      somebody who has not (D77) goes through the oracle, and it is run
      on the frozen spec's stub bodies, where it must fail.

- [ ] The property test of the privacy audit (PD-1 to PD-14 and PD-20,
      component 126;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by somebody who has not read
      `kyubi-core::privacy_audit`'s specification functions (D77),
      written from
      [D590 to D593 and D985](docs/architecture.md#decision-records) in
      `kyubi-ui`. What it covers is in the row. Done when it fails on
      the frozen spec's stub bodies and passes on the proved ones.

- [ ] The tests of changes of the room (CG-1 to CG-15, component 177),
      by neither Verus role and by somebody who has not read the
      specification functions of `kyubi-core::changes` (D77), written
      from
      [D1030, D1031 and D1033](docs/architecture.md#decision-records)
      and the prose of
      [verification.md §177](docs/verification.md#177-changes-of-the-room),
      in `kyubi-ui`. What it covers is in its row of
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell).
      `reading_tests` and `kyubi-matrix`'s `tests/timeline_list.rs`
      already take a change of the room as the design has it (RR-1,
      RR-7, RR-9, KS-35); `kyubi-ui`'s `view_tests/changes.rs` and
      `kyubi-matrix`'s `tests/changes.rs` hold the fixed cases of the
      change itself, written by who built it. Done when they fail on the
      frozen spec's stub bodies and pass on the proved ones.

- [ ] One member's changed identity stops the message to everybody
      (component 111, [D440](docs/architecture.md#decision-records)).
      Under `cross-signed-devices` matrix-sdk-crypto 0.20.1 refuses to
      share a room key at all while one person in the room is no longer
      verified as they were. The person panel of another member still
      says that this member's devices read what is sent, since
      `device_reads` knows the panel's own person alone (read in the
      source 2026-12-25, not tried). Wanted: the panel says that nothing
      can be sent in the room and because of whom, or says that its
      answer holds for a room of the two alone. Done when a test with
      three people in a room holds the panel to what the library does.

- [ ] The independent mutation pass over the components proved since
  2026-12-17 ([D84](docs/architecture.md#decision-records)). One item
  since 2026-12-23 in place of one for each component. Each component
  below is specified, audited, proved and called by the shell; what
  nobody has done is run mutants of it as an agent that is neither its
  specifier nor its prover. The plans are in the
  [ledger](docs/verification-ledger.md) entries named. Done when each
  line is struck, its mutants run and each survivor fixed or explained
  in the ledger.
  - What the fourth pass of 2026-12-15 left: its survivor and the
    misreadings it names, against the statements that answered them, and
    AT-30 and AT-31, on `master` since 2027-01-01.
  - Component 2, "Settings resolver (what could not be read)", SR-23 and
    SR-24.
  - The layout's drops and previews since D99, and the group drops of
    D102, whose freeze after its audit was not audited again.
  - The D110 loaders and save, the freeze of 2026-12-18 with its
    amendments, (28) to (33) among them.
  - Component 15, "How well a text fits what is typed, not verified",
    KT-23 to KT-27, QS-2, QS-5, QS-6 and PA-6.
  - Component 48, "Identifier escapes" and "Identifier escapes, controls
    escaped".
  - Component 50, "Emoji presentation".
  - Component 55, "Settings search".
  - Component 58, "The log table's order", and LR-13, "Log redactor
    (whether a value holds a secret)".
  - Component 59, the log table's selection, LS-1 to LS-11.
  - Component 61, "Docks and the centre's edits, not verified".
  - Component 82, "Image previews, verified" and "Image previews, a
    large thumbnail comes first on a click, verified".
  - Component 86, "Copied text".
  - Component 94, "Message heads".
  - Component 103, "Message search": misreadings by another agent than
    the specifier, who ran the 39 planned mutants; MS-12 to MS-14, whose
    planned mutants are in "The message index, verified"; and MS-15 to
    MS-21, whose are in "Search in all accounts, verified".
  - Component 157, "The message index, verified".
  - Component 187, "Fetching old messages": misreadings by another agent
    than the specifier and the prover, both of whom ran the 55 planned
    mutants, which are in "Fetching old messages, not verified" and
    "Fetching old messages, amended after the audit, not verified".
  - Component 106, "Identity reset".
  - Component 111, "Person panel".
  - Component 112, "Message text" and "Message text, typed Matrix
    names".
  - Component 114, the command language.
  - Component 141, "App links" and "App links (the guard of an opened
    setting)", with HS-2 and HS-3 of component 16 for the target of an
    `a`.
  - Component 177, "Changes of the room, verified", and with it the
    clauses that took in a change of the room in component 119 (RR-1,
    RR-7, RR-9) and in KS-35.
  - Component 122, "The palette's order, verified"; its slips on the
    second pass concern `keys::highest_first`.
  - Component 128, "The room's sidebar, verified" and "The width of a
    thread's split, verified".
  - Component 181, "The poll form, not verified".
  - Component 144, "Asking to join, not verified", which holds the plan.
  - Components 219 and 220, "How far the wheel scrolls, and where a zoom
    is saved, verified".

- [ ] The tests of when an account is connected (CW-1 to CW-18,
      component 146, and PD-15 and PD-16, component 126;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by somebody who has not read the
      specification functions of `kyubi-core::connect_when` and
      `kyubi-core::privacy_audit::devices` (D77), written from
      [D590, D591 and D594 to D596](docs/architecture.md#decision-records)
      and the prose of the properties, in `kyubi-matrix` for the
      accounts and the devices and in `kyubi-ui` for the profiles. What
      they cover is in the two rows. Done when they fail on the frozen
      spec's stub bodies and pass on the proved ones.

- [ ] The test of what a cut sync left out (NT-27 to NT-29, component
      10;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell),
      the row "Notification decision"), by neither Verus role and by
      somebody who has not read the specification functions of
      `kyubi-core::notify` (D77), in `kyubi-matrix`, written from
      [D432](docs/architecture.md#decision-records). What it covers is
      in the row. Done when it fails on the frozen spec's stub bodies
      and passes on the proved ones.

- [ ] Every command of the window against D350 (component 102; D77). The
      independent test of the wrong-account guards asks about every act
      and every paste. Its third part, written on 2026-12-23, sends the
      actor every `Command`, classed through a `match` with no wildcard,
      with a room, a space, a thread or an account read-only, and looks
      at what the SDK's mock homeserver gets. It found nothing. About
      forty commands have come or changed since, so it has to be fitted
      to those of today. Done when `read_only_requests` is in
      `kyubi-matrix`'s tests.

- [ ] The mutation pass of EF-12 (component 30,
      [D84](docs/architecture.md#decision-records)), by an agent that is
      neither its specifier nor its prover. The ledger entry of
      2026-12-25 plans eight mutants. Its specifier ran 1, 2, 3 and 5,
      and its prover 5 to 8, and Verus refused each; nobody has run 4.
      Done when all eight are refused or explained.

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
      [D266](docs/architecture.md#decision-records)): the independent
      test in `kyubi-ui`, by somebody who has not read
      `kyubi-core::message_text`'s specification functions (D77), as the
      row "Message text" of
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      describes it. Done when it passes on the proved bodies, fails on
      the frozen spec's stubs, and that row says so.

- [ ] Matrix names typed as text, component 112 (MT-9 to MT-16;
      [verification.md §112](docs/verification.md#112-message-text),
      [D269](docs/architecture.md#decision-records)): the independent
      test in `kyubi-ui`, by somebody who has not read
      `kyubi-core::message_text`'s specification functions (D77), as the
      row "Message text, typed Matrix names" of
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      describes it. Done when it passes on the proved bodies, fails on
      the frozen spec's stubs, and that row says so.

- [ ] Key badges, component 154 (KB-1 to KB-9;
      [verification.md §154](docs/verification.md#154-key-badges),
      [D861](docs/architecture.md#decision-records)): which key an
      element shows while a modifier is held, and when badges are on
      screen. Specified by the verus-specifier and frozen on 2026-12-23
      (ledger entry "Key badges, not verified"), audited and proved the
      same day. *Left:* the independent property test in `kyubi-ui` by
      neither Verus role
      ([Property tests in the shell](docs/verification.md#property-tests-in-the-shell),
      D77), and the independent mutation pass
      ([D84](docs/architecture.md#decision-records)). Done when the test
      passes on the proved bodies, fails on the frozen spec's stubs and
      that row says so, and each surviving mutant is fixed or explained.

- [ ] Tabs that don't fit and pinned tabs, component 169 (TO-1 to TO-7;
      [verification.md §169](docs/verification.md#169-tabs-that-dont-fit-and-pinned-tabs),
      [D962, D963](docs/architecture.md#decision-records)): the
      independent property test in `kyubi-ui`, by neither Verus role
      ([Property tests in the shell](docs/verification.md#property-tests-in-the-shell),
      D77), and the independent mutation pass
      ([D84](docs/architecture.md#decision-records)). Done when the test
      passes on the proved bodies, fails on the frozen spec's stubs and
      that row says so, and each surviving mutant is fixed or explained.

- [ ] Links from outside Kyubi, component 141 (KL-13 to KL-25;
      [verification.md §141](docs/verification.md#141-app-links),
      [D711, D712](docs/architecture.md#decision-records)): what a link
      that the system hands over may open, when the question about it is
      answered, and what the system is told about Kyubi's link types.
      Specified and frozen on 2026-12-23 (ledger entry "App links (links
      from outside, and registering for them)"); KL-15 to KL-17 revised
      and frozen again on 2026-12-25 (ledger entry "App links (the
      second of a question begins again)") and, after the audit (D89),
      once more with KL-21 to KL-24 added (ledger entry "App links (who
      takes part, whose an entry is, and what is written)"), and after a
      second audit a third time, with KL-25 (ledger entry "App links
      (another program keeps its links, and an answer names its
      account)"). Proved on 2026-12-26 but for one lemma, and whole the
      same day, after a third audit and the changes to KL-18, KL-23 and
      KL-25 that it led to (ledger entry "App links (who keeps the
      links, tightened, and the last lemma)"). *Left:* the independent
      test (D77), as the row "App links" of
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      describes it, and the mutation pass over the planned mutants of
      the five entries. Done when each is.

- [ ] Links from outside Kyubi, in daily use
      ([D711, D712](docs/architecture.md#decision-records)). Built on
      2026-12-26 for Windows and Linux. *Left:* Windows' settings list
      Kyubi among the programs for a link type, though only the user's
      own `RegisteredApplications` names it (inferred from other
      programs); a click in a browser on Windows, GNOME and KDE brings
      the question to the front; the choices that D711 and D712 list as
      proposed are the owner's to accept or change. *Done when* each was
      looked at on such a system and is answered here.

- [ ] The entry "Choose a profile" in the icon's menu, what is left
      ([D1340, D1341](docs/architecture.md#decision-records)).
      *Problem:* on Wayland a program comes to the front only with an
      activation token, which the second start gets from the desktop and
      does not hand over, so a Kyubi that runs opens its list behind
      other windows there. On macOS the Dock has the entry only while
      Kyubi runs; else it takes a Dock plug-in in the application
      bundle, which does not exist yet. And nobody has looked at the
      menus on a desktop: the tests on Windows read the list that
      Windows keeps. *Done when* the token goes along with what is
      handed over, the bundle has the plug-in or a record says why not,
      and the entry was used on Windows, GNOME and KDE.

- [ ] Links from outside on macOS. The application bundle, which does
      not exist yet, names the schemes there, and the system hands a
      link over by an event instead of an argument
      ([D712](docs/architecture.md#decision-records)). *Done when* the
      bundle names what the settings turn on, or a record says why not.

- [ ] The room's sidebar, component 128 (RB-1 to RB-7;
      [verification.md §128](docs/verification.md#128-the-rooms-sidebar),
      [D610, D611, D613](docs/architecture.md#decision-records)): the
      independent property test
      ([Property tests in the shell](docs/verification.md#property-tests-in-the-shell),
      D77). Done when it passes on the proved bodies, fails on the
      frozen spec's stubs, and that row says so.

- [ ] Let a deletion that takes long be given up (B208, D794). The bar
      over the composer says that it is on its way, but what is written
      after it waits for up to 15 minutes, because matrix-sdk 0.20.1 has
      no way to say how long `Room::redact` is repeated (upstream wait
      `sdk-redaction-retry`). Done when the bar offers to stop waiting
      and the room's next message goes out within seconds, with a test
      whose `/redact/` answers 503.

- [ ] The property test of ticks, component 174 (TC-1 to TC-15;
      [verification.md §174](docs/verification.md#174-ticks),
      [D1010, D1011](docs/architecture.md#decision-records)). *Problem:*
      the specification was written by one agent and nobody else has
      checked it against the two records. *Intended outcome:* a test in
      `kyubi-ui` by neither Verus role, written from the records and the
      section's *What a caller must give* by an agent that has not read
      the specification functions of `kyubi-core::ticks` (D77): random
      runs of every step, filters and new listings, over lists in which
      a thing may have two rows, against a model of sets kept with the
      standard library; and `react_all` over every choice of up to four
      messages. *Done when:* it fails on the frozen spec's stub bodies,
      passes on the proved ones, and the row in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      says so.

- [ ] The files of several messages forwarded
      ([D1011](docs/architecture.md#decision-records)). A thread's
      messages are ticked as a room's since 2027-01-02 (D1438).
      *Problem:* of several messages only the texts are forwarded, and
      the menu says how many. *Intended outcome:* the files of several
      messages forwarded after one review, each fetched and cleaned as
      one is. *Done when:* view tests forward two files with a text from
      a room and from a thread, by mouse alone and by keys alone.

- [ ] The second check of the log table's selection
      ([D77](docs/architecture.md#decision-records),
      [verification.md, 59](docs/verification.md#59-the-log-tables-selection)).
      *Problem:* the view tests of `view_tests/log_view.rs` were written
      by the specification's author, so nobody else has checked LS-1 to
      LS-11 against D157. *Intended outcome:* a property test in
      `kyubi-ui`, written from D157 by an agent that has not read the
      specification functions: random runs of clicks, keys and listings
      against sets of record numbers kept with the standard library.
      *Done when:* the test is in CI.

- [ ] Commands that wait for the homeserver in the account's loop
      ([D1110](docs/architecture.md#decision-records), B1260). What the
      app does by itself no longer does. What the user asks for still
      does in `run` of `account/actor.rs`: joining a room, inviting,
      creating a room, pins, reports, renaming a device, a
      verification's steps, recovery, following a thread, opening an
      event's panel, locating a search result, mutes, and taking a
      message back. While the server answers 5xx each can hold back
      later commands for up to 15 minutes, and a message sent then is
      only said to wait. Move each to a task the actor keeps, as
      `Actor::start` does, with a second press refused where two at once
      would do harm. Done when a test gives each such command to an
      account whose server answers 502, and a message is taken within
      five seconds each time.

- [ ] The owner's reading of copied text, component 86 (PC-1 to PC-9;
      [verification.md §86](docs/verification.md#86-copied-text),
      [D207](docs/architecture.md#decision-records)), and of the person
      panel, component 111 (PV-1 to PV-17;
      [§111](docs/verification.md#111-person-panel),
      [D440, D441](docs/architecture.md#decision-records)). Both are on
      the high-stakes list, proved, and called by the shell. Done when
      the ledger says that the owner has read their top-level
      statements, or that they need not be read.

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
      [D390](docs/architecture.md#decision-records)). It is proved, and
      the actor and the panel ask it. Left: the owner's reading of the
      top-level clauses (high-stakes), and what a restart in the middle
      of a reset does: nothing tells the user when recovery counts as
      enabled while secret storage holds the old identity's secrets
      ([accounts-and-crypto.md](docs/accounts-and-crypto.md#resetting-the-identity),
      After a restart). Say so, or record that it stays as it is. Done
      when the owner has read the clauses and the restart is settled.

- [ ] A reset against a server that wants an approval on its own page
      (`m.oauth`; [D390](docs/architecture.md#decision-records)). The
      wait, its cancelling and the step after the approval are tested
      against matrix-sdk's mock server
      (`e2ee_mock::a_reset_waits_for_the_approval_and_can_be_cancelled`);
      no real server has given the page, since T1a's tuwunel asks a
      password account for its password. Done when a T2 test approves a
      reset on the server's page and it finishes, and another cancels
      while it waits.

- [ ] What the property tests of the passphrase and of the own keys
      leave out, since it needs files or an actor
      ([verification.md](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role (D77): a start of each of the four roots
      with and without `keys.enc` and a registry, end to end, where a
      refused one changes nothing in the root; a file that opens without
      a state key beside a registry, refused the same way; a session
      stored, refreshed and loaded with each store, with `keys.enc`
      unchanged byte for byte (D392); and an account whose server is out
      of reach for both requests for its own keys, and whose device
      heals once it is back (IR-20 to IR-26, D393 and D396). Done when
      each exists.

- [ ] Message search, component 103: the proof of `hit_put` takes from 4
      to over 30 million rlimit units, the default's limit, as unrelated
      lines of the module change, so an edit elsewhere can fail the
      gate. For the verus-prover to split. Done when `hit_put` stays
      well under the limit when unrelated functions are added to the
      module.

- [ ] What the warning about changed identities leaves out
      ([D870 to D873](docs/architecture.md#decision-records), built
      2026-12-25). Proposed, each on its own:
  - inviting a person whose verified identity changed shares the room's
    history with them and is not held back;

  - "Verify" on the notice asks in a direct chat, and with somebody who
    shares none it only says that one is needed; it could offer to start
    it, as the profile does;

  - under `security.encryption.send_to = verified-devices` nobody can be
    verified in an encrypted room, since the SDK encrypts the request
    for verified people alone. The way is to have matrix-sdk let the
    events of a verification through (Q1160, way d);

  - a message that waited in the send queue is not checked again
    ([Which strategy](docs/accounts-and-crypto.md#when-somebodys-identity-changes));

  - the shields of messages already shown are not worked out anew after
    the user went on without a verification; reopening the room does it.

    Done when each is built or turned down in
    `docs/accounts-and-crypto.md`.

- [ ] The independent test of changed identities (CK-1 to CK-8 and
      CK-10, component 155;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by somebody who has not read
      `kyubi-core::identity_change`'s specification functions (D77), in
      `kyubi-matrix`, written from
      [D870 to D873](docs/architecture.md#decision-records) and
      [When somebody's identity changes](docs/accounts-and-crypto.md#when-somebodys-identity-changes).
      What it compares is in the row "Changed identities" of that table.
      Done when it passes on the proved bodies, fails on the frozen
      spec's stubs, and the row says so.

- [ ] The mutation pass of component 155 (verification.md section 155,
      [D84](docs/architecture.md#decision-records)). The prover ran 38
      planned mutants by hand (2026-12-25), all rejected. Done when
      `cargo-mutants` runs over `identity_change.rs` too, and each
      mutant it leaves is explained.

- [ ] Person panel, the profile's other accounts (component 111, PV-18
      to PV-29;
      [verification.md §111](docs/verification.md#111-person-panel),
      [D442](docs/architecture.md#decision-records)): the spec of
      `looked_through`, `look_asks`, `shared_rooms`, `opens_as` and
      `next_account` was frozen on 2026-12-23 over stubs, audited by the
      verus-auditor ([D89](docs/architecture.md#decision-records)) and
      frozen again the same day with the audit's eight findings answered
      (ledger entry "Person panel (the profile's other accounts), not
      verified"); the verus-prover proved the five bodies and every
      lemma that day (ledger entry "Person panel (the profile's other
      accounts), verified"). The callers are `kyubi-matrix`'s
      `account/person.rs` and `kyubi-ui`'s `workspace/person.rs`, in the
      same feature. Left: the owner's reading of the top-level
      statements (the component is on the high-stakes list), and the
      independent mutation pass
      ([D84](docs/architecture.md#decision-records)). Done when the
      ledger says whether the owner has read the statements, and the
      mutation pass has run with each survivor fixed or explained.

- [ ] Person panel, blocking one device (component 111, PV-9 and PV-16
      as amended and PV-30 to PV-38;
      [verification.md §111](docs/verification.md#111-person-panel),
      [D444](docs/architecture.md#decision-records)): the spec of
      `block_button`, `block_covers` and `block_step`, and what the
      patched matrix-sdk-crypto changes for `device_reads`, was frozen
      on 2026-12-23 over stubs (ledger entry "Person panel (blocking one
      device), not verified"). Audited
      ([D89](docs/architecture.md#decision-records)) and amended the
      same day; the verus-prover proved the bodies and every lemma that
      day (ledger entry "Person panel (blocking one device), verified").
      The shell's side landed with it. PV-30 was amended and frozen
      again after that proof ([B388](docs/bug-ledger.md#entries)),
      audited and proved the same day (ledger entry "Person panel (a
      block on a device of the user's own), verified"). Left: the
      owner's reading of the top-level statements (the component is on
      the high-stakes list); and the independent mutation pass
      ([D84](docs/architecture.md#decision-records)), of which the
      prover ran mutants 124 and 129 to 133. Done when all are, and the
      ledger says so.

- [ ] What the profile view leaves out
      ([D440 to D444](docs/architecture.md#decision-records), built
      2026-12-22 and 2026-12-23). Proposed, each on its own:
  - the person's permalink, and moderation (kick, ban, change of role)
    where the account may;
  - the profile from a reader's avatar, a reaction's sender and a search
    result (from a mention since 2026-12-26, D714);
  - a biography's formatting, once its HTML can be drawn without the
    images it may name;
  - reading whether the account still follows a person it shares no
    encrypted room with any more: matrix-sdk 0.20.1 never drops anybody
    from its tracked users, so their devices are listed as followed;
  - whether the view is dense enough beside a timeline, on real
    profiles.

- [ ] The person panel's property test for what it takes from the user's
      other accounts and for the block of a device (PV-18 to PV-26,
      PV-28 to PV-36;
      [verification.md](docs/verification.md#property-tests-in-the-shell)),
      for neither Verus role (D77), in `kyubi-matrix`, written from D442
      and D444 without reading `person`'s specification functions, as
      the end of the row "Person panel" and the row "Blocked devices" of
      verification.md's *Property tests in the shell* describe it. PV-1
      to PV-14, PV-16 and PV-17 have theirs since 2026-12-25, a blocked
      device's keys (`device_reads`, D444) among them since 2026-12-26.
      Done when the test exists, fails on the frozen spec's stubs and
      passes on the proved bodies.

- [ ] Animated pictures, component 145 (AM-1 to AM-11;
      [verification.md §145](docs/verification.md#145-animated-pictures),
      [D750, D751](docs/architecture.md#decision-records)): whether a
      picture plays, holds its frame or stands still, what a press of
      its badge does, which are tried and carry a badge or a pause
      button, when a file is fetched, how long a frame lasts and how
      many play at once. Specified by the verus-specifier, audited,
      frozen again with the audit's findings and proved by the
      verus-prover on 2026-12-23 (ledger entries "Animated pictures":
      8,155 verified, 0 errors on the whole crate). *Left:* the owner's
      reading of AM-10's clauses, which are on the high-stakes list, the
      independent property test
      ([Property tests in the shell](docs/verification.md#property-tests-in-the-shell),
      D77) and the independent mutation pass
      ([D84](docs/architecture.md#decision-records)). Done when the
      owner has read them, the test passes on the proved bodies, fails
      on the frozen spec's stubs and that row says so, and each
      surviving mutant is fixed or explained.

- [ ] Record what matrix-rust-sdk answers about `Room::leave`, which
      follows a room's `predecessor` without checking it
      ([D281](docs/architecture.md#decision-records), B220). The owner
      has reported it, as told on 2026-12-25. Done when the answer is
      recorded; once the SDK checks (upstream wait `sdk-leave-room`;
      0.21.0 does not, read 2026-12-23), `ThisRoomOnly` is needed only
      where the client holds no create event.

- [ ] A message that is deleted one at a time leaves the text of its
      edits on the homeserver: each edit is an event of its own, and
      only `/delete` takes them along
      ([D467](docs/architecture.md#decision-records)). The menu's
      "Delete" should go the same way (`workspace/deleting.rs`), with
      the edits named in its question. Done when a deleted message that
      was edited leaves no event with its text, tested against the mock
      homeserver.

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
      stubs and pass on the proved bodies. Since 2026-12-23 also JL-8 to
      JL-10, from [D282](docs/architecture.md#decision-records): texts
      of each kind at, below and above each limit, in characters and in
      lines, with characters of more than one byte; and lists of rooms
      of every join rule, the sender in them or not, of none to more
      than five of each kind, against a plain filter and sort.

- [ ] The tests of moderation (MO-1 to MO-24;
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
      ([D471](docs/architecture.md#decision-records)): the policy lists
      and policy servers (MSC2313, MSC4284) many rooms moderate with.
      Each is another client's work today. (An upgrade to a newer
      version is there since 2027-01-02, D1266.) Outcome: each is a line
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

- [ ] The members of a very large room are asked for anew each time
      ([D972](docs/architecture.md#decision-records)). Of a room with
      more than 10,000 members, the answer is held only while a view
      shows the list, so opening it again, or acting on a member (D470),
      downloads tens of megabytes again. Outcome: an answer is used
      again for as long as the sync has brought every change since, or
      the SDK's store holds it (upstream wait
      `matrix-sdk-members-timeout`). Done when a test opens such a list
      twice and sees one request.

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

- [ ] Layout contracts that a wrong body meets, for the verus-specifier:
      the refusal `Full`
      ([audit batch L1](docs/audits/2026-12-16-core-specs/L1.md), L1-2
      and L1-7). Every other finding of batches L1 and L2 this item held
      is proved since 2026-12-23. An always-refusing body that answers
      `Full` still meets the contracts of `split_out`, `open` and
      `move_panel`; only `tests/layout/refusals.rs` refuses it. Done
      when the contracts name the node table's free places, so that such
      a body is rejected.

- [ ] The rule for held keys, in the core. Which repeats run and which
      are dropped ([Held keys](docs/ui-and-keyboard.md#held-keys)) is
      decided in `kyubi-ui`'s `workspace/held_keys.rs` since 2026-12-17,
      over a key and the name of its action. D15 puts a decision over
      plain data in `kyubi-core`. Done when a verified step there takes
      the presses and releases and answers, and the shell only maps
      keystrokes and action names to its input.

- [ ] Property tests for saved window layouts, in `kyubi-ui`, written by
      neither Verus role (D77): random workspaces with previews, thread
      marks and links, saved through `describe` and the file form and
      restored, compared by walking both trees; hand-drawn ones beside
      them (two centre groups of unequal weights, a dock with a
      collapsed group, a dock and a centre of previews alone, a focus
      history that is not in reading order, a zoomed group), each also
      in the shape-only form, in which no entry shows a room, thread or
      space; and random homes and unavailable lists, where exactly the
      named panels and those of accounts not at home go and everything
      else stays. Expected values come from
      [Persistence](docs/ui-and-keyboard.md#persistence) and D110, not
      from the specification functions. Done when the tests run in CI's
      test job.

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
  - Event and source panels are saved by view and account only and do
    not come back (D268), nor does the browser of a space the account is
    not in (D490).
  - A panel opened in this run whose room was never named before quit is
    saved without its room.
  - A room the user opened while its placeholder waited shows in two
    panels once the account answers: the core has no edit that gives a
    panel another context, so the two cannot merge.
  - Fields above panel level (window, region, tabs, split, child) that
    this build does not read are not written back.
  - With saving off for a run (a transient read error at start), a
    removed account's panels stay in `windows.enc` until a later run
    saves.
  - An offline start holds every account's restore question, and its
    panels wait, until a sync completes the room list.
  - "Complete" is the room list service running and the store holding
    the server's count of rooms, since matrix-sdk-ui 0.20.0 keeps the
    list's own loading state private; replace it when that state is
    public.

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

- [ ] Specifications that Fable's second look found weak
      ([second look, 2026-12-19](docs/audits/2026-12-19-fable-second-look.md)):
      one is left, HS25-3. Which of the user's own accounts count, and
      when their list counts as not read, are folded in the shell
      (`own_users.rs`, `actor.rs`), since `party` and `request_permit`
      take a list; whatever [Q258](docs/open-questions.md#for-the-user)
      (1) and (2) answer cannot be proved with this signature. Done when
      it is specified again and proved, or the design is changed to
      match it with the owner's word.

- [ ] Tie a preview's answer to its request
      ([verification.md §143](docs/verification.md#143-previews-of-rooms-not-joined)).
      `kyubi_core::room_preview` tells an answer from another by its
      shape alone, and cannot say that loading again failed, since the
      state after it is the state before: `kyubi-matrix`'s `Reader`
      keeps both right by holding one request at a time and a field of
      its own. Intended outcome: a permit carries a number that
      `Preview::answered` compares, and the core says which request
      failed last. Done when `Reader::failed` is gone and a late answer
      changes nothing by a proved clause. Found by the audit of the
      second freeze on 2026-12-23. The planned mutants of the component
      have not been run either (D84).

- [ ] The tests of previews of rooms not joined (RV-1 to RV-13,
      component 143;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by somebody who has not read
      `kyubi-core::room_preview`'s specification functions (D77), in
      `kyubi-matrix`, written from
      [D730 and D731](docs/architecture.md#decision-records). What they
      cover is in the row "Previews of rooms not joined". Done when
      those of the functions fail on the frozen spec's stub bodies, and
      all pass on the proved ones.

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
      (`security.encryption.receive_from`: application
      `cross-signed-or-legacy`, profile `any-device`, account
      `cross-signed`). The random comparison against a reference
      resolver written from configuration.md's prose runs since
      2026-12-23 (`tests/random_stacks.rs`). Done when the examples pass
      against the proved core and Q368's parts below follow its answer.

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
      event (upstream wait `sdk-raw-account-data`; kyubi can close this
      leak without it); with the test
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

- [ ] **The order of the accounts' turns in the core** (D15, D333).
      Which account asks first when timelines of several change is
      decided in `kyubi-ui`'s `page_turns.rs`, `ask_for_changed`: the
      focused panel's, then those on screen, and who is held back while
      accounts have yet to say which rooms their panels show. It is a
      decision over plain data. Done when `kyubi-core::timing` makes it,
      specified, audited and proved, and the shell only asks it.

- [ ] **Requests of a workspace that pass no queue of turns.** What the
      timelines of a layout need takes turns since 2026-12-23 (B472,
      B681, [D333](docs/architecture.md#decision-records)). A layout's
      other panels still ask as they open, those of two accounts in one
      instant: thread panels, thread lists, member lists and member
      sidebars, message panels and space browsers. So do more threads in
      a thread list and the context of a message loaded again. Avatars
      and previews that are not here wait up to a second of their own
      (`SPREAD_MS`), less than the least gap. The catch: a thread is
      written in before its timeline is open only with an error, so its
      opening has to be split as D333 split a room's. Outcome: they take
      turns in `kyubi-ui`'s `page_turns.rs` as well. Done when
      `timeline_turns_tests` opens a saved layout with each of these
      panels for two accounts and their requests go a gap apart.

- [ ] **The event panel passes its rows to `NewerWatch::step` (TL-20).**
      When the event panel calls the newer watch (nothing does yet), it
      passes its rows with the kinds `workspace/focused.rs` draws them
      by, and no longer a length. The place after its last row on screen
      comes from its list's latest layout, as for its older rows
      (verification.md §36, reading 38; `NewerSeen`'s doc since
      2026-12-19), and it steps as reading 41 says, but not after an
      answer. No caller is planned in this milestone.

- [ ] The key pool passes the account's own answer (K-2, K-3; KS-30, KS-32,
  KS-33, KS-37 and KS-43 to KS-45). Proved, wired and reviewed on
  2026-12-19. Left, in `kyubi-matrix`:
  - a test through the real SDK that a key which arrives between the
    first read and the take still drops the pooled result
    ([Q371](docs/open-questions.md#settled-by-a-test-or-prototype));
  - KS-42's `row_seen` given the read's answer;
  - a deterministic test that the forwarders subscribe before their
    first report, which needs a seam in `run`;
  - a two-profile test that catches a call per profile every time, not
    only when the two schedules come within a second.

  Done when each is built.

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
      the locked SDK asks after the answer (upstream wait
      `sdk-first-key-query`).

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
      public lookup across event-focused caches (upstream wait
      `sdk-event-focused-lookup`), or the owner's acceptance of the gap.
      Done when one of these is in place and reading 14 says so.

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
      [N](docs/audits/2026-12-16-core-specs/N.md), N-5; read again in
      `crates/kyubi-net/src/tor.rs` on 2026-12-23). The supervisor
      reports an exit only once the helper's standard output has ended
      and the process has been waited for, so a helper that closes its
      output but lives on, or exits while a child holds the pipe open,
      leaves the gates open. Nothing leaves around Tor, since the
      clients still point at the helper. The app starts the supervisor
      since D312. Done when either event alone closes the gates and a
      supervisor test shows both.

- [ ] The platform's wake hooks beyond Windows
  ([D111](docs/architecture.md#decision-records), proposed; bug B2's
  remainder, bug B11). Windows reports a resume and a network change and
  every account is woken (2026-12-19); what is left:
  - macOS reports nothing (`kyubi-platform`'s `wake.rs`). It needs
    IOKit's power notifications and `SCNetworkReachability` or
    `nw_path_monitor`. Linux reports both since 2026-12-23 over the
    system bus ([D795](docs/architecture.md#decision-records)), the
    network only where `NetworkManager` keeps it: `systemd-networkd`'s
    `OnlineState` would be another source.
  - A failure reported after a wake replaces the wake's 0–5 s delay with
    the failure's longer one (the shell-reviewer's F3, 2026-12-19), and
    a network change is when attempts in flight die. Whether the sooner
    of the two should hold is the core's (verification.md §45, a change
    to SY-4's frozen spec through the specifier, D89).
  - A wake does nothing to a service still `Running` on a long poll the
    network took with it (verification.md §45, the audit's reading);
    ending such a poll on a wake is the core's choice too.
  - Not tested: a resume on a real machine, which no CI runner can do
    (that Windows calls the power callback, and logind and
    `NetworkManager` themselves, which the tests make up), the app's
    task in `kyubi`'s `wakes.rs` that reads the window's handles, and
    the actor's handling of a wake for a healthy, paused, signed-out or
    `WaitingForTor` account and of two wakes in a row.

  Done when macOS reports a resume and a connectivity change without
  waking on anything else, the order above is settled, and a resume was
  seen to wake the accounts on a real Windows machine.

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

- [ ] Ask the SDK to stop once. `SyncService::stop` of matrix-sdk-ui can
      lose its stop, so kyubi asks the room list's loop again every 100
      ms, waits for the encryption's loop to have run (`LOOPS_RUN`,
      B333) and ends an account that has not stopped after two seconds
      with its runtime (upstream wait `sdk-sync-stop`). Done when the
      SDK's stop always returns and the first two are taken out.

- [ ] Smaller findings of Fable's second look
  ([2026-12-19](docs/audits/2026-12-19-fable-second-look.md)). Left,
  both for the owner's word:
  - HS7-4: privacy-and-security.md marks "The SOCKS5 subset"
    **Proposed**, though the helper is built on it.
  - HS19-6: D26's record in architecture.md lacks the subject of "They"
    ("... is a `kyubi-core` decision. the file-backed fixture credential
    store ..."), as written on 2026-11-29. An accepted record is
    corrected only with the owner's word or by a record that supersedes
    it; testing-and-automation.md's Gating has the rule whole.

  And HS17-5: `kyubi-media`'s `sniff::stem_of`, which decides what an
  item is sent as, is a decision over plain data in the shell (D15); it
  moves to the core with the answer to
  [Q335](docs/open-questions.md#for-the-user) (f), which it turns on.

  Settled on 2026-12-23: HS7-2 (the class is named at `target_host`:
  whether bytes are text is the standard library's), HS7-4's comments,
  HS7-5 (`Debug` leaves out a slot's ID and a destination's port), HS9-6
  (`SendFacts.relation` says what it is given), HS17-4 (both comments),
  HS20-6 (right since the citation was corrected with the secret store),
  and HS23-4 (the capture setting is read for the window's profile since
  the profile switcher, PF-16).

  Done when each is fixed or dropped with a reason.

- [ ] Smaller findings of the one-time audit
      ([core specs, 2026-12-16](docs/audits/2026-12-16-core-specs.md)).
      Left:
  - R-4: nothing warns of a non-compliant user ID; `compliant()` has no
    caller (R-9, in Q334, first).
  - G-4, its third case: a module that publishes data about the user
    through the homeserver alone (a location) may be declared with
    `replace`, and a space's settings could then turn it on. The
    declaration has no field that says so. No module does yet; the field
    and its rule come with the first one, before it lands.

  Settled: S-4, C-4, C-5, P-5, P-8 and RT-8 are fixed or gone (B340,
  B479, B680, B276). KT-4, built (D334, component 100), and KT-10, built
  too (`controls.keyboard.which_key_delay`, B686). Dropped on
  2026-12-23, with the reason:
  - S-8: nothing calls `pick_profile` since the core decides the launch
    and each switch (component 92).
  - G-3: `on_ready` runs once the sync runs, maybe before its first
    answer. matrix-sdk-ui does not report that answer, and no module
    waits for it; features-and-mscs.md now says what holds.
  - G-4, its other cases: a default that is off, or a stricter merge
    kind, than the design's table costs a user a feature and discloses
    nothing.
  - G-10: a switch that is some other module's setting. No module has an
    egress entry with a switch, and the entry needs the owner's egress
    review (D16), which reads the key.
  - M-6: with one account that does not know the room's encryption yet
    and one that knows it is off, the merged notification shows the
    text. The second account alone would show the same text on the same
    screen, so nothing more is disclosed.

  Done when each is fixed or dropped with a reason.

- [ ] Matrix links in the shell, what is left. A click or `o` on a link
  opens what it names, asks before a join or a new chat, and says why
  when it cannot; `link::OpenUri` takes a `matrix:` URI and `shift-y`
  copies a permalink. Left:
  - a link is refused while a question already waits in its panel, by a
    rule of the shell: a decision for the core beside `hold_send`
    (SA-15, D15);
  - a permalink from an event panel (a thread's messages have it since
    2027-01-02, D1436);
  - a T1b step for the join and the chat a link asks for;
  - an upstream report that ruma-common 0.21.0's
    `MatrixId::parse_with_sigil` panics on an empty piece of a
    `matrix.to` path (`tests/uri_differential.rs` records it).

  Done when each is built, answered or recorded as declined.

- [ ] Timed delays in the shell, what is left
  ([verification.md §11](docs/verification.md#11-timing-schedule)). The
  start delay, the server-facts refresh and the key pool's fan-out ask
  the core. Left:
  - several paused accounts resumed at once start on one schedule;
  - an account whose restore failed for another reason than an
    unsupported server stays `Stopped`
    ([Q227](docs/open-questions.md#for-the-user)); a rule for when it
    tries again is the verus-specifier's;
  - actions over several accounts ("leave with all my accounts", mutual
    cross-verification) and their settings-sync uploads, once built, go
    through one `fan_out_schedule` call;
  - the weekly rotation of a dehydrated device takes its offset from
    `phase_in`, once kyubi has dehydrated devices.

  Done when no shell code computes a delay, an order or a phase itself.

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
  hands every key-down event to `hint_narrow`.
  `controls.keyboard.hint_alphabet` is a registered setting, read as
  code points. The snapshot lists the labels (`hints`), and the T1b test
  `hint_mode` in `kyubi-e2e/tests/gui.rs` selects a row by its label.

  *Built 2026-12-20 ([D122](docs/architecture.md#decision-records)):*
  `secondary-j` starts hint mode in every preset, text included; the
  bare `f` and `shift-f` are the vim-like preset's alone (the Vim keys'
  since 2026-12-23, D560), and `controls.keyboard.hint_alphabet`
  defaults to `asdfghjklqwertyuiop`. Every element made pressable
  through `a11y::Pressable` (`a11y.rs`) is a target: it sets the
  element's `accessibility_id` and click handler and records its bounds
  and press in `a11y::Pressables` during prepaint, so the space rail,
  the navigator's accounts, space tabs, rooms, subspace folds and
  *On screen* rows, tabs and their close buttons, the title bar's and
  panels' buttons, timeline and thread rows, reactions, links and
  spoilers (the bounds of their first run of text), members, the entries
  and buttons of the account manager, log, palette, room picker, new-tab
  panel, space browser, verification panel, settings editor and every
  dialog are labelled, as are the timeline and thread composers and the
  navigator's and member list's filters. A completed label does what a
  click does, focusing the target's panel first; a last letter typed
  with `shift` runs the target's split variant, which a navigator room
  has (`navigator::OpenRight`). The snapshot names targets by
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
  not yet run locally:* `controls.keyboard.hint_alphabet` is read in the
  profile of the account the focused panel is bound to (D37), or in the
  window's for a panel bound to none (`view_tests/rebuild.rs`,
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
    read of `writing.composer.confirm_send` refuses the send; the
    session counts as confirmed when the permit is issued, before the
    send succeeds; a command refused anyway keeps its reason over the
    unread setting; a typing notice in the same room is turned on again
    without being ended first; a read permit the actor did not take
    leaves nothing noted; and whether the draft changed is one flag
    `kyubi-ui` reports. With them, the readings made on 2026-12-07 with
    D70's change of SA-15: the refused send is handed back and not
    dropped, who sent which send is not read, and a send that arrives
    after the waiting one was answered is held.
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
    state; an absent `messages.threads.notify` is `subscribed`; the
    account's answer stands in for the room's where the threads module's
    activity for a room is not known; an invite shows nothing; the title
    joins labels with a comma and the body is "sender: text".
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

- [ ] Attachments: what is left. The upload path, the review dialog, the
  settings and the corpus test are built, and Q141, Q186 and Q187 are
  answered. Left:
  - `privacy.attachments.review = when-unclean` is read but not applied:
    the dialog always opens;
  - several files dropped or pasted at once are refused with a sentence.
    Wanted: a queue the dialog walks through, or one dialog over all;
  - on Linux, GPUI 0.3.0 gives a copied file as its path in text, and a
    spreadsheet's cells as a picture though it offers their text. Both
    need the clipboard's list of types, which GPUI keeps to itself;
  - a picture copied on macOS may arrive as TIFF alone, which kyubi does
    not decode; not tried on macOS or Windows;
  - an animation plays in the dialog (D750). Wanted still: every frame
    can be looked at one by one, since a single one may show what the
    others do not;
  - the dialog does not show whether the room is encrypted, a duration,
    or what was removed; `alt-c` confirms every finding at once; and no
    blurhash or thumbnail is sent;
  - whether the platform's file dialog records the file in the OS's
    recent files (egress row 46, item 15), and a GUI-tier test of the
    dialog;
  - no test sends anything through a running account as the answer to a
    message, or in a thread whose root, another local account's keys
    decrypted, and sees it held back (KS-24): a text, a sticker, a file.

- [ ] Callers for the components verified without one. All but one have
      theirs. Left: the voice-message and location texts of
      `kyubi_core::attachment::generated_text`, which wait for their
      features; a media message's formatted caption, which is read only
      to see whether it may hold a spoiler and is never drawn as rich
      text, so `g h` does not reveal it; and a test that clicks the
      "Message shortened" button and a spoiler. Done when each is built
      or recorded as declined.

- [ ] The device rename: what is left. The dialog, the permit (DN-9 to
  DN-21, asked by the dialog and the actor since 2026-12-26), the
  independent test and the live tests are built. Left:
  - the chosen name is not kept as the account's
    `accounts.names.device`, which nothing reads, and a login cannot
    take a name;
  - the device-names steps of an OAuth login
    ([Q12](docs/open-questions.md#settled-by-a-test-or-prototype)).

  Done when each is built and tested, or recorded as declined.

- [ ] Desktop notifications, what the closed item left (its history is the
  Done item "Desktop notifications: what is left"):
  - what waits on GPUI (0.3.0 has none of it): an event when a
    notification is dismissed or expires, so that its record can be
    dropped; `ToastNotification.ExpiresOnReboot` (D62's recorded gap);
    and an image for `notifications.details.images`;
  - the total broken down by account: the counts exist (NT-18), the
    account manager does not show them;
  - an actor test that the room list sends a room again when only its
    counts change;
  - whether an invite should notify
    ([Q580](docs/open-questions.md#for-the-user));
  - every notification in the snapshot rather than the latest.

  Done when each is built and tested, or recorded as waiting on upstream
  or declined by the owner. GPUI's part is the upstream wait
  `gpui-notification-dismissed`, `gpui-notification-image` or
  `gpui-notification-reboot`.

- [ ] Network decisions not yet made
  ([verification.md](docs/verification.md#account-policy-and-accepted-urls)):
  - a development build with a harness file and an empty allowlist keeps
    secrets in the fixture store (ST-3) while NP-1 accepts real
    homeservers ([Q311](docs/open-questions.md#for-the-user); two ways
    to close it are in
    [verification.md §20](docs/verification.md#20-storage-decisions)).

  Done when each is decided and, where it changes the core, proved again
  with a ledger entry.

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
    - a process that dies while it adds or removes an account leaves the
      account's store key, session and directories without a registry
      entry, and nothing looks for them at the next start (§20, Not
      proved). An add that is refused, fails or is stopped undoes what
      it made since D310 (AA-1 to AA-11;
      `a_refused_add_leaves_nothing_and_an_accepted_one_is_kept`);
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

- [ ] Onboarding asks `env_in_force` (NP-9,
      [verification.md §13](docs/verification.md#account-policy-and-accepted-urls)).
      Built: `kyubi_matrix::account::advice` asks it before it suggests
      an endpoint or a policy. Done when a view test shows the Tails
      preselection made with detection on and not with it off.

- [ ] The timeline's paging keys, proved, built and tested for the one
      case that rests on no reading (TL-15 to TL-17). Left is the
      owner's word on the readings of
      [Q272](docs/open-questions.md#for-the-user), and then the rest of
      the independent test in `kyubi-matrix`'s `tests/timeline_list.rs`
      (D77): every key on every list of up to six rows, every selection
      and every range of rows on screen, against a rule that walks the
      rows one press of `j` or `k` at a time. Done when Q272 is answered
      and that test runs.

- [ ] The composer's send decisions in the verified core. Three
      decisions of [D180](docs/architecture.md#decision-records) are
      made in `kyubi-matrix`'s shell over plain data, which D15 puts in
      `kyubi-core`: `markdown::compose`, whether a draft goes out as
      typed, formatted or not at all; `markdown::plain_text`, the `body`
      with `[Spoiler]` for each hidden stretch, whose property is that
      no text run under a spoiler node is named in it; and
      `SendChecks::outgoing`'s reading of `writing.composer.markdown`,
      as SA-11 reads `writing.composer.confirm_send`. Found by the
      `shell-reviewer` (2026-12-21). For the verus-specifier, then the
      auditor and the prover. Done when the three are proved, the shell
      calls them, and the ledger has their entry.

- [ ] A quick switch for read-only rooms.
      [D350](docs/architecture.md#decision-records) is set in the
      settings editor, for one room or space in the room's own
      ([D146](docs/architecture.md#decision-records)), which the line in
      place of the composer opens. Left: turning it on and off in one
      step, and seeing it in the navigator. Done when a room's menu and
      an action turn `writing.composer.read_only` on and off for that
      room, and the navigator marks a read-only room.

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
      `formatted_body` are, `writing.composer.markdown` governs
      captions, and the review dialog's field is coloured as the
      composer is.

- [ ] Spoilers that span paragraphs, and a spoiler's reason. A
      `||spoiler||` with an empty line inside is sent as typed, bars and
      hidden text included; only the missing colour in the composer
      warns of it ([D180](docs/architecture.md#decision-records)). There
      is no way to type a reason, which Matrix's `data-mx-spoiler` can
      carry. Done when a spoiler over several paragraphs is hidden in
      each, or its message is refused, and the owner has said whether a
      reason is wanted and how it is typed.

- [ ] Custom-event edits and reaction rows (CE-1 to CE-13,
      [verification.md §39](docs/verification.md#39-custom-event-edits-and-reaction-rows)):
      proved, with no caller, since no module needs them. When one does:
      the service of
      [Module-side aggregation](docs/features-and-mscs.md#limits-of-the-module-path),
      which keeps the events that relate to an item and asks
      `applied_edit` and `reaction_row` whenever they change;
      mock-server tests that an edit by another sender, of another type
      or in clear is not applied, that the latest valid edit is whatever
      the order of delivery, and that a row counts a user once; and the
      answers to [Q223 and Q224](docs/open-questions.md#for-the-user).
      Done when a module's renderer draws an edited custom event and a
      reaction row through them.

- [ ] The keymap's conflict findings (KT-12 to KT-18,
      [verification.md §15](docs/verification.md#15-keyboard-tools)):
      proved, with no caller. Left is the checker of
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#conflict-detection),
      once the user's keymap file is loaded (D530): one `Probe` for each
      key-context stack and each sequence of the keymap, built as
      section 15 says, with the user's layer at meta 0 or none so that
      its `false` entries disable what they name.
      [Q175, Q366 and Q375](docs/open-questions.md#for-the-user) may
      change what counts as a clash. Done when a test over the shipped
      keymap and every module runs the checker, and another shows that a
      `false` entry of the user's file takes a default and a binding of
      the component library out of `bindings_for_input`'s answer.

- [ ] The chords the OS reserves (KT-20 to KT-22,
      [verification.md §15](docs/verification.md#15-keyboard-tools)):
      proved, with no caller. Left: the keymap loader asks
      `first_reserved` for each binding, with the design's five examples
      alone until the rest of the table is confirmed
      ([Q273](docs/open-questions.md#for-the-user)); then the
      independent test's other rows, and kyubi's default bindings on
      every system. Done when the loader calls it and the test runs.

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
      [D77](docs/architecture.md#decision-records)). The core's part is
      built in `kyubi-matrix`'s `tests/notify.rs` (`nt21_` to `nt24_`).
      Left, once [Q265](docs/open-questions.md#for-the-user) is
      answered: the cases it left out (two accounts whose settings
      differ, the room named at `generic` and `sender`, a merged
      notification's room name, where the name stands, a room of unknown
      encryption, a setting with nothing read), and the actor's tests
      once it reads the two settings. Done when they run and the row in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      says so.

- [ ] A test of where an opaque ID's span ends that does not come from
      the specification (LR-9,
      [D77](docs/architecture.md#decision-records)). Built for what
      rests on no reading, in the `kyubi` binary's
      `src/logs/opaque_span_tests.rs`. Left, once
      [Q266](docs/open-questions.md#for-the-user) is answered: a room ID
      with a domain, also one whose localpart holds a space; bytes from
      `0x80` up after a sigil; and punctuation after a sigil or inside a
      span. Done when they run and the row in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      says so.

- [ ] The owner's answers to Q145 and Q195 in the core and the shell
  ([D79](docs/architecture.md#decision-records)). Hint rows and the
  workspace that holds its profile are proved, and the session and the
  saved layouts load through the checked loaders. Left:
  - `kyubi-ui` still calls the plain `open`, `insert`, `split`,
    `replace_context`, `open_thread_tab` and `open_in_place`. Each goes
    through its checked form with the registry's rows, after which the
    plain forms become private to the crate; until then the core does
    not enforce that a panel's account belongs to the window's profile;
  - the new-tab panel lists only the rooms of accounts at home in the
    window's profile (D112, `offers` in `workspace/new_tab.rs`);
  - ui-and-keyboard.md still binds `space m w`
    (`workspace::MoveToWindow`) and `ctrl-w shift-t`, and lists dragging
    a tab out of the window, with no edit behind them;
  - for the verus-specifier: the checked forms' success arms do not say
    that a start panel's facts are refused, nor when the result is `Ok`,
    so a body that made a start panel would meet them;
  - the owner's word on [Q263](docs/open-questions.md#for-the-user).

  Done when the shell calls the checked forms alone, their contracts say
  when they succeed, and a test shows a refused panel of another
  profile.

- [ ] A test of hint rows that does not come from the specification
      (KT-19, [D77](docs/architecture.md#decision-records)). Built for
      what rests on no reading, in `kyubi-ui`'s `hint_tests` (`kt19_`).
      Left, once [Q263](docs/open-questions.md#for-the-user) is
      answered: a chain of targets that overlap the next but not all one
      another, edges that touch, a target of no height, and two targets
      of one row with one left edge. Done when they run and the row in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      says so.

- [ ] Tests of the checked edits and loaders of the layout that do not
      come from the specification (LT-48 to LT-51,
      [D77](docs/architecture.md#decision-records)). Built for what
      rested on no reading, in `kyubi-ui`'s `tests/layout/profiles.rs`
      (`lt49_` to `lt51_`). [Q267](docs/open-questions.md#for-the-user)
      is answered since 2026-12-18 (D110), so the cases it left out can
      be written: a loader drops a panel of another profile and does not
      refuse the description; whether a pruned panel, a replaced region
      or an unused fallback is asked about; whether the four edits
      beside `open_within` ask the profile before their own refusals;
      and `replace_context_within` and `open_thread_tab_within` with a
      context open already. Done when they run and the row in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      says so.

- [ ] The owner's answers to Q138, Q140, Q161, Q162, Q179 and Q187
  ([D80](docs/architecture.md#decision-records)). The core's part is
  proved, saved names are cleaned and a poll asks again when sync
  returns. Left:
  - `key_pool.confirm` (**`ask`**, `allow`; room scope; ordered `ask` ⊑
    `allow`; tag `security`) is not registered, and the five calls of
    `needs_confirmation` do not ask `kyubi-core`'s `asks_first` with it
    ([Q284](docs/open-questions.md#for-the-user));
  - `kyubi-media` does not ask `jpeg_benign` and `found_places`, so a
    plain JPEG's JFIF header still needs a confirmation
    ([Q297](docs/open-questions.md#for-the-user));
  - which text a poll's end carries, and whether the event ID belongs in
    it ([Q298](docs/open-questions.md#for-the-user));
  - the readings of [Q296](docs/open-questions.md#for-the-user) about a
    cleaned name, with the cases the tests left out for it and for Q297
    (`kyubi-media`'s `tests/cleaned.rs` and `tests/found.rs`).

  Done when the setting is registered and read, and tests show each
  answer's behaviour.

- [ ] Tests of the pooled row's confirmation setting that do not come
      from the specification (KS-41,
      [D77](docs/architecture.md#decision-records)). The core's part is
      built (`kyubi-matrix`'s `tests/pool_confirm.rs`). Left, once the
      actor reads the setting (held on
      [Q284](docs/open-questions.md#for-the-user)): an actor test that a
      pin, an unpin, a report and a reply on a pooled row go out
      unconfirmed under `allow` and are refused under `ask` and under a
      failed read. Done when it runs and the row in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      says so.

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

- [ ] The mutation pass of background tasks and of a broadcast that is
      held, and the owner's reading
      ([verification.md §138](docs/verification.md#138-background-tasks),
      [§49](docs/verification.md#49-sending-to-several-rooms);
      [D84](docs/architecture.md#decision-records)). Both are proved
      (2026-12-23) and on the high-stakes list. *Left:* the planned
      mutants of the ledger entries "Background tasks, not verified",
      "Sending to several rooms (a run that is held), not verified" and
      "Background tasks (amended after its audit), not verified" and
      "Background tasks (what is kept, after a second audit), not
      verified", "Background tasks (the fetching of old messages), not
      verified", "Background tasks (the fetching of old messages,
      amended after its audit), not verified" and "Background tasks
      (what is listed is a setting), not verified", by neither Verus
      role; and the owner's reading of the top-level statements. Done
      when each mutant is rejected or answered and the ledger says that
      the owner has read the statements.

- [ ] The tests of background tasks and of a broadcast that is held
      ([D681 to D683, D1362](docs/architecture.md#decision-records)), by
      neither Verus role and by an agent that has not read the
      specification functions of `kyubi-core::tasks`, `spec_went_on` or
      `spec_begins` (D77), in `kyubi-ui`. What they cover is in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell),
      "Background tasks" and "Sending to several rooms". That two bulk
      commands of one account take turns, and that a paused one holds up
      neither, is no rule of the core's and needs a test against a mock
      server, in `kyubi-matrix`. Done when they fail on the frozen
      spec's stubs and pass on the proved bodies, and that test passes.

- [ ] The mutation pass of an account's line
      ([verification.md §229](docs/verification.md#229-an-accounts-line),
      TQ-1 to TQ-10; [D1361](docs/architecture.md#decision-records)).
      `kyubi-core::task_line` is specified, audited and proved since
      2027-01-01, and `account/steer.rs` asks it since 2027-01-02. Done
      when the planned mutants of the ledger entry "An account's line,
      not verified" are rejected or answered by an agent of neither role
      (D84).

- [ ] The property test of an account's line
      ([verification.md §229](docs/verification.md#229-an-accounts-line)),
      by neither Verus role and by an agent that has not read
      `task_line`'s specification functions (D77). What it covers is in
      verification.md, *Property tests in the shell*, "An account's
      line". What no proof says of the shell is tested in
      `account/steer.rs`: that two accounts have two lines, that a
      dropped step gives its place back, and that a job paused while it
      waits does so too. That a command goes before the fetching with
      all its steps is tested on a started account
      (`tests/fetching.rs`). Nothing tests yet that a started account
      gives the sharing of history ahead its rank and has what loads on
      screen hold it back. Done when the property test stands in
      `kyubi-matrix`, fails on the frozen spec's stubs and passes on the
      proved bodies.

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

- [ ] The property test of emoji that are found
      ([verification.md](docs/verification.md#193-emoji-that-are-found)),
      by neither Verus role and by an agent that has not read
      `emoji_search`'s specification functions (D77), and its mutation
      pass (D84). What the test covers is in verification.md,
      *Property tests in the shell*, "Emoji that are found". Done when
      the test stands in `kyubi-ui` and passes on the proved body, and
      the ledger says what became of each mutant.

- [ ] The property test of emoji that are found
      ([verification.md](docs/verification.md#193-emoji-that-are-found)),
      by neither Verus role and by an agent that has not read
      `emoji_search`'s specification functions (D77), and its mutation
      pass (D84). What the test covers is in verification.md,
      *Property tests in the shell*, "Emoji that are found". Done when
      the test stands in `kyubi-ui` and passes on the proved body, and
      the ledger says what became of each mutant.

- [ ] The property test of VPN exits
      ([verification.md](docs/verification.md#234-vpn-exits)), by
      neither Verus role and by an agent that has not read `vpn_exits`'
      specification functions (D77), and its mutation pass (D84).
      `belongs`, `gateway`, `Country::new`, `draw`, `still_free`,
      `changes_itself`, `fetch_route` and `take_list` are specified and
      have no check that does not come from the specification. What the
      test covers is in verification.md, *Property tests in the shell*,
      "VPN exits". Done when it stands in `kyubi-matrix`, fails on the
      frozen spec's stubs and passes on the proved bodies, and the
      ledger says what became of each mutant.

- [ ] The property test of quick reactions
      ([verification.md](docs/verification.md#165-quick-reactions)), by
      neither Verus role and by an agent that has not read
      `quick_reactions`' specification functions (D77). `offered`,
      `listed`, `well_kept`, `counted`, `counting`, `menu_start` and
      `menu_step` are specified and have no check that does not come
      from the specification. What it covers is in verification.md,
      *Property tests in the shell*, "Quick reactions". Done when it
      stands in `kyubi-ui` and `kyubi-matrix` and passes on the proved
      bodies.

- [ ] The property test of several rooms at once (component 175;
      [verification.md](docs/verification.md#175-several-rooms-at-once)),
      by neither Verus role and by an agent that has not read
      `several_rooms`' specification functions (D77). *Problem:* what
      the page says, the list of changes, the check of a whole room
      before each of its requests and the order of these (D1021) are
      specified and have no check that does not come from the
      specification. What it covers is in verification.md,
      *Property tests in the shell*, "Several rooms at once"; it also
      holds that the way for several rooms never uses the calls of the
      "Manage" view for one, which take moderation's permit alone. Done
      when it stands in `kyubi-ui` and `kyubi-matrix` and passes on the
      proved bodies.

- [ ] The rule "members of its spaces" of a room whose allow list holds
      only entries that are no rooms. *Problem:* the "Manage" view shows
      such a room as open to the members of its joined spaces and offers
      to save that, but `write_join` (`kyubi-matrix`
      `account/room_admin.rs`) keeps an allow list that is not empty, so
      the spaces are not written and nobody can join. Read from the code
      by the audit of component 175 on 2026-12-26, not run. *Outcome:*
      what is saved is what was shown (D471). Done when a test with such
      a list passes, with the bug in the ledger.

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

- [ ] The independent look at where a completed word ends (CM-14 and the
      `=` of CM-7, component 108,
      [D413](docs/architecture.md#decision-records)): the property test
      of `word_end` by neither Verus role, from the prose of
      [verification.md §108](docs/verification.md#108-completion-the-emoji-grid-and-stored-drafts)
      alone (D77), and the pass over its slips and misreadings (D84), of
      which the author ran six. Done when `completion_property_tests.rs`
      has the test, it fails on the frozen spec's stub and passes on the
      body, and the ledger names what the pass found.

- [ ] The property test of the message a reply answers
      ([verification.md](docs/verification.md#139-the-message-a-reply-answers),
      RP-1 to RP-14, D690 to D692 and D695), by neither Verus role and
      by an agent that has not read `replied`'s specification functions
      (D77). What it covers is in verification.md,
      *Property tests in the shell*, "The message a reply answers". Done
      when it stands in `kyubi-matrix`, fails on the frozen spec's stubs
      and passes on the proved bodies, and the shell's part stands
      beside the callers.

- [ ] A second `summary` in a `details` folds away with the rest, as in
      browsers and on the line over a reply (OL-3, D696). Today
      `rich_rows.rs` draws each `summary` of a `details` as one that
      opens it (D139). Done when only the first that is its child does,
      with a test beside `a_details_in_a_summary_folds_its_own`.

- [ ] The room list's and the inbox's latest-message lines show the
      plain text, with a custom emoji as its short code, and a link's
      tooltip has a formatted message's words without their styles.
      `one_line` in `kyubi-matrix` gives a message's formatted text on
      one line and `Workspace::draw_line` draws it (D696). Done when all
      three use them, under the media rules of their room.

- [ ] The window parses the HTML of a message it draws with no limit
      (`rich_rows.rs`, `prepare`), on a background thread: a message of
      64 KiB can take hundreds of megabytes for a moment (B1250). Done
      when it goes through `html::tokens_within` and a message past the
      limits is drawn from its plain body, with a notice as for a
      shortened one.

- [ ] The property test of cleaning up after a wave of spam (component
      209, CU-1 to CU-13;
      [verification.md](docs/verification.md#209-cleaning-up-after-a-wave-of-spam),
      [D1261, D1262](docs/architecture.md#decision-records)), by neither
      Verus role and by somebody who has not read `cleanup`'s
      specification functions (D77). *Problem:* whose messages are
      deleted after a ban and who is taken for a newcomer have no check
      that does not come from the specification. What it covers is in
      verification.md, *Property tests in the shell*, "Cleaning up after
      a wave of spam". Done when it stands in `kyubi-matrix`, fails on
      the frozen spec's stubs and passes on the proved bodies.

- [ ] Mutate the spec of cleaning up after a wave of spam, component 209
      ([verification.md](docs/verification.md#209-cleaning-up-after-a-wave-of-spam)).
      CU-1 to CU-13 are proved against the second frozen spec
      (2027-01-02, ledger entry "Newcomers by what the events say,
      verified"), and the question about a removal or a ban asks
      `offers_to_delete`. What remains: the mutation pass and the
      owner's reading. Done when the mutation pass (D84) has run with
      each survivor fixed or explained, and the owner has read its
      top-level statements, since it is on the high-stakes list of
      [the companion](docs/implementation/verus.md).

- [ ] The property test of a room's addresses
      ([verification.md](docs/verification.md#210-changing-a-rooms-addresses),
      AD-1 to AD-11 of component 210, D1265), by neither Verus role and
      by somebody who has not read `addresses`'s specification functions
      (D77). What it covers is in verification.md,
      *Property tests in the shell*, "Changing a room's addresses". Done
      when it stands in `kyubi-matrix`, fails on the frozen spec's stubs
      and passes on the proved bodies.

- [ ] Mutate the spec of changing a room's addresses, component 210
      ([verification.md](docs/verification.md#210-changing-a-rooms-addresses),
      AD-1 to AD-11). It was audited (D89) and proved on 2027-01-02; the
      entry "Changing a room's addresses, not verified" of the
      [ledger](docs/verification-ledger.md) holds the plan of mutants.
      What remains is the independent mutation pass (D84), the property
      test, which is the item above, and the owner's reading. Done when
      the pass has run with each survivor fixed or explained, and the
      owner has read the component's top-level statements, since it is
      on the high-stakes list of
      [the companion](docs/implementation/verus.md).

- [ ] The property test of upgrading a room
      ([verification.md](docs/verification.md#244-upgrading-a-room),
      UP-1 to UP-12 of component 244, D1266), by neither Verus role and
      by somebody who has not read `room_upgrade`'s specification
      functions (D77). What it covers is in verification.md,
      *Property tests in the shell*, "Upgrading a room". One by the
      shell's author, who had read the module, stands in
      `tests/room_upgrade_props.rs` since 2027-01-02 and finds each of
      27 planted mistakes. Done when somebody who has not read it wrote
      theirs, and it passes on the proved bodies.

- [ ] Mutate the spec of upgrading a room, component 244
      ([verification.md](docs/verification.md#244-upgrading-a-room),
      UP-1 to UP-12). It was proved as frozen and audited (D89) on
      2027-01-02; the entry "Upgrading a room, not verified" of the
      [ledger](docs/verification-ledger.md) holds the plan of mutants.
      What remains is the independent mutation pass (D84), the property
      test, which is the item above, and the owner's reading. Done when
      the pass has run with each survivor fixed or explained, and the
      owner has read the component's top-level statements, since it is
      on the high-stakes list of
      [the companion](docs/implementation/verus.md).

- [ ] What Kyubi keeps for a room goes along when the room is upgraded
      ([D1266](docs/architecture.md#decision-records)): how much it
      notifies, its own settings, its place among the pinned rooms and
      whether it is hidden from the navigator. Today the new room starts
      like any other, and the old one stays in the navigator beside it.
      Outcome: the first time the account is in both, Kyubi offers once
      to take these over and to hide the old room. Done when that is
      built with its tests, and tried with an upgrade on the local
      homeserver.

- [ ] The property test of a message on one line
      ([verification.md](docs/verification.md#184-a-message-on-one-line),
      OL-1 to OL-8 of component 184, D696), by neither Verus role and by
      somebody who has not read `rich_line`'s specification functions
      (D77). What it covers is in verification.md,
      *Property tests in the shell*, "A message on one line". Done when
      it stands in `kyubi-matrix` and passes.

- [ ] Spell checking, component 233
      ([verification.md](docs/verification.md#233-spell-checking), SP-1
      to SP-9): the independent property test, by neither Verus role and
      by somebody who has not read `kyubi-core::spelling`'s
      specification functions (D77), and the mutation pass
      ([D84](docs/architecture.md#decision-records)). The view tests in
      `kyubi-ui` and the word lists in `kyubi-spelling` compare it with
      drafts written by the author of the feature. Done when the test
      passes and each mutant is killed or explained.

- [ ] Mutate the spec of a message on one line, component 184
      ([verification.md](docs/verification.md#184-a-message-on-one-line),
      OL-1 to OL-8). It was audited
      ([D89](docs/architecture.md#decision-records)), revised and proved
      on 2026-12-26, ledger entry "A message on one line, verified"; the
      entry before it, "not verified", holds the plan of mutants. What
      remains is the independent mutation pass (D84), and the property
      test, the item above. Done when the pass has run with each
      survivor fixed or explained, and the owner has read the
      component's top-level statements, since it is on the high-stakes
      list of [the companion](docs/implementation/verus.md).

- [ ] Mutate the spec of the message a reply answers, component 139
      ([verification.md](docs/verification.md#139-the-message-a-reply-answers),
      RP-1 to RP-14). It was audited
      ([D89](docs/architecture.md#decision-records)) and proved on
      2026-12-23, RP-13 and RP-14 on 2026-12-26, ledger entry "The
      message a reply answers, verified"; the entry before it, "not
      verified", holds the plan of mutants. What remains is the
      independent mutation pass (D84), and the property test, the item
      above. Done when the pass has run with each survivor fixed or
      explained, and the owner has read the component's top-level
      statements, since it is on the high-stakes list of
      [the companion](docs/implementation/verus.md).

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

- [ ] The mutants of component 125, what a file gives away, in the next
      independent mutation pass (D84). The ledger entry "What a file
      gives away, not verified" lists them. Done when each is rejected
      or the statement it passes is repaired.

- [ ] Check MX-12 to MX-15 of component 125, what a check of older
      pictures that the user starts may download, how long it waits,
      whether a download for a look alone may start, what is kept of one
      that has ended, and how many are left
      ([verification.md](docs/verification.md#125-what-a-file-gives-away),
      D584). `check_own_counted`, `older_wait_ms`, `may_fetch`,
      `kept_after` and `Checks::left` are specified and proved
      (2026-12-23). Done when `tests/exposure_properties.rs` holds them,
      from the text of D584 and the prose of section 125 alone, by
      neither Verus role (D77): every setting with and without a check,
      each also through `look` with every other fact and both answers of
      `loads`; the wait at and beside the ends of its range; `may_fetch`
      for every look, record, asker and `busy`, with check numbers
      below, at and above the one a download failed for; `kept_after`
      for every asker and end; both over random runs for several files
      and two lists, with checks started, stopped and started again
      while downloads run, against a plain record; and `left` in the
      random runs of `Checks`; when the mutants of the ledger entry
      "What a file gives away (a check the user starts), not verified"
      are rejected (D84); and when the owner has read the clauses of
      `check_own_counted`, `may_fetch` and `kept_after`.

- [ ] Have the owner read what component 125 says, what a file gives
      away
      ([verification.md](docs/verification.md#125-what-a-file-gives-away),
      D580 to D582). `kyubi-core::exposure` is specified and proved
      (2026-12-23), each with its ledger entry. The component is on the
      high-stakes list, so what remains is that the owner reads the
      top-level statements of `value_shown`, `look`, `exif_kind` and
      `track_kind`. Done then.

- [ ] Check the command language, component 114, once more
      ([verification.md](docs/verification.md#114-the-command-language),
      D460 to D462). `kyubi-core::command` is proved and the composers
      read every command with it; a unit test there holds each table to
      `well_formed`, since one lemma of CL-8 is false for a long name
      with white space of CL-8's list. Done when the owner has read the
      top-level statements of CL-8, CL-18 and CL-22.

- [ ] The last tests that name the keymaps of before D566
      ([D566](docs/architecture.md#decision-records)). Features that
      waited to land beside the `vim` preset have tests that ask for
      Vim's keys by `KeymapPreset::VimLike`, `Keymap::vim` and
      `Keymap::plain`, so `kyubi-settings` keeps hidden items of these
      names for them, which no setting reaches (`groups.rs`). Intended
      outcome: one way to name a keymap, `KeymapPreset`. Done when no
      test names the others and they are removed, with the conversion
      `From<KeymapPreset> for Keymap` where nothing else needs it.

- [ ] Take `keymap.modal` out of the settings reader
      ([D566](docs/architecture.md#decision-records)).
      `kyubi-settings`'s `old_keys.rs` turns the two keys of before
      2026-12-26 into `controls.keyboard.preset` at each start. Done
      when it is removed, once every version that wrote them is a year
      old (2027-12).

- [ ] The property test of Vim keys, component 123
      ([verification.md](docs/verification.md#123-vim-keys), D560 to
      D563). Verus checks `kyubi-core::vim` against its specifier's
      reading alone (D77), and the lemmas in values are the specifier's
      too. Intended outcome: a test in `kyubi-ui`, by neither Verus role
      and by an agent that has not read `vim`'s specification functions,
      with the expected values from
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#vim-keys) and, where
      it lists no difference, from Vim. What it covers is in
      verification.md, *Property tests in the shell*, "Vim keys". Done
      when it passes on the proved bodies, the mutants of the
      component's ledger entry are rejected, and the owner has read the
      statements of VI-17.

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

- [ ] The independent test of whom a message to several rooms notifies
      (BR-15, component 49;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by somebody who has not read
      `kyubi-core::broadcast`'s specification functions (D77), written
      from [D236](docs/architecture.md#decision-records). It takes
      `calls_unseen` over all 20 cases, in `kyubi-ui`'s
      `broadcast_rules_tests`. Done when it passes on the proved body,
      fails on the frozen spec's stub, and the row "Sending to several
      rooms" says so.

- [ ] The second check of rooms kept out of messages to several rooms
      (BR-3's `kept_out`, BR-19 and BR-20, component 49;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by somebody who has not read
      `kyubi-core::broadcast`'s specification functions (D77), written
      from [D237](docs/architecture.md#decision-records), in
      `kyubi-ui`'s `broadcast_rules_tests`, where a room is never kept
      out yet. It takes `barred` over all 768 combinations for a room
      and for a thread, `keeps_out` over its four reads, and
      `room_kept_out` over random lists of several accounts' reads. Done
      when it passes on the proved bodies, fails on the frozen spec's
      stubs, and the row "Sending to several rooms" says so.

- [ ] The second check of the rooms a space keeps out of messages to
      several rooms (BR-21, component 49;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by somebody who has not read
      `kyubi-core::broadcast_spaces`'s specification functions (D77),
      written from [D237](docs/architecture.md#decision-records), in
      `kyubi-ui`'s `broadcast_rules_tests`. It takes `read_with_spaces`
      over random spaces that list rooms and each other, circles and
      repeated entries among them, and over every read. Done when it
      passes on the proved body, fails on the frozen spec's stub, and
      the row "Sending to several rooms" says so.

- [ ] Show what a spoiler is about. `/spoiler --reason` sends a reason
      (`data-mx-spoiler="<reason>"`,
      [spec](https://spec.matrix.org/v1.19/client-server-api/#spoiler-messages)),
      and `kyubi-core::rich_text` drops it, so a spoiler's reason is
      seen in other clients and in the plain body alone. Intended
      outcome: the reason stands before the covered text, as text, with
      the limits the rest of a message has. Done when a message with a
      reason shows it in the timeline and HS-9 still holds.

- [ ] The second check of long messages (LM-1 to LM-12, component 135;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by somebody who has not read
      `kyubi-core::long_message`'s specification functions (D77),
      written from [D670](docs/architecture.md#decision-records). What
      it covers is in the row "Long messages" of that table. Done when
      it passes on the proved bodies, fails on the frozen spec's stubs,
      and the row says so.

- [ ] Mutate the spec of long messages, component 135
      ([verification.md §135](docs/verification.md#135-long-messages),
      ledger entry "Long messages"). Done when the mutation pass
      ([D84](docs/architecture.md#decision-records)) has run with each
      survivor fixed or explained.

- [ ] Text files, component 124 (TF-1 to TF-21;
      [verification.md §124](docs/verification.md#124-text-files)), and
      RF-7 as amended for them. `kyubi-core::text_file` was specified on
      2026-12-23 for
      [D570 and D571](docs/architecture.md#decision-records); its spec
      was audited ([D89](docs/architecture.md#decision-records)) and
      frozen again that day. The verus-prover wrote the bodies and
      proved every property the same day, `Limits::document()` and RF-7
      with them (ledger entry "Text files, and opening one, verified").
      Left: the independent mutation pass
      ([D84](docs/architecture.md#decision-records)). Done when it has
      run with each survivor fixed or explained. The joiners and
      variation selectors for
      [Q861](docs/open-questions.md#for-the-user).

- [ ] The property test of the feature switches (SW-1 to SW-6, component
      133;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by an agent that has not read the
      specification functions of `kyubi-core::switch` (D77). What it
      covers is in that table's row, "What a feature switch turns off".
      Done when it stands in `kyubi-ui` and `kyubi-feature-api` and
      passes on the proved bodies.

- [ ] The property test of a room's topic (TP-1 to TP-4, component 163;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by an agent that has not read the
      specification functions of `kyubi-core::topic` (D77), and the
      independent mutation pass (D84). What the test covers is in that
      table's row, "Which form of a room's topic is shown". Done when it
      stands in `kyubi-matrix` and passes on the proved body, and the
      pass has run with each survivor fixed or explained.

- [ ] **Turning off what notifications show leaves what was shown.** On
      Windows, with `notifications.details.content` at `full`, turning
      off `notifications.details.show_encrypted_text`, choosing a lower
      content or muting the account leaves earlier notifications with
      their text in the system's history until kyubi quits; only turning
      notifications off clears it (D62, D503). Wanted: the history is
      cleared when one of these settings gets stricter, at any scope.
      Done when a view test counts the clearing for each of them, and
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

- [ ] **The property test of the notification levels** (NL-1 to NL-14,
      [verification.md §117](docs/verification.md#117-notification-levels)),
      by neither Verus role (D77), from D500 to D502 without reading
      `levels`'s specification functions. Done when every combination of
      the inputs of `room_level`, `lets_through` and `level_marks` is
      checked against tables written from the records, and `total_marks`
      against a sum over random rooms, the row in the property-test
      table says so, and the tests fail on the frozen stubs.

- [ ] **The taskbar's icon: what is left** (D830 to D832).
  - The Dock's label has not been seen on a Mac. macOS may hide it for a
    program that asked for notifications without asking for badges, as
    GPUI does. To be tried with a signed app; done when the label shows,
    or kyubi asks for badges too.
  - On Wayland desktops other than Plasma and GNOME with a dock, such as
    Sway, the icon does not ask for attention: GPUI's
    `request_attention` does nothing there (0.3.0, read 2026-12-23).
    Done when the window asks through `xdg-activation` (upstream wait
    `gpui-attention-wayland`).
  - On X11 desktops the urgency hint stays when the messages were read
    on another device, until the window becomes active: GPUI has no call
    that takes it back (0.3.0, read 2026-12-23). Done when the end of a
    flash (TB-6) clears it (upstream wait `gpui-attention-end`).

- [ ] **The property test of encrypted room state** (ST-1 to ST-9,
      [verification.md §185](docs/verification.md#185-encrypted-room-state)),
      in `kyubi-matrix`, by neither Verus role (D77), from D1090 to
      D1094 and MSC4362 without reading `encrypted_state`'s
      specification functions. Done when random types and state keys
      (among them the eight that stay plain, the two of a space, and
      names one letter off) and every combination of forms, permissions,
      histories and moments are checked against tables the test writes
      from the design, the property-test table has a row that says so,
      and the test fails on the frozen stubs.

- [ ] **When a message says that the user is here, in the core** (D1094,
      D15). `Written` and `just_now` in `kyubi-matrix`'s
      `account/resend_state.rs` decide that over plain data: written
      since the start, within the last minute, and not failed before.
      Done when a function of `kyubi-core::encrypted_state` decides it
      under ST-7, with a property of its own.

- [ ] **What is left of encrypted room state for new members** (D1094,
      [plan](docs/plans/encrypted-state.md)). Not built:
      `encryption.resend_state_on_join`; the words "the name is
      encrypted, and nobody has sent you its key" where a name is
      missing; a timeline that leaves out a repeat that changes nothing.
      Not tested: that a pin made while a room's state is sent again
      stays, and that an invitation's failed sending is tried with the
      next message. Done when each is built with a test.

- [ ] **The message index hears of shared keys** (D893, D1103). Keys
      that come with a history somebody shared are told on a channel of
      Kyubi's own, and `account/message_index.rs` listens only to
      matrix-sdk's (read in the code 2027-01-01, not tried). Messages
      that such keys open would then be searchable only after the index
      tries its locked events again. `history_share::keys_received`
      joins both. Done when the index uses it, with a test that takes an
      offered history and finds one of its messages.

- [ ] **matrix-sdk-base from crates.io again** (D1095). Kyubi builds
      with a copy, `crates/matrix-sdk-base`, because the feature that
      encrypts room state also reads it, which Kyubi does itself. Each
      new version of matrix-sdk needs a new copy. Done when a release
      separates the two (upstream wait `sdk-encrypted-state`), and the
      copy, its patch and its lines in `REUSE.toml`, `.rumdl.toml` and
      the inventory test are gone.

- [ ] **Smooth scrolling, what is left** (D1040, from 2026-12-26). Three
      places still jump: lists that follow a selection (the rooms, the
      palette, the inbox), the settings when a section is chosen, and a
      jump over messages that were never drawn, such as from the unread
      mark to the newest, for GPUI knows no height of them. On X11 a
      touchpad's quick scroll arrives as whole lines and glides like a
      wheel's. Done when each is built, or decided against with the
      reason here.

- [ ] **The property test of smooth scrolling** (GL-1 to GL-10,
      [verification.md §179](docs/verification.md#179-smooth-scrolling)),
      in `kyubi-ui`, by neither Verus role (D77), from D1040 and D1041
      without reading `glide`'s specification functions. Done when
      random runs of turns and frames are checked against a model that
      keeps what was asked and what was scrolled, `arrival` over random
      places and views, the row in the property-test table says so, and
      the tests fail on the frozen stubs.

- [ ] **The property test of the picture of a Tor circuit** (TR-1 to
      TR-10,
      [verification.md §227](docs/verification.md#227-what-the-picture-of-a-tor-circuit-says)),
      in `kyubi-ui`, by neither Verus role and by somebody who has not
      read `tor_circuit`'s specification functions (D77), from
      [D1350 and D1351](docs/architecture.md#decision-records) and the
      prose of the section. Built 2027-01-01 in
      `tests/core/tor_circuit.rs`, with every input that the component's
      row in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      names, and it fails on the frozen stubs; but by the verus-prover,
      who had read the specification functions. *Remains:* the
      independent check. Done when somebody of neither Verus role who
      has not read them has written the expected values anew from D1350,
      D1351 and the section's prose, or gone through the test's tables
      against these, and the row says so. *Also open:* the mutation pass
      of `tor_circuit` by an agent of neither role (D84); the specifier
      only tried its own wrong versions. Done when the ledger has it.

- [ ] **The property test of how far the wheel scrolls** (WD-1 to WD-7,
      [verification.md §219](docs/verification.md#219-how-far-the-wheel-scrolls)),
      in `kyubi-ui`, by neither Verus role (D77), from D1310 and the
      prose of section 219 without reading `wheel`'s specification
      functions. Done when random turns, zooms, speeds and views, and
      the least and greatest of each type, are checked against a model
      in exact fractions or wider numbers: lines stay, a page is three
      quarters of the view whatever the zoom and the speed, three lines
      are 100 pixels, and a turn cut into random parts goes as far as
      the whole; the row in the property-test table says so, and the
      test fails on the frozen stubs.

- [ ] **The property test of where a zoom is saved** (ZW-1 to ZW-6,
      [verification.md §220](docs/verification.md#220-where-a-zoom-is-saved)),
      in `kyubi-ui`, by neither Verus role (D77), from D1311 and the
      prose of section 220 without reading `appearance`'s specification
      functions. Done when every step, listed through a `match` with no
      wildcard, is tried from every zoom of 0 to 400, with up to three
      profiles in a chain that set one or none, against a model that
      keeps the files and carries the answers out, and resets in a row
      are seen to end at 100; the row in the property-test table says
      so, and the test fails on the frozen stubs.

- [ ] **The property test of the log button's badge** (LU-1 to LU-5,
      [verification.md §151](docs/verification.md#151-the-badge-of-the-logs-button)),
      in `kyubi-ui`, by neither Verus role (D77), from D814 without
      reading `log_badge`'s specification functions. Done when random
      runs of records of every level (listed through a `match` with no
      wildcard) and of looks at the log are checked against a list the
      test keeps of what came since the last look, the largest numbers
      are tried, the property-test table has a row that says so, and the
      test fails on the frozen stubs.

- [ ] **The property test of fetching old messages** (HF-1 to HF-17,
      [verification.md §187](docs/verification.md#187-fetching-old-messages)),
      in `kyubi-matrix`, by neither Verus role (D77), from
      [D893](docs/architecture.md#decision-records) and the prose of the
      section without reading `history`'s specification functions. Done
      when random rooms with a pretended homeserver (syncs that cut and
      that do not, a limited one that comes late, updates that get lost,
      crashes, pages of any size, empty ones, ones without a token short
      of the room's creation, and ones that show several lines) are
      checked after every step against the test's own list of what the
      index was given, so that no message later than the claim is
      missing and no gap closes that the page does not show; what
      *only what arrives* fetches, before and after a cancel; forged
      times, pages of fewer than five events, `next_room` against a sort
      and over a run with a room that never ends, `trouble` for each
      request and status, and `pace` on a clock that also goes back are
      covered; the row in the property-test table says so; and the test
      fails on the frozen stubs and passes on the proved bodies.

- [ ] **The property test of letting go of old messages** (HL-1 to
      HL-10,
      [verification.md §191](docs/verification.md#191-letting-go-of-old-messages)),
      in `kyubi-matrix`, by neither Verus role (D77), from
      [D894](docs/architecture.md#decision-records) and the prose of the
      section without reading `history::limits`'s specification
      functions. Done when random rooms whose settings, space and clock
      change are checked after every step against the test's own list of
      messages: what is deleted, what the search claims, and that no
      message the setting wants is neither here nor on record as
      missing; `shrink_to` against a search over all levels,
      `cut_to_fit` and `may_keep` against sums in 128 bits; the row in
      the property-test table says so; and the test fails on the frozen
      stubs and passes on the proved bodies.

- [ ] **The property test of which account keeps a shared room** (KR-1
      to KR-13,
      [verification.md §192](docs/verification.md#192-which-account-keeps-a-shared-room)),
      in `kyubi-matrix`, by neither Verus role (D77), from
      [D895](docs/architecture.md#decision-records) and the prose of the
      section without reading `history::shared`'s specification
      functions. Done when up to four accounts with random settings,
      ignored people, records and homeservers that answer or don't are
      asked in every order of the board: exactly the messages that each
      would have fetched alone are in its own index or in that of its
      keeper; `older_part` and `together` against a set of moments
      written out; `takes` over every case; `all_heard` against a
      pretended room list that asks for 20 rooms and then 100 more each
      time; the row in the property-test table says so; and the test
      fails on the frozen stubs and passes on the proved bodies.

- [ ] **The property test of the taskbar's icon** (TB-1 to TB-7,
      [verification.md §152](docs/verification.md#152-the-taskbars-icon)),
      in `kyubi-ui`, by neither Verus role (D77), from D830 and D831
      without reading `taskbar`'s specification functions. Done when
      `profile_total` is checked over random lists of rooms of several
      accounts against a map from each room to its largest count,
      `taskbar_total` over random profiles, `badge` and `overlay` in
      every style at 0, 1, 9, 10 and the largest number, and
      `attention_step` over random runs of events and D831's own cases,
      the row in the property-test table says so, and the tests fail on
      the frozen stubs.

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

- [ ] The tests of asking to join (KN-1 to KN-14, component 144;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by somebody who has not read
      `kyubi-core::knocking`'s specification functions (D77), in
      `kyubi-matrix`, written from
      [D740 to D742](docs/architecture.md#decision-records). What they
      cover is in the row "Asking to join". Done when they fail on the
      frozen spec's stub bodies and pass on the proved ones.

- [ ] The confinement of the decoding process on macOS (D841,
      [D850](docs/architecture.md#decision-records)). Every received
      picture is decoded in `kyubi-decoder`, and the test of what it can
      still reach passed on Linux and Windows. It has never run on
      macOS, where no runner was free on 2026-12-23. Done when
      `kyubi-decoder`'s tests have passed there.

- [ ] More of the decoding process's rules in the core (D15, component
      153; the audit of 2026-12-25). `kyubi-decoder` still decides which
      bound a kind of picture has and that an undefined bit of a report
      counts as a reach, and the core lets a file of 512 MiB be asked
      for, which no process of 768 MiB can hold (no caller sends one
      over 64 MiB). Intended outcome: the core takes the kind and the
      raw report, and its limit on a file is one that fits. Done with
      the first new kind, a received SVG or a video, in one new freeze.

- [ ] No crash dump of the decoding process on Windows (D850, Q38).
      kyubi has Windows make no error report of a crashed
      `kyubi-decoder` (D632), which shows no dialog and is ended by its
      job. Where `LocalDumps` is set, Windows may still write its
      memory, the picture in it, to the disk. Done when a crash on a
      machine with `LocalDumps` leaves no file, or Q38 says that it
      cannot be helped.

- [ ] Read what a received file gives away in the decoding process
      (D841, D580). `kyubi_matrix::account::file_facts::read` runs
      `kyubi_media::traces` on received files in the main process: a
      walk over the file's parts and the EXIF, XMP and video metadata
      readers. They hold no `unsafe` of kyubi's, and what they find is
      text, but the rule is that no received file is parsed there.
      Intended outcome: a question to `kyubi-decoder` that is answered
      with a bounded list of kinds and values, whose bounds are the
      core's. Done when `clippy.toml`'s entry for
      `kyubi_media::traces::traces` is expected in `kyubi-decoder`
      alone.

- [ ] The tests of the decoding process's decisions (DC-1 to DC-13,
      component 153;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by somebody who has not read
      `kyubi-core::decoding`'s specification functions (D77), in
      `kyubi-media`, written from
      [D841 and D850](docs/architecture.md#decision-records) and the
      prose of [§153](docs/verification.md#153-the-decoding-process).
      What they cover is in the row "The decoding process": each
      decision over every input or at its edges, and that every size
      `kyubi-media` makes for the sides kyubi asks for is a size the
      core accepts; since 2026-12-26 also the files it may answer with
      (DC-11 to DC-13). Done when they fail on bodies that refuse
      everything and pass on the proved ones.

- [ ] End a decoding process on macOS that takes too much memory.
      *Problem:* macOS enforces no limit on it
      ([D850](docs/architecture.md#decision-records)), and a crafted SVG
      ([D931](docs/architecture.md#decision-records)) can take gigabytes
      in its two seconds. *Outcome:* the thread that watches the time
      also reads the process's footprint (`proc_pid_rusage`) and ends it
      above `kyubi_decoder::MEMORY`. *Done when* a stand-in that takes
      more is ended on macOS in a test.

- [ ] The tests of drawings in code blocks (DS-8 to DS-13, component
      161;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by somebody who has not read the
      specification functions of `kyubi-core`'s `decoding::code_block`
      (D77), written from
      [D932 and D933](docs/architecture.md#decision-records) and the
      prose of the properties. What they cover is in the row "Drawings
      in code blocks". Done when they stand in `kyubi-ui`, fail on the
      frozen spec's stubs and pass on the proved bodies.

- [ ] The mutation pass of component 161 and of PI-10 (verification.md
      sections 161 and 82,
      [D84](docs/architecture.md#decision-records)), by neither Verus
      role. The specifier tried its planned mutants itself (2026-12-26).
      Done when an independent run has killed or explained each.

- [ ] The test of the avatars' queue (AV-1 to AV-9, component 180).
      *Problem:* the specification of which avatars load and are kept
      was written by the author of the shell, and nothing checks it
      apart from that author
      ([D77](docs/architecture.md#decision-records)).
      *Intended outcome:* random runs of batches, ready loads, ends and
      late answers, against a model of the test's own that keeps every
      want with the time it was last drawn, and random sets of images
      for `lets_go`, written from
      [D1155](docs/architecture.md#decision-records) alone. *Done when:*
      the test is in `kyubi-matrix`, by an agent that has not read the
      specification functions, and the row in
      [verification.md](docs/verification.md#property-tests-in-the-shell)
      says so.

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

- [ ] The test of one view beside a room (LT-61 to LT-64,
      [D961](docs/architecture.md#decision-records)), by neither Verus
      role and by an agent that has not read `layout::side`'s
      specification functions (D77). Its expected answers come from D961
      and D615. What it covers is in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell),
      "Workspace and layout tree". Done when it stands in `kyubi-ui`'s
      `tests/layout`, fails on the frozen spec's stubs and passes on the
      proved bodies.

- [ ] The account as a badge in the inbox
      ([D496](docs/architecture.md#decision-records)). A room's line in
      the inbox shows the account's avatar and the room's side by side.
      Intended outcome: the badge a tab has (`Workspace::with_account`),
      with the account's name still in a tooltip. Done when a view test
      finds the badge on the room's avatar.

- [ ] The property test of where a closed panel goes, component 148
      (HM-1 to HM-6;
      [verification.md §148](docs/verification.md#148-where-a-closed-panel-goes),
      [D780](docs/architecture.md#decision-records)), and its
      independent mutation pass
      ([D84](docs/architecture.md#decision-records)). The view tests in
      `workspace/home_tests.rs` hold D780's cases, not random layouts.
      Left: random runs of the shell's edits, with each answer of
      `Layout::close_plan` against D780's sentences, written by neither
      Verus role (D77), and the mutants the ledger entry "Where a closed
      panel goes, not verified" plans. Done when both have run with each
      survivor fixed or explained.

- [ ] The property test of the rails (RA-1 to RA-16, component 162;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell),
      [D940, D941](docs/architecture.md#decision-records)), by neither
      Verus role and by an agent that has not read the specification
      functions of `kyubi-core::rail_order` (D77). What it covers is in
      that table's row, "How the rails are arranged". With it the
      independent mutation pass
      ([D84](docs/architecture.md#decision-records)), over the mutants
      that the ledger entry "How the rails are arranged, verified"
      plans. Done when the tests stand in `kyubi-matrix` and `kyubi-ui`,
      fail on the frozen stubs and pass on the proved bodies, and each
      surviving mutant is fixed or explained.

- [ ] The property test of which browser a link opens in
      ([verification.md §158](docs/verification.md#158-which-browser-a-link-opens-in),
      LB-1 to LB-14,
      [D900, D901, D902](docs/architecture.md#decision-records)), by
      neither Verus role and by an agent that has not read
      `link_browser`'s specification functions (D77), and its
      independent mutation pass
      ([D84](docs/architecture.md#decision-records)). What the test
      covers is in verification.md, *Property tests in the shell*,
      "Which browser a link opens in"; the plan of mutants is in the
      ledger entry "Which browser a link opens in, not verified" and,
      from 40 on, in "Which browser a link opens in, additions of the
      second audit, not verified". Done when the test stands in
      `kyubi-ui`, fails on the frozen spec's stubs and passes on the
      proved bodies, the pass has run with each survivor fixed or
      explained, and the owner has read the component's top-level
      statements.

- [ ] The property test of the theme lookup, component 156 (TV-1 to
      TV-10;
      [verification.md §156](docs/verification.md#156-theme-lookup),
      [D881, D883, D885](docs/architecture.md#decision-records)), and
      its independent mutation pass
      ([D84](docs/architecture.md#decision-records)). The component is
      verified since 2026-12-25 (ledger entry "Theme lookup, verified").
      Left: the test that the row "Theme lookup" of
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      describes, in `kyubi-ui`, by neither Verus role and by somebody
      who has not read the specification functions (D77), and the
      mutants that the ledger entries "Theme lookup, not verified" and
      "Theme lookup amended after its audit, not verified" plan. The
      loader's own test holds that no theme, no `appearance.custom` and
      no theme of the user's own called `kyubi` changes the colour of a
      security mark (D885). A grey on one grey never takes as many steps
      towards white as towards black, so the test of a tie needs colours
      that are not grey. Done when the test fails on the stubs of
      `36ed1b37` and passes on the proved bodies, and each surviving
      mutant is fixed or explained.

- [ ] The property test of the parts a theme takes from others,
      component 199 (TX-1 to TX-8;
      [verification.md §199](docs/verification.md#199-parts-a-theme-takes-from-others),
      [D1210](docs/architecture.md#decision-records)), and its
      independent mutation pass
      ([D84](docs/architecture.md#decision-records)). The component is
      specified, audited, amended and verified since 2027-01-01, and
      `kyubi-ui`'s theme library calls it since 2027-01-02. What was
      amended is audited too (2027-01-02, D89). Left: the test that the
      row "Parts a theme takes from others" of
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      describes, in `kyubi-ui`, by neither Verus role and by somebody
      who has not read the specification functions (D77); and the
      mutants that the ledger entries "Parts a theme takes from others,
      not verified" and "Parts a theme takes from others, amended after
      its audit, not verified" plan. Done when the test fails on the
      stub of `fae64eca` and passes on the proved code, and each
      surviving mutant is fixed or explained.

- [ ] The property test of see-through surfaces, component 171 (TW-1 to
      TW-16;
      [verification.md §171](docs/verification.md#171-see-through-surfaces),
      [D883, D884, D1000, D1002, D1004, D1008, D1133](docs/architecture.md#decision-records)),
      and its independent mutation pass
      ([D84](docs/architecture.md#decision-records)). TW-1 to TW-14 are
      verified since 2026-12-26, with what D1008 changed, and TW-15 as
      D1133 changed it and TW-16 since 2026-12-27. Left: the audit of
      those two (D89), the test that the row "See-through surfaces" of
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      describes, by neither Verus role and by somebody who has not read
      the specification functions (D77), and the mutants its ledger
      entries plan. Done when the two are audited, the test fails on the
      stubs of `d484f439`, `a92921d7` and `dea3ac06` and passes on the
      proved bodies, and each surviving mutant is fixed or explained.

- [ ] The property test of what the system says of looks, component 201
      (OW-1 to OW-9;
      [verification.md §201](docs/verification.md#201-what-the-system-says-of-looks),
      [D1220, D1221](docs/architecture.md#decision-records)), and its
      independent mutation pass
      ([D84](docs/architecture.md#decision-records)). Verified and
      audited since 2027-01-01. Left: the test, by neither Verus role
      and by somebody who has not read the specification functions
      (D77), and the mutants. Done when the test passes on the proved
      bodies and fails on bodies that answer a constant, and each
      surviving mutant is fixed or explained.

- [ ] See the system's wishes followed on real desktops
      ([D1220](docs/architecture.md#decision-records)). Tests hold what
      Kyubi does with each answer, and nobody has yet changed the
      settings of Windows 11, macOS, GNOME or KDE Plasma and watched an
      open window (2027-01-01). Done when less motion, less
      transparency, the text size, scroll bars and the font `system`
      were each seen to change on Windows 11, and on the others as
      machines can be had, with what was wrong fixed.

- [ ] The property test of the fonts a theme brings, component 173 (FT-1
      to FT-6;
      [verification.md §173](docs/verification.md#173-fonts-a-theme-brings),
      [D1006](docs/architecture.md#decision-records)). The component is
      verified since 2026-12-26. Left: the test that its row of
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      describes, in `kyubi-ui`, by neither Verus role and by somebody
      who has not read the specification functions (D77): every answer
      against every state of the cleaning, which font is meant for every
      combination, files of random sizes against a sum that cannot
      overflow, and random runs of yes, no and an answer taken back.
      Done when it fails on the stubs of the frozen spec and passes on
      the proved bodies.

- [ ] The property test of the redacted source, component 188 (RC-1 to
      RC-12;
      [verification.md §188](docs/verification.md#188-redacted-source),
      [D1120](docs/architecture.md#decision-records)), and its
      independent mutation pass
      ([D84](docs/architecture.md#decision-records)). RC-1 to RC-10 are
      specified and proved since 2026-12-26. RC-11, how a time is told
      from the event's own (`distance`), and RC-12, whether the real
      text stays (`text_stays`), are specified since that day and proved
      since 2026-12-27. Left: the test that the row "Redacted source" of
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      describes, by neither Verus role and by somebody who has not read
      the specification functions (D77), and the mutants that the ledger
      entries "Redacted source, not verified" and "Redacted source,
      times and the real text, not verified" plan. Done when the test
      fails on the stubs of the frozen specs and passes on the proved
      bodies, and each surviving mutant is fixed or explained.

- [ ] The independent check of the same file again, component 231 (SF-1
      to SF-4;
      [verification.md §231](docs/verification.md#231-the-same-file-again),
      [D1372](docs/architecture.md#decision-records)). *Problem:* the
      test over every combination and the ten mutants are by the author
      of the specification. *Intended outcome:* a test from D1372's
      words alone, by neither Verus role (D77), and a mutation pass by
      somebody else (D84). *Done when:* that test passes and fails on
      each of the eight conditions left out.

- [ ] The property test of strengthened colour schemes, component 172
      (HC-1 to HC-7;
      [verification.md §172](docs/verification.md#172-strengthened-colour-schemes),
      [D1003](docs/architecture.md#decision-records)), and its
      independent mutation pass
      ([D84](docs/architecture.md#decision-records)). The component is
      specified since 2026-12-26 and not proved yet. Left: the test that
      the row "Strengthened colour schemes" of
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      describes, by neither Verus role and by somebody who has not read
      the specification functions (D77), and the mutants that the ledger
      entry "Strengthened colour schemes, not verified" plans. Done when
      the test fails on the stub of the frozen specification and passes
      on the proved body, and each surviving mutant is fixed or
      explained.

- [ ] One layout edit for a panel that goes back to its dock
      ([D780](docs/architecture.md#decision-records)). The shell moves
      it with several of the layout's edits, so the undo stack gets
      several entries for one close. No action undoes a layout edit yet.
      Done when an action does and one undo takes such a close back.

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
      a group in the centre and in a dock (since D414 the theme and the
      place of the focus no longer count) (UC-12, UC-14;
      `the_frame_of_every_case` in `tests/core/identity_colours.rs`
      covers them, but its author had seen the specification);
      `row_mark` and `field_outlined` over every input (AP-7, AP-8),
      each list built through a `match` with no wildcard; and `can_jump`
      in `tests/layout/jumps.rs` against what a jump then does (LT-60).

- [ ] Message times, component 140 (TI-1 to TI-13;
      [verification.md §140](docs/verification.md#140-message-times),
      [D701](docs/architecture.md#decision-records)): which messages are
      marked as late, which have the date, and which rules between days
      are drawn. The spec was audited (D89) and is frozen again
      (2026-12-23), and the body, in linear passes, is verified
      ([the ledger](docs/verification-ledger.md), "Message times"). The
      times of arrival (TI-14 to TI-24, `kyubi-core::message_arrivals`,
      [D709](docs/architecture.md#decision-records)) are audited and
      verified since 2026-12-25. *Left:* the independent mutation pass
      ([D84](docs/architecture.md#decision-records)). Done when it has
      run with each survivor fixed or explained.

- [ ] The tests of message times (component 140;
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by somebody who has not read
      `kyubi-core::message_times`' specification functions (D77), in
      `kyubi-ui`, written from
      [D701](docs/architecture.md#decision-records). What they cover is
      in the row "Message times". One is of the shell alone: a time of
      arrival is given only for an event that continued a timeline this
      device held. That a late message always has a head, and a rule
      that is not drawn parts nobody, is tested since 2026-12-23
      (`heads_are_as_the_design_says` in `workspace/runs.rs`). The times
      of arrival (TI-14 to TI-24,
      [D709](docs/architecture.md#decision-records)) need theirs too,
      from D709 and without reading `kyubi-core::message_arrivals`'
      specification functions; the row says which. Done when the first
      fail on the frozen spec's stub and pass on the proved body, and
      the last passes on the shell that keeps the time of arrival.

- [ ] The property test of the numbers of the map's controls, component
      215 (MC-1 to MC-4;
      [verification.md §215](docs/verification.md#215-the-numbers-of-the-maps-controls),
      [D1293](docs/architecture.md#decision-records)). By neither Verus
      role (D77), from D1293 and the prose, against a model that lists
      the marks. Done when it is in `kyubi-ui` and passes.

- [ ] The property test of what of the network map is shown, component
      216 (MV-1 to MV-9;
      [verification.md §216](docs/verification.md#216-what-of-the-network-map-is-shown),
      [D1290, D1291, D1295, D1296](docs/architecture.md#decision-records)).
      By neither Verus role (D77), from the records and the prose:
      random small maps against a search that walks every path. Done
      when it is in `kyubi-ui` and passes.

- [ ] The theme editor's sliders use the shared slider. *Problem:* the
      network map's numbers have a slider of their own
      (`kyubi-ui::workspace::slider`, D1293), written so that others can
      use it; the theme editor draws its own. *Done when* there is one
      slider in `kyubi-ui`.

- [ ] **The test of which servers a link names** (component 221, VS-1 to
      VS-8), by neither Verus role (D77), since 2027-01-01. Outcome: a
      property test in `kyubi-matrix` over random rooms, written from
      [D1320](docs/architecture.md#decision-records) and the prose of
      [§221](docs/verification.md#221-which-servers-a-link-names). Done
      when it passes and a few wrong bodies of `choose` each fail it.
      The mutants planned in the ledger entry wait for the next
      independent pass (D84).

- [ ] The rooms a space lists, component 248 (CH-1 to CH-7;
      [verification.md §248](docs/verification.md#248-the-rooms-a-space-lists),
      [D1440](docs/architecture.md#decision-records)). Specified,
      audited (D89) and proved on 2027-01-02: `kyubi-core` verifies with
      it (ledger entry "The rooms a space lists, verified"). Left: the
      mutation pass (D84). Done when no mutant is left unexplained.

- [ ] Post-quantum sessions, components 240 and 241 (PQ-1 to PQ-13;
      [verification.md §240](docs/verification.md#240-the-post-quantum-upgrade-of-a-session),
      [D1420](docs/architecture.md#decision-records)). Specified and
      proved on 2027-01-02 (ledger entry "Post-quantum sessions,
      verified"). Left: an audit of the last repair of the
      specification, before the shell of step 2 of the plan calls it;
      the property test of *Property tests in the shell*; the mutation
      pass (D84). Done when all three are.

- [ ] Rooms left out of the key backup, component 251 (BK-1 to BK-10;
      [verification.md §251](docs/verification.md#251-which-room-keys-go-to-the-key-backup),
      [D1421](docs/architecture.md#decision-records)). Step 1 of
      [post-quantum sessions](docs/plans/post-quantum-sessions.md#steps-each-with-a-place-to-stop).
      *Outcome:* `security.encryption.backup_upload` keeps a room's keys
      on this device, room info says where they go, and removing an
      account warns of keys that are nowhere else. Built 2027-01-02: the
      setting, the filter in the account's store (D1415), the line, the
      warning, and the export and import of keys
      ([D1422](docs/architecture.md#decision-records)). Left: the
      property test of *Property tests in the shell*; the mutation pass
      (D84). Random orders of saved keys, settings, batches and resets
      are tested since 2027-01-02 against the SDK's store in memory.
      Done when such a test runs on the account's own store and uploads
      no key of a room that stays, and an export opens in Element.

- [ ] Keys that a space keeps out of the backup when the room leaves it.
      *Problem:* a room goes by the spaces it is in now
      ([D1421](docs/architecture.md#decision-records)). If somebody with
      the power for it takes the room out of the space whose setting
      keeps its keys on this device, or the user leaves that space, the
      keys go to the backup, and nobody is told. *Outcome:* before the
      keys of a room go that stayed until then by a space's setting, the
      user is asked, or the room keeps the value as its own.
      *Done when:* a test takes the room out of the space and no key
      goes up unasked.

- [ ] Person block, component 218 (PB-1 to PB-6;
      [verification.md §218](docs/verification.md#218-person-block),
      [D1301](docs/architecture.md#decision-records)). Specified on
      2027-01-01 with stub bodies, audited, and frozen again on
      2027-01-02, and proved the same day: `kyubi-core` verifies with it
      (ledger entry "Person block, verified"). Its exhaustive test is
      `kyubi-matrix`'s `tests/person_block_props.rs`. Left: the mutation
      pass (D84). Done when no mutant is left unexplained.

- [ ] Block a person for all accounts of the profile at once. *Problem:*
      the block of all devices of a person
      ([D1301](docs/architecture.md#decision-records)) is the view's
      account's alone, while that of one device can be set for every
      account that shares a room with them (D444). *Outcome:* the
      question has the same second answer, each account acting at a turn
      of its own where it has to ask its homeserver (D332). *Done when:*
      a view test with three accounts shows it for both acts.

- [ ] The mutation pass (D84) of device trust, component 217 (DV-1 to
      DV-8;
      [verification.md §217](docs/verification.md#217-device-trust),
      [D1300](docs/architecture.md#decision-records)). Specified,
      audited, proved and given its exhaustive test on 2027-01-01. Done
      when no mutant is left unexplained.

- [ ] The second looks at what a change names, component 236 (EL-1 to
      EL-10;
      [verification.md §236](docs/verification.md#236-what-a-change-names),
      [D1406 to D1408](docs/architecture.md#decision-records)),
      specified, audited and proved on 2027-01-02: the property test
      that the row of that name in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      describes, by neither Verus role and by somebody who has not read
      the specification functions of `kyubi-core::event_lines`
      ([D77](docs/architecture.md#decision-records)), and the mutants
      planned in its ledger entry
      ([D84](docs/architecture.md#decision-records)). Done when the test
      fails on the frozen spec's stub bodies and passes on the proved
      ones, and every mutant is rejected or explained.

- [ ] The tests of the limits of received media (component 197, BL-1 to
      BL-7, and with it PI-11, RF-18, TF-22, AM-12, DS-1 and DS-3;
      [D1202](docs/architecture.md#decision-records);
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and by an agent that has not read the
      specification functions of those components. *Problem:* the only
      reading of D1202's table is the specifier's. *Outcome:* the tests
      that the rows describe, with their expected values from D1202
      alone. *Done when* those of `MediaLimits::of` and `defaults` fail
      on the frozen stubs, all pass on the proved bodies, and the
      existing tests of components 82, 97, 124, 145 and 161 pass with
      the defaults and their expected values unchanged.

- [ ] The tests of packed drawings, of one account's places and of who
      asks about a person (DS-6, DS-14 and DS-15 of component 161, DC-19
      of component 153, PV-39 of component 111;
      [D1201, D1203, D1204](docs/architecture.md#decision-records);
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)),
      by neither Verus role and without reading the three components'
      specification functions. *Outcome:* `is_packed` and `is_drawing`
      over every first byte, every beginning of up to four of the bytes
      1F, 8B, 08, 3C, 20, EF, BB and BF, and each kind of fetch; in
      `kyubi-decoder` a packed drawing that unpacks to 16 MiB, to one
      byte more, to another packed one, and one that is cut off;
      `of_one_account` over 0 to 20 and the largest number; and
      `others_asked` over all 24 inputs, built through a `match` with no
      wildcard arm. *Done when* each fails on the frozen stubs and
      passes on the proved bodies, and `drawing_rules.rs` no longer says
      that only `<` begins a drawing.

- [ ] The independent mutation pass of the limits of received media,
      packed drawings, one account's places and who asks about a person
      (components 197, 82, 97, 124, 145, 161, 153 and 111;
      [D84](docs/architecture.md#decision-records)): the mutants planned
      in the ledger entry "The limits of received media as settings,
      packed drawings and who asks about a person, not verified".
      *Done when* each is rejected by Verus or explained.

## Testing and automation

- [ ] Names of functions in a report from a package. A report of a
      freeze or a panic (D1160) takes the functions' names from the
      build's symbols. The packages have none, so a report from one
      gives each program file and the offset in it. Outcome: whoever
      holds the release's symbols can turn such a report into names.
      *Done when:* each release keeps its symbols as a file beside the
      packages, and a command in `scripts/` prints a report's offsets as
      names, tried on a report from an installed package.

- [ ] A freeze in which the window waits for another thread. A report
      (D1160) shows the functions of the window's thread alone. If that
      thread waits for a lock or an answer, the report says where it
      waits and not for whom. Outcome: a report names the functions of
      every thread of kyubi's own. *Done when:* a test in which the
      window's thread waits for a lock finds the function that holds it
      in the report, on Windows and Linux.

- [ ] A quit that hangs leaves no report. The recorder stops with the
      window (`Recording::end`, D1160), so a process that stays after
      its window closed says nothing. Outcome: an end that takes more
      than five seconds gets a report as a freeze does. *Done when:*
      `kyubi-ctl` can block the end of a session and a report names the
      function.

- [ ] Two account tests that fail on a busy machine. *Problem:* seen on
      2026-12-25 ([docs/check-ledger.md](docs/check-ledger.md)).
      `actor_timelines::a_failed_invitation_keeps_its_reason` fails in
      about 1 of 40 runs, twelve at a time: an invitation that the
      homeserver was to refuse goes out.
      `quotes::a_key_that_comes_later_shows_the_text` failed once and
      passed the 35 runs after it: `Account::settle` takes 750 ms
      without an event for the end of the work. *Outcome:* the first
      test's cause is named, and if the actor sends one request more or
      fewer than it should, that is mended; the second waits for the
      text it expects. *Done when:* both pass 150 runs, twelve at a
      time.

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

- [ ] An error on the machine that waits keeps a landing's place. Of the
      script's ways to stop, `scripts/land_together.py` takes the
      request back for all but a conflict once D797 has landed. On
      2026-12-26 a full disk made a `git log` fail while a script
      waited, and its feature, which nothing was wrong with, went from
      9th to the end of a line of 54. Intended outcome: the request
      stays when a command fails on the machine (no space, no network),
      as when the script is killed, and goes only when the feature
      failed alone or the user withdraws it. Done when a test of
      `land_together.py` makes git fail while the script waits, finds
      the request on origin, and finds that the next landing of the
      branch has its place.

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
      the workspace walk's `pointer_rests` workaround removed (upstream
      wait `gpui-hover-style`). Done when the walk passes without the
      workaround.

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
      such as `security.key_pool.enabled`, undecryptable rows, paging
      keys, window and divider drags that span frames) while the shell's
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

- [ ] What the test layers still lack
  ([testing-and-automation.md](docs/testing-and-automation.md#assurance-layers-for-the-shell)):
  - the action-registry drift test over the feature-module crates'
    actions, which `kyubi-ui`'s tests do not link;
  - golden snapshots of the settings editor, the account manager, the
    space browser, a thread panel and the log, and of the keymap's
    schema once it is generated;
  - `kyubi-net`'s and `kyubi-tor`'s log-event lists as snapshots;
  - fuzz targets for the keymap's file, once it is loaded, in a file
    without GPUI.

  Done when each exists.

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
      reach the most recent side dock from the centre. Done when the Vim
      keys ([D560](docs/architecture.md#decision-records), which replace
      the `vim-like` preset) bind the four keys, both presets reach the
      action through the palette or a chord, a view test resizes a dock
      through them, and the drift test's exception for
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
  ([testing-and-automation.md](docs/testing-and-automation.md#end-to-end-matrix-tests)):
  what is left. The mock, real, gui, leak and tor tiers run from
  `just e2e`, and CI runs all but tor's. Left:
  - continuwuity as a second server (Q7, Q91);
  - at T0, the scenarios of verification, backup and recovery, MSC4268
    and the key pool;
  - a check that a pooled attempt sends nothing from the account that
    holds the key: a test that sees the ask answered "not held" and that
    account's recorded requests without `/room_keys/keys` and
    `m.room_key_request`; and the pool's quote and read-receipt steps;
  - the device-name steps of an OAuth login (Q12);
  - the T2 tier and the rest of T3.

  Done when `just e2e` runs on Windows and in Linux CI with those tiers.

- [ ] The network-leak harness beyond its in-process tier
      ([testing-and-automation.md](docs/testing-and-automation.md#11-the-network-leak-harness)):
      what is left. The OS-level tier runs on Linux and Windows as trial
      jobs, with canaries that must fail. Left: the refused `https` to
      `http` redirect under Tor and on Windows, where the harness's
      throwaway CA is not trusted without a test hook in `kyubi-net`;
      the `proxy` policy; the two whole-process runs (a build idling on
      a seeded data root, and one driven through every inventoried
      path), which need a seeded root with a `tor-external` account, a
      display and a D-Bus session inside the namespace; and the owner's
      word on when the trial jobs gate a landing. Done when each runs
      from `just leak-test` and `just e2e`.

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
      (upstream wait `verus-argument-file`) and the recipe drops the
      variable, or when a D-record accepts it.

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

- [ ] `gui::two_accounts_send_read_and_pool_keys_in_their_own_panels` fails
  now and then on Windows. It failed in 3 of the 25 landing runs
  completed from 2026-12-22 to 2026-12-23, and never on Linux in those.
  Two steps failed in the sightings of 2026-12-13 and 2026-12-14
  ([check-ledger.md](docs/check-ledger.md)):
  - "vault removed from team": the edit closed and the child still
    listed. Either account 2's own state lacked the child it had just
    added (`NotAChild`, no request), or the reload read a hierarchy that
    tuwunel v2.1.0 had cached across the removal;
  - the 15 s wait for `kyubi.panel.timeline.2.composer`, which the
    tree's listing taken right after held.

  The test now prints each poll's figures and the log outline's space
  events. Done when the cause is found and fixed, or the test has passed
  20 Windows runs in a row with the failures explained.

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

- [ ] Audit the keyring crates before a public release.
      *Read 2026-12-23:* `keyring-core` and its three store crates, at
      the locked versions, with nothing found against them
      ([review](docs/research/2026-12-23-keyring-crates-review.md)).
      *Left:* record it with `cargo vet certify` once the store of
      "Commit a cargo-vet store for both workspaces" exists, and
      re-certify each bump by `cargo vet diff`. *Done when* the four are
      certified.

- [ ] Put the AppImage in the menu by mouse. `--install` does it from a
      terminal ([D800](docs/architecture.md#decision-records)); someone
      who only clicks starts the file and finds no way to keep it.
      *Done when* a kyubi that runs from an AppImage and is not
      installed offers it once, as a named action with a palette entry,
      and the answer is kept.

- [ ] Try the keyring on a KDE desktop. KDE's Secret Service had a fault
      in its key exchange until 2026-03-20
      ([bug 514194](https://bugs.kde.org/show_bug.cgi?id=514194)), so on
      a distribution with an older Frameworks some starts of kyubi may
      find a keyring that fails (inferred,
      [review](docs/research/2026-12-23-keyring-crates-review.md)).
      *Done when* the packaged kyubi has kept a key in KDE's wallet over
      20 starts, with a fixed and an unfixed version, and what it says
      in the unfixed case tells the user what to do.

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
      (cargo-deny's default `unmaintained = "workspace"`). Three have
      left the lockfiles since (read 2026-12-23): `rustybuzz`, `instant`
      and `rustls-pemfile`. Left, each with its upstream wait:
      `ttf-parser` (GPUI; upstream wait `unmaintained-ttf-parser`),
      `zvariant`, `zvariant_derive` and `zbus_names` (zbus 5, through
      AccessKit; upstream wait `unmaintained-zvariant`), `chrono`
      (`nom-exif`, and matrix-sdk through `oauth2`; upstream wait
      `unmaintained-chrono`), `paste` (gpui-component, `lofty`, `rav1e`,
      arti; upstream wait `unmaintained-paste`) and `humantime` (arti;
      upstream wait `unmaintained-humantime`). *Intended outcome:* each
      tracked through its parent (an upstream issue, or a parent bump
      that drops it), and `deny.toml` set to `unmaintained = "all"` with
      a dated `ignore` entry per advisory
      ([Q363](docs/open-questions.md#for-the-user)). *Done when* each
      has a recorded route out and `just deny` passes with the setting.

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

- [ ] Leave the patched wiremock (D337). The tests use a copy in
      `crates/wiremock` whose drop cannot hang; it waits for a release
      that needs no copy (upstream wait `wiremock-drop`). Done when the
      copy and its `[patch.crates-io]` entry are gone and
      `mock_server::a_drop_needs_no_budget` passes with the release.

## Feature modules

- [ ] Commands that an account's actor waits for.
      *Found 2027-01-02 with B1860.* A command that waits for the
      homeserver inside the account's actor holds every later command of
      that account up until the answer comes, and some may be left.
      Outcome: a command that waits for a homeserver runs beside the
      others, as pages, joins and previews of a space do since
      [D1440](docs/architecture.md#decision-records), unless a later one
      relies on its result. Done when each `.await` of the actor's
      commands is read for this, what should move has, and a test like
      `a_slow_space_holds_no_other_command_up` holds it.

The module path is built (2026-12-03): `kyubi-feature-api` (trait, gate,
registries, flag macro, widget-kit trait), the freeze in
`crates/kyubi/src/features.rs`, server and room facts and services in
`kyubi-matrix`, and the gate's evaluation and wiring in
`kyubi-ui/src/features.rs`
([features-and-mscs.md](docs/features-and-mscs.md#the-featuremodule-trait)).
What is left:

- [ ] The setting that turns on a finished module which reaches a third
      party. Such a module is off until the user turns it on (D16) and
      is no experiment, so its key is `privacy.third_parties.<id>` and
      not `labs.<id>`
      ([D651, D1190](docs/architecture.md#decision-records)). The
      registry and the startup check know only `labs.<id>` as a module's
      flag, and no module needs the other yet; `kyubi-core` already pins
      `privacy.third_parties.calls`. Done when the first such module
      (calls, GIF search) is linked, its key is what the gate reads as
      its flag, and a test shows that it starts off.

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

- [ ] A timeline rebuilt for a new claim set keeps its place. Built: the
      panel's selection, reply target, confirmation, spoilers and scroll
      place follow their events to the new keys. Left: a feature
      module's send held for its confirmation (`PendingSend::Module`)
      keeps the old row inside the module's closure; and where the list
      stands when an event is missing from the rebuilt rows, which is
      the next item. Done when a module's held send follows its row,
      with a test.

- [ ] Where a timeline panel's list stands, and what it selects, after a
      batch that replaces its rows, for the verus-specifier (D15). After
      a rebuild the first batch is the room's last chunk, so a panel
      scrolled further back misses its event until later pages bring it.
      Today the shell puts the list back at the row with the old top key
      or leaves it at its end, and a selected event that has not arrived
      moves to a neighbour for good. Wanted: one core function over the
      keys held before, read through the actor's pairs, the rows after
      the batch, the top key and its offset, whether the list followed
      its tail, and the selected key. Done when it answers the place and
      the selection with meaningful `ensures`, and `timeline_list.rs`
      calls it.

- [ ] The rest of the module UI. The Labs view, its settings group, the
      source panel and the fallback's sanitized text are built and
      tested. Left: the fallback draws the sanitizer's text without its
      formatting or links; a thread panel reveals no spoiler; and a row
      the fallback stands in for after a failed parse offers no reveal.
      Done when each has its view test or is recorded as declined.

- [ ] Which rows take `timeline::ToggleSpoilers`. The rule is proved
      (`kyubi_core::renderer`'s `spoiler_text` and `toggle_taken`, RN-14
      and RN-15) and the shell still decides it itself
      (`Workspace::find_spoilers`), as it does for
      `timeline::ToggleDetails` (`find_details`), which needs a core
      function beside it. The call builds in the readings of
      [Q326](docs/open-questions.md#for-the-user). Done when the shell
      asks the core for both, and a view test checks a refused and an
      accepted row of each kind.

- [ ] Module key contexts and key groups in the startup check. The rule
      is proved (`kyubi_core::registry`'s `check_contexts` and
      `contexts_outcome`, RG-13 to RG-16) and nothing calls it. Left: a
      list in code of the core's key contexts, with a test that it holds
      what the views set; the call; and a test by neither Verus role
      (D77). The call builds in the readings of
      [Q327](docs/open-questions.md#for-the-user). Done when the startup
      check calls it and a test with a module that declares each case
      passes.

- [ ] Three choices M6 task 12A left in the shell (D15). Each rule is
      proved and the shell still decides it itself: which module actions
      a space browser installs (`gate::browser_installs`, GT-16,
      [Q323](docs/open-questions.md#for-the-user)), what a source panel
      shows (`renderer::source_shown`, RN-13, Q324), and what a fallback
      row's formatted text is (`renderer::formatted_text`, RN-12, Q325),
      for which `FallbackText` must carry the representation's kind.
      Each call builds in its question's readings. Done when the shell
      calls all three and each has a test by neither Verus role (D77).

- [ ] Spaces: the rest of the module
      ([Spaces](docs/features-and-mscs.md#spaces)). Left: whether
      removing a child also clears its `m.space.parent`
      ([Q146](docs/open-questions.md#for-the-user)); and a way from the
      browser to the settings editor at the (account, space) scope. Done
      when the first is answered and followed, and the second is built
      or recorded as declined.

- [ ] Threads: the rest of the module
  ([Threads](docs/features-and-mscs.md#threads)). Left:
  - the cause of one lost `n`: on 2026-12-14 (`gui-windows`, run
    49192090054) the next-unread move left the second thread focused for
    a minute while the first showed unread. The step now names the
    notice and the thread events since the press;
  - the rest of the independent test of a waiting move (TH-14 to TH-17,
    `tests/core/unread_wait.rs`), now that the readings of Q320 hold
    ([D381](docs/architecture.md#decision-records)): a press while a
    move waits, one between the first page's threads and its end, a list
    whose last page failed, which drop a look answers where several
    apply, and a draft typed before the page ended;
  - a live check that the receipt goes out when the user scrolls back to
    the end;
  - a changed module set reaches only the timelines opened after it, and
    a threading setting changed at the account's own scope waits for the
    next start, since the account's client must be built again;
  - the owner's word on three readings of replies in a thread whose root
    was read with another account's key: a root that is not loaded
    counts as undecryptable, one confirmation covers every reply of a
    thread opened from its row, and one reply where it was opened
    another way.

  Done when each is built with its test, answered, or recorded as not
  planned.

- [ ] An event that is not loaded opens in a new panel
  ([D68](docs/architecture.md#decision-records)): what is left of the
  event panel.
  - Rows newer than the context brought are never asked for. The rule is
    proved (`kyubi_core::timeline_list::NewerWatch`, TL-20 to TL-22 and
    TL-25). Wanted: a `FocusCommand` over `Timeline::paginate_forwards`,
    a `NewerWatch` beside each panel's `PageWatch`, and the egress
    inventory's note.
  - Whether opening an event asks the actor again is decided in the
    shell (`open_focused`). The rule is proved (`open_event`, TL-23 and
    TL-24); the shell is to ask it.
  - The cases the independent tests in `kyubi-matrix`'s
    `tests/event_panel.rs` left out wait on
    [Q321](docs/open-questions.md#for-the-user), whose readings both
    calls build in.

  Done when both calls are made and tested.

- [ ] Pinned events: the rest of the module
      ([Pinned events](docs/features-and-mscs.md#pinned-events)). Left:
      the window keeps a closed timeline's rows until the room is opened
      again. Done when closing a room's last timeline frees them, with a
      test, or that is recorded as not planned.

- [ ] The members view
  ([ui-and-keyboard.md, Views](docs/ui-and-keyboard.md#views)): what is
  left.
  - The account's own member is offered a chat with itself: a decision
    for the core (D15), whose input is whether the member is the
    account.
  - `reporting::ReportUser` opens its dialog even while the question
    about a chat waits.
  - The owner's word on the order of members
    ([Q178](docs/open-questions.md#for-the-user)), how the memberships
    share the view ([Q206](docs/open-questions.md#for-the-user)), and
    user IDs in it ([Q207](docs/open-questions.md#for-the-user)).

  Done when each is built or answered.

- [ ] The members view's selection when its list changes. The rule is
      proved and tested (`kyubi_core::members::selection_after`, MB-8),
      and the settings editor asks it; the members view still searches
      for the key itself. Done when the members view asks
      `selection_after` for every list it is about to draw and before
      every step.

- [ ] The polls module, what is left
  ([features-and-mscs.md, MSC3381](docs/features-and-mscs.md)):
  - a vote whose cancellation the actor missed (its send queue lagged)
    leaves a note, and a later vote can start from it. Which rule holds
    waits on [Q319](docs/open-questions.md#for-the-user); then the
    verus-specifier writes it and an actor test shows the note gone;
  - `/poll` is refused in a thread panel, and `polls::Create` there
    starts the poll in the room. Whether a thread should start one in
    itself is the owner's to say.

  Done when both are settled and built.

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
      `network.connections.ipv4_only` applies only to accounts added
      after the next start, because the binary reads it once for the
      account manager; and the leak harness has no `direct` run with it
      on. Done when a settings write rebuilds the `direct` accounts'
      clients and `just leak-test` covers the IPv4 binding.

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
      the window, with a tab for each account of its profile since
      2026-12-23 (D660), editing the application, profile and account
      files through `Settings::write`, with a scrolling list under
      section headings, search with `@modified`, `@tag:`, `@scope:`,
      `@id:` and `@feature:`, and a checkbox, drop-down list or text
      field by the value's type
      ([ui-and-keyboard.md](docs/ui-and-keyboard.md#settingseditor)),
      and since 2026-12-26 a list for a map of choices (D1032). Left,
      from [configuration.md](docs/configuration.md#the-settings-ui):
      the filters `@stored:`, `@managed` and `@deprecated`; an editor
      for the entries of the other maps in place of JSON; the row menu
      ("Use for all profiles" (D145), copy ID, copy as JSONC, YAML or
      TOML, open in file); condition-block targets and the user's lock
      file; fan-out to all accounts in a room; the confirmation before
      moving a security-ordered setting toward its unsafe end; hiding
      deprecated settings; the settings text view and the Problems
      panel; and writes off the UI thread. Done when each is built or
      dropped from configuration.md.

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
      `network.tor.required` is on. It is told of `default`, the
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

- [ ] A lint for settings read in too broad a place (B98,
      [bug-ledger.md](docs/bug-ledger.md)). A setting whose max scope is
      `room` can be read for `Place::Account` alone, and a room's own
      value is then ignored without a word. Wanted: a check, in the
      registry's tests or `just lint`, that each such read outside the
      account actors is on a list with its reason. Done when removing an
      entry of the list fails the check. That every registered setting
      is read by something at all (B1180) has its test since 2027-01-02:
      `readers.rs` in `kyubi-settings`. It lists the one that nothing
      reads, `privacy.clipboard.mark_messages`, which has an item of its
      own.

- [ ] The settings store over the core's layer model. Built (M3,
      2026-12-01): `kyubi_settings::store::Settings` reads every scope
      file with the core's `permits`, builds a context's layers for
      `LayerStack::new`, answers `get`, `inspect` and typed groups, and
      writes through `Settings::write`, confirmed against
      `expected_after` (SR-20) with an atomic rename
      ([configuration.md](docs/configuration.md#as-built-in-kyubi-settings);
      evidence in `crates/kyubi-settings/tests/`: `resolve.rs` with
      configuration.md's worked examples 1 to 6, `write.rs`,
      `convert.rs`). Built 2026-12-23: files edited outside kyubi are
      read again as they are saved
      ([D533](docs/architecture.md#decision-records), `tests/look.rs`).
      Left: built-in profiles and conditional defaults; and the actors'
      use of the store (the GUI's began 2026-12-01: the settings editor
      and account markers). Done when each is built or dropped from
      configuration.md.

- [ ] `kyubi config`: the parts left after the first subcommands. Built
      (M3, 2026-12-01): `check`, `path`, `defaults`, `schema` and
      `get <key> [--explain] [--profile <name>]`
      ([configuration.md](docs/configuration.md#where-diagnostics-appear));
      since 2026-12-23 `defaults --format`, `convert`, and the keymap
      file in `check`, `path` and `schema`. Left: miette rendering of
      `check`; `get` for an account, room or space context, which needs
      the account registry without opening the keyring; and the machine
      policy directory, whose locations are only proposed, so `kyubi`
      passes none to the store yet. Done when each is built or dropped
      from configuration.md.

- [ ] Settings registry and schemas: the parts left after the first
      registry. Built (M3, 2026-12-01): `#[derive(Setting)]` and
      `#[derive(SafeOrder)]` in `kyubi-settings-macros`, the inventory
      registry and the keys in `crates/kyubi-settings/src/groups.rs`,
      and `kyubi config schema`, which writes the four scope schemas
      from the core's `permits` answer, only those whose text changed
      (`kyubi_settings::schema::write_schemas`); since 2026-12-23 the
      keymap's schema and the write at every start, checked with Tombi.
      Left: the theme schema, conditional defaults, runtime enums
      (`replace_subschema`), and the registry test that inline code
      spans in descriptions name registered keys. Done when each is
      built.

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
      `security.encryption.send_to` as a setting
      ([D135](docs/architecture.md#decision-records),
      [accounts-and-crypto.md, Shields](docs/accounts-and-crypto.md#shields)).
      Built 2026-12-21: `security.encryption.receive_from` defaults to
      `any-device`; `security.encryption.send_to` is registered
      (account, `tighten-only`, `verified-devices` ⊑
      `cross-signed-devices` ⊑ `all-devices`) and reaches
      `with_room_key_recipient_strategy` through `ClientSpec::send_to`,
      `ClientSettings::send_to` and `Manager::with_send_to`; a row head
      draws the SDK's red or grey shield before the time (`kyubi-ui`
      `workspace/trust_mark.rs`), with its words in a tooltip, a
      `Status` node and the row's label. Tests, passed in on-ci runs
      50784207447 and 50785379005 (2026-12-21): the registry and
      resolver tests and schema snapshots of `kyubi-settings`,
      `send_to_maps_to_its_recipient_strategy`,
      `the_restore_resolves_receive_from_in_each_accounts_own_context`
      (now with `send_to`), and the view test
      `a_shield_stands_before_the_time_of_a_row_that_has_one`. An
      undecryptable row says why (`rows::Utd` from `UtdCause`, or the
      key pool's own read for a refusal), tested by
      `an_undecryptable_row_says_why`. Left: the shield in the
      automation snapshot's row (a protocol bump);
      `security.encryption.strict_shields` registered and read with
      `get_shield(true)`; a T1a test in which a peer without
      cross-signing sends to kyubi and the row arrives decrypted with
      the `unsigned device` shield, and one in which each
      `security.encryption.send_to` value decides who gets the room key
      (the built client's strategy cannot be read back, matrix-sdk
      0.20.0 `base_client()` is `pub(crate)`), and a pooled pair on the
      default `any-device` (every pool test attaches with
      `cross-signed-or-legacy`); an account added while kyubi runs is
      built with `security.encryption.send_to` and
      `security.encryption.receive_from` as resolved at start, not after
      a settings write since (`Manager::with_send_to`, as
      `with_receive_from` since 2026-12-12); and the shield beside the
      text of a red-shielded message where kyubi shows it without its
      row: a desktop notification, a reply preview, the pinned-events
      list and a thread summary (shell review of D135, 2026-12-21).

- [ ] A changed `security.encryption.receive_from` or
      `security.encryption.send_to` restarts the account's actor
      ([matrix-sdk.md, Building a Client](docs/implementation/matrix-sdk.md#building-a-client)).
      The settings are registered and read when an account starts
      (2026-12-12; `security.encryption.send_to` 2026-12-21), so a
      change made while the account runs applies only at its next start,
      which the settings editor says beside them and
      `security.encryption.backup_download` since 2026-12-23. What made
      it more than a stop and a start is built since 2026-12-23 for a
      changed connection (D541): `Manager::restart` hands the key table
      on, and the window's `take_over` has the account's open tabs ask
      again. Left: the core's `may_restart` allows a restart for a
      connection or a new circuit alone, so a changed setting needs a
      reason of its own there, and `Manager` has to read both settings
      again at a restart. Done when a settings write that changes an
      account's resolved value restarts that account's actor with the
      new value (and no other account's), and a test shows the pool's
      record of the value change with it.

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
      [Q251](docs/open-questions.md#for-the-user). Left: the space browser's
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
  - for the shell: the setting `security.encryption.cross_verify`; the
    action and its dialog, with the second confirmation for a pair with
    a Tor account; the key query taking the `CrossQueryPermit` and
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
      `own_accounts::a_request_between_two_accounts_of_the_user_is_refused`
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
      fixes #7490 and #5007 (upstream wait `sdk-late-verification`), or
      kyubi narrows the loss, and a T1a test has a peer ask in a room
      where it has not written before and kyubi is still shown the
      request. *2026-12-23:* kyubi narrows the loss: when a key opens a
      request that is already there, the room is read again from it on
      ([D395](docs/architecture.md#decision-records)); the T1a test
      `e2ee::a_request_that_comes_before_its_key_is_shown` holds the key
      back and expects the request. *Left:* a request that decrypts in
      time but comes from a device kyubi does not know yet, for which no
      key follows; a test that refuses a reading once and expects the
      next one (B453).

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
      T1a tests first give the two accounts a shared encrypted room
      (upstream wait `sdk-history-bundle`). Left: ask upstream, or
      design an invitee-side fetch. Done when Q123 is answered and a T1a
      test invites with no shared room.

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

- [ ] Post-quantum cryptography beyond the homeserver connection
      ([D720](docs/architecture.md#decision-records)). *Problem:*
      connections prefer X25519MLKEM768 since 2026-12-23, and the rest
      does not. (a) Matrix's end-to-end encryption agrees on keys with
      X25519; the spec's survey is
      [matrix-spec#2491](https://github.com/matrix-org/matrix-spec/issues/2491)
      and Olm's part
      [matrix-spec#2492](https://github.com/matrix-org/matrix-spec/issues/2492)
      (both opened 2026-12-04; upstream wait `matrix-post-quantum`).
      Kyubi follows matrix-sdk there, and builds sessions between its
      own devices meanwhile (next item). (b) `tor/` keeps rustls
      0.23.46: it prefers the hybrid already, but a newer one sends a
      P-384 share instead of an X25519 one, which changes how the helper
      looks to relays and to whoever watches the line, so it moves with
      arti (upstream wait `arti-rustls`). (c) *Proposal:* a third value
      of `network.connections.key_exchange` that refuses a server
      without the hybrid. Done when each has its decision, (a) with a
      matrix-sdk release that has it, (b) with an arti release that
      takes a newer rustls, and (c) only with a message that says why
      the server was refused: today a failed handshake looks like a
      server out of reach.

- [ ] Post-quantum sessions between Kyubi devices
      ([D1420](docs/architecture.md#decision-records),
      [plan](docs/plans/post-quantum-sessions.md),
      [protocol](docs/plans/post-quantum-sessions-protocol.md)).
      *Problem:* room keys reach other devices and the server's backup
      under Curve25519 alone, so recorded ones open if it breaks.
      *Intended outcome:* two Kyubi devices mix an ML-KEM secret into
      their session, the SDK never goes back to another for them, and
      the interface claims it only where the core allows. Done so far:
      the formal model, the exact exchange, and the rules of components
      240 and 241, specified and proved (2027-01-02). *Left, in order:*
      reading vodozemac's issue 477; rooms left out of the key backup;
      own devices; a look at Matrix's own; direct chats; rooms. *Done*
      when the owner stops it at a step or the last one is built. On by
      default is no part of it.

- [ ] A second check on encryption trust
      ([plan](docs/plans/trust-check.md), D1414 to D1417; Q1605 and
      Q1606). *Problem:* who is verified and who gets a room key is
      matrix-sdk-crypto's word alone, and four flaws in that were fixed
      on 2026-12-17. *Intended outcome:* the core decides it again from
      keys and signatures, and where the two differ nothing is trusted
      or sent. Steps 1 to 3 are approved (Q1604). Step 1 is built
      (2027-01-02): components 238 and 239 and KV-26 are proved, every
      disagreement is in the log as `account.trust_differs`, and the
      confirm button holds for the emoji that were shown. Nothing else
      is held back yet. Owed: steps 2 and 3, Q1605 before step 2. Done
      when they are built and the old behaviour of each flaw that the
      plan says is caught fails a test.

- [ ] Encryption under random input
      ([plan](docs/plans/trust-check.md#fuzzing-and-libolm)). *Problem:*
      no fuzz target or property test of Kyubi's reaches the encryption.
      *Built (2027-01-02):* (a) a property test that plays a hostile
      homeserver against an `OlmMachine` (`kyubi-matrix`,
      `account/trust/hostile_tests.rs`): false identities and devices,
      old and mixed answers about keys, verification messages held back,
      repeated, reordered and under other senders. It knows who made
      each key, and judges Kyubi's answers and matrix-sdk's by that.
      *Owed:* in (a) secrets and key backups, comparisons that the
      homeserver begins again under the same number, and the order in
      which the SDK's own tasks run; (b) a fuzz target for vodozemac's
      readers of keys and messages. Not proposed: a comparison with
      libolm. Done when both run in CI.

- [ ] Build with the curve code that is proved
      ([research](docs/research/2027-01-02-verified-and-post-quantum-crypto.md#the-curve-most-of-the-proved-code-already-runs)).
      *Proposal.* *Problem:* curve25519-dalek 5.1.0 has Lean proofs of
      its `serial` code. On x86-64 key agreement and signing run it
      already, but checking a signature runs AVX2 code without proofs.
      *Intended outcome:* `--cfg curve25519_dalek_backend="serial"` in
      every build of both workspaces, beside the flags that
      `scripts/release_build.py` and `ci-macos.yml` pass. Measured on
      2027-01-02: a check takes 33.2 µs instead of 31.1. *Done* when a
      test fails in a build without the flag.

- [ ] Other protocols as apps inside the window, IRC first
      ([plan](docs/plans/protocol-apps.md),
      [research](docs/research/2026-12-26-other-protocols.md), D1140 and
      D1141, proposed; Q1320 to Q1327). *Problem:* people who use Matrix
      for some projects need a second program for those on IRC, and the
      window's shell can't hold another protocol, since 144 of the 221
      source files of `kyubi-ui` name the Matrix crate.
      *Intended outcome:* the shell knows no protocol, Matrix is its
      first app and IRC its second. Not before the first release. The
      first step (neutral identifiers) is useful by itself; the second
      (one IRC channel in one panel) decides whether the rest is worth
      it. *Done* when step 5 of the plan is, or when Q1320 is answered
      with no.

- [ ] Let databases from before matrix-sdk 0.21 shrink
      ([D1171](docs/architecture.md#decision-records)). *Problem:* such
      a file keeps its largest size for good, and the SDK's own
      conversion can lose it. *Intended outcome:* `kyubi-sqlite` writes
      it once more with `auto_vacuum = INCREMENTAL` through the same
      steps as the move into encrypted databases (D630): the directory
      locked, the copy read whole and compared, and the original
      replaced with the core's `ReplacePermit`. The caches of events and
      media first, since they grow and can be fetched again. *Done* when
      a database 0.20.1 wrote shrinks after a deletion and keeps its
      rows, and a stop at each step leaves one that opens.

- [ ] Tell matrix-rust-sdk of two faults in 0.21.0 (both found
      2027-01-01; the owner sends reports). (a) Its HTTP/2 pings wait 5
      s for an answer, which cuts an upload on a line slower than about
      200 kB a second, and the sync with it
      ([D1170](docs/architecture.md#decision-records); `kyubi-net`'s
      `a_slow_upload_is_not_cut` shows it). (b) Two conversions of one
      database at once can put an empty file in its place
      ([D1171](docs/architecture.md#decision-records); read in
      `src/vacuum.rs`, not seen). *Done* when both are reported, or the
      owner has said no.

- [ ] Log in with a code on another device (Q64,
      [D1172](docs/architecture.md#decision-records)). *Problem:* a
      login through the browser happens on this computer, or its address
      has to be copied there and back; Tor Browser on another device
      can't be used. *Intended outcome:* kyubi shows an address and a
      short code, the user types the code in any browser, and the login
      goes on by itself, through `OAuth::login_with_device_code` of
      matrix-sdk 0.21. It adds the grant type `device_code` to what
      kyubi registers as an OAuth client, so the metadata is either the
      same in every login or says which way was taken
      ([D23](docs/architecture.md#decision-records)): decide that first.
      *Done* when it works against a test server over each network
      policy, can be stopped, has a time limit of its own as the other
      OAuth calls have, and its requests are in the inventory of
      [privacy-and-security.md](docs/privacy-and-security.md).

- [ ] Setting up recovery can wait forever (B729, found 2026-12-26).
      *Problem:* matrix-sdk-crypto takes two locks in one order when it
      signs a key backup and in the other when it collects what to send,
      in 0.20.1 and in 0.21.0 (both read 2026-12-26; upstream wait
      `sdk-backup-locks`). Beside a sync, `set_up_recovery`
      (`account/identity_reset.rs`) can then wait for good, and the
      account uploads no keys meanwhile. *Intended:* each step that
      makes a backup has a time limit. Dropping the call frees its lock,
      so the account goes on, and the step is tried again or says that
      it failed; a backup the server has made by then is what the core's
      `BackupInTheWay` is for. *Done:* a test that holds such a call up
      sees the step end and the account upload keys after it.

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

- [ ] SVG avatars that take the theme's colours
      ([plan](docs/plans/svg-avatars.md),
      [mockup](docs/design/mockups/workspace-svg-avatars-dark.png),
      [Q1200](docs/open-questions.md#for-the-user)). *Problem:* a room's
      avatar has fixed colours and blurs when small. Sable draws SVG
      avatars, but only from the normal avatar, which other clients then
      cannot show. *Intended outcome:* `m.room.avatar` may name an SVG
      beside the normal picture and say whether clients may recolour it.
      Kyubi draws it in the decoding process
      ([D850](docs/architecture.md#decision-records)), fills it with the
      room's identity colour, and falls back to the normal avatar.
      *Done when:* Q1200 is answered with a record; the rule for which
      picture is shown is verified; SVG avatars are drawn and filled,
      with a test of hostile files on Linux and Windows; and a room's
      SVG and PNG can be set together. Setting one waits until the
      Matrix proposal has a number.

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

- [ ] A saved file, a room's images and a message to several rooms begin
      their background tasks by hand
      ([plan](docs/plans/tasks-system.md), step 5). *Problem:* each says
      by itself that its task is over, so a way out that forgets it
      leaves the task on the list for ever. *Intended outcome:* they run
      through `Workspace::run_job`, whose task ends with its code.
      *Done when:* `begin_task` is called for work that Tasks only
      watches or follows, and nowhere else.

- [ ] A save of the layout waits for every account
      (`Workspace::save_layout`,
      `crates/kyubi-ui/src/workspace/session.rs`). It asks each account
      for the names of the rooms that the file lacks and writes once all
      have answered. One that does not answer, such as one whose Tor
      bridge is not up, holds the save up until the quit, which takes
      the names at hand; after a crash the changes since are lost. The
      background tasks had the same fault ([B1071](docs/bug-ledger.md)).
      *Done when:* an account that leaves the question open holds up
      nothing of the others, with a test.

- [ ] The navigator's room tree: the owner's readings and one decision
      ([verification.md, 41](docs/verification.md#41-room-tree),
      [D38](docs/architecture.md#decision-records)). `kyubi-core`'s
      `room_tree` is proved, and since 2026-12-16 the navigator draws
      its tree, its reveal and its accounts' marks from it. *Left:*

      - [Q341](docs/open-questions.md#for-the-user): four readings the
        navigator now follows, for the owner to confirm;
      - which of several rows of one room a reveal selects is the core's
        since 2026-12-25 (`kyubi_core::navigator::row_of`, NV-8): the
        nearest to the selection, proposed in D453, for the owner to
        confirm.

      *Done when:* Q341 is answered or its readings confirmed.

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
      (`space n s`) with optional `navigator.sync = "follow_focus"`
      (built 2026-12-25 as `interface.navigator.follow_open_room`,
      D453), and keep named layout perspectives keyboard/palette-driven
      by default (titlebar pills opt-in). *Done when:* G2 mockup details
      (account overflow, rail expand toggle, preview promotion on
      draft/receipt focus) are confirmed (updating D38 and
      `ui-and-keyboard.md`), `kyubi-core::layout` adds and verifies the
      new targeting, empty-split, preview, reveal and presence helpers,
      and the updated navigator passes view tests and live `kyubi-ctl`
      split workflows. *Built (2026-12-16,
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
      upstream (upstream wait `matrix-threads-in-sync` and upstream wait
      `matrix-thread-names`). *Done when:* the D53 revision is recorded,
      updated `thread_rules`/`notify` proofs pass, unopened-room
      sliding-sync delivery is measured against Tuwunel and Synapse, and
      sidebar threads, standalone thread panels and `ThreadInbox` pass
      view and `kyubi-ctl` tests.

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

- [ ] Themes ([plan](docs/plans/runtime-theming.md),
      [D880 to D889, D1000 to D1009, D1133](docs/architecture.md#decision-records)).
      *Problem:* Kyubi has one look, its four colour schemes are
      constants, and corners, spacing and fonts are too.
      *Intended outcome:* theme directories with colours, shape, fonts,
      icons and a window material, the user's own values over them,
      parts of several themes combined, a theme editor, and the bundled
      themes the plan lists. *Done when:* the five steps of the plan
      have landed: colours; shape, fonts and icons; the editor;
      see-through windows, accent colour, grain and images; the
      remaining themes and high-contrast schemes made from the others.
      *Built 2026-12-25:* the first step, colours: theme folders, the
      schema, the user's own colours, `appearance.colours.theme`, the
      palette's entries, and Catppuccin, Gruvbox, Nord and Solarized.
      Left of it: `kyubi config check` reads the user's themes too; and
      names in a user's high-contrast scheme fall back to `text` where
      its identity colours have less than 7:1. *Built 2026-12-26:*
      shape, icons and fonts by name (D886 to D888). Left of the second
      step: font files that a theme brings, once the locked-down process
      (D850) is there to clean them. *Built 2026-12-26:* the theme
      editor (D889). Left of the third step: `.shows(..)` on more of
      what is drawn, so that pointing finds every colour (links in
      messages, names of buttons, the focus ring). *Built 2026-12-26:*
      see-through bars and navigator, the system's accent colour and
      grain (D1000 to D1002). *Built 2026-12-26:* the other thirteen
      themes, and high-contrast schemes made from ordinary ones (D1003);
      a theme's own pictures and fonts (D1004 to D1006); and what was
      fixed as defaults, with cards for panels and messages (D1008).
      *Built 2026-12-27:* see-through menus and no outlines (D1133).
      Left over from the mockup of Iron 98: the focused panel's header
      in the accent colour, a second step in the raised edge, and a
      button that moves by a pixel when pressed. Also left: the height
      of the inbox's rows, which is a constant, and the dot on the first
      account's picture, which a panel's corner covers in part when it
      is about as round as it can be.

- [ ] Exploratory: sandboxed plugin / extension system ("maybe")
      ([plan](docs/plans/plugin-system.md),
      [research](docs/research/2026-12-29-latex-math-and-merman-plugin.md),
      [D5, D6, D10, D11, D15, D16, D20, D23, D37, D134, D850, D930](docs/architecture.md#decision-records)).
      *Problem:* decide whether and how third-party runtime extensions
      could work in a pure-Rust, privacy-first, Tor-capable E2EE client
      without breaking transport isolation, OS hardening (ACG / no-
      `PROT_EXEC`), or leaking keys/messages. *Intended outcome:*
      **defer until after the first release** and exhaust declarative
      options first (themes, keymaps, layouts, slash-command templates,
      room filters, compiled-in `FeatureModule` crates). Native dynamic
      libraries (`abi_stable`, `stabby`) are rejected because they
      share process memory and OS sockets. If runtime plugins are later
      chosen, run **no-JIT WASM by default** (`wasmi 2.0` or
      `wasmtime 52.0` Pulley, the latter requiring `Apache-2.0 WITH
      LLVM-exception` in `deny.toml` and allowing an optional separate
      non-ACG worker if per-plugin JIT is ever opted in) inside a
      lazy-spawned, network-denied, dynamic-code-denied worker process
      **per `(plugin, active profile)`** (D134), returning bounded
      declarative `WidgetNode` ASTs or SVG routed through `kyubi-decoder`
      (D850, D930), gated by verified default-deny per-account/room
      capabilities, hash pinning, `--no-plugins` safe mode and explicit
      taint warnings whenever `read.room_messages` meets any egress
      capability. *Done when:* the user either records a decision not
      to support runtime plugins, or approves 3–5 motivating use cases
      (starting with [merman-plugin.md](docs/plans/merman-plugin.md))
      and kicks off the Stage 1 `wasmi 2.0`-vs-`wasmtime` Pulley spike.

- [ ] Exploratory: LaTeX math (`data-mx-maths`, Matrix v1.11 / MSC2191)
      and on-demand `svg` code-block preview
      ([plan](docs/plans/latex-math.md),
      [research](docs/research/2026-12-29-latex-math-and-merman-plugin.md),
      [D15, D21, D23, D25, D27, D180, D200, D207, D841, D842, D850, D930](docs/architecture.md#decision-records)).
      *Problem:* Matrix v1.11 standardizes inline `<span data-mx-maths>`
      and block `<div data-mx-maths>`, which Kyubi's sanitizer currently
      drops, and users have no way to render or send LaTeX math safely
      without bundling a TeX compiler or JS runtime; ` ```svg ` code
      blocks can also preview on demand via D930's existing
      `kyubi-decoder` `resvg` worker at zero extra dependency cost.
      *Intended outcome:* run a Linux CI size/fuzz/licence spike on
      pure-Rust math engines (`RaTeX 0.1.16` with `mhchem` off as
      primary candidate; `latex-rust 4.0.2` blocked on D21/D27 while
      `dvipsnames.tsv` carries `LPPL-1.3c`), extend
      `kyubi_core::rich_text::sanitize` with formula caps and spoiler
      precedence, render math inside confined `kyubi-decoder` returning
      RGBA pixels + baseline metrics, wire atomic whole-formula
      selection in `text_select.rs`, add `$...$`/`$$...$$` composer
      sending with `code` or two-tier HTML approximation fallback, and
      add click-to-preview on ` ```svg ` code blocks. *Done when:* the
      Step 0 fuzz/size/licence spike is recorded in `docs/research/`,
      open design choices are promoted to a `D`-record, and Steps 1–3
      land and pass CI.

- [ ] Exploratory: Mermaid diagrams (`merman`) as a WASM plugin
      ([plan](docs/plans/merman-plugin.md),
      [research](docs/research/2026-12-29-latex-math-and-merman-plugin.md),
      [plugin-system.md](docs/plans/plugin-system.md),
      [D25, D134, D200, D842, D850, D930](docs/architecture.md#decision-records)).
      *Problem:* D930 keeps Mermaid out of core Kyubi because `merman`
      adds 27–41 MB and ~1M lines of weekly-churning single-author code,
      leaving users who want ` ```mermaid ` diagrams with raw source
      code. *Intended outcome:* once `plugin-system.md` Stages 1–2
      exist, package `merman` (`MIT OR Apache-2.0` default features, no
      ELK, no `merman-resvg`) as an opt-in no-JIT WASM plugin under
      `ui.render_code_block("mermaid")` emitting SVG into Kyubi's
      existing `kyubi-decoder` `resvg` worker (D930), with a per-block
      Diagram/Code toggle and atomic source-copy selection. *Done when:*
      `plugin-system.md` Stages 1–2 land, `kyubi-plugin-merman` is built
      and benchmarked under `wasmi 2.0` / `wasmtime` Pulley, and 50,000
      fuzzed inputs pass the WASM -> `kyubi-decoder` pipeline without UI
      freezes or leaks.

- [ ] The proof of `clear_hidden` (component 96, WR-1 and WR-2) that a
      random seed stops
      ([verification-ledger.md](docs/verification-ledger.md),
      "Attachment decisions (the ways of naming a file), verified").
      *Problem:* under seed 7 its loop ran out of its resource limit at
      31 million units, and under seven other seeds it took 1.6 to 3.1
      million, so a new Verus release or an unrelated change can stop
      the gate there. *Done when:* it verifies under the seeds 0 to 7
      with less than 10 million units each, and the ledger says so.

- [ ] The property test of the ways of naming a file (AT-42 to AT-46,
      and AT-2, AT-4 and AT-7 with them;
      [verification.md §17](docs/verification.md#17-attachment-decisions),
      [D77, D583](docs/architecture.md#decision-records)). *Problem:*
      `kyubi-media`'s `tests/attachment.rs` checks the four ways with
      one set of bytes, and the shell's author wrote it, so nothing
      checks that specification over many names apart from its author.
      *Intended outcome:* tests by an agent of neither Verus role that
      has read D583 and privacy-and-security.md's "Names that differ",
      and not the specification functions: names compared with what the
      standard library's formatting gives for random bytes and for the
      first eight bytes of real SHA-256 digests, given whole, under
      every sniffed type and none; every mode with each source there and
      absent, where a name is missing exactly when the mode's own source
      is; original names seeded with dates, languages and counters that
      never reach `body`, `filename` or a permit in the other three
      ways; a list of modes built through a `match` without a wildcard.
      *Done when:* they pass on the proved bodies and section 17's row
      in *Property tests in the shell* names them.

- [ ] Naming the file of a long message as other uploads are named
      ([D583, D670](docs/architecture.md#decision-records), component
      17). *Problem:* such a file is called `message` with its extension
      whatever `privacy.attachments.filename_mode` says. The name says
      nothing of the user, but one who chose `random` or `hash` gets
      neither. The core's names take their extension from the sniffed
      type, so they would turn the `message.rs` of `/paste --as rs` into
      `.txt`. *Intended outcome:* under `random` and `hash` the file
      gets such a name with the extension it has now, and the event is
      measured with that name; `neutral` and `original` stay as they
      are. The extension is a new input of the core's `naming`, checked
      as `/paste` checks it. *Done when:* the new clause is proved and a
      test sends such a file in each of the four ways.

- [ ] The privacy dashboard's third part
      ([plan](docs/plans/privacy-dashboard.md),
      [privacy-and-security.md](docs/privacy-and-security.md#matrix-leak-controls),
      [D6, D15, D16, D590, D591](docs/architecture.md#decision-records)).
      *Problem:* the dashboard shows an address without saying what the
      address gives away. *Intended outcome:* from data on this computer
      alone, the country, the network and whether an address looks like
      a home's or a server's (a guess, and drawn as one); a warning for
      an account that is meant to use a VPN; and a check of the exit
      address that asks an outside service only when the user presses
      it, after the review of D16. *Done when:* it has its egress review
      and its tests against a mock service.

- [ ] Choosing profiles that never run together without writing JSON
      ([D596](docs/architecture.md#decision-records),
      [configuration.md](docs/configuration.md#initial-registry-outline)).
      *Problem:* `privacy.timing.apart` is a list of lists, which the
      settings editor offers only as text, by the names of the profiles'
      folders, and a name that no profile has is passed over in silence:
      a slip there leaves two profiles together that the user believes
      apart. *Intended outcome:* the profile switcher and the
      dashboard's finding between two profiles offer "Never run together
      with ...", and take it back, and a name without a profile is a
      line of the dashboard. Adding and removing a pair in the groups is
      a decision over plain data and goes to the core (D15).
      *Done when:* it works by mouse alone and by keys alone and the
      core's part is proved.

- [ ] The rooms and messages of a paused account
      ([D594, D597](docs/architecture.md#decision-records)). *Problem:*
      after a start, a paused account shows its name and no rooms, and a
      panel that was not open before the pause stays empty: both are in
      the account's database, which only its actor opens.
      *Intended outcome:* what is stored can be read while the account
      is paused, from a client that cannot reach the network.
      *Done when:* a test opens a room of a paused account after a
      restart, reads its stored messages, and the mock server has seen
      no request.

- [ ] What is typed while an account is paused
      ([D594](docs/architecture.md#decision-records), B1018 of
      [bug-ledger.md](docs/bug-ledger.md)). *Problem:* the panels of a
      paused account stay open with their message fields, and drafts are
      kept in the account's own store, which nobody has open then. Text
      typed meanwhile is in the window alone: it is kept once the
      account is connected, and lost without a word when kyubi quits or
      the profile is disconnected. *Intended outcome:* the draft is kept
      without connecting the account, or the user is asked before it is
      lost. *Done when:* a test types into a paused account's field,
      quits, starts again and finds the text.

- [ ] What the privacy dashboard leaves out
      ([D590 to D593](docs/architecture.md#decision-records)).
      *Problem:* profile fields besides the time zone, and names that
      differ in single rooms, are not looked at. A direct chat counts as
      unencrypted while kyubi does not know its state, which is until
      its first sync. An address is judged as the homeserver last saw
      it; nothing asks from where the account would be seen now, which
      needs a third party and the egress review (D16, D980).
      *Intended outcome:* the other profile fields are listed; a chat
      whose state is not known is no finding; and a press checks the
      address the account goes out from. *Done when:* each has a view
      test. (The buttons that lead to the device and to the connection
      were built on 2026-12-26.)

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
      [D9, D25, D50, D101, D560 to D563](docs/architecture.md#decision-records)).
      *Problem:* only built-in preset tables are wired
      (`crates/kyubi-ui/src/keymap.rs`), user keymaps are outside the
      scope resolver (no per-room bindings), palette rebinding is not
      inline, there is no Helix mode or base keymaps for VS Code / Emacs
      / tmux / Discord-style users, and the default bindings do not
      match desired browser, editor and chat ergonomics.
      *Intended outcome:* build the TOML/JSONC/YAML keymap loader and
      `keymap.schema.json` using locked `gpui-pre` 0.3.14's native
      `KeyBindingContextPredicate` exposed as VS Code-style `when`
      clauses (alias `context`) with `keys = [...]` multi-binding and
      `action = false` unbind; integrate `[keymap]` into trusted
      settings scopes (`application`, `profile`, `account`, pinned
      `space`, `room`, `policy`) compiled via opaque `keymap_scope=s<n>`
      context tags (zero rebuilds on focus change, no room IDs in
      contexts); add inline key-capture rebinding with scope/`when`
      picker and live `KT-12`..`KT-18` conflict preview inside the
      command palette; adopt a Zed-style orthogonal split of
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
      as the `kyubi` preset of `controls.keyboard.preset`, which is the
      default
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
      chords. The quick switcher is built (D370). *Built (2026-12-23,
      [D560 to D563](docs/architecture.md#decision-records)):* the Vim
      part, as [Vim keys](docs/ui-and-keyboard.md#vim-keys) describes
      it: `keymap.modal` and `keymap.modal_scope`, the engine
      `kyubi_core::vim` (in place of `kyubi-core::modal` and `MD-1` to
      `MD-5` above; component 123), modes in the composer and in a
      message's text, and Vim's keys in lists, messages and for windows.
      The `vim-like` preset is gone, without an alias. Tested by
      `kyubi-ui`'s `view_tests::vim` on Linux and Windows, and each mode
      tried in the running app on Linux. *Left of Vim:* macros, marks,
      blocks (`ctrl-v`), `:s`, `g j` and `g k`, `g e`, `g v`, `g i`,
      paragraph objects, a count before `i` or `o`, numbered and capital
      registers, `n` and `N` for a search, `z z`, `z t` and `z b`, and
      Visual over several messages. *Left of the modes:* Helix.
      *Since 2026-12-26* (D565 to D569) Vim is
      `controls.keyboard.preset = "vim"`, a preset of its own that
      counts at once, and the walk ends with a way out in it.
      *Left of their tests:* input methods among the steps of the
      workspace walk, and random keys pressed one by one against the
      same given to `vim::Press` (B560 to B563).

- [ ] The user's keymap file: what is left of it
      ([ui-and-keyboard.md](docs/ui-and-keyboard.md#user-keymap-files),
      [D531](docs/architecture.md#decision-records)). Built 2026-12-23:
      the file with `when`, `os=` and `secondary-`, its schema, its
      problems in the status bar and in `kyubi config check`, the
      commands that open it and read it again, and a new read whenever
      it is saved. Left: the conflict checker on the user's entries,
      names for key groups, and an editor for keys in the settings view.
      Done when each is built or dropped.

- [ ] Configuration ergonomics: XDG directories, CLI path flags, TOML
      default, full schemas and Vim `:make` validation
      ([plan](docs/plans/configuration-ergonomics.md),
      [configuration.md](docs/configuration.md),
      [D9, D20, D26, D40](docs/architecture.md#decision-records)).
      *Problem:* `directories` 6.0.0 ignores `XDG_*` on macOS/Windows,
      only `--data-root` exists for CLI path overrides, the `theme` and
      `layout` schemas are missing, and `kyubi config check` validates
      only the installed store rather than arbitrary files or stdin
      buffers with editor-friendly paths. (TOML as the default, the
      keymap's schema and the write at a start are built since
      2026-12-23, [D532](docs/architecture.md#decision-records).) *Intended outcome:* honour `XDG_*`
      environment variables cross-platform (evaluating `etcetera`
      0.11.0) and add `--config-dir`, `--data-dir`, `--cache-dir` and
      `--config <file>` flags with precedence proved in
      `kyubi-core::dirs`; write the `theme` and `layout` schemas with the
      others, with `--print`/`--out`; extend `kyubi config check [FILE...]`
      with `--kind`, `--lang`, `--stdin`, `--strict`, caller-relative
      paths, `--format compact|pretty|json` (`miette` 7.6.0 for
      `pretty`) and documented Vim `:make` / `errorformat` support.
      *Done when:* `kyubi-core::dirs` proofs cover all new overrides,
      TOML is the default for newly created files, all seven schemas
      generate and validate TOML/JSONC/YAML, and `kyubi config check
      <file>` tests pin exact `file:line:col: severity[code]: message`
      quickfix output and exit codes.

- [ ] On-device data security, what is left
      ([plan](docs/plans/on-device-data-security.md),
      [D630 to D639, D990](docs/architecture.md#decision-records)).
      *Built 2026-12-23:* encrypted databases, hardened processes, a
      passphrase that can be chosen, changed and given up, the lock,
      encrypted log files with `kyubi logs`, the check of the data
      folders, and received media kept off the disk. *Built 2026-12-25:*
      a permit of the core for each use of a received file (D638), and
      keys in locked memory (D639), and a button for the way back to an
      old key file (D634). *Built 2026-12-26:* kyubi's memory closed to
      the user's other programs on Linux (D990). Left:

      - **Keyrings.** Windows Credential Manager and Secret Service
        outside a sandbox let every program of the user read the keys;
        macOS uses the login keychain. The plan's upgrades: the Data
        Protection Keychain, which needs a signed and provisioned
        `.app`; `oo7` for Flatpak and Snap, which kyubi is not packaged
        as; on Windows a key in the TPM with a question to the user.
      - Less memory while matrix-sdk compacts a large media database,
        which SQLite now does in memory; and `on_connect` in
        matrix-sdk-sqlite and a SQLite3MultipleCiphers feature in
        `libsqlite3-sys`, offered upstream, which would replace the
        vendored crate (upstream wait `sdk-sqlite-page-key`).
      - D990 looked at on a real GNOME and KDE desktop, and with
        KeePassXC as the keyring; and a way to hand a connection to
        `ashpd` (upstream wait `ashpd-own-connection`) and to the
        keyring's crate (upstream wait `zbus-keyring-own-connection`),
        which would replace the vendored copies.
      - The lock and sleep reports of Windows and macOS looked at on
        such a machine; and whether a screen reader reaches a kyubi
        whose access list keeps other programs out, on Windows.

      Done when each is built or ruled out.

- [ ] On macOS, quitting ends the accounts in order. *Found 2026-12-23*
      in GPUI's source and not looked at on a Mac: its quit ends the
      process before `run` returns, so `Manager::end` in `kyubi`'s
      `main.rs`, which waits for writes that have begun, never runs
      there. *Built 2026-12-25*, read and type-checked only: an on-quit
      hook ends them after 150 of GPUI's 200 ms, in which the last
      drafts are written, and one poll of it is never cut short. Done
      when that is seen on macOS.

- [ ] Search over all past messages
      ([plan](docs/plans/message-search-index.md),
      [design mockup](docs/design/mockups/workspace.html),
      [D890](docs/architecture.md#decision-records)). *Problem:* a
      search finds only what this computer happened to load, one account
      at a time, and reads every stored event again for it.
      *Intended outcome:* the plan's five steps: an encrypted index per
      account, a search across the profile's accounts, old messages
      fetched in the background to a depth the user chooses, limits on
      age and disk space, and finding by meaning on this computer. The
      index is built (D891, 2026-12-25), and so is the search over all
      accounts (D892, 2026-12-26), the fetching (D893, 2026-12-26) with
      its row among the tasks (D685, 2027-01-01), the deletion by age
      and for space (D894, 2026-12-27), and that one account fetches a
      shared room for all (D895, 2026-12-27); the other two are not.
      *Done when* the steps are built and tested, and the fourth, a
      measurement on the owner's accounts, has said whether the fifth is
      needed.

- [ ] Search what a person wrote while they were ignored
      ([D893](docs/architecture.md#decision-records)). *Problem:* a
      homeserver leaves the messages of an ignored person out of syncs
      and pages (Synapse does, read in its source on 2026-12-26), and
      nothing says that it did. Once they are no longer ignored, those
      messages are not in the index, and the search says all the same
      that nothing is missing. *Intended outcome:* the stretch in which
      somebody was ignored is on record as a gap in the rooms shared
      with them, and is fetched again when they no longer are.
      *Done when* a test ignores a person, stops, and finds what they
      wrote in between.

- [ ] Privacy-first in-app AI agent ([plan](docs/plans/ai-agent.md),
      [design mockup](docs/design/mockups/workspace.html),
      [research/ai-integration.md](docs/research/ai-integration.md),
      [D16, D17, D20, D23, D25, D46, D134, D146, D462](docs/architecture.md#decision-records);
      proposed 2026-12-25). *Problem:* using AI helpers for moderation,
      triage, catch-up or workspace control today requires copying
      encrypted Matrix traffic into external tools with no data
      minimisation, no verified permission boundary, no prompt-injection
      taint guards, and no transparent disclosure of cloud/ZDR limits.
      *Intended outcome:* an off-by-default agent split into a separate
      `ai/` workspace (parallels D5) and verified `kyubi-core` policy,
      taint, handle-translation and script-gating modules (`AI-1`..
      `AI-22`), supporting multiple providers and privacy tiers (local
      `kyubi-ai-host` tuned for models like Qwen 4, built-in TEE
      attestation via `tinfoil-verifier` / `dcap-qvl` / `sev`, first-
      class NanoGPT Private Mode EHBP and fail-closed ZDR, and external
      Claude/ChatGPT subscriptions via unmodified user CLIs over ACP
      `agent-client-protocol` 5.10 with explicit warnings that external
      CLIs bypass `kyubi-net` and Tor), built-in Exa plus stdio/HTTP MCP
      (`rmcp` 3.17), editable `system.md` and on-demand `SKILL.md`
      skills, a VS Code-style right dock / split / tab panel, `/ai`
      room-context launch, data-minimised obfuscated tools (`<room::…>`,
      `<user::…>`, `string[N]` outlines, burst/timing stats and local
      ONNX classification), structural prompt-injection resistance,
      inspectable sandboxed **Pydantic Monty** (`monty` / `monty-pool`
      1.7) scripts with sealed local execution (chosen over Rhai and
      WebAssembly for ad-hoc LLM scripts), fine-grained
      `Allow`/`Ask`/`Deny` controls with convenience switches and sealed
      per-room overrides, and long-running AI jobs reported in the
      [background tasks view](docs/plans/background-tasks-view.md).
      *Done when:* the plan's candidate questions are promoted to
      `open-questions.md` and answered, D-records and D16 egress rows
      are recorded, `kyubi-core::ai_*` proofs pass, and the Phases 0–4
      test gates pass without weakening Matrix transport isolation or
      E2EE guarantees.

- [ ] Bots' commands, buttons and marks ([plan](docs/plans/bots.md),
      [design mockup](docs/design/mockups/workspace.html); proposed
      2026-12-25). *Problem:* a bot's commands have to be known by heart
      and typed as text, its buttons are not shown, and nothing tells a
      bot from a person. *Steps 1 to 3 are built*: the commands
      ([D920](docs/architecture.md#decision-records)), the buttons with
      their form ([D921](docs/architecture.md#decision-records)) and the
      tag with the typing line
      ([D922](docs/architecture.md#decision-records), 2026-12-26),
      tested against a fake bot and tried in the running app with
      scripted ones, never with a bot of somebody else's. Step 4 is
      open. *Intended outcome:* commands of bots in the composer's `/`
      menu (MSC4391), buttons with a form for values (MSC4604), a "Bot"
      tag from what Kyubi knows already, and a typing line that says a
      bot prepares a reply, behind `labs.bots`. *Done when:* the four
      steps of the plan's order of work are built and tested, each with
      its record; the last one waits for the owner to read the drafts of
      a profile field for bots and of a mark for AI-generated text.

- [ ] Local machine translation with optional AI-agent LLM backend
      ([plan](docs/plans/machine-translation.md),
      [design mockup](docs/design/mockups/workspace.html),
      [plans/ai-agent.md](docs/plans/ai-agent.md),
      [research/ai-integration.md](docs/research/ai-integration.md),
      [D16, D23, D25, D46, D146, D462, D630](docs/architecture.md#decision-records);
      proposed 2026-12-25). *Problem:* translating multilingual Matrix
      rooms today sends decrypted messages to external services and
      lacks per-room language configuration, outgoing composer preview,
      or privacy-preserving offline execution. *Intended outcome:*
      zero-Java, pure-Rust live language detection (`fasttext-pure-rs`
      `0.1.0` + Apache-2.0 GlotLID v4-small `.ftz`, avoiding `lingua`'s
      compile-time binary bloat and `lid.176.ftz`'s CC-BY-SA-3.0
      licence) paired with Firefox's Bergamot models via `fxtranslate`
      `0.5.1` (MPL-2.0, `net` disabled so downloads route through
      `kyubi-net` with SHA-256 pins and optional language packs) plus
      optional local `Hy-MT3-1.8B`/`7B` (Apache-2.0) in the no-network
      `kyubi-ai-host` helper; viewport-deferred auto-translation with
      `Show original` (`g o`) and bilingual toggle; encrypted L2 cache
      inside D630 SQLite (never plaintext on disk); outgoing composer
      auto-translate with live preview, optional back-translation check
      and D23 clean wire output; manual selected-message action,
      right-click menu and `/translate` slash command; sealed per-space
      and per-room overrides in `rooms.enc` (D146); and optional AI
      Agent LLM translation strictly behind explicit opt-in, separate
      encrypted/DM/auto gates (preserving D16 item 9 against
      sender-triggered cloud egress), bare-text non-streaming calls, and
      verified `TR-14` link-injection stripping
      (`kyubi-core::translate`, `TR-1`..`TR-16`). *Done when:* candidate
      questions are answered, D-records and D16 mirror rows are
      recorded, `kyubi-core::translate` proofs pass, and Phases 1–4 pass
      tests without leaking plaintext caches or weakening E2EE/Tor
      boundaries.

- [ ] Images in the timeline, at least as previews (the owner,
      2026-12-18). *Previews built 2026-12-22*
      ([D190](docs/architecture.md#decision-records),
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#image-previews)): an
      image message shows its thumbnail, or a tile that says why not,
      with `privacy.media.autoload` and Q160 asked through
      `media_loads`; tested by `kyubi-ui`'s `view_tests/previews.rs` and
      `kyubi-matrix`'s `tests/previews.rs`. The media viewer opens them
      since the same day (D301). Left: images in rows only the key pool
      could decrypt (their rows carry no source) and a click on the tile
      in thread and event panels. Done when each is built or ruled out.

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

- [ ] A fuzzer over Markdown files
      ([D571](docs/architecture.md#decision-records), B570, B573).
      *Problem:* the bounds on a hostile file are tested with files
      written by hand, and two ways round them were found by reading.
      *Intended outcome:* a target beside `formatted_body` that gives
      `markdown_file::file_tokens` files of up to 256 KiB and judges by
      the time and the memory of each input. *Done when* it runs
      nightly.

- [ ] What the view of text files leaves out
      ([D570](docs/architecture.md#decision-records), 2026-12-23).
      *Problem:* a file in the viewer cannot be searched, its text
      cannot be selected without the mouse, a file in another encoding
      than UTF-8 or UTF-16 is refused, and the columns of a table in a
      document are not aligned as its Markdown says, since the
      sanitizer's model has no alignment, and the rows of a table past
      the 500th are lines of text, as in a message, though a document
      draws a table in parts. *Intended outcome:* each built, or ruled
      out with a reason. *Done when* each of the five is one or the
      other.

- [ ] What the media viewer and saving leave out
      ([D300, D301](docs/architecture.md#decision-records), 2026-12-22;
      [plan](docs/plans/media.md)). *Problem:* the viewer steps only
      through the images its panel has loaded; the image or file of a
      message that only the key pool could decrypt can be neither opened
      nor saved; a save shows no progress; and on Windows a saved file
      enters the recent documents, since GPUI's dialog has no switch for
      `FOS_DONTADDTORECENT`. *Intended outcome:* each built, or ruled
      out with a reason: progress in the
      [background tasks view](docs/plans/background-tasks-view.md),
      older images through the media browser's list (Q352). *Done when*
      each of the four is one or the other.

- [ ] Look at the player on Windows and macOS
      ([D851](docs/architecture.md#decision-records);
      [plan](docs/plans/video-playback.md); Q1140 to Q1142). Videos and
      sounds play in Kyubi since 2026-12-26: in the live app on Linux,
      and in the player's and the window's tests on Linux and Windows.
      *Problem:* nobody has watched a video or heard its sound in the
      app on Windows, and nothing of it ever ran on macOS, whose build
      of FFmpeg is written but untried. *Done when* a sent video plays
      with its sound in the real app on both.

- [ ] What SVG files leave open
      ([D1375, D1376](docs/architecture.md#decision-records),
      2027-01-02). *Problem:* the details of a received message
      (`media::ShowDetails`, D580) name nothing of an SVG, though it can
      hold a path or a name; animation is taken out at original quality,
      since nothing here draws it; a damaged SVG can't be sent at all,
      and the dialog doesn't say what to do about it; and the cleaning
      was tried with files laid out as Inkscape, Illustrator and Figma
      write them, and with 13,687 SVGs from a Linux system, but with no
      file that one of the three has just saved. *Intended outcome:*
      each built, or ruled out with a reason. *Done when* each of the
      four is one or the other.

- [ ] Jumps in a video without an index ([B1682](docs/bug-ledger.md)).
      *Problem:* in an MPEG-TS file FFmpeg searches for a moment and not
      for a picture that stands for itself, so after a jump nothing is
      seen up to the next such picture, and in a short file nothing at
      all (run by hand 2027-01-01, a jump to 1.5 s in a file of 2 s). No
      test holds such a file, since `scripts/privacy_guard.py` takes no
      `.ts`. *Intended outcome:* a jump there shows the place at once,
      as in an MP4. Done when a test makes or holds an MPEG-TS file and
      `it_goes_on_from_where_it_is_sent` and
      `a_file_gives_the_same_from_its_start_again` in `kyubi-player`
      hold for it.

- [ ] A video that stands where its sound ends
      ([B1871](docs/bug-ledger.md)). *Problem:* the first silence after
      sound waits for as many pictures as may wait, which is seconds of
      small ones, so a video that is still fetched stands there and says
      that it loads. *Intended outcome:* it goes on with the pictures
      that wait, and still waits for sound that is only late.
      *Done when* VP-17 says what is enough, and a test in
      `kyubi-player` plays such a file while it arrives.

- [ ] Large videos with a sound card more than half a second behind
      (VP-29's reading in
      [verification.md](docs/verification.md#168-the-playing-process)).
      *Problem:* a 4K video at 60 a second loses its sound when the card
      says that it is more than about 550 milliseconds behind, since the
      player gives sound half a second ahead (`SOUND_AHEAD` in
      `c/player.c`). No card is known to be that slow: on Linux Kyubi
      itself keeps it at 100 milliseconds, and on Windows and macOS
      nobody has measured one. *Intended outcome:* its sound is heard.
      *Done when* the process is told how far the card is behind and
      gives sound that far ahead, or a measurement shows that no card
      needs it.

- [ ] A file the account sent encrypted answers for its bare address
      ([B1564](docs/bug-ledger.md)). *Problem:* matrix-sdk keeps what an
      account sends under its address, in the clear within the encrypted
      store, and an event without encryption that names this address is
      shown it. *Intended outcome:* such an event gets what the
      homeserver has. *Done when* what was sent is known apart from what
      was received without encryption, and a test puts a file in the
      store as the send queue does and asks for it by an event without
      encryption.

- [ ] A test of shared downloads through the account's own actor
      ([D1205](docs/architecture.md#decision-records)). *Problem:* the
      tests ask the loader of files; that the actor hands each loader
      its seat, and that a preview asks the same way, only reading
      shows. *Done when* two running accounts of one profile show the
      same encrypted picture and the homeserver sees one request.

- [ ] Save a played file without fetching it again (D300, D851).
      *Problem:* a video that has just played is in memory, and saving
      it asks the homeserver for all of it once more, which costs the
      time and tells the server of a second look. *Intended outcome:* a
      file that is here whole and passed its check is written from
      memory, by the same `FilePermit`. *Done when* a test against a
      mock server sees one request for a file that is played and then
      saved.

- [ ] Keep the screen awake while a video plays (D851). *Problem:* the
      system dims or locks the screen in the middle of a video.
      *Intended outcome:* kyubi asks the system not to, only while a
      video plays in a window that is in front, and takes it back on a
      pause, at its end and when the viewer closes. What the request
      names on Linux's session bus is reviewed as D23 asks. *Done when*
      a test of the decision sees the request end in each of these
      cases.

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
      and LR-13 has not run; and one small decision stands in
      `log_view.rs` and not in the core (D15), found by the shell review
      of 2026-12-22: the dock height `open_log` asks for. (The other it
      found, what is left of a selected range, went to the core with
      D157.) The values in the clear are wiped on eviction (D155);
      wiping the ring on lock belongs to the D74 item above.
      *Intended outcome:* the e2e test; a test that the poll picks up a
      record and stops when the last log panel closes; columns that can
      be made wider by a drag and by an action; the pass's kills written
      down; that decision in the core with a contract. *Done when:* the
      e2e test passes on CI, the poll has a test, the widths can be
      changed, the pass is in the verification ledger, and the decision
      is proved.

- [ ] Say what more kinds of files give away
      ([D580](docs/architecture.md#decision-records),
      [Metadata of files](docs/ui-and-keyboard.md#metadata-of-files)).
      *Problem:* kyubi reads images and MP4 and QuickTime videos. Of
      audio, PDF, office documents and archives the details say only
      that such files are not read, though author names and album
      pictures are common there; XMP and IPTC blocks of an image are
      named as other data and not read, so a place that only XMP holds
      is not called one; and the picture of a message that only the key
      pool could decrypt is not looked at. *Intended outcome:* these are
      read with the parsers that already clean what the user sends, each
      new field given its kind by a table in the core. *Done when:* each
      type has a synthetic fixture whose kinds a test names, the fuzzer
      covers the new readers, and the details no longer refuse them.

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
      are decoded in kyubi's main process. The disk rule is done since
      2026-12-26 ([D638](docs/architecture.md#decision-records)).
      *Outcome:* sandboxed processes, one for the pictures of each
      profile and a fresh one for each video, landed for pictures first,
      and the other proofs and tests in the table of
      [privacy-and-security.md](docs/privacy-and-security.md#received-media).
      *Done when* every row of that table is proved or tested, on
      Windows, Linux and macOS, and no decoder of received media runs in
      the main process.

- [ ] Share a room's older messages with somebody already in it
      ([D1100 to D1103](docs/architecture.md#decision-records), the
      owner's ask of 2026-12-26). Problem: somebody who joins an
      encrypted room of a space by themselves can read nothing said
      before, and nobody can help them without removing and inviting
      them. Outcome: `/sharehistory` and the person's menu share the
      keys; an offered bundle waits for the user's approval; a message
      read with a shared key says who shared it. Design:
      [Sharing history with somebody already in the room](docs/accounts-and-crypto.md#sharing-history-with-somebody-already-in-the-room).
      Done when component 186 is verified, and a test against the local
      server shares into a room joined through a space, both between two
      Kyubi accounts and from a client that uses another SDK. The SDK's
      own calls would replace the detour of D1103 (upstream wait
      `matrix-sdk-history-share`). Built on 2026-12-26: the command, the
      entries of the member menu, the profile and the palette, the
      question and the notice of offers. Tested that day: two Kyubi
      accounts in the end-to-end tests; and by hand in the running app,
      on the local server, getting what matrix-js-sdk 45.4.0 shared for
      a room before and after Kyubi joined it. Left: the entry on the
      line that says somebody joined, once timelines show it; and the
      look into the SDK's store for a person and room after a join,
      which "The callers" in verification.md §186 describes, since the
      stream of arrivals can drop some when many come at once.

- [ ] Share the history of a space's rooms with its invitation
      ([D1104 to D1107](docs/architecture.md#decision-records), the
      owner's asks of 2026-12-26). Problem: somebody invited to a space
      joins its restricted rooms and can read nothing until a member
      shares each room by hand. Outcome: the invitation shares the rooms
      ticked on it; messages that came later are asked about, or go as
      the invitation says; what arrives with an accepted space
      invitation is taken without a question. Design:
      [Sharing ahead with a space invitation](docs/accounts-and-crypto.md#sharing-ahead-with-a-space-invitation).
      Built on 2026-12-27: component 189, the shell, the window and the
      end-to-end tests. Left: a walk of the running app by mouse and by
      keys, and the landing. Done when component 189 is verified; an
      end-to-end test invites to a space with two ticked rooms, and the
      person reads both after joining them, without a question; another
      sends messages between the sharing and the join, and the notice
      shares them; each of the four choices has a test; and the size and
      time of a bundle of 5,000 sessions are written down.

- [ ] **People who lack keys, in the inbox**
      ([D1105](docs/architecture.md#decision-records), 2026-12-27).
      Problem: the card that says that somebody the user invited to a
      space joined a room without all its keys stands only in that room,
      so whoever doesn't open the room never sees it. Outcome: an entry
      in the inbox, beside the requests to join, that names the room and
      how many lack keys, and opens it. `AccountEvent::LackingKeys`
      already comes for rooms that are not open. Done when a view test
      opens the room from the entry, by mouse and by keys, and the entry
      goes when the card does.

- [ ] **The mutation pass of component 232**
      ([verification.md §232](docs/verification.md#232-svg-files-the-user-sends),
      [D84](docs/architecture.md#decision-records)). Problem: the five
      functions are proved, but nobody has tried a wrong rule against
      their specification, and what SG-1 to SG-5 let through leaves the
      machine. Done when an agent that is neither the specifier nor the
      prover has run the 38 mutants planned in the ledger entry "SVG
      files the user sends, not verified" and the four in "No brace in a
      value of an SVG, not verified", each survivor is fixed or
      explained there, and the ledger says whether the owner has read
      the top-level statements, since SG-1 to SG-5 are on the
      high-stakes list.

- [ ] **The property test of shared history** (HX-1 to HX-20,
      [verification.md §186](docs/verification.md#186-sharing-history-with-somebody-already-in-the-room)),
      in `kyubi-matrix`, by neither Verus role (D77), from D1100 to
      D1102, the design and the prose of the properties, without reading
      `history_share`'s specification functions. Problem: nothing checks
      the specification apart from its author. Done when every
      combination of a share's facts, with up to three devices and every
      kind of yes, is checked against the design's list of refusals and
      its rule on when the user is asked again; `device_gets` against
      the settings, for each way the user can know a person; random runs
      of arrivals, the same bundle again among them, approvals, ends,
      not-nows and what they leave on a person's next bundles,
      invitations, leavings and ignored people against a model of the
      test's own; the same runs with so many people and bundles that
      both limits are met, with people the account knows and strangers;
      what a room shows, for random facts; lists to read back that hold
      anything, and what is written read back; the limits (4, 128, 512,
      24 hours, 32 MiB, 50,000 keys) one below, at and one above; random
      keys of few sessions; and every shield with and without a sharer;
      the table of property tests says so, and the test fails on the
      frozen stubs.

- [ ] **The property test of sharing ahead** (HA-1 to HA-17,
      [verification.md §189](docs/verification.md#189-sharing-a-spaces-history-ahead)),
      in `kyubi-matrix`, by neither Verus role (D77), from D1104 to
      D1107, the design and the prose of the properties, without reading
      `history_ahead`'s specification functions. Problem: nothing checks
      the specification apart from its author. Done when random spaces
      are checked against a filter of the test's own, with 199, 200, 201
      and more rooms that fit; every combination of the facts of a share
      ahead, on each occasion and after each choice, against the
      design's list; `device_gets` under every identity, key and
      setting, with notes that changed since the permit in every way;
      random runs of every call against a model that keeps the whole
      history of invitations, whose they are, uploads, rooms given up,
      joinings with the keys read or not, and answers, with so many
      people that each limit is met (1,024, 65,536, 1,000,000), and what
      the notice says and what goes by itself against that history, so
      that with *Ask me* nobody whose keys the rules let go is left with
      neither, also who was in a ticked room before the invitation; that
      after a stop nothing of the invitation goes on any occasion;
      joinings by this account's invitation, another's and one not
      known; the moment of the invitation, the seven days and the year
      one millisecond below, at and above; lists to read back that hold
      anything, and what is written read back; and every combination of
      the facts of a bundle, with several records of one space, one
      millisecond below, at and above an hour and 24 hours; the table of
      property tests says so, and the test fails on the frozen stubs.

- [ ] Act on several rooms and spaces at once
      ([plan](docs/plans/several-rooms-at-once.md), accepted 2026-12-26,
      D1020). *Problem:* leaving or configuring many rooms goes room by
      room. *Outcome:* rooms and spaces are ticked in the navigator,
      left together, and changed on one page that shows where they
      differ and lists every change before it is made. Done when
      selecting, leaving and both tabs of the page work by mouse alone
      and by keyboard alone, component 175 is verified, tests cover
      rooms with different values, missing power and a value that
      changed meanwhile, and the Matrix part runs in the background
      tasks view.

- [ ] What acting on several rooms still lacks
      ([plan](docs/plans/several-rooms-at-once.md), D1020, D1021).
      *Problem:* the page has no line for the banned servers, a finished
      run cannot be put back (Q1282), and the menu of selected rooms has
      no entries to send a message to them, invite somebody to them, add
      them to a space or take them out of one. *Outcome:* servers are
      added to each room's list or taken out of it, after a list of
      changes of their own, and never by replacing a list; the menu has
      the four acts, each through the question it has for one room. Done
      when each works by mouse alone and by keyboard alone, the rule for
      the banned servers is verified, and tests cover rooms with
      different lists.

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
      *Problem:* a file converted to JPEG keeps the name `.png`, a kept
      segment may hold any number of bytes, a finding in kyubi's own
      output can be confirmed and sent, and a stripped MP3 can start
      with stray bytes. *Outcome:* the answers to Q255, Q335 (c), (e)
      and (f) and Q387. *Done when* the core's parts are specified and
      proved, and `kyubi-media` has a test for each.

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
      the question before a link saying that
      `network.connections.ipv4_only` does not reach the browser (Q386).
      *Done when* the core's rule reads the host, and tests hold the
      rest.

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

- [ ] Verification while an account is locked (Q258 (2) to (4)).
      *Problem:* a locked account, and one not started yet, are left out
      of the list of own accounts, so a request to one of them goes
      through. *Outcome:* the user ID of every account kyubi can read is
      on the list; while one cannot be read, kyubi refuses and says that
      an account is locked; and this comparison takes server names in
      lower case. *Done when* KV-13 to KV-16 say so and are proved, and
      a test with a locked account shows the refusal and no request.

- [ ] No link preview for an event that came encrypted (Q385 (b)).
      *Problem:* `preview_requested` knows the room's state alone, so in
      a room that reads as not encrypted the link of a decrypted event
      could go to the homeserver. Nothing calls it yet. *Outcome:* it
      takes whether the event came encrypted, and answers no.
      *Done when* EG-23 says so and is proved, before anything calls it.

- [ ] Ideas from the research of 2026-12-22, none of them accepted
  ([record](docs/research/2026-12-22-new-ideas.md), which has the
  evidence and a rough size for each). *Problem:* nineteen features that
  fit kyubi were found and not yet planned; the owner has not chosen
  among those left. *Built since:* read-only rooms (D350), the paste
  check between accounts (D351), timed mutes and quiet hours (D340,
  D341) and "Did this notify?" (D342); the inbox (D430, D431) covers
  most of the catch-up queue. *Left, in the record's order:*
  - reminders and saved messages, sealed on this machine;
  - a number of its own for a room, which never moves;
  - tracking parameters stripped from links before they are sent;
  - selecting rooms in the navigator, to mute, move or leave them at
    once (slash commands do part of it, D461);
  - a conversation saved to a file;
  - an edited message's versions compared;
  - a watch panel, one stream of several rooms;
  - names hidden while the screen is shared;
  - long messages folded;
  - private names for people, and a warning at a look-alike;
  - several actions on one key;
  - a jump to a date;
  - an alert at a room's next message, or when it falls silent;
  - marks on the scroll bar.

  *Done when:* each has an item of its own because the owner wants it,
  or is noted here as turned down.

## Done

- [x] The property test of the rooms a space lists (component 248, CH-1
      to CH-7; [D1440](docs/architecture.md#decision-records)), done
      2027-01-02. `tests/space_list_props.rs` of `kyubi-matrix`, written
      by the author of D1440 from the record and the prose of
      [§248](docs/verification.md#248-the-rooms-a-space-lists), by
      neither Verus role. It passes on the proved bodies. The frozen
      stubs and 13 wrong bodies, one after another in a copy of the
      module, each fail it.

- [x] Whatever may take long is in Tasks
      ([plan](docs/plans/tasks-system.md),
      [D1360 to D1369](docs/architecture.md#decision-records)), done
      2027-01-02. Each account has one line with ranks (component 229,
      verified); `run_job` is the one way to run a job; uploads, what
      the user waits for, recovery and its keys, removals, Tor and
      fetched files are listed; what is listed is a setting. Evidence:
      no command compiles without `Command::pace`,
      `only_tasks_steers_a_job`, and the view tests `tasks.rs`,
      `uploads.rs`, `watched.rs` and `forward.rs`.

- [x] The notifications and the inbox agree, and one message is read
      once ([plan](docs/plans/notifications-and-inbox.md), D1240 to
      D1249), done 2027-01-02. One rule gives every number and the
      account rail has dots; the inbox says what it has not loaded and
      looks for it; what others did to the user has a tab; invitations
      notify from people one knows; and what is read in one account
      counts in the profile's others, on this computer. Evidence:
      `every_number_agrees_with_the_inbox` over random worlds, the tests
      of `view_tests/inbox/look_rooms.rs`, `view_tests/invited.rs` and
      `view_tests/inbox/read_together.rs`, `tests/looks.rs`,
      `tests/put_out.rs` and `tests/read_together.rs` of `kyubi-matrix`,
      the last with random accounts against a plain model; and the rules
      HN, IB-42 to IB-45, IN-1 to IN-3 and RR-17 to RR-20, verified.

- [x] A room's addresses in "Manage room"
      ([D1265](docs/architecture.md#decision-records)). Done 2027-01-02:
      added, made the main one, listed, left unlisted and taken away, in
      view tests and against a mock homeserver. Live against the local
      homeserver: three were added, the main one was freed after its
      question, and one that leads to another room was refused before
      anything was sent.

- [x] Audit and prove the spec of changing a room's addresses (AD-1 to
      AD-11 of component 210,
      [D1265](docs/architecture.md#decision-records)), done 2027-01-02.
      The audit (D89) found no contradiction, and its three doubts are
      kept as specified. Both bodies are proved against the frozen
      clauses, with no assumption. Evidence: the entry "Changing a
      room's addresses, verified" of the
      [ledger](docs/verification-ledger.md). The mutation pass, the
      property test and the owner's reading are open items.

- [x] A chosen person is kept by the network map's people limits
      ([D1298](docs/architecture.md#decision-records), 2027-01-02). The
      limits didn't know whom the user chose, so a quiet person who was
      chosen could be left out while the bar named them. Everybody who
      is chosen or selected ranks first now, and a limit makes room for
      them: proved (NM-8, MV-10), and tested in `network_map_filter.rs`.

- [x] The property tests of one run at a time and of the network map's
      member lists, components 211 and 212
      ([verification.md §211](docs/verification.md#211-one-run-at-a-time),
      [§212](docs/verification.md#212-member-lists-of-the-network-map)),
      by neither Verus role
      ([D77](docs/architecture.md#decision-records)), 2027-01-02.
      `reruns_properties.rs` and `member_lists_properties.rs` in
      `kyubi-matrix/tests` pass on the core's functions, and the same
      checks fail on two wrong ones each.

- [x] The independent mutation pass of the profile network map,
      component 183 (NM-1 to NM-13;
      [verification.md §183](docs/verification.md#183-the-profile-network-map),
      [D84](docs/architecture.md#decision-records)), and of components
      211 and 212, 2027-01-02. All planned mutants of 183 and 211 were
      rejected; nineteen misreadings passed, sixteen of 183 and three of
      212, and each has a statement now that rejects it. Evidence:
      [the ledger](docs/verification-ledger.md), "Mutation pass of the
      network map".

- [x] An encrypted file can be forwarded as it is
      ([D1372](docs/architecture.md#decision-records)), done 2027-01-02,
      asked for by the owner. With
      `privacy.attachments.forward_without_copying` on for both rooms, a
      file the same account forwards into an encrypted room is sent with
      the address and key it has, to one room or several; off, the
      default, and everywhere else each room gets a new copy. Evidence:
      component 231 is verified; `kyubi-matrix`'s `tests/same_file.rs`
      looks at the message sent and at the settings and rooms that
      refuse; `kyubi-ui`'s `view_tests/forward.rs` and
      `forward_several.rs` have the review that opens without a
      download, and *Make a new copy*. Not tried against a real
      homeserver.

- [x] Each account can have a VPN exit of its own
      ([D1390, D1391](docs/architecture.md#decision-records),
      [plan](docs/plans/per-account-vpn-proxies.md)), done 2027-01-02.
      Mullvad's and IVPN's lists are fetched by a button and through
      that VPN alone, a list of one's own comes from a file, no two
      accounts get the same exit, and an account keeps its exit until
      the user asks for another one or sets it to change at each
      activation. Evidence: VX-1 to VX-10 proved
      ([component 234](docs/verification.md#234-vpn-exits)),
      `exits_tests.rs` in `kyubi-matrix` with a stand-in for the VPN's
      proxy, and `workspace/exits_tests.rs` in `kyubi-ui`. Not tried:
      either provider from inside its VPN
      ([Q1580](docs/open-questions.md#settled-by-a-test-or-prototype)).
      The property test and the mutation pass are an item of their own
      above.

- [x] A 4K video with a slow sound card
      ([B1683, B1870](docs/bug-ledger.md)), done 2027-01-02. It plays to
      its end and at its speed, however far the card is behind, and with
      all of its sound up to half a second. Evidence: VP-29's
      `lemma_vp29_it_never_stands_before_a_picture` (verified), and in
      `kyubi-player` `large_pictures_never_stand_before_a_slow_card` and
      `a_very_large_video_ends_with_a_slow_card`, which plays a file of
      3840 by 2160 through the real program with cards 200 and 400
      milliseconds behind. Nobody tried it with real headphones.

- [x] 2027-01-02: The composer's send key setting
      ([D1193](docs/architecture.md#decision-records)). With
      `writing.composer.send_key` at `ctrl-enter`, `enter` starts a new
      line in a room's or a thread's composer and `secondary-enter`
      sends; the view test is
      `enter_starts_a_new_line_where_the_other_key_sends`.

- [x] Limits of received media as settings (Q355, Q860;
      [D1202](docs/architecture.md#decision-records)), done 2027-01-01.
      Six settings of a room, `messages.media_limits.*`, with the sizes
      there were as defaults, and five minutes instead of one for a
      picture the user clicked. The core takes them as values (component
      197, verified). Evidence: `limits_rules.rs`, and in
      `media_rules.rs` `a_limit_is_read_from_its_own_setting`. Not
      tested: a picture that takes more than a minute to come.

- [x] An encrypted change of the room in the timeline says what it
      changed ([D1098](docs/architecture.md#decision-records)), done
      2027-01-01. The line, the difference and the source are those of
      the event inside, also of what was there before, and it has no
      mark of a message that wasn't encrypted. Evidence, in
      `tests/sealed_changes.rs` of `kyubi-matrix`:
      `an_encrypted_change_says_what_it_changed` (a name, a topic and
      pins from a sync), `a_change_whose_key_comes_late_is_read_then`
      and `a_page_of_history_says_what_changed`. The last one also shows
      that an encrypted `m.room.member` has no line of its own (D1095),
      which was an item here.
      `a_timeline_around_an_event_says_what_changed` has the event
      panel, and `a_change_under_another_name_than_its_keys_has_no_line`
      what somebody else's key wrote.

- [x] A list given again is not a list cut short (B687, EF-12;
      [verification.md §30](docs/verification.md#30-timeline-filter)),
      done 2027-01-02. A list the SDK replaced asks for a page when
      fewer rows than a first screen are left in it and the account's
      turn has come (`asks_for_first_screen`), and not for every reset.
      Specified, audited and proved; `Forward` in `kyubi-matrix`'s
      `account/actor.rs` asks it after each batch. Tested by every batch
      of up to three diffs with 0 to 31 rows (`first_screen_rule.rs`, by
      neither Verus role, D77), and by
      `opening_and_closing_ask_nothing_until_told_to_fetch`, which
      counts pages with no allowance.

- [x] A shared history opens a room's encrypted name too
      ([B1490](docs/bug-ledger.md#b1490-2027-01-01-a-rooms-encrypted-name-stays-locked-after-its-keys-came-with-a-shared-history),
      D1103), done 2027-01-01. Evidence:
      `an_encrypted_room_name_is_read_with_the_shared_keys`, with two
      accounts and the bundle one of them sends.

- [x] **Try the wheel on Windows** (D1310, B1190, from 2027-01-01). That
      a notch goes as far as in a browser, and three quarters of a panel
      with the system at "one screen at a time", rested on GPUI's source
      and on view tests that send its events. Measured on 2027-01-02 on
      Windows Server 2025 (`on-ci.yml`, run 53219917226), by turning the
      wheel over the settings with `mouse_event` and comparing
      screenshots: 100 pixels with the system at three lines, down and
      up, 33 at one, 167 at five, 125 at three with a zoom of 125 %, and
      462 of a panel 616 high at one screen. Kyubi heard each change of
      the system's setting without a restart. `ctrl` and the wheel wrote
      the zoom to the application's file. A room's list was not among
      it, since no homeserver runs there; the view tests hold that it
      goes as far as the settings.

- [x] Move to matrix-sdk 0.21 ([plan](docs/plans/matrix-sdk-0.21.md),
      [D1170 to D1172](docs/architecture.md#decision-records)), done
      2027-01-01. Kyubi sends the HTTP/2 pings a plain SDK client sends,
      new databases give deleted space back, and the workarounds the
      plan lists are gone, but for the empty page of a thread, which
      0.21 still gives. Q64 is answered; its login is an item of its
      own. Evidence: the tests the records name, the `mock`, `real` and
      `leak` tiers in a cloud thread and the `tor` tier on CI.

- [x] Decline an invitation through the SDK again (B753), done
      2027-01-01 with matrix-sdk 0.21. `account/membership.rs` calls
      `Room::leave` for an invitation too, and waits at most ten seconds
      for the homeserver to forget the room. Evidence:
      `declining_twice_does_not_break_the_sync` and
      `a_homeserver_that_does_not_forget_holds_nothing_up` in
      `tests/membership.rs`.

- [x] The shared CI runs stay
      ([D1175](docs/architecture.md#decision-records)), decided
      2027-01-01. The item was to take them out once their days were
      over, or to have a D-record say that they stay. Instead the date
      is gone, and with it the way to land one feature a run, in
      `scripts/land.py`, its tests and
      [testing-and-automation.md](docs/testing-and-automation.md#ci-as-the-gate).
      Evidence: `just land-test`, which now starts each landing by the
      command itself.

- [x] A room that opens asks nothing about older messages that it takes
      by itself
      ([B1428](docs/bug-ledger.md#b1428-2026-12-30-a-room-that-opens-asks-about-older-messages-that-are-taken-once-it-is-gone-to)),
      done 2026-12-31. The account hears when the user comes to a room
      and when they leave it, by mouse too
      ([B1429](docs/bug-ledger.md#b1429-2026-12-31-a-room-opened-with-the-mouse-doesnt-count-as-gone-to)),
      and asks only about what waits for them while they are there.
      Evidence: the tests that B1428 and B1429 name.

- [x] Encrypted room state is held back for a changed identity
      ([D1097](docs/architecture.md#decision-records),
      [B1425](docs/bug-ledger.md#b1425-2026-12-30-a-rooms-encrypted-state-goes-to-somebody-whose-verified-identity-changed)),
      done 2026-12-30. CK-4 has a kind for state that leaves encrypted
      (verified), and `state_writes.rs`, the one place that sends state,
      asks it. `send_state` cannot be called without the account's gate,
      so room edits, pins, a new room's name and the sending again all
      pass it. Evidence: `a_state_that_leaves_encrypted_is_held_back` in
      `identities_tests.rs`, for a name, a topic and a list of pins
      under `all-devices`, and that a state in the clear goes on; and
      `who_waits_for_the_state_outlasts_what_holds_it_back`, for sending
      it again. Room edits, pins and a new room's name are not tested
      with a changed identity.

- [x] Pictures on the buttons of bots
      ([D923](docs/architecture.md#decision-records),
      [features-and-mscs.md](docs/features-and-mscs.md#buttons-of-bots)),
      done 2026-12-26: they load as custom emoji do. Evidence: the view
      test `a_picture_loads_with_its_button` (asked for only while its
      button is drawn, the sign where it fails) and, against a mock
      homeserver, `pictures_on_buttons_are_in_the_row`. Whether a room's
      setting lets a preview load is asked in one place for all of them,
      and tested there (D190).

- [x] Second statements for the misreadings of bot commands that Verus
      accepted
      ([verification.md](docs/verification.md#160-bot-commands)), done
      2026-12-26. The mutation pass (D84) had found 23: 22 of BO-7 and
      one of BO-1. Evidence: the values that caught each of them in the
      pass's trial stand as four lemmas of `bot_command`, and the module
      verifies (124 verified, 0 errors). The 23 were not run again with
      the lemmas as they stand (ledger entry "Bot commands, second
      statements in values, verified").

- [x] The property test and the mutation pass of bot buttons
      ([verification.md](docs/verification.md#170-bot-buttons)), done
      2026-12-26, each by neither Verus role (D77, D84). Evidence: the
      11 tests of `kyubi-matrix`'s `account/buttons_property_tests.rs`
      pass on the proved bodies; Verus rejected 127 of 129 planted
      misreadings, and the statements in values that the other two
      called for are proved (ledger entry "Bot buttons, the mutation
      pass, verified").

- [x] The property test of bot commands
      ([verification.md](docs/verification.md#160-bot-commands)), done
      2026-12-26 by neither Verus role and by an agent that had not read
      `bot_command`'s specification functions (D77). Evidence: the 20
      tests of `kyubi-ui`'s `bot_command_property_tests.rs` pass on the
      proved bodies and catch 51 planted faults of 51; what they cover
      is in verification.md, *Property tests in the shell*.

- [x] A decoder that outlives an update (D850, B1300), done 2026-12-26:
      an update may replace the program files while kyubi runs, and the
      old kyubi then refuses a `kyubi-decoder` whose
      `kyubi_core::decoding::PROTOCOL` is another. The image's tile and
      the status bar now say that kyubi was updated and has to be
      started again ([D1130](docs/architecture.md#decision-records)).
      View test: `an_update_meanwhile_is_said`; the client against a
      stand-in that reports another version:
      `a_process_that_is_not_confined_is_handed_nothing`.

- [x] Prove PO-1 to PO-10 of component 181, the form of a new poll
      ([verification.md §181](docs/verification.md#181-the-poll-form),
      D1050). `kyubi-core::poll::form` was specified with stub bodies
      (2026-12-26). Done when `just verify` passes with the bodies
      written.

      Done 2026-12-26: the 17 functions and the nine lemmas are proved,
      with no change to the frozen spec. `just verify`'s command on
      `kyubi-core` gives 9,877 verified and 0 errors under
      `--no-cheating`, and `verus-api-check.py` 0 findings (ledger entry
      "The poll form, verified"). The mutants of the ledger entry "The
      poll form, not verified" are on the list of the item "The
      independent mutation pass over the components proved since
      2026-12-17" (D84); the property test is an item of its own.

- [x] Renaming a profile with its folder, and deleting one
      ([D243, D244](docs/architecture.md#decision-records)). Done
      2026-12-25: `profile::Rename` moves the settings folder, the saved
      layout and the accounts to the new name, and `profile::Delete`
      asks what becomes of each account first. The rules are verified
      (PF-17 to PF-24). Evidence: `kyubi-ui`'s
      `workspace::profile_work_tests`, with keys and with the mouse,
      `kyubi-settings`'s `tests/profiles.rs`, and `kyubi-matrix`'s
      `a_renamed_profiles_accounts_follow_and_a_deleted_ones_go_where_sent`.

- [x] The `standard` preset against browsers and desktop apps
      ([D568](docs/architecture.md#decision-records),
      [D1060](docs/architecture.md#decision-records)). Done 2026-12-26:
      every key is listed against Chrome's, Firefox's, Slack's and
      Discord's in
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#what-browsers-and-desktop-apps-have);
      text typed or pasted outside a field goes into the composer in
      view (`typed_into`, SL-14 and SL-15, proved); the arrow keys go
      over the composer's edge, and `escape` only closes and cancels.
      Evidence: `workspace/view_tests/standard.rs`, dead keys and input
      methods among them, and `keymap/tests.rs`. Not tried by hand:
      `AltGr` and an input method on a real Windows or macOS desktop.

- [x] Convert HEIC and AVIF pictures with FFmpeg's libraries (D856),
      done 2026-12-26: `kyubi-player still` decodes one in a confined
      process, and it is sent as a JPEG or a lossless WebP image that
      holds nothing the file said, or shown where it was received.
      Tests: `tests/it/stills.rs` in `kyubi-player`,
      `a_decoded_heic_picture_is_written_anew` in `kyubi-media` and
      `a_heic_picture_goes_out_as_a_jpeg` in `kyubi-matrix`.

- [x] What the one avatar switch left (D499), done 2026-12-26. The old
      functions of `avatars.rs` that took a place, and the six old names
      in `identity.rs`, are gone; the row
      `appearance.identity_colours.<element>` in
      [configuration.md](docs/configuration.md) lists the elements there
      are; the notices for no navigator, for no room selected and for a
      panel that does not scroll say what to do (the fourth, for no
      search, did so already), each asked for by a view test; and the
      time of a found message has the whole one in its tooltip
      (`the_time_of_a_result_has_the_whole_one_in_its_tooltip`).

- [x] Prove the fetching of old messages as a background task
      (2026-12-26,
      [verification.md §138](docs/verification.md#138-background-tasks),
      BT-1 and BT-19; [D683](docs/architecture.md#decision-records)).
      `Work::more` and `Work::hear` meet the contracts frozen after the
      audit, unchanged. Evidence: the gate on the whole crate with
      `--no-cheating`, 9,445 verified and 0 errors, and the ledger entry
      "Background tasks (the fetching of old messages), verified". The
      mutation pass and the owner's reading are an item of their own,
      under *Verified core*.

- [x] The independent mutation pass (D84) of deleting many messages
      (component 176), of the account's own name and picture in one room
      (182) and of how a sum is spelled (164), done 2026-12-26: 50
      misreadings, all refused now. Ten of the sums had got through; the
      lemma `lemma_su2_inches_by_every_sign` refuses them (ledger entry
      "Misreadings of /delete, of the own member event and of the
      sums").

- [x] The property test of how a sum is spelled, component 164 (SU-1 to
      SU-7), by neither Verus role (D77), done 2026-12-26:
      `tests/core/sums.rs` in `kyubi-ui`, written from
      [D464, D465](docs/architecture.md#decision-records) and the prose
      of [§164](docs/verification.md#164-how-a-sum-is-spelled). Of 31
      wrong bodies, one after another in a copy of `kyubi-core`, 30 each
      failed a test, one of them only once the texts held a `_`; the
      last, an `fl` and an `oz` with no space between, can't be told
      apart, since `floz` is one word.

- [x] The tests of deleting many messages (DL-1 to DL-10, component 176)
      and of the account's own name and picture in one room (OM-1 to
      OM-6, component 182), by neither Verus role (D77), done
      2026-12-26: `tests/sweep_properties.rs` and
      `tests/own_member_properties.rs` in `kyubi-matrix`, written from
      [D466 to D469](docs/architecture.md#decision-records) and the
      prose of the properties. 37 wrong bodies, one after another in a
      copy of `kyubi-core`, each failed a test, a `step` that writes for
      an invited account and a `carries` that carries
      `join_authorised_via_users_server` among them.

- [x] `/whois` opens the profile of anybody
      ([D469](docs/architecture.md#decision-records)), done 2026-12-26:
      the view asks the profile's other accounts only about people whom
      the panel's own account has met (PV-39, D714), so the command
      names a stranger to no other homeserver. Tested by
      `whois_opens_a_stranger` and `nobody_else_asks_about_a_stranger`
      in `kyubi-ui`'s view tests.

- [x] Prove background tasks and a broadcast that is held (2026-12-23,
      [verification.md §138](docs/verification.md#138-background-tasks),
      BT-1 to BT-18, and
      [§49](docs/verification.md#49-sending-to-several-rooms), BR-9 to
      BR-11 as amended and BR-16 to BR-18;
      [D680 to D682](docs/architecture.md#decision-records)). The
      twenty-four stubs of `kyubi-core::tasks`, `Run::step` and
      `Run::go_on` have bodies that meet the specs frozen in `4da3417`,
      unchanged. Evidence: the gate on the whole crate with
      `--no-cheating`, 8,243 verified and 0 errors, and the ledger entry
      "Background tasks and a run that is held, verified". The mutation
      pass and the owner's reading are an item of their own, under
      *Verified core*.

- [x] Views beside a room make no tabs under `tabs.keep_previews`
      ([D961](docs/architecture.md#decision-records)). Done 2026-12-26:
      with `when-asked`, room info, a search, members, a person, the
      threads and a message's source take each other's place beside
      their room, by the core's LT-61 to LT-64, and `panel::KeepOpen`
      keeps each. Evidence: `kyubi-ui`'s `workspace::beside_tests` and
      `view_tests::message_edit::an_edit_waits_in_its_thread`. The
      core's independent test is an item of its own ("The test of one
      view beside a room").

- [x] Another tab has the keys where the one before had them
      ([D964](docs/architecture.md#decision-records)). Done 2026-12-26:
      a click on a tab, the keys to one, the list of places and a close
      keep the composer, the messages or the list at the side, with
      Vim's Insert and Normal. Evidence: `kyubi-ui`'s
      `workspace::tab_focus_tests`, and component 178 proved.

- [x] A setting for what makes a preview a tab
      ([D960](docs/architecture.md#decision-records)). Done 2026-12-25:
      with `tabs.keep_previews = "when-asked"` only asking makes a tab,
      and an unsent edit, unsaved room settings and a shown recovery key
      wait for their next panel. Evidence: `kyubi-ui`'s
      `workspace::one_place_tests`,
      `view_tests::message_edit::an_edit_waits_in_its_room` and
      `an_edit_left_on_its_way_ends_with_its_answer`, and
      `view_tests::moderation::changes_wait_for_the_next_manage_view`
      and `a_save_ends_in_the_next_manage_view`.

- [x] Theme contrast in the user theme loader (BC-1 to BC-5,
      [verification.md §37](docs/verification.md#37-theme-contrast)).
      Done 2026-12-25 with the first step of themes (D880):
      `kyubi_ui::theme::library` asks `contrast_findings` for each
      scheme a user's theme sets, and choosing or reading that theme
      names the first finding and the number of the others in the status
      bar; the theme loads all the same. Test: `theme::library_tests`,
      the theme "fog". [Q177](docs/open-questions.md#for-the-user) may
      change the pairs.

- [x] Ask the key backup less often, and when the user asks (2026-12-26,
      [D773](docs/architecture.md#decision-records)). Once the backup
      had no key for a session, its messages ask nothing for an hour,
      and *Look for the key in the backup* asks at any time
      (`timeline::LookForKey`). KS-25 and KS-42 are proved again, stated
      a second time in `kyubi-matrix`'s `tests/backup_refetch.rs`; the
      shell is tested in `key_pool/fetch_tests.rs`, in the view tests of
      `key_lookup.rs` and against tuwunel in
      `a_row_fetches_its_key_from_the_backup_when_the_setting_says_so`.

- [x] Mock servers dropped in a fresh poll (2026-12-26). An async test
      that drops a `MatrixMockServer`, or the mock of one sync, when
      tokio's budget for the current poll is used up spun for ever
      ([check-ledger.md](docs/check-ledger.md), 2026-12-22 to
      2026-12-26). A patched wiremock
      ([D337](docs/architecture.md#decision-records)) waits without a
      budget, for every test and for matrix-sdk's own helpers.
      `mock_server::a_drop_needs_no_budget` holds it to that.

- [x] A room can be kept out of messages to several rooms (2026-12-26,
      [D237](docs/architecture.md#decision-records), asked for by the
      owner). `broadcast.keep_out` in a room, a space, an account or
      wider bars the room from the picker, from the flags and from
      forwards to several rooms, for every account of the profile, and
      the account refuses such a message by itself. A space's setting
      holds for every room it lists. Evidence: BR-3 and BR-19 to BR-21,
      proved; `kyubi-ui`'s `view_tests::broadcast`
      (`a_room_kept_out_is_passed_over_and_named`,
      `one_account_keeps_a_room_out_for_all`,
      `a_room_kept_out_meanwhile_receives_nothing`,
      `a_room_the_account_keeps_out_is_not_tried_again`) and
      `view_tests::forward_several`; `kyubi-matrix`'s
      `actor_timelines::a_room_kept_out_takes_only_messages_of_its_own`
      and `account::keep_out`'s tests of rooms in spaces.

- [x] `notify-debouncer-full` is gone (2026-12-26): nothing used it
      since saved settings files are read again
      ([D533](docs/architecture.md#decision-records)). Neither manifest,
      neither lockfile nor [docs/dependencies.md](docs/dependencies.md)
      names it, and the bare `use` in `watch.rs` went with it. The
      workspace lints clean with warnings denied, cargo's
      unused_dependencies among them, and the fuzz targets check with
      their lockfile.

- [x] A mention in a message to several rooms stays one (2026-12-25,
      [D236](docs/architecture.md#decision-records), as Q407 was
      answered). The composer's account makes the links, the picker and
      the question say whom the message notifies, and what they did not
      say asks first (BR-15, proved): after a flag, at a second try, and
      when a room's level changed meanwhile. Evidence: `kyubi-ui`'s
      `view_tests::broadcast`, among them
      `a_mention_stays_one_in_the_rooms_of_two_accounts`,
      `a_room_that_would_now_be_notified_is_asked_about`,
      `trying_again_asks_before_it_notifies_anyone` and
      `the_account_written_in_makes_the_links`; `kyubi-matrix`'s
      `mentions::tests::a_key_is_only_its_accounts`, and
      `actor_timelines::a_broadcast_replies_in_a_thread_and_writes_in_its_room`
      for what reaches the homeserver.

- [x] The navigator stays on its room and can show the open one
      (2026-12-25, B221 in [docs/bug-ledger.md](docs/bug-ledger.md),
      [D824, D453](docs/architecture.md#decision-records)). The
      selection stays on its room when the list changes, and goes to the
      row that takes its place when the room leaves; an answer to an
      invitation is still refused in that one case. With
      `navigator.follow_open_room` on, the navigator goes to the room of
      the focused panel once whenever that becomes another one. Verified
      in `kyubi-core` (NV-8 to NV-13); tested in `kyubi-ui`'s
      `workspace::view_tests::follow` and
      `an_answer_never_goes_to_an_invitation_that_moved_in`.

- [x] Tests of taking a device's name away (DN-18 to DN-21), by an agent
      that has not read the specification functions (D77), with expected
      values from D545 and privacy-and-security.md. *Done 2026-12-26:*
      `kyubi-matrix`'s `tests/typed_name.rs` has the random runs of the
      dialog's steps, a removal driven to its end over all 256
      combinations of what its reads find and how its requests end, and
      which HTTP statuses count as an answer. D545 does not say how 1xx,
      3xx, 401, 408 and 5xx other than 502, 503 and 504 count, so no
      test there holds the core to a reading of them.
      `tests/device_rename.rs`, by the author of the shell, has a
      removal over mock homeservers that keep the name, drop it, refuse
      the request without one, answer 429, or stand behind a proxy that
      answers 403 or 502, with each request counted on the wire.

- [x] Prove DN-18 to DN-21, taking a device's name away
      ([D545](docs/architecture.md#decision-records),
      [verification.md §5](docs/verification.md#5-device-name-generator)).
      *Done 2026-12-26*: `device_name::typed` and its submodules verify,
      with DN-14 to DN-16 as amended and the frozen spec unchanged; the
      whole crate gives 9,328 verified and 0 errors under
      `--no-cheating`, and `verus-api-check.py` 0 findings (ledger entry
      "Taking a device's name away, verified").

- [x] Draw the SVG pictures people send
      ([D930, D931](docs/architecture.md#decision-records)). Done
      2026-12-26: an image message that declares an SVG is fetched
      itself and drawn by resvg in the decoding process, in the timeline
      and the viewer, within the core's limits (component 161).
      Evidence: `kyubi-decoder`'s `tests/it/drawings.rs` draws an
      everyday file with text, a style sheet and an embedded picture,
      shows nothing of a linked file or address, and ends each hostile
      file once within its time with the next file drawn;
      `kyubi-matrix`'s `drawing_rules.rs`, `previews.rs` and
      `downloads.rs`; and the fuzz target `drawing`. An SVG larger than
      1 MiB keeps its tile and can be saved.

- [x] Draw code blocks tagged `svg`, in the reader's colours
      ([D932, D933](docs/architecture.md#decision-records)). Done
      2026-12-26: a formatted message's block is drawn in its place, at
      most 600 by 400 pixels, with its code behind `g z` or a click, and
      opens in the viewer; colours named by the theme follow it.
      Evidence: component 161's DS-8 to DS-13 (proved), `kyubi-ui`'s
      `view_tests/drawings.rs`, `kyubi-decoder`'s `tests/it/theme.rs`,
      which draws a flowchart as Mermaid writes it in both themes,
      `kyubi-matrix`'s `tests/previews.rs`, and a look in the running
      app. [docs/for-bot-authors.md](docs/for-bot-authors.md) tells what
      a bot sends.

- [x] The tests of received drawings (DS-1 to DS-7, component 161, and
      PI-10 of component 82). Done 2026-12-26 by the shell's author, who
      had read the contracts and none of the specification functions:
      the eight tests of `kyubi-matrix`'s `tests/drawing_rules.rs` fail
      on the frozen spec's stubs and pass on the proved bodies.

- [x] **The number on a room misses mentions from before the start.**
      The number is matrix-sdk's `num_unread_mentions`, which counts
      only messages the client has loaded, and the room list asks for
      each room's newest one alone. A room with two unread mentions
      showed 1 right after signing in, where the homeserver said 2
      (2026-12-23, in the running app); had the newest message been no
      mention, it would show a dot alone. D432 fills such gaps only
      after a session's first sync. Intended outcome: the number is
      right without opening the room, for encrypted rooms as far as the
      messages can be read. *Done 2026-12-23* with the look for older
      messages ([D434](docs/architecture.md#decision-records)): it loads
      through the event cache, whose events the SDK counts. The limits
      are its own: the latest 50 rooms that may hold one, about 90
      events back in each until the user asks for more. The homeserver's
      `highlight_count` is no help, since Synapse sends 0 for it under
      simplified sliding sync. Test: `kyubi-matrix`, `looks.rs`,
      `it_finds_what_the_homeserver_counted`, and in the running app.

- [x] The tests of what an address says (AF-1 to AF-11, component 167,
      and PD-17 to PD-19, component 126), by neither Verus role and by
      somebody who has not read the specification functions of
      `kyubi-core::address_facts` and `kyubi-core::privacy_audit` (D77),
      written from
      [D980 to D982](docs/architecture.md#decision-records), IANA's
      registries and the format of a table in
      [verification.md §167](docs/verification.md#167-what-an-address-says),
      in `kyubi-ui`: both ends of every block of the registries and the
      addresses beside them; random tables, whole, broken off and
      damaged, asked through `look_up` in pairs with different values,
      against a naive reader over a list of ranges, with IPv4 addresses
      written both ways; every kind under every route and value of
      `privacy.expect_vpn`; random runs of marks; and the dashboard's
      finding, dismissed and seen again from another network, and again
      from the first after a check that saw another, one that failed and
      one of another account (`is_over`). The row in
      [Property tests in the shell](docs/verification.md#property-tests-in-the-shell)
      is to be added with them. Done when they fail on the frozen spec's
      stub bodies and pass on the proved ones. Done 2026-12-26 in
      `crates/kyubi-ui/tests/core/address_facts.rs` and
      `view_tests/privacy.rs`, by the shell's author: the five tests of
      AF-1 to AF-11 fail on the stub bodies of the frozen spec and pass
      on the proved ones.

- [x] **A log cell's whole value in a tooltip.** The log viewer's cells
      are cut at their column's width, and the details cell at 600
      characters, so a long value could be read only in the fields under
      the table, and a long source or account nowhere. Asked for by the
      owner. *Done 2026-12-26:* resting the mouse on a cell, or on one
      field in the details cell, shows it whole, up to 1,200 characters,
      and a line over the fields under the table gives the other cells
      whole for the keyboard
      ([LogViewer](docs/ui-and-keyboard.md#logviewer)). Test:
      `view_tests/log_view.rs`, `a_cells_whole_value_is_in_its_tooltip`,
      which also reads the rendered accessibility tree and finds no
      value in it, and in the running app on Linux.

- [x] Remove link types with the Windows package
      ([D712](docs/architecture.md#decision-records)).
      *Done, 2026-12-26:* `kyubi.nsi` deletes `Kyubi.Link`, `kyubi` and
      `matrix` of the user's classes where their command starts the
      removed program, and with the first of them Kyubi's line among the
      programs for links. `try.ps1` writes such entries, and one of
      another program, and looks for them after the removal.

- [x] The privacy dashboard's button that checks the user's own older
      photos (D584, Q870), a button for each account. Its line says how
      many pictures a check would download and that the homeserver sees
      each download, and while a check runs, how many are left, with
      *Stop*. An account with none to download has no line, and nothing
      says that the other pictures are clean. What a check found, and
      what was found before, is one finding that opens the newest
      message. Tested 2026-12-26 by
      `view_tests::privacy::older_photos_are_checked_from_their_line`
      and `pictures_that_say_a_place_are_a_finding`.

- [x] Connections prefer post-quantum key exchange (2026-12-23,
      [D720](docs/architecture.md#decision-records)).
      `network.key_exchange`, `post-quantum` by default or `classical`,
      per profile and account. Evidence: `kyubi-net`'s `tls::tests`
      (servers with and without the hybrid, P-256 alone, TLS 1.2 alone)
      and `kyubi-e2e`'s `tls` tests, which read the ClientHello of
      `direct`, `proxy` and `tor-external` clients.

- [x] The mutation pass of component 119 (verification.md section 119,
      [D84](docs/architecture.md#decision-records)), by neither Verus
      role (2026-12-25). Evidence: the ledger entry "Reading a room, the
      mutation pass": the 25 mutants that nobody had run are rejected,
      and the entry says which of them only break the proof.

- [x] The Unix startup check of file modes. *Done 2026-12-23* by the
      check of the data folders
      ([D633](docs/architecture.md#decision-records), ST-23), on Unix
      and on Windows. At a start kyubi looks at `<config>`, `<data>` and
      `<cache>`, closes what others may reach, and refuses a folder of
      another user ([D825](docs/architecture.md#decision-records)) or
      one that others can still write to. The folders in them are not
      looked at one by one, since nobody else gets through a closed one.
      Tested: `kyubi`'s `folders` tests, on Linux and Windows.

- [x] The tests of folders, moves of the keys, the lock and log files
      (ST-23 to ST-30, LK-1 to LK-6 and LE-1 to LE-10), and of the
      permit for received files (RF-12 to RF-17). *Done 2026-12-25* by
      an agent that read no specification function
      ([D77](docs/architecture.md#decision-records)): 27 tests in
      `kyubi`'s `core_rules_tests` and two in `kyubi-ui`'s
      `tests/core/received.rs`. All 29 pass on the proved functions and
      fail on the frozen spec's stub bodies. They disagreed with the
      proofs nowhere.

- [x] The independent tests of the person panel, the status bar and
      quiet with its reasons, by neither Verus role (D77). Done
      2026-12-25: `person_props.rs`, `person_props_library.rs` and
      `push_rule_reasons.rs` in `kyubi-matrix`'s tests and
      `status_bar_props.rs` and `quiet_props.rs` in `kyubi-ui`'s, 38
      tests. No function does other than the design says; what the
      design leaves open is in their entry of the
      [ledger](docs/verification-ledger.md). They were not run on the
      frozen specs' stubs: 366 mistakes were planted in the functions'
      answers instead, and all but two caught.

- [x] Attachment review, what the audit found and was left (2026-12-25,
      audit batch [AT](docs/audits/2026-12-16-core-specs/AT.md); AT-2
      and AT-4 are in "Pictures are sent by default"). AT-3: kyubi's own
      walk cleans an audio file by the core's keep lists, and `lofty`
      reads the result too
      ([D796](docs/architecture.md#decision-records), B807). AT-6: the
      contract says, as the code does, that kyubi's own orientation
      block is no finding.

- [x] The time a message arrived
      ([D709](docs/architecture.md#decision-records)), which the owner
      asked for on 2026-12-23. Done 2026-12-25: the tooltip of a
      message's time says "Received" under "Sent" where they are a
      minute or more apart, so does `g n`, and a message is marked as
      late by it where it is known. Which events have a time, and which
      of them say that a message was late, is verified in
      `kyubi-core::message_arrivals` (TI-14 to TI-24). Tested:
      `kyubi-matrix`'s `account::arrivals::tests`, among them that the
      record is read back after a start, is sealed for its room and goes
      with it, and that a start of the sync or lost answers make up
      nothing; and `kyubi-ui`'s
      `row_notes::a_time_says_when_the_message_came_in`.

- [x] Onion addresses that end in a dot, and certificate checks under
      "IPv4 only" (2026-12-23, B802 and B803 in
      [docs/bug-ledger.md](docs/bug-ledger.md)). An onion homeserver or
      redirect written with a dot after it is refused under every policy
      ([D822](docs/architecture.md#decision-records), NP-10 and EG-28),
      and with `network.direct.ipv4_only` on, the operating system
      fetches no revocation data (Q386, EG-29). Verified in
      `kyubi-core`; tested apart from the specification in
      `kyubi-matrix`'s `tests/policy.rs` and `kyubi-net`'s
      `tests/client.rs` and `tests/route.rs`.

- [x] Feature switches that mean what they say
      ([D650](docs/architecture.md#decision-records)). Done 2026-12-23:
      spaces have no switch, pins, polls, threads, reporting and
      broadcast keep theirs, and what off left behind is gone (B650 to
      B654). Evidence: `kyubi`'s
      `features::tests::a_switch_says_what_off_means_and_basic_parts_have_none`
      over the linked modules, `kyubi-ui`'s
      `workspace::view_tests::switches`, and
      `a_setting_that_is_gone_leaves_its_file_readable` in
      `kyubi-settings` for a value of `features.spaces` left in a file.
      The one exception, an open thread panel, is an item under Feature
      modules.

- [x] Packages for Windows and Linux
      ([D800, D826](docs/architecture.md#decision-records)).
      *Done 2026-12-23*: an installer for one Windows user and an
      AppImage, unsigned, with `kyubi` and `kyubi-tor`, made by
      `packages.yml` on each landing and on a version's tag, with
      SHA-256 sums. Neither looks for updates. A removal leaves the
      user's data and says where. `scripts/package.py` refuses a program
      that holds the automation endpoint, a build path or an unknown
      library. Evidence: `packages.yml` run 51409741276 installed,
      started, updated and removed both, on Windows Server 2025, Debian
      12 and 13, Ubuntu 24.04 and 26.04, Fedora 45, openSUSE Leap 16.0
      and Arch. Not tried: a Windows 10 or 11 desktop, and the build of
      a tag, since there is none yet.

- [x] Build paths in a release binary. A release build embedded the
      paths of the machine that built it: the cargo registry under the
      building user's home and the checkout. *Done 2026-12-23*
      ([D801](docs/architecture.md#decision-records)):
      `scripts/release_build.py` renames them, for `app.yml` and
      `just release-check`, and `scripts/build_paths.py` fails both on a
      program that still holds one. Evidence, 2026-12-23: the CI builds
      of both programs for both systems passed the scan, which finds
      thousands of paths in an unrenamed build.

- [x] The restore tests' stop hang came back after the re-ask fix
      (2026-12-13; closed 2026-12-23). `SyncService::stop` lost its stop
      twice more on CI, on 2026-12-13 and 2026-12-17, though the room
      list's loop was asked again every 100 ms. Two changes since cover
      what was left: the encryption's loop, which nothing can ask again,
      is stopped only once the loops have run (`LOOPS_RUN`, B333), and
      an account that has not ended two seconds after it was told to
      ends with its runtime
      ([D233](docs/architecture.md#decision-records)). Evidence: the two
      tests that hung, 515 times each on 2026-12-23, twelve at a time on
      four cores: none failed, and no run of both took over 3.6 s. The
      SDK's race stays an upstream wait (`sdk-sync-stop`).

- [x] What the mouse cannot do yet (built 2026-12-23,
      [D200](docs/architecture.md#decision-records), D810, D811, the
      table in
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#for-newcomers-and-power-users-alike)).
      A filter that matches nothing offers a button that clears it, and
      the field has one; verification opens in the one place and is kept
      once used; the crate's description no longer says keyboard-driven.
      A survey of every registered action added a menu on the window
      bar's mark and one for the log, "Create a poll" and "Report room"
      in the menus, "Mark all" under the members and a double click on a
      divider. Evidence: `kyubi-ui`'s `workspace/mouse_alone_tests.rs`,
      `the_search_is_emptied_by_mouse`, `the_filter_is_emptied_by_mouse`
      and `do_not_disturb_is_switched_by_mouse`.

- [x] The palette lists what was run lately first (KT-4, D334, component
      100), and the key list waits as long as
      `controls.keyboard.which_key_delay` says (KT-10, B686). Done
      2027-01-02: the specification (HY-1 to HY-8) is audited and
      proved, `palette/recent.rs` numbers the commands, and
      `workspace/palette_tests.rs` tests the palette. The property test
      of component 100 is `kyubi-ui/tests/core/recent_props.rs`, by
      neither Verus role (D77); it was written against the proved bodies
      and not run on the frozen spec's stubs, but refuses nineteen wrong
      variants.

- [x] The privacy dashboard's second part: when an account is connected
      ([plan](docs/plans/privacy-dashboard.md),
      [accounts-and-crypto.md](docs/accounts-and-crypto.md#states),
      [D594 to D596](docs/architecture.md#decision-records)). Built
      2026-12-25: an account is paused and connected in its place by
      hand, has a start mode, and pauses by itself when unused; and
      profiles of one group never run at the same time, with a random
      wait between them. The decisions are the verified
      `kyubi_core::connect_when` (CW-1 to CW-18), and the shell asks
      `privacy_audit::devices::renewed` (PD-15, PD-16) in place of a
      decision of its own. Checked by `kyubi-matrix`'s
      `tests/pausing.rs` against a mock server and by the view tests
      `workspace/pausing_tests.rs` and `stage_tests/apart.rs`.

- [x] The privacy dashboard's first part
      ([plan](docs/plans/privacy-dashboard.md),
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#the-privacy-dashboard),
      [D590 to D593](docs/architecture.md#decision-records)). Built
      2026-12-23: a view that lists what the accounts of the window's
      profile give away, by the verified `kyubi_core::privacy_audit`
      (PD-1 to PD-14), from what kyubi knows by itself and from what an
      account's homeserver answers when the user presses Check; the way
      to each remedy; dismissals sealed in `windows.enc`; and the count
      of serious findings in the status bar. Checked by the view tests
      in `view_tests/privacy.rs`, and against a mock server by
      `kyubi-matrix`'s `tests/exposure.rs` and `tests/room_settings.rs`.

- [x] Prove the privacy audit
      ([component 126](docs/verification.md#126-the-privacy-audit), D590
      to D593). Its spec is frozen and its bodies are stubs that list
      nothing, so the dashboard shows nothing until then. The
      verus-auditor's findings were answered and the spec frozen again
      on 2026-12-23 (D89). Done when PD-1 to PD-14 are proved and the
      ledger says so.

      Done 2026-12-23: the nine functions and the fourteen lemmas are
      proved; the whole crate gives 7,773 verified and 0 errors under
      `--no-cheating`, and `verus-api-check.py` 0 findings (ledger entry
      "The privacy audit, verified"). `audit` goes through the rooms
      once.

- [x] The end-to-end test
      `outage::a_recovered_account_starts_its_delays_over` fails now and
      then on Windows, on changes it cannot reach: three times on
      2026-12-20 and 2026-12-21, and again on master on 2026-12-23 (job
      158252280504; [check-ledger.md](docs/check-ledger.md) has the
      first three). The account came back after 4.0 s, 1.7 s and 1.4 s
      where the test allows 1.2 s. Inferred, not shown: the test waits a
      fixed 500 ms after `Syncing` for the room list's `Running`, which
      starts D107's delays over, and a slow runner reports it later.
      Intended outcome: the test waits for the reset itself (an event or
      log line saying the count started over) rather than a fixed span.
      Done when the cause is shown and the test passes 20 Windows runs
      in a row.

      Done 2026-12-26. It stopped a landing on Linux too (job
      160595633432, 1.7 s). The limit measured the SDK as well: a
      sliding-sync request that fails is tried again after 0.5 s and
      after 1 s more before the service reports a failure, and the log
      of a run shows a restart that met such a try take 1.5 s with a
      delay of 89 ms armed. The test now reads the count of failures at
      each delay armed (`account.sync_restart_armed`), so the first of
      the second outage must be 1, and how long anything takes doesn't
      matter. It passed 190 runs in a container, 40 of them at a time,
      and 25 runs in a row on Windows; with the reset taken out of the actor it fails.

- [x] The name typed at login does not reach the log (2026-12-23,
      [D823](docs/architecture.md#decision-records), Q329). matrix-sdk's
      record "Logging in" held it in the field `identifier`, which the
      logging layer drops now by its name, as it does the SDK's device
      ID and key fields. `kyubi`'s `logs::tests` pin the dropped names
      and feed the layer the SDK's shape with a localpart, an email
      address and a number.

- [x] No read receipt from behind a dialog (2026-12-23, Q383 (b), B804
      in [docs/bug-ledger.md](docs/bug-ledger.md)). While the palette, a
      dialog or question, a menu, the key hints, the image viewer, the
      profile switcher or, in a narrow panel, the member or thread list
      lies over the messages, one that comes is not marked read; once
      the user is back, it is. A receipt that was on its way before may
      still take in a message that came just after: that is Q383 (c), in
      "Receipts and typing notices". Verified in `kyubi-core` (SA-2,
      SA-18), tested in `kyubi-matrix`'s `tests/send.rs` and in
      `view_tests/reading.rs`.

- [x] Say that a deletion is being repeated (2026-12-23, B208,
      [D794](docs/architecture.md#decision-records)). matrix-sdk repeats
      a redaction for up to 15 minutes while the homeserver answers with
      a fault. After 15 seconds the bar over the composer says that it
      is still on its way (ME-13), and a room whose queue the SDK keeps
      locked meanwhile holds up no other room. `kyubi-matrix`'s
      `message_edits` tests answer `/redact/` with 503.

- [x] Ask before one of the user's accounts reaches another (2026-12-23,
      [D821](docs/architecture.md#decision-records), Q312, Q239). An
      invite to another account kyubi holds, of whichever profile, and a
      new direct chat with one ask first, each time, naming both
      accounts and what their homeservers see: the invite dialog,
      `/invite` also with `--yes`, a link, `/msg`, the navigator's
      dialog, the members view, a person's panel and the note to a
      file's sender. A verification with one is refused across profiles
      too. Proved in `kyubi-core` (KV-23 to KV-25); a refusal sends
      nothing on every route (`kyubi-matrix`'s `own_invites::` and
      `moderation::`, `kyubi-ui`'s `own_asks_tests::`). The test by
      neither Verus role is
      `own_accounts::an_own_account_is_reached_after_a_yes_to_that_question`:
      every pair of four IDs against every list of up to three and one
      not read, both steps and every agreement; it fails on the frozen
      spec's stubs and passes on the proved bodies.

- [x] Profiles hold accounts
      ([D37](docs/architecture.md#decision-records)). The property is
      LT-44 to LT-51, proved, and the profile switcher (D240 to D242,
      2026-12-23) moves an account between profiles and closes its
      panels in the old one. That the shell calls the checked edits
      alone is part of the open item "The owner's answers to Q145 and
      Q195".

- [x] Take the second independent mutation pass's findings to the
      verus-specifier. Each finding of the second and the fourth pass is
      answered in the [ledger](docs/verification-ledger.md) (2026-12-14
      and 2026-12-15). What the next pass has to run again is a line of
      the open item "The independent mutation pass over the components
      proved since 2026-12-17".

- [x] Check every open item of the sections Workspace, Accessibility,
      Verified core, Testing and automation, and Feature modules against
      the code, the tests, the ledger, CI's runs and the Git history
      (2026-12-23). Finished items came here with a line of evidence,
      and the others were cut to what is left. What was cut, history of
      the work included, is in `TODO.md` at `3bd7712e`. Not checked by
      running anything: the tests named are those CI runs on
      `origin/master`.

- [x] A workspace as its description, for saving (LT-53 to LT-55).
      Proved on 2026-12-13, 2026-12-14 and, for D110, 2026-12-18. The
      session's saves (`kyubi-ui`'s `workspace/session.rs`) and
      `workspace::SaveLayout` (`workspace/saved_layouts.rs`) call
      `describe`. Its independent test is part of the open item
      "Property tests for saved window layouts".

- [x] Masked inputs for login and the account manager. The password, the
      recovery key and the passphrase fields are masked and publish no
      value: the a11y tier's `the_password_field_is_masked`, the item
      "Masked inputs: the verification panel's recovery-key field"
      below, and `kyubi-ui`'s `unlock.rs` (`masked_field`).
      `account_manager::Recover` takes its key as an argument for
      automation alone, and the recovery panel is where a user types it.

- [x] The second checks of the log table's order and of LR-13. Evidence:
      `crates/kyubi-ui/src/log_order_tests.rs` and
      `crates/kyubi/src/logs/holds_secret_tests.rs`, by neither Verus
      role.

- [x] The room order's property test, and the tab of direct messages'
      (RO-1 to RO-8, RL-10, RL-11, RL-14, RL-23 and RT-8). The tests in
      `crates/kyubi-ui/tests/core/room_tree.rs` and
      `crates/kyubi-matrix/tests/room_list.rs` fail on the frozen spec's
      stubs and pass on the proved bodies in every landing's test job
      since 2026-12-22.

- [x] Specifications that say the wrong thing, from the one-time audit
      ([core specs, 2026-12-16](docs/audits/2026-12-16-core-specs.md)).
      Every finding was specified again, audited, proved and wired
      between 2026-12-19 and 2026-12-23 (the ledger's entries of those
      days). The owner's answers to Q366 to Q381 are open in
      [open-questions.md](docs/open-questions.md#for-the-user), and the
      second checks that are missing are items of their own.

- [x] Every other verified component, in
      [verification.md](docs/verification.md): each component this item
      named is specified, proved and called. What newer components still
      lack has an item for each.

- [x] Shell-side decisions of the M6 wiring (2026-12-05). Each decision
      the item named is the core's and asked by the shell (SA-15, SH-13
      to SH-15, NT-18 to NT-20, `kept_tab_after`), with its view tests.

- [x] Which timeline rows are newly failed sends, and when a Tor
      connection is lost (AN-10 and AN-11). Proved, wired on 2026-12-22
      (`announcer::failed_in`,
      `a_send_is_heard_when_it_fails_and_not_again`) and tested by
      neither Verus role in `kyubi-ui`'s `announce_runs_tests.rs`. The
      readings are [Q315 and Q317](docs/open-questions.md#for-the-user).

- [x] The composer's `enter` (SL-12 and SL-13). Proved on 2026-12-12 and
      asked on every press of either key; the open menu is passed and
      `Accept` carried out since 2026-12-22
      ([D410](docs/architecture.md#decision-records)). Evidence:
      `composer_tests::sl12_enter_accepts_the_selected_completion_and_otherwise_sends`
      and
      `view_tests::composer::enter_and_secondary_enter_send_from_either_composer`.
      The twelve menus with no selected entry, which the app never
      shows, wait for [Q271](docs/open-questions.md#for-the-user).

- [x] The session test
      `session_tests::a_read_file_is_restored_set_aside_and_saved`
      failed at a seed of its own. The cause is in
      [check-ledger.md](docs/check-ledger.md), and the test calls
      `allow_parking` since. It passed with 50 seeds on Windows and on
      Linux in each of the 25 landing runs completed from 2026-12-22 to
      2026-12-23.

- [x] Kyubi's data on Windows in the folder that does not roam (B621).
      Built 2026-12-23 ([D792](docs/architecture.md#decision-records)):
      `<data>` is `ProjectDirs::data_local_dir`, and a start moves the
      data of an earlier version there before anything opens them
      (`crates/kyubi/src/data_move.rs`, over the verified
      `kyubi-core::data_move`). Tested over real files on one volume and
      as if on two, killed at every change, twice in a row; with a full
      disk, a folder in use, a new folder that is not the copy, and with
      a key file, a sealed file and an encrypted database that open
      afterwards; `next_step` over all 125 inputs.

- [x] kyubi's single-instance lock on `<data>` (from "The automation
      endpoint and `kyubi-ctl`"). Built 2026-12-23
      ([D790](docs/architecture.md#decision-records), B800): kyubi takes
      the operating system's lock on `<data>/kyubi.lock` before it reads
      the settings or a key and holds it until its accounts have ended
      (`kyubi_platform::hold_instance`), and a second start waits eight
      seconds, says that kyubi is running and ends with code 2. Tested:
      `a_second_kyubi_is_refused_and_touches_nothing` runs the binary on
      a data directory another process holds, and `instance` in
      `kyubi-platform` kills the holding process. `kyubi-ctl` judges an
      instance alive from the lock and removes the file a crash left
      (`a_file_a_crash_left_is_no_instance`). Left: on Linux, a kyubi
      started from the desktop says why it ends on standard error only,
      until a second start hands over to the open window.

- [x] The passphrase's property test (ST-4, ST-8, ST-9 and ST-18 to
      ST-22), by neither Verus role (D77). Done 2026-12-23:
      `kyubi-matrix`'s `tests/passphrase_props.rs`, 19 tests, from D392.
      It found no start that loses or ignores a key, over every input
      and over random histories of one data directory.

- [x] The property tests of moderation, of joining and leaving a room,
      and of the identity reset, by neither Verus role (D77). Done
      2026-12-23 by three agents that had read the design and not the
      specification functions: `moderation_props.rs` (MO-1 to MO-23, 22
      tests, against ruma's power levels and server access lists),
      `membership_props.rs` (JL-1 to JL-5, JL-7 and RL-24, 8 tests) and
      `identity_reset_props.rs` (IR-1 to IR-11, IR-13 to IR-26, 16
      tests, over every reachable stage) in `kyubi-matrix`'s tests. No
      test shows a function doing other than its record says. They were
      not run on the frozen specs' stubs: 178 mistakes were planted in
      the functions' answers instead, always refusing and always
      allowing among them, and all but two caught; those two concern a
      space not joined that `m.direct` names, which the design did not
      settle and now does, with a test. What the actors send is in
      `moderation.rs` and `membership.rs`, and what the next sync brings
      after a leave in `kyubi-e2e`'s `membership.rs`.

- [x] Emoji in the composer and the other input fields (2026-12-23,
      [D640](docs/architecture.md#decision-records), B641). They are
      drawn in the face `appearance.emoji` names, with the caret, the
      selection and the wrap by its widths, and a sender's name is
      measured with it too. Evidence: `kyubi-ui`'s
      `view_tests::typed_emoji::typed_emoji_are_laid_out_in_the_emoji_faces`
      and `emoji::faces::tests`, and on Windows
      `a_typed_emoji_is_drawn_from_the_setting_s_face` in
      `crates/kyubi/tests/faces.rs`.

- [x] One device of a person can be blocked (2026-12-23,
      [D444](docs/architecture.md#decision-records), Q740). The profile
      view's *Block* button and `shift-b` ask first, for one account or
      for all of the profile's that share a room with the person, and
      the device gets no key from the next message on under every value
      of `encryption.send_to`, for which `crates/matrix-sdk-crypto`
      patches upstream. Evidence: `kyubi-matrix`'s `device_block` tests
      with real keys and the four of `person` that block a device, and
      `kyubi-ui`'s `view_tests::device_blocks`.

- [x] Late answers that move the focus (2026-12-23, B301 and B801 in
      [docs/bug-ledger.md](docs/bug-ledger.md)). An answer opens a room,
      a message or a thread only where the user still is where they
      asked: the same panel has the focus, shows the same, and nothing
      over it has the keys (`Workspace::still_asking`). It holds for a
      pinned message, a followed link, the thread of a message and a
      direct chat from the member list. What the user agreed to, a room
      joined or a chat made, is done all the same, and the status line
      says so. `view_tests/late_answers.rs` and
      `a_chat_that_comes_late_moves_no_focus` answer late.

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

- [x] Names of uploaded files that differ
      ([D583](docs/architecture.md#decision-records), component 17).
      Done 2026-12-23: `privacy.attachments.filename_mode` with
      `neutral` (default), `random`, `hash` and `original` in place of
      `keep_filenames`, and the same choice in the review dialog for
      each send. The hash is SHA-256 over the bytes that are uploaded,
      after stripping, turning and re-encoding. Proved: AT-42 to AT-46.
      Tested: `kyubi-matrix`'s `attachments::a_hash_is_of_what_is_sent`
      and `message_edits::a_file_is_sent_under_the_name_that_was_shown`,
      `kyubi-ui`'s `attaching::a_file_is_named_by_keys_or_by_clicks`.

- [x] Sealed settings edited as text, and from a terminal
      ([D620 to D623](docs/architecture.md#decision-records),
      [configuration.md](docs/configuration.md#editing-sealed-settings-as-text)).
      *Done 2026-12-23*: "Edit as text" for an account, a room or a
      space, each save applied, and `kyubi config edit`. Evidence:
      `kyubi-ui`'s `text_edits_tests` and
      `room_settings_tests::a_rooms_settings_are_edited_as_text`,
      `kyubi`'s `edit_text::tests` and `tests/edit.rs`, and
      `kyubi-settings`' `edit_dir::tests`; and both scopes edited in the
      running app with two accounts of a local server.

- [x] The palette lists what a query names (B550, built 2026-12-23,
      [D550](docs/architecture.md#decision-records), component 122).
      `logs` lists "Open the log" first and no command that only has the
      letters. Evidence: `kyubi-ui`'s
      `palette_tests::a_word_lists_only_the_commands_that_have_it` and
      `command_search_tests`, 4,000 random lists against a model.

- [x] The wrong-account guards' independent test (WA-1 to WA-7,
      component 102, D77). *Done 2026-12-23*: `read_only_acts` in
      `kyubi-matrix`, `wrong_account_pastes` in `kyubi-ui`
      ([verification.md](docs/verification.md#property-tests-in-the-shell),
      the row "Wrong-account guards"). They pass on the proved bodies
      and fail with a wrong answer planted in each; the spec's stubs
      were not run again. They found B476 to B478, fixed in the same
      commit.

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

- [x] A completion replaces the whole word the caret stands in
      ([D413](docs/architecture.md#decision-records)), 2026-12-26: for
      people, rooms, emoji, commands and what a command takes, by the
      core's `word_end` (CM-14). One `undo` takes it back together with
      its space. Tested by
      `view_tests::completion::an_entry_replaces_the_whole_word`.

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

- [x] Text files on their cards and in the media viewer
      ([D570, D571](docs/architecture.md#decision-records),
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#text-files-in-the-viewer)),
      and the property test of component 124 (TF-1 to TF-21). Done
      2026-12-23: a text file's card has its first lines, and the viewer
      shows the whole of it with numbers and highlighting, or a Markdown
      file rendered through the messages' sanitizer, with nothing
      fetched. Proved: TF-1 to TF-21. Tested: `kyubi-ui`'s
      `view_tests/text_files.rs` and `tests/core/text_file.rs`, which
      fails in all 15 tests on the frozen spec's stub bodies and passes
      on the proved ones; `kyubi-matrix`'s `it::texts` and
      `markdown_file`. Seen in the running app on Linux, light and dark.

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

- [x] What an invitation's page still left out
      ([D282, D283](docs/architecture.md#decision-records)). Done
      2026-12-26: the page lists the rooms and spaces that any account
      of the profile shares with the sender, each with a badge for the
      accounts in it, and says when an account has not been read. The
      inbox's list of invitations has the facts in short since the same
      day, of the invited account alone, and says so. Tested:
      `kyubi-ui`'s `workspace/membership_tests.rs` and
      `view_tests/inbox/tabs.rs`, and `kyubi-matrix`'s `person` tests.

- [x] An invitation says what this device knows of its sender
      ([D282](docs/architecture.md#decision-records),
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#invitations-and-leaving)).
      Done 2026-12-23: the page says whether the account has verified
      the sender, whether the room is encrypted and which rooms and
      spaces are shared, cuts what the sender wrote, asks no server, and
      opens the profile on `u` or a click. The core cuts and picks (JL-8
      to JL-10, verified). Tested: `kyubi-matrix`'s `membership` tests
      and `kyubi-ui`'s `workspace/membership_tests.rs`. Left, as an open
      item: the independent tests of component 95.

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
      is open under *Verified core*, and the "New messages" line came
      with [D520](docs/architecture.md#decision-records).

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
      for each theme and switch). Done 2026-12-20: landed as `a8b711722`
      (the frozen spec), `222093798` (the proof and D120) and
      `e1347d85a` (the shell), each through `just land` with CI whole,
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
      this item first said) and 50436711571 (2026-12-19, on `119279b80`)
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
      After landing (b40e0859): `on-ci.yml` on Linux and Windows (runs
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
      module's `Gate` and its `labs.<id>` flag's metadata (the switch is
      `ModuleFlag` when it names the module's own flag key; a module
      with no flag reads as on by default and `replace`, which is the
      core's `flag_as_read` since 2026-12-05, RG-12), and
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
      endpoint for `hello` (and, since D790, the single-instance lock).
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
    as built; and anew on 2026-12-26: no finished feature has a switch
    ([D651](docs/architecture.md#decision-records)). Nothing is left of
    it.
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
