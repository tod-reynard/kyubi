# Bug ledger

The record of every defect found in kyubi, however it was found, and of
the check that would have found it first (D105 in
[architecture.md](architecture.md#decision-records)). Read with
[check-ledger.md](check-ledger.md), which records the checks that
failed, and [verification-ledger.md](verification-ledger.md), which
records the exec bugs a failed proof exposed. Over time it says which
kinds of check pay for themselves.

Add the entry in the commit that fixes the bug, or in the commit that
records it as a `TODO.md` item. Entries are never deleted; a bug found
again after a fix is a new entry that links the earlier one.

## How to write an entry

Add a `###` section under *Entries*, newest last, titled
`B<n>. YYYY-MM-DD, <what goes wrong>`, numbering on from the last entry.
Then these fields, writing "none" rather than leaving one out:

- **Found by**: a check (link its check-ledger entry), a failed proof
  (its verification-ledger entry), an audit, the `shell-reviewer`, the
  owner using the app, an agent reading code, or upstream.
- **Where**: the crate and module, and whether the code is verified
  (`kyubi-core` or an island), unverified shell, or a dependency.
- **What goes wrong**: the behaviour and what triggers it, with no
  identifier from a real account.
- **Since**: the commit that brought it in, if known.
- **Would have caught it first**: a check that someone who had never
  heard of this bug would have written, and that would have found it
  before whoever did. Name both halves: what the check generates (random
  action sequences, fuzzed input, injected faults, thread interleavings,
  an idle run, every OS) and what it judges by without knowing the
  answer in advance (an invariant, a round trip, two outputs that must
  agree, a rate budget, a proof's property, no panic). Link its family
  in [the table below](#checks-the-entries-call-for), adding a family
  when none fits. A test that replays this bug's own trigger is not an
  answer; it goes under *Regression test*. If no general check would
  have come before the finder, say so. Say whether the check exists now.
  This is the field the ledger is for.
- **Regression test**: the test added so this bug cannot come back, or
  "none" and why.
- **Fixed by**: the commit, or the open `TODO.md` item.

## Checks the entries call for

Each family is a check that finds bugs nobody has described yet. A
family that keeps collecting entries is where checking effort should go
next; one that never does is a candidate to stop paying for. Rows were
written on 2026-12-19, when the owner pointed out that the first
entries' answers named each bug's regression test rather than a general
check. B18 to B55 were answered again the same day, which added the rows
I, T, V, A and E. The bugs of Fable's second look of the same day, B57
to B65, added the rows L and D.

Most of B18 to B55 are defects in verified specifications: a proof shows
that code meets its spec, not that the spec says what the design means.
The checks that find those are I, V and A. The one-time audit of
2026-12-16, which found B18 to B37, was A run late; most of what it
found is answered under I or V, which would have come before it.

| Family | Generates | Judges by | Entries | Exists |
|---|---|---|---|---|
| W. Workspace walk | random sequences of actions, keys, pointer moves and window resizes over a fixture workspace, with background events (records, list reorders, an account removed) between any two steps, a draw and a key dispatch among them, and any fallible dependency or OS call failing at any call | the frame drawn equals the frame a forced full redraw draws; what is drawn agrees with each panel's `Snapshot`; the entry a panel says it has selected is drawn inside its panel; every state kept per panel names a live panel; the focused element is drawn and takes keys; a key or press acts on the entry last drawn selected, and on nothing that is not drawn; what the UI claims (snapshot, settings, status line) is what is running; state tied to a selection refers to what is selected; save then restore gives the same workspace; no region draws a frame with nothing drawn in it; an entry the palette offers changes the snapshot, asks an account or says something | 279: B3, B5, B8, B9, B10, B12, B13, B14, B15, B38, B60, B62, B66, B67, B68, B69, B70, B72, B73, B75, B76, B77, B78, B79, B84, B87, B99, B100, B115, B117, B124, B125, B128, B155, B156, B160, B161, B162, B163, B175, B176, B180, B181, B187, B188, B189, B190, B191, B192, B194, B196, B198, B199, B201, B202, B203, B204, B205, B209, B210, B213, B218, B219, B221, B223, B225, B228, B229, B230, B233, B235, B236, B237, B239, B241, B242, B243, B246, B247, B266, B273, B277, B278, B280, B281, B282, B301, B303, B304, B310, B311, B312, B313, B314, B315, B322, B323, B324, B325, B330, B332, B344, B345, B346, B347, B349, B351, B352, B358, B359, B381, B382, B385, B391, B394, B396, B401, B402, B406, B408, B420, B421, B422, B423, B424, B425, B426, B431, B432, B433, B434, B435, B436, B440, B441, B442, B443, B462, B463, B464, B466, B467, B468, B469, B471, B480, B481, B491, B493, B497, B498, B499, B504, B513, B530, B541, B542, B544, B545, B560, B561, B563, B565, B567, B568, B584, B587, B589, B590, B591, B593, B594, B596, B598, B599, B610, B615, B616, B622, B625, B626, B650, B652, B654, B672, B698, B699, B710, B711, B715, B720, B721, B722, B723, B726, B742, B746, B748, B757, B761, B762, B763, B764, B780, B782, B801, B820, B821, B868, B920, B924, B930, B931, B934, B935, B936, B958, B961, B962, B963, B964, B965, B990, B991, B992, B1010, B1016, B1018, B1019, B1020, B1021, B1022, B1024, B1025, B1027, B1028, B1029, B1040, B1060, B1061, B1062, B1063, B1064, B1065, B1067, B1071, B1073, B1100, B1116, B1134, B1135, B1152, B1161, B1162, B1164, B1165, B1166, B1167, B1169, B1181, B1205, B1208, B1209, B1210, B1211, B1212, B1215, B1216, B1218, B1246, B1251, B1269, B1272, B1299, B1345, B1412, B1413, B1420, B1421 | yes, since 2026-12-19: `kyubi-ui`'s `workspace/walk_tests.rs`, layer 5 of [testing-and-automation.md](testing-and-automation.md#5-property-and-model-based-tests), in every `kyubi-ui` run; `TODO.md`, "A random walk of the workspace", names the steps and rules it does not yet take; the palette's rule is judged by `workspace/palette_tests.rs` instead, over every entry from ten places |
| I. Independent tests | random inputs to a verified component, made as its callers make them and through the real library where one is involved (ruma's encoders, GPUI's keymap, matrix-sdk-ui's timeline), written by neither Verus role (D77) | an oracle written from the design, not from the spec: no byte of a planted identifier survives redaction; the library's own answer agrees with the component's; the design's sentences hold after every step | 78: B18, B19, B20, B27, B28, B29, B30, B31, B32, B33, B34, B35, B36, B37, B42, B43, B46, B47, B50, B57, B61, B63, B64, B96, B97, B150, B151, B152, B209, B231, B255, B260, B261, B263, B264, B265, B267, B268, B270, B272, B274, B275, B290, B353, B388, B403, B404, B409, B430, B502, B505, B512, B713, B724, B727, B740, B747, B951, B1011, B1017, B1068, B1091, B1092, B1156, B1270, B1271, B1273, B1274, B1275, B1276, B1278, B1279, B1305, B1306, B1308, B1309, B1310, B1311 | in part: `conflict_tests` for the keymap's conflict findings since 2026-12-19, and `announce_tests.rs` with hand-built diffs; the rest are planned per component in [verification.md](verification.md#property-tests-in-the-shell) and `TODO.md` |
| N. Faulty network | random faults on each account's connection at the harness relay (cuts, stalls, resets, redirects, bodies cut short, 5xx) for random spans, while the accounts send messages of random lengths | once the faults stop, every account syncs again within its bound, and every message sent meanwhile goes out once; the state shown names the fault's class; a request refused for good is named in the room it holds back | 41: B2, B4, B39, B182, B206, B207, B208, B222, B250, B252, B253, B254, B331, B458, B511, B546, B592, B670, B694, B741, B744, B954, B1066, B1112, B1117, B1151, B1185, B1260, B1261, B1262, B1263, B1264, B1267, B1268, B1290, B1294, B1295, B1317, B1337, B1339, B1340 | in part: `Relay::cut` on a fixed schedule since B2's fix; `TODO.md`, "Random faults and peer orders in end-to-end runs" |
| P. Randomised peers | end-to-end scenarios whose peer actions (key rotations, new devices, messages, requests) come in a random order, the seed logged | everything a peer sends kyubi is shown, and every peer stands at the last message they read | 16: B1, B91, B251, B457, B759, B1000, B1113, B1118, B1231, B1232, B1235, B1236, B1237, B1280, B1291, B1292 | no; `TODO.md`, "Random faults and peer orders in end-to-end runs" |
| C. Interleavings | every schedule of the threads or tasks that share a structure, through loom or shuttle | the result of the same operations run one after another | 46: B7, B51, B130, B141, B226, B240, B262, B300, B356, B380, B387, B459, B490, B501, B510, B543, B595, B612, B623, B692, B712, B714, B729, B745, B863, B901, B903, B927, B952, B1023, B1026, B1072, B1131, B1133, B1153, B1157, B1244, B1245, B1249, B1265, B1266, B1319, B1320, B1322, B1323, B1342 | no; `TODO.md`, "Interleavings of the shell's shared structures" |
| R. Library sequences | random sequences of calls through the real library | an invariant kyubi relies on (a record inside an account span carries its account; every room the client holds is listed; a call about one room changes no other) | 25: B6, B80, B127, B212, B215, B220, B224, B302, B320, B321, B611, B614, B783, B923, B925, B928, B1012, B1080, B1217, B1230, B1233, B1234, B1281, B1296, B1313 | no |
| S. Idle soak | an hour of an idle app with fixture accounts on each OS | rate budgets on log events (wakes, restarts, requests a minute) | 8: B11, B725, B781, B784, B788, B1013, B1014, B1110 | no; `TODO.md`, "An idle soak with rate budgets" |
| Q. Clean machines | the packages and the installed app, each installed, started, updated over an older version and removed on machines that never built or ran kyubi: old and new releases of several systems | it starts and shows its window, its helper answers, what the system's menu shows is complete, the user's files stay byte for byte, and nothing of the program is left behind | 8: B810, B811, B812, B813, B814, B932, B966, B1300 | yes for the packages, but for an update under a running app, since 2026-12-23: `packages.yml`, with `packaging/linux/try.sh` and `packaging/windows/try.ps1` |
| T. Account timing | runs of two or more accounts in more than one profile, under random user actions that reach several accounts (settings changes, undecryptable rows, paging keys, drags that span frames) while the shell is busy, on a virtual clock | D11's budget, read from each account's request instants: no two accounts' requests that one action caused are closer than the least gap | 14: B52, B53, B54, B55, B193, B195, B383, B384, B472, B473, B865, B1015, B1314, B1336 | no; `TODO.md`, "Account timing under D11's budget" |
| F. Fuzzers | fuzzed input to parsers and boundaries | no panic; round trips; an invariant of the output (masked text stays masked, an empty result says so) | 27: B17, B21, B22, B23, B59, B74, B140, B200, B234, B276, B392, B514, B516, B531, B570, B573, B580, B581, B620, B688, B1119, B1213, B1220, B1277, B1307, B1312, B1410 | yes, nightly (`fuzz.yml`), judging no panic, round trips and limits only |
| O. Every OS | the same tests on each OS | two outputs that describe one thing agree (the accessibility tree's key and the automation endpoint's); a name kyubi asks the platform for (a face's family) resolves there | 6: B16, B93, B126, B269, B350, B1051 | nightly only on macOS |
| V. Second statements | each rule stated a second time from the design in another form: the design's worked examples and sentences in values, cases at its corners, relational properties (a set in another order is the same set) (D77) | Verus proves each against the frozen spec | 5: B24, B25, B26, B551, B653 | yes, for properties specified or changed since 2026-12-12 (D77); older properties have them where a change touched them |
| A. Spec audit | nothing run: an agent that did not write the spec reads the design, then the frozen spec and the source of the libraries it relies on (D89) | each case the spec permits that the design rules out | 12: B40, B41, B44, B45, B48, B142, B271, B326, B482, B760, B1214, B1411 | yes, at every freeze since 2026-12-16; the one-time audit of 2026-12-16 ran it late over specs proved before |
| E. The change's own tests | the fixed cases written with a change, from its design | the outcome the design states | 74: B49, B109, B110, B173, B174, B177, B197, B238, B354, B355, B393, B405, B437, B438, B439, B550, B562, B566, B571, B572, B583, B585, B586, B597, B624, B673, B674, B690, B691, B693, B695, B696, B697, B730, B785, B786, B815, B816, B861, B862, B866, B867, B900, B902, B904, B905, B921, B922, B926, B929, B953, B959, B1070, B1081, B1090, B1111, B1114, B1182, B1184, B1200, B1201, B1202, B1203, B1204, B1206, B1241, B1315, B1316, B1318, B1321, B1335, B1338, B1346, B1400 | yes, with every change |
| L. Planted data | a session whose accounts, drafts, room names, refusal texts and module texts hold planted identifiers and text, in sessions that are and are not fixture sessions, under random endpoint requests, actions and failures | no reply, log line or record handed to the OS carries a planted byte except where the design lets it out (a reveal permit for its kind) | 16: B58, B81, B211, B407, B474, B475, B532, B582, B787, B938, B955, B1130, B1150, B1154, B1155, B1324 | in part, since 2026-12-23: `planted_tests` in `kyubi-automation`, over the endpoint's replies in sessions the core refuses and in fixture sessions; not over log lines on disk, notifications or the tree handed to the OS |
| D. Data-root states | random data roots (accounts stored under the keyring's or the fixture store's key, a harness file absent, damaged or naming other homeservers, a kyubi already running there) started with each flag and build kind | the design's start rules: the endpoint starts only when every stored account is on the allowlist, and a start the rules refuse changes nothing in the root | 6: B65, B533, B800, B1041, B1050, B1132 | yes, since 2026-12-23: `start_rules_tests` in `kyubi`, over every root as plain data and, for a development build, on disk |
| Z. Paint order | every frame a view test or the workspace walk draws | nothing is painted over an element except by its own descendants and by overlays (tooltip, menu, dialog, toast, palette); a child that overhangs its parent, such as a badge on an avatar's edge, is not painted over by the parent's border or background; an overlay stays inside the window | 9: B56, B71, B111, B116, B120, B216, B217, B671, B939 | yes, since 2026-12-19: `kyubi-ui`'s `paint::checks`, after every step of the workspace walk and callable from any view test; quads only, text and icons unchecked (`TODO.md`, "A random walk of the workspace"); overlays inside the window: the palette alone, by its own test |
| G. Text geometry | rows of random texts (display names, user IDs, times, marks) of random lengths in faces of different sizes, drawn at random panel widths, scale factors and text sizes | texts drawn on one line have their baselines painted on one device pixel row, read from the shaped lines GPUI paints and compared exactly, never within a rounding tolerance; a text is cut only where its whole width does not fit the space its layout rule gives it, and what gives way first does; every text of a line lies within the line's box; a gap between two texts is the same whatever their lengths; marks that hold one place in the rows of a list have their middles on one line; and a box as wide as what it holds has the same room at both ends | 13: B82, B83, B85, B86, B121, B390, B395, B492, B495, B496, B588, B613, B993 | in part, since 2026-12-20: two `kyubi-ui` view tests over a timeline row's head (`timeline_look.rs`); not yet over other rows or the workspace walk's frames (`TODO.md`, "Text geometry over every drawn row") |
| U. Hostile text | identifiers, names and room texts holding every class of character a homeserver may send: controls (a line feed, a tab, NUL, DEL, C1), bidirectional and format characters, combining marks, look-alikes, through every drawn text, tooltip and label | a drawn text or tooltip holds no control or bidirectional character from its input, and has exactly the lines its design gives it; each character the design escapes is escaped wherever it is drawn | 10: B88, B227, B244, B245, B269, B503, B937, B950, B957, B1115 | in part, since 2026-12-21: `id_draw`'s tooltip tests feed a line feed, NUL, DEL and a C1 control; not over every drawn text |
| M. Image sampling | every frame a view test or the workspace walk draws, at random element sizes, text sizes and scale factors (1, 1.25, 1.5, 2), with images of random sizes and with thin lines and transparent edges | each raster image is painted from a texture of the device pixels its bounds cover, give or take one: GPUI samples once per pixel without mipmaps, so a larger texture aliases; and a transparent edge is no darker than the colours beside it; and an emoji looks as the same glyph drawn much larger and averaged | 2: B92, B640 | in part, since 2026-12-21: `kyubi-media`'s `sized` tests (an even tone from thin lines, no dark fringe) and `kyubi-ui`'s `picture` tests (a picture is made at the size asked); since 2026-12-23 `crates/kyubi/tests/faces.rs` compares every 29th glyph of the bundled emoji fonts on Windows; nothing reads the sizes a frame paints (`TODO.md`, "Image sampling over every drawn frame") |
| V. Unicode corpus | every sequence of Unicode's emoji test list (fully qualified, unqualified, with `U+FE0E`) and every character a bundled text face has a glyph for, inside and between words, through every kind of site that draws text a user or a server wrote, with each `appearance.emoji` value, on each OS | Unicode's own rules: a sequence with emoji presentation is drawn from a colour glyph of an emoji face, one glyph per sequence where the face has one, and none of its ink is lost; a sequence with text presentation is drawn in the text face; under a spoiler's mask neither can be seen | 9: B89, B94, B165, B166, B168, B170, B357, B641, B1069 | no; `TODO.md`, "Every emoji sequence drawn as Unicode presents it" |
| K. Refused steps in scripts | each git push, gh call and file write of a workflow script (`scripts/land.py`, `scripts/app-install.py`) refused or failing in turn, in a throwaway repository | the script ends, says what failed, and leaves nothing held that it does not name (a lock, a moved branch, a half-installed file) | 4: B95, B171, B172, B689 | in part: `just land-test` makes up a refused deletion, a refused takeover, a refused push to master and a GitHub that gives no answer, chosen by hand |
| X. Zoom scaling | every frame of the workspace, drawn at two interface zooms in windows whose sizes have the same ratio | each element's bounds have that ratio too, but for one-pixel lines | 1: B123 | in part, since 2026-12-21: `kyubi-ui`'s `zoom_tests` measure parts chosen by hand; not over every drawn element (`TODO.md`, "Every drawn element follows the zoom") |
| Y. Accessibility contract | every frame any view test or the workspace walk draws, in a window with a screen reader connected | the tree GPUI makes for the reader: every element with a role has a name, what can be selected or pressed has a Click, no label holds an identifier, and a selection the keys move is the focused element or is spoken; and each announcement changes what the platform's adapter reads | 9: B178, B340, B341, B342, B343, B348, B1160, B1163, B1183 | yes, since 2026-12-22: `kyubi-ui`'s `workspace/contract_tests.rs`; that every announcement is a change is a unit test of the live region, not judged over every frame |
| H. Load | the workspace over synthetic accounts of the largest sizes there are (a room of 200,000 members, 5,000 rooms, a day's messages in a minute), with every view opened and every kind of event arriving | the window's thread never works longer than a set time on one event or frame | 4: B1030, B1207, B1243, B1250 | no; `TODO.md`, "Performance at scale, DWIM input composition and CI benchmarks" |
| J. Read scopes | nothing run: every place in the shell that reads a setting | every registered setting is read somewhere; a setting whose max scope is `room` is read for its room, except at listed sites with a reason | 5: B98, B651, B743, B1180, B1186 | in part, since 2026-12-26: a view test that hands the workspace a room's setting which no watch asks for stops (`only_asked_for`); the rest: `TODO.md`, "A lint for settings read in too broad a place" |

## Entries

### B1. 2026-12-12, an in-room verification request is never shown

- **Found by**: a flaky end-to-end test (check ledger, 2026-12-12,
  `a_peer_user_asks_kyubi_to_verify_in_the_room_they_share`) and the
  SDK's source.
- **Where**: matrix-sdk (upstream), as kyubi uses it.
- **What goes wrong**: a request that arrives with a new room key, or
  from a device new to kyubi, never reaches the verification machine,
  and kyubi gives no sign of it (Q247; matrix-org/matrix-rust-sdk#7490).
- **Since**: upstream behaviour.
- **Would have caught it first**: randomised peer scenarios
  ([P](#checks-the-entries-call-for)): end-to-end runs whose peers
  rotate keys, add devices, send messages and ask to verify in a random
  order, judged by "everything a peer sends kyubi is shown". The flaky
  test was such a run by accident. It does not exist.
- **Regression test**: none; the fix is upstream's and still open.
- **Fixed by**: open; the `TODO.md` item "A verification request kyubi
  cannot decrypt when its sync brings ...".

### B2. 2026-12-18, an account never syncs again after a lost network or a sleep

- **Found by**: the owner using the app; cause read in the source on
  2026-12-18.
- **Where**: `kyubi-matrix::account::actor`, unverified shell.
- **What goes wrong**: any sync error, such as a dropped connection,
  ends matrix-sdk-ui's `SyncService` loop, which the caller must start
  again; kyubi starts it once, so the account stays in `Error` until
  kyubi restarts.
- **Since**: the first sync service (M2).
- **Would have caught it first**: a faulty-network run
  ([N](#checks-the-entries-call-for)): random cuts, stalls and resets of
  each account's connection for random spans, judged by "once the faults
  stop, every account syncs again within its bound". It exists in part
  since the fix: the relay cuts on a fixed schedule, with no random
  faults.
- **Regression test**: `kyubi-e2e`'s `tests/outage.rs`.
- **Fixed by**: the landing of the branch
  `t3/fix-sync-restart-after-error`, 2026-12-18
  ([D107](architecture.md#decision-records)): the actor starts its sync
  service again after a growing delay of its own, verified in
  `kyubi-core::sync_restart`, and a lost network shows as `Offline`. The
  platform's hooks followed on 2026-12-19
  ([D111](architecture.md#decision-records)): a resume from sleep and a
  network change wake every account on Windows, which syncs again within
  0–5 s instead of waiting out its delay, unless a failure reported
  after the wake replaces that delay. Linux reports both since
  2026-12-23 ([D795](architecture.md#decision-records)). Left: the hooks
  on macOS, a long poll the network took with it, and that order
  (`TODO.md`, "The platform's wake hooks beyond Windows").

### B3. 2026-12-18, a timeline row's hover background lags

- **Found by**: the owner using the app; cause read in the source on
  2026-12-18 and confirmed the same day by the view test below, which
  fails without the element's ID (`on-ci.yml` run 50395134439).
- **Where**: `kyubi-ui::workspace::timeline_view`, unverified shell.
- **What goes wrong**: the hover style sits on an element without an id,
  so GPUI keeps no hover state for it and does not repaint on a mouse
  move; the background changes only at the next repaint something else
  causes.
- **Since**: not traced.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) judged by its stale-frame check:
  after every input of a random walk, pointer moves across the window
  among them, the frame drawn must equal the frame a forced full redraw
  draws. It needs no knowledge of which elements have a hover style, and
  it would also catch any state change that forgets to notify its view.
  gpui-pre 0.3.14's test windows give both frames (`Window::refresh`,
  `Window::painted_quads`, read in the locked source 2026-12-19). It
  does not exist.
- **Regression test**:
  `timeline_look::a_row_s_hover_is_drawn_as_the_pointer_reaches_it`.
- **Fixed by**: the commit that gives `row_frame`'s inner frame an ID
  (2026-12-18, landing "Polish the timeline, composer and tabs"); the
  live check stays open in the `TODO.md` item on the timeline's hover
  lag.

### B4. 2026-12-19, a refused redirect shows as a lost network

- **Found by**: the shell-reviewer's review of the sync-restart change
  (D90), by reading the code against reqwest 0.13.5 and `kyubi-net`'s
  redirect policy; not reproduced.
- **Where**: `kyubi-matrix::account::actor::state`, `transport_failed`,
  unverified shell.
- **What goes wrong**: every `HttpError::Reqwest` counted as a failed
  transport, so a sync whose redirect the egress policy refused, or
  whose response body failed to read, showed the account `Offline`
  although the server had answered. The restarts were the same; only the
  state and its gate phase were wrong.
- **Since**: the sync-restart change on the branch
  `t3/fix-sync-restart-after-error`, before it landed.
- **Would have caught it first**: the faulty-network run
  ([N](#checks-the-entries-call-for)), with redirects and bodies cut
  short among its faults, judged by "the state shown names the fault's
  class": an answer from the server never shows as `Offline`. It does
  not exist.
- **Regression test**: none; a reqwest error cannot be built by hand,
  and the outage tests cover only a cut connection and an answer.
- **Fixed by**: the same branch, before landing: only a reqwest error of
  kind `Request` (connecting among them) or a timeout counts as a lost
  network.

### B5. 2026-12-18, the log list blanks when its oldest record is dropped between polls

- **Found by**: the `shell-reviewer` (D90), reading the code and
  `gpui-pre` 0.3.14's `uniform_list`.
- **Where**: `kyubi-ui::workspace::log_view`, unverified shell, not
  landed.
- **What goes wrong**: with the ring full, a record stored after a poll
  drops the oldest kept one; a frame drawn before the next poll measures
  a missing row at height zero, so the list blanks or jumps.
- **Since**: `79543f2df`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with records stored between a poll
  and a draw, judged by "what is drawn agrees with the panel's
  `Snapshot`". It does not exist.
- **Regression test**: `a_record_dropped_between_polls_leaves_the_list`.
- **Fixed by**: the commit that adds this entry: the list drops such
  records at each draw, and a missing record draws as a placeholder row.

### B6. 2026-12-18, records lose their account after the log filter is loosened

- **Found by**: the `shell-reviewer` (D90), reading `tracing-subscriber`
  0.3.23's per-layer filtering.
- **Where**: `kyubi::main` and `kyubi::logs`, unverified shell, not
  landed.
- **What goes wrong**: a per-layer filter fixes a span's enablement when
  it opens; an account span opened under a stricter filter kept no
  `acct`, so after the log view loosened the filter its records had no
  account for the rest of the run.
- **Since**: `79543f2df`, which made the filter reloadable.
- **Would have caught it first**: random sequences of filter reloads
  through the real `tracing-subscriber`
  ([R](#checks-the-entries-call-for)), judged by "every record written
  inside an account span carries its account". It does not exist.
- **Regression test**: `a_reloaded_filter_keeps_the_account_span`.
- **Fixed by**: the commit that adds this entry: `AccountSpans` always
  enables the account span.

### B7. 2026-12-18, a log record stored during a scan could be kept twice

- **Found by**: the `verus-auditor`'s audit of the log viewer's query
  (D89), reading the shell.
- **Where**: `kyubi-ui::workspace::log_view`, unverified shell, not
  landed.
- **What goes wrong**: the scan read the ring's counter and its records
  under two locks; a record stored between them was kept and read again
  on the next pass.
- **Since**: `79543f2df`.
- **Would have caught it first**: every interleaving of the ring's
  writers and the scan, through loom or shuttle
  ([C](#checks-the-entries-call-for)), judged against the same
  operations run one after another. It does not exist; loom 0.7.3 is in
  the lockfile only as a dependency's dependency.
- **Regression test**: none.
- **Fixed by**: the commit that adds this entry: the scan takes the
  counter from the records it read.

### B8. 2026-12-18, a failed reload left the session log filter set

- **Found by**: the `shell-reviewer` (D90).
- **Where**: `kyubi-ui::workspace::log_view`, unverified shell, not
  landed.
- **What goes wrong**: when the reload failed after the session value
  was written, the setting and the snapshot claimed a filter that was
  not running.
- **Since**: `79543f2df`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with every fallible dependency
  able to fail at any call, the reloader among them, judged by "what the
  UI claims (snapshot, settings, status line) is what is running". It
  does not exist.
- **Regression test**:
  `a_policy_keeps_its_filter_and_a_failed_reload_writes_nothing`.
- **Fixed by**: the commit that adds this entry.

### B9. 2026-12-18, a failed secret copy on Windows could leave its text unmarked

- **Found by**: the `shell-reviewer` (D90), reading code the log viewer
  relies on.
- **Where**: `kyubi-ui::secret_clipboard`, Windows, unverified shell.
- **What goes wrong**: if placing a mark failed after the text was
  placed, the clipboard closed with the text and without its marks,
  while the status line said nothing was copied.
- **Since**: the Windows secret copy (M6, 2026-12-07).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with each OS call of the secret
  clipboard able to fail, judged by "the status line agrees with what
  the clipboard holds". Injected failures make an unlikely path as cheap
  to reach as a likely one. It does not exist.
- **Regression test**: none.
- **Fixed by**: the commit that adds this entry: the clipboard is
  emptied before it closes on that path.

### B10. 2026-12-18, the log detail's cursor and the scroll position outlived their record

- **Found by**: the `shell-reviewer` (D90).
- **Where**: `kyubi-ui::workspace::log_view`, unverified shell, not
  landed.
- **What goes wrong**: while following, a new record moved the selection
  but kept the detail's cursor, so `r` could reveal a different field
  than the one shown; and every poll scrolled back to the selection,
  undoing a wheel scroll.
- **Since**: `79543f2df`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with records arriving between any
  two steps, judged by "state tied to a selection refers to what is
  selected". It does not exist.
- **Regression test**: none.
- **Fixed by**: the commit that adds this entry: the cursor resets and
  the list scrolls only when the selection changes.

### B11. 2026-12-19, a Linux network hook wakes accounts without any change of connectivity

- **Found by**: the shell-reviewer's review of the platform's wake hooks
  (D90), by reading the code against what the kernel sends on the
  netlink groups it joined; not reproduced, and never landed.
- **Where**: `kyubi-platform`'s `wake/linux.rs` on the branch
  `t3/wake-sync-on-resume-network` (commit 56ec82c22), unverified shell.
- **What goes wrong**: every message of a `NETLINK_ROUTE` socket on the
  link and address groups became a wake. The kernel sends on those
  groups when a router advertisement or a DHCP renewal refreshes an
  address's lifetimes and when containers or VPNs add links, so a
  failing account retried every few seconds instead of at D107's 30–60
  s, and every failing account was brought back into one 5 s window at
  each message (D11).
- **Since**: the same branch; never on `master`.
- **Would have caught it first**: an idle soak
  ([S](#checks-the-entries-call-for)): an hour of an idle app with
  fixture accounts on each OS, IPv6 on, judged by rate budgets on log
  events, `accounts.woken` among them. It would catch any busy loop, not
  only this one. It does not exist.
- **Regression test**: none; the hook was removed.
- **Fixed by**: removing the Linux hook before landing (D111); Linux
  reports nothing until a source that reports connectivity, or a core
  rule bounding a wake's effect, is chosen (`TODO.md`, "The platform's
  wake hooks beyond Windows").

### B12. 2026-12-19, a new-tab panel can open another entry than the one chosen

- **Found by**: the `shell-reviewer`, reviewing the new-tab panel before
  it landed (D90).
- **Where**: `kyubi-ui::workspace::new_tab`, unverified shell.
- **What goes wrong**: the selection and a press named a row of the
  list, and the list was ranked again when enter or the press came.
  Rooms follow the SDK's order, which a new message changes, and GPUI
  draws a dirty window again before it dispatches a key, so enter could
  open the room that moved into the selected row, unseen; a press, whose
  handler kept the row of the last frame, could too, and after an
  account's removal could open another account's room, whose read
  receipt would then go out from that account.
- **Since**: `d2db74ee0`, unlanded.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with list reorders and an
  account's removal between any two steps, a draw and a key among them,
  judged by "a key or press acts on the entry last drawn selected". It
  does not exist.
- **Regression test**: `the_selected_entry_opens_under_its_own_account`.
- **Fixed by**: the commit "Choose a new-tab entry by what it is, and
  give a filter brought back the keys": the selection and each press
  name the entry; an entry no longer listed is refused.

### B13. 2026-12-19, a loaded layout can give the keys to a filter no longer drawn

- **Found by**: the `shell-reviewer` (D90).
- **Where**: `kyubi-ui::workspace::layouts` (`forget_panels`) and
  `new_tab`, unverified shell.
- **What goes wrong**: loading a layout renumbers the panels, but the
  new-tab filters kept by panel number stayed, so a room given the
  number of an old new-tab panel had its keys sent to that panel's
  filter, which no frame draws; a new-tab panel given an old number
  inherited the old filter's text.
- **Since**: `d2db74ee0`, unlanded.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with layout loads among its
  actions, judged by "every state kept per panel names a live panel" and
  "the focused element is drawn and takes keys". It does not exist.
- **Regression test**: none.
- **Fixed by**: the same commit as B12.

### B14. 2026-12-19, a new-tab panel brought back does not get the keys

- **Found by**: the `shell-reviewer` (D90).
- **Where**: `kyubi-ui::workspace` (`sync_focus`) and `new_tab`,
  unverified shell.
- **What goes wrong**: `workspace::ReopenClosed`, a jump or undo that
  brings a new-tab panel back gave focus before its filter existed, so
  the panel's handle took the keys and typing went nowhere.
- **Since**: `d2db74ee0`, unlanded.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with reopens, jumps and undos
  among its actions, judged by "the focused element is drawn and takes
  keys". It does not exist.
- **Regression test**: `a_reopened_new_tab_gives_its_filter_the_keys`.
- **Fixed by**: the same commit as B12: `sync_focus` makes missing
  filters before it gives focus.

### B15. 2026-12-19, a restored new-tab panel shares its context with every other

- **Found by**: reading master's restored-window shell (D110) while
  merging it into the new-tab branch.
- **Where**: `kyubi-ui::workspace::session` (`load_plan`), unverified
  shell.
- **What goes wrong**: a saved new-tab panel came back through
  `ViewKind::facts()`, with the view kind's fixed context, where
  `workspace::NewTab` gives each new-tab panel a context of its own; two
  restored new tabs shared one context, and none was in the set the
  shell knows new-tab panels by.
- **Since**: the merge of `119279b80` into the new-tab branch, unlanded.
- **Would have caught it first**: the workspace walk's round trip
  ([W](#checks-the-entries-call-for)): after any sequence, saving and
  restoring gives the same workspace, each panel's context included. It
  does not exist.
- **Regression test**: `a_restored_new_tab_is_a_new_tab_of_its_own`.
- **Fixed by**: the merge commit: `load_plan` gives a new-tab panel
  `new_tab_facts()`.

### B16. 2026-12-19, on macOS a key hint is spelled with GPUI's symbols

- **Found by**: the nightly macOS CI (check ledger, 2026-12-19,
  `the_start_panel_names_the_presets_own_keys` on macOS).
- **Where**: `kyubi-ui::a11y::shortcut`, unverified shell.
- **What goes wrong**: on macOS every binding the UI names (the start
  panel's keys, the status line's hints, a button's key and every
  `aria_keyshortcuts`) came out as GPUI's key caps rather than as the
  key map writes it: `ctrl-h` as `^H`, `secondary-t` as `⌘T`, `up` as
  `↑`. The start panel showed `^H J K L`, and the accessibility tree
  disagreed with the automation endpoint's action list, which said
  `ctrl-h`. On Windows and Linux a `cmd` (`win`, `super`) binding came
  out as `⊞W` or `❖W` the same way.
- **Since**: `52037da69`, which gave bound elements their shortcut.
- **Would have caught it first**: every OS before landing
  ([O](#checks-the-entries-call-for)), judged by "two outputs that
  describe one binding agree": the accessibility tree's key and the
  automation endpoint's action list. The nightly macOS run, which found
  it, is this check run late; a landing runs Linux and Windows only.
- **Regression test**:
  `a11y::tests::keys_are_written_as_the_key_map_writes_them`.
- **Fixed by**: the commit of this entry: `shortcut` spells each
  keystroke with `KeybindingKeystroke::unparse`.

### B17. 2026-12-16, a malformed TOML settings file stops kyubi instead of being refused

- **Found by**: the fuzzer `settings_toml` (check ledger, 2026-12-16 and
  2026-12-19, both `upstream`).
- **Where**: toml_edit 0.25.21 (a dependency), `parser/document.rs`,
  called by `kyubi-settings::toml::parse`, unverified shell.
- **What goes wrong**: an inline table whose dotted key runs past
  toml_edit's recursion limit (80) with no value, followed by a table
  header, panics the parser ("setting a key should set a prefix" or
  "suffix") instead of returning an error. The smallest case is
  `x = { a.a…a, b }` with 81 parts, then `[c]`. A settings file is read
  at launch, so the file would stop kyubi before a window opened.
- **Since**: toml_edit 0.25.21 as pinned; when upstream brought it in
  was not looked for.
- **Would have caught it first**: the fuzzer that found it
  ([F](#checks-the-entries-call-for)), which existed. Nothing general
  would have come earlier; a fuzz run on each change of a parser
  dependency would have found it at the bump rather than at the next
  nightly.
- **Regression test**: the 81- and 80-part seeds and both crash inputs
  of `settings_toml`, and `kyubi-settings`' tests that refuse them.
- **Fixed by**: upstream in toml_edit 0.25.22+spec-1.1.0, released
  2026-12-17: the owner reported it as
  [toml-rs/toml#1273](https://github.com/toml-rs/toml/issues/1273) on
  2026-12-16, and
  [toml-rs/toml#1274](https://github.com/toml-rs/toml/pull/1274) fixed
  it (merged as `b8ed94d1b0ef`), whose own test now expects an error for
  the 81-part input; pinned in `66d7be1bd`. Since D113 a parser panic in
  any settings format is a syntax error over the file.

### B18. 2026-12-19, an encoded room alias with `&` or `'` is partly left in a log

- **Found by**: an audit,
  [core specs, 2026-12-16](audits/2026-12-16-core-specs/R.md), R-1.
- **Where**: `kyubi-core::redact` (`is_segment_byte`), verified.
- **What goes wrong**: in a request path such as
  `/_matrix/client/v3/directory/room/%23rock&roll:example.org`, the
  redactor's span ends at the `&`, so `&roll:example.org` stays in the
  log line; likewise `'s:example.org` of `%23it's:example.org`. ruma
  writes `&` and `'` raw in a path; matrix-sdk logs reqwest errors,
  whose `Debug` holds the URL, at `error`.
- **Since**: the redactor's first proof (2026-11-30).
- **Would have caught it first**: an independent test of the redactor
  ([I](#checks-the-entries-call-for)): random identifiers and secrets
  drawn from the spec's grammar, printed as the pinned crates print them
  (in a request path by ruma's encoder, in the `Debug` of a reqwest
  error) inside random log text, judged by "no byte of a planted value
  survives the redactor". It needs no list of the bytes ruma leaves raw.
  It does not exist; the `TODO.md` item "Property tests for LR-10 to
  LR-12 of the log redactor" plans tests aimed at the audit's findings.
- **Regression test**: `lemma_lr11_a_path_segment_is_one_match`, a
  second statement in the frozen spec of 2026-12-19 relating segment
  bytes to ruma's set, proof pending.
- **Fixed by**: open; the frozen spec of 2026-12-19 (LR-11), proof
  pending.

### B19. 2026-12-19, a match that starts inside a redactor span keeps its rest in clear

- **Found by**: an audit,
  [core specs, 2026-12-16](audits/2026-12-16-core-specs/R.md), R-2.
- **Where**: `kyubi-core::redact` (`scan`, `find`), verified.
- **What goes wrong**: when an identifier or a secret starts inside the
  span of another and ends after it, the span stops where its own match
  ends and the rest is copied: `#3:Authorization: Bearer <token>` keeps
  `: Bearer <token>`; a 255-byte opaque room span that reaches into an
  `access_token=` value keeps the token's last bytes;
  `@a:mxc://example.org/<media>` keeps `://example.org/<media>`.
- **Since**: the redactor's first proof (2026-11-30); the 255-byte case
  since LR-9 (2026-12-12).
- **Would have caught it first**: the same independent test
  ([I](#checks-the-entries-call-for)) with several planted values in one
  line and no separator between them, judged by "no byte of a planted
  value survives"; matches that start inside one another then come by
  chance. It does not exist.
- **Regression test**: none yet; the `TODO.md` item "Property tests for
  LR-10 to LR-12 of the log redactor" starts with overlapping matches.
  LR-10, stated over bytes in the frozen spec of 2026-12-19, is the fix,
  not a test.
- **Fixed by**: open; the frozen spec of 2026-12-19 (LR-10), proof
  pending.

### B20. 2026-12-19, an `Authorization` header printed by Rust's `Debug` or with a tab is not redacted

- **Found by**: an audit,
  [core specs, 2026-12-16](audits/2026-12-16-core-specs/R.md), R-3.
- **Where**: `kyubi-core::redact` (`auth_ok`), verified.
- **What goes wrong**: `{"authorization": "Bearer <token>"}`, the
  `Debug` of an http `HeaderMap`, and `Authorization:` followed by a tab
  are not matched, so the token would be copied. No pinned crate was
  found logging either; ruma does not mark the header sensitive.
- **Since**: the redactor's first proof (2026-11-30).
- **Would have caught it first**: the same independent test
  ([I](#checks-the-entries-call-for)), printing each planted secret
  through every printer the pinned crates have for its type (an http
  `HeaderMap`'s `Debug`, JSON, a request line with any whitespace),
  judged by "no byte of a planted value survives". It does not exist.
- **Regression test**: none yet; the same `TODO.md` item lists the
  header's spellings.
- **Fixed by**: open; the frozen spec of 2026-12-19 (LR-12), proof
  pending.

### B21. 2026-12-19, a spoiler nested 32 levels deep is shown in the clear

- **Found by**: an audit (the one-time audit of the core specs,
  `audits/2026-12-16-core-specs/RT.md`, RT-1).
- **Where**: `kyubi-core::rich_text` (verified: the specification was
  wrong), as `kyubi-ui::workspace::rich_rows` draws it.
- **What goes wrong**: a spoiler at the depth limit (32 nested elements,
  then `<span data-mx-spoiler>`) loses its spoiler node, so its text is
  drawn, labelled, put in the snapshot and quoted into the composer in
  the clear, and `g h` says the message has no spoilers.
- **Since**: `c39c1fe16` (the sanitizer).
- **Would have caught it first**: the fuzzer `formatted_body`
  ([F](#checks-the-entries-call-for)), which exists, judged by an
  invariant it does not check: text inside a spoiler element of the
  input stays inside a spoiler node of the output. It asserts no panic
  and the sanitizer's limits only; fuzzed nesting reaches the depth
  limit without anyone choosing 32.
- **Regression test**: `rich_text_tests::a_spoiler_keeps_the_last_level`
  (`061f3c0c9`), through `sanitize` only; through html5ever and the
  row's label, snapshot text and quote it is the `TODO.md` item "Shell
  tests for HS-9, the new HS-8 and a code's class list". HS-9 in the
  frozen spec of 2026-12-19 is the fix, not a test.
- **Fixed by**: open: frozen spec of 2026-12-19, proof to follow.

### B22. 2026-12-19, a message whose formatted body keeps only empty nodes draws a blank row

- **Found by**: an audit (RT-2).
- **Where**: `kyubi-core::rich_text` (`RichText::is_empty`, verified to
  a wrong spec), read by `kyubi-ui::workspace::rich_rows::prepare`.
- **What goes wrong**: `<p></p>`, or a paragraph that held only a remote
  image, sanitizes to a paragraph and its close; `is_empty` is false, so
  the row draws nothing where it should show `body`, and the generic
  fallback shows "" where it should say "Formatted text with nothing to
  show".
- **Since**: `c39c1fe16`.
- **Would have caught it first**: the fuzzer `formatted_body`
  ([F](#checks-the-entries-call-for)), which exists, judged by two
  outputs that must agree: `is_empty` is true exactly when the sanitized
  body holds no text or image to draw. It does not check that, and
  `<p></p>` is among the first inputs a fuzzer tries.
- **Regression test**: none yet; part (2) of the `TODO.md` item "Shell
  tests for HS-9, the new HS-8 and a code's class list", `<p></p>` and
  its kin through `prepare`, is left.
- **Fixed by**: open: frozen spec of 2026-12-19, proof to follow.

### B23. 2026-12-19, a code's language is lost when its class names a second class

- **Found by**: an audit (RT-6).
- **Where**: `kyubi-core::rich_text` (`spec_language`, verified to a
  wrong spec).
- **What goes wrong**: `<code class="language-rust hljs">` keeps no
  language. No visible effect yet: the renderer does not read the
  language.
- **Since**: `c39c1fe16`.
- **Would have caught it first**: the fuzzer `formatted_body`
  ([F](#checks-the-entries-call-for)), which exists, given a dictionary
  of the attributes and classes clients send, judged by an oracle
  written from the design: the language is the suffix of the element's
  `language-` class, whatever other classes the attribute names. It
  checks no language. `rich_text_tests` then had only one-class
  attributes and took `language-a b` as no language.
- **Regression test**: the class lists added to `rich_text_tests` in
  `061f3c0c9`, part (3) of the `TODO.md` item "Shell tests for HS-9, the
  new HS-8 and a code's class list".
- **Fixed by**: open: frozen spec of 2026-12-19, proof to follow.

### B24. 2026-12-16, the profile `default` takes another profile's values through `extends`

- **Found by**: an audit (the one-time core-spec audit, batch S, S-3).
- **Where**: `kyubi-core::settings::profile` (`climb`,
  `spec_profile_chain`, `profile_chain`), verified: the proved spec was
  wrong.
- **What goes wrong**: a `default` profile file with `extends` names a
  base, and every window on `default`, or on a profile that extends it,
  takes the base's values, profile layers being trusted;
  configuration.md says `default` may not have `extends`.
- **Since**: the settings resolver's proof, 2026-12-01.
- **Would have caught it first**: a second statement of each of the
  design's sentences in values ([V](#checks-the-entries-call-for)),
  written from configuration.md rather than from the spec: "`default`
  may not have `extends`" is one sentence, and a case of a `default`
  file naming a base fails against the proved spec. D77 asks for such
  statements for properties specified from 2026-12-12; the resolver was
  proved on 2026-12-01 and had none.
- **Regression test**: `lemma_sr16_default_has_no_base`.
- **Fixed by**: the frozen spec of 2026-12-19 (SR-16, S-3), proved on
  2026-12-19 (`a7af436b9`, `e9f85d90f`, `bd928018e`; the verification
  ledger's entry of that day).

### B25. 2026-12-16, the settings editor names a layer that did not give the value

- **Found by**: an audit (batch S, S-5).
- **Where**: `kyubi-core::settings::fold` (`tstep`) and `resolve`
  (`inspect`), verified: the proved spec was wrong; shown by
  `kyubi-ui::settings_editor`.
- **What goes wrong**: when a narrower layer's meet gives the value
  (worked example 1's profile, worked example 3's `[public]` block), the
  winner stays the layer set before it, or none, so the editor says the
  value comes from the application file or from the default.
- **Since**: the settings resolver's proof, 2026-12-01.
- **Would have caught it first**: a second statement of
  configuration.md's worked example 1 in values
  ([V](#checks-the-entries-call-for)), its winner and roles copied from
  the design. A fixed case of that example existed
  (`example_1_a_narrower_scope_cannot_loosen_a_tighten_only_setting`),
  but its expected roles were the code's answer, not the design's, so it
  agreed with the bug. The resolver predates D77.
- **Regression test**:
  `example_1_a_narrower_scope_cannot_loosen_a_tighten_only_setting`,
  rewritten to configuration.md in `fb51d0588`.
- **Fixed by**: the frozen spec of 2026-12-19 (SR-8, S-5), proved on
  2026-12-19 (`a7af436b9`, `e9f85d90f`, `bd928018e`; the verification
  ledger's entry of that day), and
  `example_1_a_narrower_scope_cannot_loosen_a_tighten_only_setting`
  rewritten to configuration.md in `fb51d0588`. What the editor lists
  under "Limited by" waits for Q368.

### B26. 2026-12-16, the same set in another order counts as limited and as a sync conflict

- **Found by**: an audit (batch S, S-11).
- **Where**: `kyubi-core::settings::fold` (`tstep`) and `sync`
  (`spec_sync_merge`), verified: the proved spec was wrong.
- **What goes wrong**: for a set setting, a layer holding the same
  members in another order is reported as clamped ("Limited by"), and
  the sync merge reports a conflict between such lists. The effective
  value is right.
- **Since**: the settings resolver's proof, 2026-12-01.
- **Would have caught it first**: a relational second statement
  ([V](#checks-the-entries-call-for)): a set setting whose members come
  in another order gives the same result, its trace and the sync merge
  included. A set has no order by definition, so the statement follows
  from the type alone. The resolver predates D77 and had none.
- **Regression test**: `lemma_sr8_a_set_in_another_order` and
  `lemma_sr17_a_set_in_another_order_is_the_same`.
- **Fixed by**: the frozen spec of 2026-12-19 (SR-8, SR-17, S-11),
  proved on 2026-12-19 (`a7af436b9`, `e9f85d90f`, `bd928018e`; the
  verification ledger's entry of that day).

### B27. 2026-12-19, a module's aggregation can be drawn as an unsupported event, or its item left unclaimed

- **Found by**: an audit (the one-time audit of the core's specs,
  [batch G](audits/2026-12-16-core-specs/G.md), finding G-1).
- **Where**: `kyubi-core::timeline` (`claim_set`, `admits`,
  `rebuild_due`), verified code meeting a wrong specification (EF-1 to
  EF-3).
- **What goes wrong**: when a module that only reads a type
  (`EventRole::Hidden`) sorts before another module that declares the
  same type as an aggregation, the filter admits the aggregation and the
  generic fallback draws it as an unsupported event; with an item
  instead, the item is never claimed while its module is active. The
  registry check reports nothing, since it never sees `Hidden` entries.
  No module of this release reaches it: their `Hidden` types are state
  types no other module declares.
- **Since**: a58bb1d92 (2026-12-03), which specified and verified the
  filter.
- **Would have caught it first**: an independent test of the timeline
  filter ([I](#checks-the-entries-call-for)): random module registries,
  each type declared by random modules in random roles and orders
  (`Hidden` readers among them), judged by "every aggregation or item is
  claimed by the module that declares it, and nothing a module declares
  reaches the generic fallback". It does not exist; the `TODO.md` item
  "The timeline filter's second check for a `Hidden` entry of a type
  another module registers" plans one aimed at this case.
- **Regression test**: planned: `lemma_ef1_a_read_entry_decides_nothing`
  in the frozen spec of 2026-12-19, and the `TODO.md` item above.
- **Fixed by**: the frozen spec of 2026-12-19 and its proof (open until
  the prover lands it).

### B28. 2026-12-19, a short binding bound after a longer one makes the longer unreachable, and the conflict checker reports nothing

- **Found by**: an audit (the one-time audit of the core's
  specifications, 2026-12-16, batch KT, finding KT-2), confirmed by the
  verus-specifier against the locked source of `gpui-pre` 0.3.14 on
  2026-12-19.
- **Where**: `kyubi-core::keys::conflicts` (verified: KT-15 and
  `spec_ambiguous_at`), and ui-and-keyboard.md's account of GPUI's
  pending flag, which the specification followed.
- **What goes wrong**: an ambiguity was found only when GPUI's pending
  flag is set, which `gpui-pre` 0.3.14 does only for a longer binding
  bound after the winning short one. A default `g g` followed by the
  user's `g` gives no finding, though GPUI runs `g` at once and `g g`
  can never be typed; two shipped defaults in that order give no error,
  so the planned test of the shipped keymap would pass. No shipped
  default is hit today, and the checker's shell is not built.
- **Since**: `6373d3f08` ("Freeze the spec of the keymap conflict
  findings (KT-12 to KT-18)", 2026-12-07).
- **Would have caught it first**: an independent test of the conflict
  findings ([I](#checks-the-entries-call-for)): exhaustive runs over
  small real `gpui::Keymap`s holding a short and a longer binding in
  both orders, judged by what GPUI does when the keys are typed rather
  than by its pending flag alone. It exists now (`conflict_tests`); it
  did not when the audit found this.
- **Regression test**:
  `lemma_kt15_a_prefix_is_found_whichever_binding_came_first`, both
  orders of a short and a long binding, proved on 2026-12-19; the shell
  test is the `TODO.md` item "The conflict findings' test after the
  amendment of 2026-12-19".
- **Fixed by**: open: the amendment of KT-15 (2026-12-19), proved the
  same day, and the `TODO.md` item "The conflict findings' test after
  the amendment of 2026-12-19".

### B29. 2026-12-16, a new message is not announced while one of the account's own messages is unsent or failed

- **Found by**: an audit (the one-time core-spec audit, batch P, P-2).
- **Where**: `kyubi-core::announce::rows` (`new_messages`,
  `spec_adds_at_end`), verified: the proved spec was wrong, resting on a
  wrong assumption about matrix-sdk-ui written under Not proved in
  verification.md §34.
- **What goes wrong**: with any local echo held at the timeline's end (a
  message sending, or failed), matrix-sdk-ui 0.20.0 inserts a newly
  arrived event ahead of the echo (`VectorDiff::Insert`), and AN-9 took
  every insert for history, so nothing is announced. A failed send keeps
  its row until it is resent or discarded, so the room stays silent for
  that whole time; a message being sent does the same for its round
  trip.
- **Since**: `5e9557231` (AN-9, 2026-12-05).
- **Would have caught it first**: an independent test of the announcer
  ([I](#checks-the-entries-call-for)) through matrix-sdk-ui's real
  timeline: random sync responses and own sends (sending, failed,
  resent, discarded), judged by "each remote message that arrives while
  the room is open is announced once, and no other". It takes the SDK's
  diffs from the SDK, not from the spec's reading of it. It does not
  exist: the shell's property test took the specification's reading, and
  `announce_tests.rs` builds its diffs by hand.
- **Regression test**:
  `workspace::announcer::tests::a_message_ahead_of_a_failed_echo_is_heard`.
- **Fixed by**: the frozen spec of 2026-12-19 (`ee833337f`, amended to
  `aadc30e22` after four audits; the first frozen fix let history be
  heard from the second row of a batch into a list with no remote event,
  which the verus-auditor found and which was corrected before its
  proof; the facts moved into the core after the re-audit, F2), its
  proof (`aae3849ed` to `5772afd0f`, gate run 50466712244), and
  `8d80c4c4a`, in which `announcer::added_rows` passes the held rows,
  the diffs as `ListDiff`s, the carried rows with their keys and the key
  moves. Tested by
  `workspace::announcer::tests::a_message_ahead_of_a_failed_echo_is_heard`
  (run 50464825887, against the body of `85e0dc4e7`, which the later
  trims changed in proof hints only).

### B30. 2026-12-16, a row first shown in an event-focused panel is never pooled in the run

- **Found by**: an audit (the one-time audit of the core's specs,
  [batch K](audits/2026-12-16-core-specs/K.md), finding K-2).
- **Where**: `kyubi-core::key_pool` (`SeenRows::sight`, KS-30),
  verified: the proved spec was wrong; and the shell's asker in
  `kyubi-matrix::key_pool`, which read a reason it could not find as
  `Other`.
- **What goes wrong**: when the first report of an undecryptable row
  comes from an event-focused timeline, whose events the room's event
  cache does not hold, the asker reads no reason, passes `Other`, and
  `sight` spends the row: the pool never asks another account for it in
  the run, even when the room timeline reports it later as lacking a
  key.
- **Since**: the coordinator's choices moved into the core, 2026-12-02.
- **Would have caught it first**: an independent test of the key pool
  ([I](#checks-the-entries-call-for)): random runs of sightings of
  undecryptable rows from each kind of timeline (room, event-focused,
  thread) in random order, keys arriving and trust changing among them,
  judged by accounts-and-crypto.md: a row an account lacks the key for
  is asked of another account, and a row it refuses itself is never
  pooled. It does not exist; the `TODO.md` item "The key pool passes the
  account's own answer" plans tests aimed at these cases.
- **Regression test**: `lemma_ks30_cases`, in the frozen spec of
  2026-12-19, proof pending.
- **Fixed by**: open; frozen spec of 2026-12-19, the proof and the shell
  change pending (`TODO.md` "The key pool passes the account's own
  answer").

### B31. 2026-12-16, a pooled result stays shown after the account itself refuses the sender

- **Found by**: an audit (batch K, finding K-3).
- **Where**: `kyubi-core::key_pool` (`row_standing`, `row_pending`,
  `row_provenance`, `keeps_result`, `RowAsk::next`; KS-32, KS-33,
  KS-37), verified: the proved spec was wrong; and the shell, which asks
  `pool_eligible` once, at the first sight.
- **What goes wrong**: a row taken up because the account lacked its key
  gets another account's result. When the account then receives the key
  and its own client refuses the sender (`SenderIdentityNotTrusted`
  under its trust requirement), the pooled plaintext stays shown, the
  row keeps standing as pooled, and if it was hidden it keeps being
  asked for, against "a row R refused itself, above all
  `SenderIdentityNotTrusted`, is never pooled" (accounts-and-crypto.md).
- **Since**: the coordinator's choices moved into the core, 2026-12-02.
- **Would have caught it first**: the same independent test
  ([I](#checks-the-entries-call-for)), judged at every step, not only
  the first sight, by "a row R refused itself, above all
  `SenderIdentityNotTrusted`, is never pooled". It does not exist.
- **Regression test**: `lemma_ks33_cases` and
  `lemma_ks32_a_refused_row_keeps_no_result`, in the frozen spec of
  2026-12-19, proof pending.
- **Fixed by**: open; frozen spec of 2026-12-19, the proof and the shell
  change pending (`TODO.md` "The key pool passes the account's own
  answer").

### B32. 2026-12-19, a `tor` account whose sync failed while its bridge was down stays in `Error` after the bridge comes back

- **Found by**: an audit (the one-time audit of the core's
  specifications, 2026-12-16,
  [batch V](audits/2026-12-16-core-specs/V.md), finding V-1); its values
  were changed on 2026-12-18 for the spec's own audit (A1 of the sync
  restarts), and the verus-specifier found the remaining part on
  2026-12-19 by walking the run through the stepping rule.
- **Where**: `kyubi-core::account_state` (`after_sync`, `after_bridge`)
  and the stepping rule in `account_state/edges.rs`'s module
  documentation and verification.md §18, verified code under a wrong
  rule for its caller.
- **What goes wrong**: the helper dies; the account waits for Tor; the
  closed gate fails its sync. Until 2026-12-18 that report gave `Error`,
  which `Ready` kept. Since then the account keeps waiting and `Ready`
  gives `Starting`, but the rule had the actor ask `after_sync` with the
  service's stale `Error` before starting it, giving `Error` with no
  restart pending (the one the report armed ended while the account
  waited, SY-5): the account never synced again until a wake. Not
  reached: nothing reports a bridge at run time.
- **Since**: the specification of AS-11, 2026-12-07 (the edges' frozen
  spec, "Freeze the spec of AS-9 to AS-15").
- **Would have caught it first**: an independent test of the account
  state ([I](#checks-the-entries-call-for)): random runs of an account's
  events (the bridge down and up, failed syncs, stale reports, restarts,
  wakes) fed to the core's steps as verification.md §18's stepping rule
  feeds them, judged by "once the faults stop, the account syncs again
  within its bound", the oracle of [N](#checks-the-entries-call-for)
  applied to the core. It does not exist; the `TODO.md` item "The
  account state's test for AS-6 as changed and for the audit's runs V-1
  and V-3" plans one aimed at these runs.
- **Regression test**: `lemma_as11_a_tor_outage_waits_then_starts`, in
  the frozen spec of 2026-12-19, proof pending; the shell test is the
  `TODO.md` item above.
- **Fixed by**: open; the frozen spec of 2026-12-19, its proof pending,
  and the shell that reports the bridge at run time (the `kyubi-tor`
  helper's `TODO.md` item).

### B33. 2026-12-19, stopping a paused account's actor loses the pause, and a resume then does nothing

- **Found by**: an audit (batch V, finding V-3).
- **Where**: `kyubi-core::account_state` (`after_stop`, AS-6), verified:
  the proved spec was wrong.
- **What goes wrong**: a pause gives `Paused`, the stop of the actor it
  causes gave `Stopped`, and `after_resume(Stopped, _)` is `Stopped`:
  the account reads "stopped" and a resume starts nothing. The same for
  an `Unsupported` account (D13's "server not supported" state lost) and
  a `Locked` one (an unlock lost). Not reached: pause is not built, and
  no shell path stops a locked or unsupported account's cell today.
- **Since**: AS-6's proof, 2026-12-05, with AS-12 (2026-12-07), which
  made the pause and resume edges meet it.
- **Would have caught it first**: the same independent test
  ([I](#checks-the-entries-call-for)), with pauses, resumes, stops of
  the actor, locks, unlocks and a server found unsupported among its
  events, judged by the states accounts-and-crypto.md names: a resume
  after a pause brings the account back, and no stop of the actor
  forgets a state the user must act on. It does not exist.
- **Regression test**: `lemma_as6_a_stop_keeps_the_pause`, in the frozen
  spec of 2026-12-19, proof pending; the shell test is the same
  `TODO.md` item as B32's.
- **Fixed by**: open; the frozen spec of 2026-12-19, its proof pending.

### B34. 2026-12-19, a restored session whose history leads to a hidden dock loses every link

- **Found by**: an audit (the one-time audit of the core's
  specifications, 2026-12-16,
  [batch L2](audits/2026-12-16-core-specs/L2.md), finding L2-5).
- **Where**: `kyubi-core::layout::restore` (`merged`, `merge`,
  `restore_session`), verified code meeting a wrong specification
  (LT-37).
- **What goes wrong**: when a region of the session file fails its check
  and held focus, focus falls to the first remaining focus-history entry
  even when it is in a hidden dock. That merge is never well formed, so
  the session is loaded as the plain merge: every link, the focus
  history and every thread or preview mark between regions are dropped,
  though only the replaced region's were to go. The session's restore
  (`restore_session_within`, since 2026-12-18) reaches it with a damaged
  session file whose history names a hidden dock.
- **Since**: 6375ea76a (2026-11-30, "Write and verify the rest of the
  layout component").
- **Would have caught it first**: an independent test of the session's
  restore ([I](#checks-the-entries-call-for)): random workspaces saved,
  one random region damaged, then restored, judged by "everything
  outside the damaged region comes back": its links, the focus history
  and the marks between other regions. It does not exist; the `TODO.md`
  item "Property tests for a restored session's focus and for the docks
  under a zoom" plans one aimed at this case.
- **Regression test**:
  `lemma_lt37_focus_falls_back_to_a_group_that_can_hold_it` and
  `lemma_lt37_a_hidden_dock_keeps_the_links`, in the frozen spec of
  2026-12-19, proof pending.
- **Fixed by**: the frozen spec of 2026-12-19 and its proof (open until
  the prover lands it).

### B35. 2026-12-19, `dock_extents` draws docks that a zoom hides

- **Found by**: an audit (batch L2, finding L2-6).
- **Where**: `kyubi-core::layout::extents` (`dock_extent`,
  `dock_extents`), verified code meeting a wrong specification (LT-23).
- **What goes wrong**: while a group is zoomed, a shown dock is given
  its stored size, though D17 hides the docks until unzoom and
  `draw_state` hides the dock's groups; a shell following the design
  would draw an empty band beside the zoomed group. Not reached today:
  the shell does not call `dock_extents` (L2-4).
- **Since**: 6375ea76a (2026-11-30).
- **Would have caught it first**: an independent test of the layout
  ([I](#checks-the-entries-call-for)): random layouts with zooms among
  their actions, judged by "two outputs that describe one layout agree":
  `dock_extents` gives space only to docks `draw_state` draws. The
  agreement lemma required no zoom, and so stepped round it; a random
  test has no such precondition. It does not exist; the same `TODO.md`
  item as B34's plans one aimed at this case.
- **Regression test**: `lemma_lt23_a_zoom_draws_no_dock` and the literal
  clause of `dock_extents`, in the frozen spec of 2026-12-19, proof
  pending.
- **Fixed by**: the frozen spec of 2026-12-19 and its proof (open until
  the prover lands it).

### B36. 2026-12-16, rows the selection cannot rest on stop the timeline's back-pagination

- **Found by**: an audit (the one-time core-spec audit, batch C, C-1).
- **Where**: `kyubi-core::timeline_list` (`PageWatch::step`, TL-11) and
  `timeline_list::event_panel` (TL-20), verified: the proved spec was
  wrong.
- **What goes wrong**: the watch counted mirror rows, not rows the
  selection may rest on. With twelve membership rows before the oldest
  message, `g g` selected place 12, the watch asked for nothing, and `k`
  there stayed, so the keyboard could never load older history in that
  room. The same after a page of twenty such rows in front of the
  selection, and in a list of such rows alone; and the event panel's
  newer rows from the end.
- **Since**: `b22d733a9` (TL-11, 2026-12-07); TL-20 since 2026-12-14.
- **Would have caught it first**: an independent test of the timeline
  list ([I](#checks-the-entries-call-for)): random timelines mixing
  messages with rows the selection cannot rest on, in any number and
  place, with random keys (`g g`, `k`, `j`) and page answers, judged by
  the key table: moving up from the oldest loaded row asks for older
  history until the room's start. It does not exist.
- **Regression test**: none named; the amended TL-11 and TL-20 are the
  fix, and the shell's tests are to follow them under the `TODO.md` item
  "The timeline list's property tests follow the amended TL-11, TL-19
  and TL-20".
- **Fixed by**: open: the frozen spec of 2026-12-19 (TL-11, TL-20
  amended), its proof and the shell change (TODO.md).

### B37. 2026-12-16, a loaded page whose rows came before its answer stops loading when no row is selected

- **Found by**: an audit (the one-time core-spec audit, batch C, C-2).
- **Where**: `kyubi-core::timeline_list` (TL-19 with `PageSeen`'s
  `first_visible`), verified, and the timeline panel's step after an
  answer (`kyubi-ui`).
- **What goes wrong**: the screen's place was dropped as stale after a
  batch, so D82's extra step after an answer saw no place when no row
  was selected and asked for nothing. Loading stopped with the screen at
  the top of the history.
- **Since**: `4892cb91c` (D82's TL-19, 2026-12-12).
- **Would have caught it first**: the same independent test
  ([I](#checks-the-entries-call-for)), with page answers and their rows
  arriving in either order, with and without a selection, judged by
  "loading goes on until the screen is filled or the room's start is
  reached". It does not exist.
- **Regression test**: none named; the shell's tests are to follow the
  amended TL-19 under the same `TODO.md` item as B36's.
- **Fixed by**: open: the frozen spec of 2026-12-19 (the screen read
  from the list at each step), its proof and the shell change.

### B38. 2026-12-19, a link inside a masked spoiler is opened by the click that reveals it, and by `o`

- **Found by**: an audit (the verus-auditor's audit of component 16's
  frozen spec, 2026-12-19, a finding on the shell), from the pinned
  sources, not run.
- **Where**: `kyubi-ui::workspace::rich_rows` (`render_body`'s click
  handler, `find_link`), unverified shell, with `gpui-pre` 0.3.14's
  `InteractiveText::on_click`.
- **What goes wrong**: on a masked row, `render_body` passes the spoiler
  ranges and then the link ranges to `on_click`, counting on the spoiler
  taking the click first; GPUI calls the listener for every range that
  holds the click (`src/elements/text.rs` 1032-1039), so one click on a
  link inside a masked spoiler both reveals it and opens the link (a
  Matrix link at once, a web link through the question that shows its
  URL). `o`, or `kyubi-ctl do timeline::OpenLink`, opens or asks about a
  link the row still masks, since `find_link` never looks at the
  spoilers. ui-and-keyboard.md: "a link inside a masked spoiler takes no
  click until it is revealed".
- **Since**: `db838d91f` (2026-12-13), which gave the spoiler ranges to
  the same `on_click` as the links.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) over fixture rooms whose messages
  hold spoilers and links, with presses at random points and `o` among
  its inputs, judged by "a key or press acts on what is drawn": masked
  text is not drawn, so a press on it or `o` on its row may reveal it
  and do nothing else. It does not exist.
- **Regression test**: `kyubi-ui`'s `view_tests::panel_links`
  (`hides_its_link`), in a thread panel and an event panel: `o` and the
  link's own action are refused, the first click reveals and asks
  nothing, the second is the link's.
- **Fixed by**: this entry's commit of 2026-12-23: a masked row gives
  the click no range of a link that a spoiler hides, and `find_link`
  refuses such a link until the row is revealed. The test showed both
  halves on `gpui` 0.3.0 before the fix.

### B39. 2026-12-19, a room's send queue stays disabled after a network error, so a message is never sent

- **Found by**: an audit (the verus-auditor's audit of component 18's
  frozen spec, 2026-12-19, a note on the shell), confirmed by the
  verus-specifier in the locked source of matrix-sdk 0.20.0.
- **Where**: `kyubi-matrix` (unverified shell) as it uses matrix-sdk
  0.20.0's send queue.
- **What goes wrong**: on a recoverable send error
  (`RetryKind::Transient` or `RetryKind::NetworkFailure`, or
  `ConcurrentRequestFailed`) the SDK's room queue stores
  `locally_enabled = false` and keeps the request (`send_queue/mod.rs`,
  the sending task's `Err` branch, about lines 1112-1141 at 0.20.0). The
  task then sleeps until a notification and goes back to sleep while the
  flag is false (about line 786). The flag comes back only through
  `RoomSendQueue::set_enabled(true)`, `SendQueue::set_enabled(true)` or
  `Client::resume()`; matrix-sdk-ui's `SyncService` touches none of
  them, and nothing in `kyubi-matrix/src` calls them. So after a network
  outage, a Tor outage or a sleep, the message stays unsent after sync
  is back (D107), and so does every later message in that room for the
  rest of the run. testing-and-automation.md ("Tor helper killed
  mid-request") expects "the message is sent once".
- **Since**: the first send through the send queue (not bisected).
- **Would have caught it first**: the faulty-network run
  ([N](#checks-the-entries-call-for)) with messages sent while the
  faults run, judged by "every message sent meanwhile goes out once"
  beside "every account syncs again". testing-and-automation.md already
  expects this of a Tor helper killed mid-request. It does not exist;
  `tests/outage.rs` cuts on a fixed schedule and checks sync only.
- **Regression test**: `kyubi-e2e`'s
  `outage::messages_sent_during_an_outage_go_out_once_after_it`,
  `a_message_the_server_failed_to_take_is_sent_again` and
  `a_message_left_unsent_goes_out_in_the_next_run` and
  `a_message_left_unsent_waits_for_this_runs_rooms` (2026-12-22).
- **Fixed by**: D320 (2026-12-22): the core says when the queue is
  switched on again (`kyubi_core::send_queue`, verification.md, "Kept
  sends") and the account's actor does it (`account/actor/resend.rs`).
  matrix-sdk 0.20.1 behaves as 0.20.0 did. The `shell-reviewer` (D90)
  found in the first fix that an earlier run's messages could go out
  before the account knew that their room had been encrypted meanwhile;
  they now wait for the room list.

### B40. 2026-12-19, the frozen paging spec took the first row on screen from where GPUI names none

- **Found by**: an audit (the verus-auditor's audit of the frozen spec
  ee833337f, finding 1), before any shell used it.
- **Where**: `kyubi-core::timeline_list` (`PageSeen::first_visible`'s
  documented source, TL-11), a verified component's specification.
- **What goes wrong**: the spec frozen on 2026-12-19 took the first row
  on screen from `ListState::logical_scroll_top`. At the end of a list
  aligned to the bottom that answers the list's length, so a timeline of
  ten or more messages that fits its screen could not page by the wheel,
  which it could before.
- **Since**: `ee833337f` (2026-12-19).
- **Would have caught it first**: the audit that found it
  ([A](#checks-the-entries-call-for)), which exists (D89) and ran at the
  freeze, before any shell used the spec. Nothing general would have
  come earlier: there was no body or shell to test, and a second
  statement restates the spec's rule without checking its reading of
  GPUI. An independent test through GPUI's real `ListState`
  ([I](#checks-the-entries-call-for)) would have found it once a shell
  used it.
- **Regression test**: none; the shell change is open.
- **Fixed by**: the spec's answer of 2026-12-19 (`0f911c410`, reading
  38: the rows the list prepainted in its latest layout); the shell
  change is open (`TODO.md`, "The timeline panel reads its rows on
  screen from its list's latest layout").

### B41. 2026-12-19, `j` from no selection at the end of a timeline would select the newest row

- **Found by**: an audit (the verus-auditor's audit of the frozen spec
  ee833337f, finding 4).
- **Where**: verification.md §36's feed for TL-18 and TL-15 (`Screen`),
  design text for the shell.
- **What goes wrong**: the feed, "`logical_scroll_top` for the first
  row, and `bounds_for_item` ... for the last", names no row on screen
  at the end of a list aligned to the bottom, so `j` from no selection
  would select the newest row, not the oldest on screen. No shell built
  it yet (the panel passes `None`).
- **Since**: `4892cb91c` (2026-12-12).
- **Would have caught it first**: the audit that found it
  ([A](#checks-the-entries-call-for)), which exists (D89). No shell
  built the feed, so no test could run it, and nothing general would
  have come earlier.
- **Regression test**: none; the shell change is open.
- **Fixed by**: the design text of 2026-12-19 (reading 38); the shell
  change is open (the same `TODO.md` item as B40).

### B42. 2026-12-19, the conflict checker reports a `false` entry, and the default it disables, as bindings no view handles

- **Found by**: an audit (the verus-auditor on the frozen amendment of
  KT-15, 2026-12-19, D89).
- **Where**: `kyubi-core::keys::conflicts` (verified: KT-17,
  `spec_unhandled_at`).
- **What goes wrong**: a user who writes `"q": false` to remove a
  default gets two warnings that no view handles an action: one on the
  `false` entry and one on the default it removed, although
  verification.md's own reading says such entries make no finding. The
  core could not tell a binding disabled in every stack from one bound
  in none. Not reached: the checker's shell is not built.
- **Since**: `6373d3f08` (2026-12-07).
- **Would have caught it first**: an independent test of the conflict
  findings ([I](#checks-the-entries-call-for)): exhaustive runs over
  small real `gpui::Keymap`s with `false` and `unbind` entries among
  their bindings, judged by what GPUI does when the keys are typed
  (where a binding runs, and that a disabled one runs nowhere). It
  exists now (`conflict_tests`); it did not when the audit found this.
- **Regression test**: `lemma_kt17_a_disabled_binding_is_not_unhandled`.
- **Fixed by**: open: the amended KT-17 (2026-12-19), its proof, and the
  `TODO.md` item "The conflict findings' test after the amendment of
  2026-12-19".

### B43. 2026-12-19, an ambiguity GPUI's flag alone shows is credited to the wrong keymap, or to none

- **Found by**: an audit (the verus-auditor on the frozen amendment of
  KT-15, 2026-12-19, D89).
- **Where**: `kyubi-core::keys::conflicts` (verified: KT-15,
  `spec_ambiguity_owner`).
- **What goes wrong**: where a longer binding of the user's sets GPUI's
  pending flag but a `false` entry disables it at its full length, the
  probe names it nowhere, so the ambiguity was kyubi's error (over a
  default) or no finding (over the component library's binding), while
  GPUI makes the user wait a second at every press. Not reached: the
  checker's shell is not built.
- **Since**: `6373d3f08` (2026-12-07).
- **Would have caught it first**: the same independent test
  ([I](#checks-the-entries-call-for)), whose keymaps put `false` entries
  between a short and a long binding among the shapes they enumerate,
  judged by which binding alone keeps GPUI's wait. It exists now
  (`conflict_tests`); it did not when the audit found this.
- **Regression test**: probes 8 and 9 of
  `lemma_kt15_a_prefix_is_found_whichever_binding_came_first`.
- **Fixed by**: open: the amended KT-15 (2026-12-19) and its proof.

### B44. 2026-12-19, a frozen spec loses a layer's clamp when a later layer tightens

- **Found by**: an audit (the verus-auditor on the frozen spec
  `cd45e5e53`, findings 1 to 3).
- **Where**: `kyubi-core::settings::fold` (`tstep`) and `profile`
  (`climb`), verified component, frozen spec not yet proved.
- **What goes wrong**: in the frozen spec, a meet that became the winner
  cleared the record of the meets before it, so a layer whose looser
  value was not applied was reported overridden; a winner by a meet was
  not marked as limiting; and a base `default` that the caller did not
  declare counted as missing.
- **Since**: `cd45e5e53` (the frozen spec of S-3, S-5 and S-11).
- **Would have caught it first**: the audit that found it
  ([A](#checks-the-entries-call-for)), which exists (D89), at the freeze
  and before any proof. Nothing general would have come earlier: the
  second statements written with the spec held no clamp before a later
  winner and no undeclared `default`.
- **Regression test**: `lemma_sr8_a_clamp_stays_under_a_later_winner`
  and the undeclared case of `lemma_sr16_default_has_no_base`.
- **Fixed by**: the amended spec `d086085df` (2026-12-19), proved the
  same day.

### B45. 2026-12-19, an amended spec lists a superseded limit as limiting

- **Found by**: an audit (the verus-auditor's re-audit of the amended
  spec `d086085df`, findings 1 and 2).
- **Where**: `kyubi-core::settings::fold` (`tstep`) and
  `settings::props` (`lemma_sr8_trace_explains_the_result`), verified
  component, frozen spec not yet proved.
- **What goes wrong**: in the amended spec, a layer whose meet gave the
  value and that a later meet winner made safer still was reported
  `Met { tightened: true, clamped: false }`, so "Limited by" would name
  a layer whose removal changes nothing, against two sentences of §2;
  and the rule that a set clears the record had no second statement
  left.
- **Since**: `d086085df`.
- **Would have caught it first**: the re-audit that found it
  ([A](#checks-the-entries-call-for)), which exists (D89), before any
  proof. A second statement of each of configuration.md's worked
  examples in values ([V](#checks-the-entries-call-for)) would have
  found the second half at the freeze, worked example 2 being a set
  after a clamp; for the first, two successive meet winners, nothing
  general came before the audit.
- **Regression test**: `example_three(2, 1, 0)` and
  `lemma_sr8_worked_example_2`.
- **Fixed by**: the amended spec `0f911c410` (2026-12-19), proved the
  same day.

### B46. 2026-12-19, a known message moved to the end by the event cache is announced again

- **Found by**: an audit (the verus-auditor's audit of the frozen AN-9
  spec, 2026-12-19, finding 2).
- **Where**: `kyubi-core::announce::rows` (`new_messages`,
  `spec_adds_at_end`), verified to a wrong spec.
- **What goes wrong**: a sync response that holds an event the event
  cache already has, beside a new one, is deduplicated by removing the
  held event and pushing the whole response at the end; the timeline
  removes the item and adds it again at the end under its old ID, and
  AN-9 heard it as a new message ("2 new messages" for one).
- **Since**: `5e9557231` (AN-9, 2026-12-05) for a push at the back;
  `ee833337f` widened it to an insert ahead of local echoes.
- **Would have caught it first**: an independent test of the announcer
  ([I](#checks-the-entries-call-for)) through matrix-sdk-ui's real
  timeline and event cache: random sync responses, events the cache
  already holds among them, judged by "each new remote message is
  announced once, and no other". It does not exist: `announce_tests.rs`
  builds its diffs by hand.
- **Regression test**:
  `workspace::announcer::tests::a_known_message_moved_by_deduplication_is_not_heard`.
- **Fixed by**: the frozen spec of 2026-12-19 (`known` in `0f911c410`;
  from `033b392da` the core's own replay, a row seen before when held,
  moved or carried earlier, after the re-audit's F2), its proof
  (`5772afd0f`), and the shell's conversion in `8d80c4c4a`. Tested by
  `workspace::announcer::tests::a_known_message_moved_by_deduplication_is_not_heard`
  (run 50464825887).

### B47. 2026-12-19, a new message added, removed and added again in one batch is announced twice

- **Found by**: an audit (the verus-auditor's re-audit of the frozen
  AN-9 spec `0f911c410`, 2026-12-19, F3).
- **Where**: `kyubi-core::announce::rows` (`new_messages`), verified to
  a spec that did not exclude it; and the round-2 freeze, whose `known`
  was the shell's "held before the batch" only.
- **What goes wrong**: eyeball-im hands the shell every pending
  transaction at once, so one batch can push a new message, remove it
  and push it again (the event cache's deduplication across two
  updates). Each push was judged alone and both were heard: "2 new
  messages" for one.
- **Since**: `5e9557231` (AN-9, 2026-12-05).
- **Would have caught it first**: the same independent test
  ([I](#checks-the-entries-call-for)), with the SDK's batches as
  eyeball-im hands them over, judged by counting the distinct events
  heard against the new ones sent. It does not exist.
- **Regression test**: `an9_a_row_is_heard_once` in
  `crates/kyubi-ui/src/announce_tests.rs`.
- **Fixed by**: the frozen spec of 2026-12-19 (`033b392da`: `spec_known`
  over earlier rows, the no-key-twice clause), its proof (`5772afd0f`),
  and `8d80c4c4a`. Tested by `an9_a_row_is_heard_once` in
  `crates/kyubi-ui/src/announce_tests.rs` (run 50464825887).

### B48. 2026-12-19, the frozen AN-9 spec heard the older events a sync repeats

- **Found by**: an audit (the verus-auditor's fourth audit of AN-9, of
  `c4fbee059`, finding 1).
- **Where**: `kyubi-core::announce::rows` (`spec_lands_new`), the frozen
  spec only; no body was written and no shell passed the origin.
- **What goes wrong**: a row from a sync needed no anchor before it. The
  event cache removes the held events a sync response repeats and pushes
  the whole response at the back, so the older events of the response
  landed with no anchor before them and were heard; opening a small room
  could announce up to 19 old messages.
- **Since**: `c4fbee059` (2026-12-19).
- **Would have caught it first**: the audit that found it
  ([A](#checks-the-entries-call-for)), the fourth of AN-9, which exists
  (D89). Only the frozen spec existed, with no body to test, so nothing
  general would have come earlier.
- **Regression test**:
  `workspace::announcer::tests::a_sync_repeating_older_events_is_not_heard`
  and `an9_a_repeated_sync_is_not_heard_again` in `announce_tests.rs`.
- **Fixed by**: the frozen spec of 2026-12-19 after the fourth audit
  (`aadc30e22`, the exemption withdrawn), its proof (`5772afd0f`), and
  `8d80c4c4a`. Tested by
  `workspace::announcer::tests::a_sync_repeating_older_events_is_not_heard`
  and `an9_a_repeated_sync_is_not_heard_again` in `announce_tests.rs`
  (run 50464825887).

### B49. 2026-12-19, `j` in a list filled after an empty first layout takes the newest row

- **Found by**: a view test (check ledger, 2026-12-19, `kyubi-ui` paging
  view tests and `the_selection_follows_its_row_across_a_splice`).
- **Where**: `kyubi-ui`, `workspace/timeline_list.rs`,
  `Record::on_screen`; unverified shell.
- **What goes wrong**: a timeline panel first drawn with no rows and
  then filled by a batch answered "never laid out" rather than "stale",
  so `j` pressed before the next layout moved at once with no rows on
  screen and selected the newest row instead of waiting and taking the
  oldest row on screen (TL-18, reading 44).
- **Since**: 513c8cd3f (never landed).
- **Would have caught it first**: the view tests written with the change
  ([E](#checks-the-entries-call-for)), which existed and found it on its
  CI run, before it landed. Nothing general would have come earlier; a
  Kani harness over `on_screen`'s order of checks (D109) would have
  found it at the same point.
- **Regression test**: the view tests that found it,
  `the_selection_follows_its_row_across_a_splice` among them; nothing
  was added.
- **Fixed by**: 6366dec00.

### B50. 2026-12-19, a binding the user disabled, bound before the component library's, makes the component library's wait the user's warning

- **Found by**: the independent property test of the conflict findings
  (`conflict_tests`, its named situation
  `a_binding_bound_before_the_winner_keeps_no_wait` and its real-keymap
  runs, first in CI run 50466181058 on `1bc0d2184` and again in
  50467188664 on `481ec7cd2`), by neither Verus role; and the
  verus-auditor's fourth audit of KT-15 (finding 2), 2026-12-19.
- **Where**: `kyubi-core::keys::conflicts` (verified: KT-15,
  `spec_ambiguity_owner` and `spec_ambiguity_other`, and the body proved
  against them).
- **What goes wrong**: where only GPUI's pending flag shows an
  ambiguity, the owner and the binding named were taken from every
  binding that extends the sequence, including one bound before the
  winning binding, which GPUI skips when it sets the flag. The user's
  `"g g"` in `A` and `"g g": false` in `B`, then the component library's
  `g` and `g g` in `A`: typing `g` waits for the component library's
  `g g`, yet the checker reported the user's warning naming the user's
  disabled `g g`. In the same way a finding of the user's could name a
  binding of the user's bound before the winner that set no flag. Not
  reached: the checker's shell is not built, and gpui-component 0.11.0
  and gpui-base 0.11.0 ship no multi-keystroke binding.
- **Since**: `d086085df` (the owner from `extending`) and `0f911c410`
  (`other` from `extending`), 2026-12-19; c7ae3ea61 narrowed the gate
  but not these.
- **Would have caught it first**: the independent test `conflict_tests`
  ([I](#checks-the-entries-call-for)), exhaustive runs over small real
  `gpui::Keymap`s judged by what GPUI does when the keys are typed,
  which existed and found it on its first CI run, before the proof
  landed; the fourth audit ([A](#checks-the-entries-call-for)) found it
  the same day. Nothing general would have come earlier.
- **Regression test**: `conflict_tests`' situation
  `a_binding_bound_before_the_winner_keeps_no_wait`, and probes 15 and
  18 of `lemma_kt15_a_prefix_is_found_whichever_binding_came_first`.
- **Fixed by**: `101b10477` (KT-15 amended, 2026-12-19, fifth round) and
  its proof (`b7eef0a2a`, `efe7fda6b`). `conflict_tests` passes on the
  proved body, `a_binding_bound_before_the_winner_keeps_no_wait` and the
  real-keymap runs included (run 50469268621).

### B51. 2026-12-19, a request to report undecryptable rows again can be lost

- **Found by**: the D90 `shell-reviewer` review of the key pool's shell
  (aef47cc92, edeca350a), finding 4.
- **Where**: `kyubi-matrix::account::actor` (the room timeline's
  forwarder, `Forward::run`), and the same order in `account::focused`
  and `account::threads`; unverified shell.
- **What goes wrong**: a forwarder reported its first items, then (the
  room forwarder after `refresh_roots(..).await`) subscribed to the
  seat's report-again signal and to the pool's changes. A signal the
  asker sent in between, after a read that a lag gave a permit (KS-45),
  was lost, so the open timeline's undecryptable rows were not reported
  again and a row the pool had dropped stayed unpooled until something
  else reported it; a change of what the pool holds sent after a row was
  converted left that row stale.
- **Since**: aef47cc92.
- **Would have caught it first**: every interleaving of a forwarder's
  start (its first report and its subscriptions) with the asker's
  report-again signals and the pool's changes, through shuttle
  ([C](#checks-the-entries-call-for)), judged against the same
  operations run one after another: in either order the rows end up
  reported again. It does not exist, and needs a seam in `run` so that
  its tasks run under the checker's scheduler.
- **Regression test**: none for the order; the tests added with the fix
  check that each forwarder reports again when asked.
- **Fixed by**: 858cc4363 (each forwarder subscribes before it converts
  and reports its first items). Tests: run 50468350860 (`kyubi-matrix`
  lib 65 of 65, `it` 353 of
  353) and run 50469903689 (clippy clean, lib 65 of 65, the inventory
  test 5 of 5, and mutations M1 to M10 each caught by its test).

### B52. 2026-12-19, the fan-outs' least gap was one millisecond

- **Found by**: the D90 `shell-reviewer` review of the key pool's shell,
  finding 3(a).
- **Where**: `kyubi-matrix::key_pool` (`Inner::send_opened`) and
  `kyubi-ui::workspace::timeline_list` (the paging fan-out); unverified
  shell.
- **What goes wrong**: both passed the core's `FAN_OUT_MIN_GAP`, one
  unit, as `GapBounds::min`, while the shell waits in milliseconds, so
  two accounts' own reads or older-row requests could go one millisecond
  apart, which D11 means to rule out; Q378's recommendation is one
  second.
- **Since**: the timeline list's fan-out (verification.md §36 reading
  42) and aef47cc92 for the key pool.
- **Would have caught it first**: an account-timing run
  ([T](#checks-the-entries-call-for)): two or more accounts under random
  user actions that reach several of them (here a pool toggle and
  paging), judged by D11's budget read from each account's request
  instants: no two accounts' requests that one action caused are closer
  than the least gap. It fails whenever a drawn gap falls under a
  second. It does not exist; the unit tests then asserted the gap the
  code gave, one millisecond and `1..=5_000` ms.
- **Regression test**: the key pool's test and the paging view test,
  which assert a least gap of one second since `858cc4363` and
  `525197234`.
- **Fixed by**: 858cc4363 (`FAN_OUT_MIN_GAP_MS = 1_000` in both). Tests:
  run 50468350860 (`kyubi-matrix` lib 65 of 65, `it` 353 of
  353) and run 50469903689 (clippy clean, lib 65 of 65, the inventory
  test 5 of 5, and mutations M1 to M10 each caught by its test).

### B53. 2026-12-19, one settings change gave each profile its own fan-out schedule

- **Found by**: the D90 `shell-reviewer` review of the key pool's shell,
  finding 3(b).
- **Where**: `kyubi-ui::workspace` (the settings read that calls the
  pool) and `kyubi-matrix::key_pool`; unverified shell.
- **What goes wrong**: the workspace called `KeyPool::set_enabled` once
  per profile, so one toggle of `key_pool.enabled` that opened accounts
  in two profiles started two schedules from the same instant, and the
  first accounts of each could read their own clients within a
  millisecond of each other.
- **Since**: aef47cc92.
- **Would have caught it first**: the account-timing run
  ([T](#checks-the-entries-call-for)) with accounts in two profiles and
  settings changes among its actions, judged by the same budget. It does
  not exist.
- **Regression test**:
  `turning_two_profiles_on_at_once_reads_all_their_accounts_on_one_schedule`,
  though it fails the old shape only when the two schedules happen to
  come within a second.
- **Fixed by**: 858cc4363 (`KeyPool::set_enabled_all`, one call). Tests:
  run 50468350860 (`kyubi-matrix` lib 65 of 65, `it` 353 of
  353) and run 50469903689 (clippy clean, lib 65 of 65, the inventory
  test 5 of 5, and mutations M1 to M10 each caught by its test).

### B54. 2026-12-19, an own read's turn counted from when the asker took it

- **Found by**: the D90 `shell-reviewer` review of the key pool's shell,
  finding 3(c).
- **Where**: `kyubi-matrix::key_pool` (`asker`); unverified shell.
- **What goes wrong**: `Ask::Read` carried a wait, and the asker slept
  that long from when it took the note, so a note that waited in the
  queue (the asker busy with an ask) moved the account's turn later and
  could bring two accounts' turns closer than the schedule's gap.
- **Since**: aef47cc92.
- **Would have caught it first**: the account-timing run
  ([T](#checks-the-entries-call-for)) with a busy asker, its actions
  queueing several asks at once, judged by the same budget. It does not
  exist.
- **Regression test**:
  `a_read_due_later_waits_for_its_turn_then_has_the_timelines_report_again`,
  for not-before; the late side is not tested.
- **Fixed by**: 858cc4363 (`Ask::Read { due: Instant }`). Tests: run
  50468350860 (`kyubi-matrix` lib 65 of 65, `it` 353 of
  353) and run 50469903689 (clippy clean, lib 65 of 65, the inventory
  test 5 of 5, and mutations M1 to M10 each caught by its test).

### B55. 2026-12-19, two accounts' back-pagination of one user action goes unspaced when it spans frames

- **Found by**: the D90 shell review of the timeline list's
  back-pagination (`shell-reviewer`, Fable 5.2, 2026-12-19, findings 1
  and 2), by reading; not run.
- **Where**: `kyubi-ui`, `workspace/timeline_list.rs`, `send_asks`;
  unverified shell.
- **What goes wrong**: the fan-out spaces the requests of one frame
  only. Two panels of two accounts whose first rows on screen reach the
  threshold in different frames of one gesture (a window or divider
  drag) each ask alone, so each request goes at once: two homeservers
  get a pagination request within a fraction of a second of each other
  with no jitter (D11, Q378). A `j` that waited and another account's
  layout step in one frame do the same. And a second multi-account frame
  while a schedule waits starts a second schedule with its own gaps, so
  turns of the two can fall together (TM-6 leaves one schedule to the
  shell). Before this branch every request went at once; the branch
  spaces those of one frame and leaves these.
- **Since**: 513c8cd3f (never landed); reading 42 of verification.md §36
  promises the spacing for one frame's steps only.
- **Would have caught it first**: the account-timing run
  ([T](#checks-the-entries-call-for)) with gestures that span frames
  (window and divider drags, a `j` that waits) over panels of two
  accounts, judged by the same budget. TM-6 leaves the schedule across
  frames to the shell, so only a check of the requests themselves sees
  it. It does not exist.
- **Regression test**: `a_drag_over_several_frames_spaces_the_accounts`,
  `a_second_frame_of_several_accounts_joins_the_queue` and the others of
  `kyubi-ui`'s `view_tests/page_turns.rs`; `kyubi-net`'s
  `tests/turn_queue.rs` for the queue.
- **Fixed by**: "Give every request for older rows its turn in one
  queue" (2026-12-23; D332, TM-11 to TM-25).

### B56. 2026-12-17, the selected account's ring is drawn over its avatar's counter

- **Found by**: the owner, looking at the README screenshots an agent
  had taken during the Suzuri redesign, on 2026-12-17; recorded here on
  2026-12-19.
- **Where**: `kyubi-ui`, the account strip's avatars, unverified shell.
- **What goes wrong**: the ring that marks the selected account was the
  avatar element's border, and GPUI paints an element's border after its
  children, so the ring crossed the notification counter, the open-panel
  dot and the warning shield that sit on the avatar's edge.
- **Since**: the Suzuri redesign's branch; never on `master`.
- **Would have caught it first**: the paint-order check
  ([Z](#checks-the-entries-call-for)) on any frame that shows a selected
  account with a mark: nothing is painted over an element except by its
  descendants and by overlays, and a child that overhangs its parent is
  not painted over by the parent's border. It knows nothing of rings or
  counters. The frame's quads carry their draw order (gpui-pre 0.3.14's
  `Window::painted_quads`); which element a quad belongs to is the hard
  part. It does not exist; it is being built with the workspace walk.
- **Regression test**: none; the fix was checked in screenshots.
- **Fixed by**: `96738206b` ("Give the app the Suzuri look, its
  navigator and avatars"), before it landed: the ring is a layer of its
  own beneath the marks.

### B57. 2026-12-19, a send the key pool then refuses is confirmed first, and counts as the session's confirmation

- **Found by**: an audit (Fable's second look at the high-stakes
  specifications, [HS-9](audits/2026-12-19-fable-second-look/HS-9.md),
  finding HS9-5), by reading; not run.
- **Where**: `kyubi-matrix::account::actor` (the send paths through
  `send_as` and `module_send_permit`, then `act_on_row`); unverified
  shell, which asks two verified checks in the wrong order.
- **What goes wrong**: the actor asks the send-as check
  (`SendSession::check`) before `act_on_row` asks the key pool's
  `needs_confirmation`, where accounts-and-crypto.md has the action path
  ask the key-pool policy "before the send-as check". In a room with
  `composer.confirm_send = first-in-session`, a reply whose target row
  was decrypted by the pool after the target was set is confirmed by the
  user ("Send as ...?") and then refused with `NeedsConfirmation`; the
  session counts as confirmed, so no later send of the session asks.
- **Since**: not traced to a commit.
- **Would have caught it first**: an independent test of the send paths
  ([I](#checks-the-entries-call-for)) through the real actor and a mock
  server: random sequences of reply targets, sends, confirmations and
  pooled decryptions arriving between them, judged by SA-6's sentence
  "the user is never asked to confirm a send that would be refused". It
  does not exist.
- **Regression test**: `kyubi-matrix`'s `send_as` and `pool_confirm`
  tests of 2026-12-22, which count the session's confirmations under a
  row the pool decrypted, and `kyubi-ui`'s
  `a_reply_to_a_pooled_root_asks_before_the_send_as_check`.
- **Fixed by**: the actor asks the key pool's question before the
  send-as check on every send that acts on a row (2026-12-22). The
  `shell-reviewer` (D90) found that a thread panel then lost the first
  answer while the second question stood, and asked it again; the held
  reply now carries it. Its fake actor had kept the old order.

### B58. 2026-12-19, a `do` reply carries the status line's text in clear outside a fixture session

- **Found by**: an audit (Fable's second look,
  [HS-19](audits/2026-12-19-fable-second-look/HS-19.md), finding
  HS19-1), by reading; not run. The session that filed the audit read
  the reply path again.
- **Where**: `kyubi-automation` (the `do` request's reply), unverified
  shell; and verification.md §19, which has a `Refused` or `Failed` put
  "into the reply with the text that stands beside the mark just read",
  with no reveal decision (`kyubi-core::dirs`'s `Reveal` has no kind for
  it).
- **What goes wrong**: a `Refused` or `Failed` answer puts the status
  line's text into the reply without a reveal permit. In a session the
  reveal decision does not count as a fixture session, where
  `snapshot --unredacted`, `logs --show` and `screenshot` answer
  `NotFixtureSession`, `do` of the send action with a draft beginning
  `/budget-q3` replies that there is no command `/budget-q3`: the
  draft's first word in clear. Every handler's refusal text and every
  text a module gives the status line leave the same way. Not reached
  while every session is a fixture session; it is a hole in the second
  check, which "checks it on every request, so a bug in the gate does
  not by itself reveal anything" (testing-and-automation.md).
- **Since**: the status line's text in `do`'s reply (AG-9 to AG-12, in
  `action_answer.rs`, last changed 2026-12-15); not traced further.
- **Would have caught it first**: a planted-data run
  ([L](#checks-the-entries-call-for)): a session that is not a fixture
  session, whose drafts, room names, refusal texts and module texts hold
  planted text, driven by random endpoint requests and actions, judged
  by "no reply carries a planted byte unless a reveal permit for its
  kind was given". It does not exist.
- **Regression test**:
  `do_tests::a_refusal_has_no_text_outside_a_fixture_session`
  (`kyubi-automation`).
- **Fixed by**: the commit of 2026-12-22 that adds this line: the reply
  asks `may_reveal` for `StatusText` (AG-8), and without the permit
  sends a fixed sentence.

### B59. 2026-12-19, a screenshot path with `..` writes outside the data root

- **Found by**: an audit (Fable's second look,
  [HS-19](audits/2026-12-19-fable-second-look/HS-19.md), finding
  HS19-4), by reading; not run. The session that filed the audit read
  the check again.
- **Where**: `kyubi-automation` (the `screenshot` request), unverified
  shell.
- **What goes wrong**: the check `path.starts_with(screenshots)`
  compares components and does not resolve `..`, so
  `<root>/automation/screenshots/../../../elsewhere/x.png` passes and
  the PNG is written outside the root, where testing-and-automation.md
  says "the app writes no file outside its data root". Only in a fixture
  session, by a client that holds the endpoint's token and runs as the
  same user.
- **Since**: not traced to a commit.
- **Would have caught it first**: a fuzzer of the endpoint's requests
  ([F](#checks-the-entries-call-for)) whose paths are generated with
  `..`, links and absolute parts, judged by "every file the app writes
  lies inside its data root". It does not exist: the nightly fuzzers
  judge no panic, round trips and limits only.
- **Regression test**: `screenshot_tests` in `kyubi-automation`: a path
  with `..`, a folder below or a link standing at the name is refused.
- **Fixed by**: the commit of 2026-12-23 that adds this line: `stays_in`
  admits only a plain file name right in the screenshot directory.

### B60. 2026-12-19, at the window's opening a failed read of the screen-capture setting is not reported

- **Found by**: an audit (Fable's second look,
  [HS-23-24](audits/2026-12-19-fable-second-look/HS-23-24.md), finding
  HS23-1), by reading; not run.
- **Where**: `kyubi-ui`, `Workspace::apply_capture`; unverified shell.
- **What goes wrong**: on Windows, the first `apply_capture` of a run
  sets the notice that the setting could not be read; since the window
  is then hidden and the first-hidden notice has not been shown, that
  notice replaces it and tells the user to set
  `privacy.screen_capture.exclude` to `false`, a setting that could not
  be read. privacy-and-security.md: "A failed read keeps the window
  hidden and says so in the status line." Two more of the same kind: on
  macOS and Linux the failure notice says the window stays hidden while
  nothing hides it, and "could not be hidden" is shown also when the
  failed call was the one that shows the window. On Windows the window
  is hidden either way.
- **Since**: not traced to a commit.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with any fallible read or OS call
  failing at any call, judged by "what the UI claims (snapshot,
  settings, status line) is what is running". It does not exist.
- **Regression test**:
  `stage_tests::the_status_line_says_what_the_capture_call_did` and
  `stage_tests::a_damaged_file_is_a_failed_read_of_the_capture_setting`
  (`kyubi-ui`), and every input of the core's answer in
  `capture_notices_tests`.
- **Fixed by**: the commit of 2026-12-23 that adds this line: the core
  decides what is said (SC-5 to SC-8). Since D147 a damaged settings
  file gave the safest value as if it had been read, which brought the
  wrong advice back by another way; that counts as a failed read now.

### B61. 2026-12-19, a media preview setting the homeserver sets to a value that is not text counts as unset, so media loads

- **Found by**: an audit (Fable's second look,
  [HS-2-3-6](audits/2026-12-19-fable-second-look/HS-2-3-6.md), finding
  HS2-1), by reading; not run.
- **Where**: `kyubi-matrix::account::avatars` (`room_rules`, `field`,
  `room_config`, `global_config`), unverified shell, feeding
  `kyubi-core::settings::media` (`homeserver_previews`,
  `homeserver_invite_avatars`, SR-19), verified, whose inputs cannot say
  "defined, but not text" or "could not be read".
- **What goes wrong**: a room's `m.media_preview_config` of
  `{"media_previews": false}`, `null` or `1` reaches the core through
  `as_str()` as "not set", so the global event or `on` decides and media
  loads as the local `privacy.media.autoload` allows. The Matrix
  specification has the room's value used when the event defines the
  property, and "Clients MUST treat any unrecognised value for either
  property as `off`". A failed read of the room's event is passed as
  "not set" too, decided in the shell towards loading, where
  configuration.md gives the reading of these values to the core.
- **Since**: the caller `room_rules`, written after the audit of
  2026-12-16, which judged the contract alone.
- **Would have caught it first**: an independent test of the media rules
  ([I](#checks-the-entries-call-for)) through serde_json and ruma's
  event types: random contents of every JSON type for the stable and
  unstable events at room and global level, and failed reads, judged by
  the specification's two sentences. It exists since 2026-12-23:
  `media_rules_apart` in `kyubi-matrix`.
- **Regression test**:
  `media_rules::tests::a_media_setting_that_is_not_text_is_off_and_not_unset`
  and, through the SDK's store,
  `avatars::a_media_setting_is_read_from_the_room_then_the_account`
  (`kyubi-matrix`).
- **Fixed by**: the commit of 2026-12-22 that adds this line: the four
  events reach the core as `RawSetting` (SR-19). What matrix-sdk drops
  before its store is B270.

### B62. 2026-12-19, a late rename answer lands on another account's dialog

- **Found by**: an audit (Fable's second look,
  [HS-5](audits/2026-12-19-fable-second-look/HS-5.md), finding HS5-7),
  by reading; not run.
- **Where**: `kyubi-ui`, `workspace/account_manager.rs` (`renamed`,
  `Cancel`); unverified shell.
- **What goes wrong**: a rename's answer is matched to the dialog by
  panel alone. The user submits a name for account A while A's actor is
  busy, cancels, selects account B and types the same name; A's
  `Flagged` answer then makes B's dialog flagged with A's class, and
  `ctrl-enter` sends the name on B with `confirmed`, past B's own check.
  A late `Ok` closes B's dialog with "Device renamed". The name must be
  retyped exactly before the answer comes. The design sends "a flagged
  name only when the user confirmed that very name".
- **Since**: not traced to a commit.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), with actors' answers arriving
  late between steps, judged by "state tied to a selection refers to
  what is selected": an answer changes only the dialog it was asked for.
  It does not exist.
- **Regression test**:
  `a_late_answer_leaves_a_later_rename_dialog_alone` (`kyubi-ui`,
  `workspace/view_tests.rs`).
- **Fixed by**: in two steps. By 2026-12-23 answers already found the
  dialog by its account; the commit of 2026-12-23 that adds this line
  numbers each ask, so a later dialog of the same account is left alone
  too.

### B63. 2026-12-19, two events with one ID in different rooms are merged into one notification

- **Found by**: an audit (Fable's second look,
  [HS-10](audits/2026-12-19-fable-second-look/HS-10.md), finding
  HS10-1), by reading; not run.
- **Where**: `kyubi-core::notify` (`spec_event_named`, NT-3 and NT-4),
  verified: the spec compares the interned event number alone; and
  `kyubi-matrix::account::notify` (`ProfileIds::event`), unverified,
  which interns the event ID alone.
- **What goes wrong**: account B's homeserver hands B an event with an
  ID that account A already showed in another room (in room versions 1
  and 2 the sending server chooses the ID). The core answers `Merge`:
  A's notification of the real message is replaced by the other room's
  text, under both accounts' names, and a click opens A's room. The
  design merges "the same event ID in a shared room". Not a leak; honest
  servers on room version 3 and later do not produce it.
- **Since**: the deduplication of NT-3 and NT-4, verified 2026-12-04.
- **Would have caught it first**: an independent test of the
  notification path ([I](#checks-the-entries-call-for)) through
  matrix-sdk: random events for several accounts and rooms, with IDs
  repeated across rooms as a hostile or old-version server can, judged
  by accounts-and-crypto.md's deduplication sentence. It exists since
  2026-12-23 from the interned rooms and events on:
  `tests/notify_apart.rs` in `kyubi-matrix`.
- **Regression test**:
  `notifier::tests::one_event_id_in_two_rooms_shows_two_notifications`
  (`kyubi-ui`), and `nt4_an_event_id_in_another_room_is_another_event`
  and `an_event_id_in_two_rooms_is_two_events_of_the_profile`
  (`kyubi-matrix`).
- **Fixed by**: the commit of 2026-12-22 that adds this line: an event
  is named by its room and its ID (`SharedEvent`, NT-4), in the core,
  the interner and the notification's tag.

### B64. 2026-12-19, a harness homeserver typed with a trailing slash locks the fixture root

- **Found by**: an audit (Fable's second look,
  [HS-19](audits/2026-12-19-fable-second-look/HS-19.md), finding
  HS19-3), by reading; not run.
- **Where**: `kyubi-core::dirs` (`listed`, `gate_open`; AG-1 and AG-5),
  verified: the spec compares homeservers as strings, where the harness
  file holds "scheme, host and port of each harness homeserver"; fed by
  the registry's text in `kyubi`'s `main.rs`.
- **What goes wrong**: an account added with the homeserver typed as
  `http://127.0.0.1:20123/` against the allowlist entry
  `http://127.0.0.1:20123` passes NP-1, which compares URL parts, and is
  stored with the slash. From then on every reveal answers
  `ForeignAccount`, and at the next launch the gate refuses and the app
  exits; only `kyubi-ctl fixture reset` recovers the root. It fails
  closed: equal strings have equal parts.
- **Since**: the gate's comparison (`dirs.rs`, last changed 2026-12-05).
- **Would have caught it first**: an independent test of the gate
  ([I](#checks-the-entries-call-for)): random spellings of one
  homeserver (a trailing slash, letter case, the default port written
  out) made through `Url` as the callers make them, judged by "NP-1's
  admission and the gate agree". It exists since 2026-12-23:
  `start_rules_tests` in `kyubi`.
- **Regression test**:
  `the_gate_admits_a_homeserver_however_it_was_typed` (`kyubi`).
- **Fixed by**: the commit of 2026-12-22 that adds this line: the gate
  compares as NP-1 does (AG-1).

### B65. 2026-12-19, a harness file in a root with real accounts sets their registry aside and opens the endpoint

- **Found by**: an audit (Fable's second look,
  [HS-20](audits/2026-12-19-fable-second-look/HS-20.md), finding
  HS20-1), by reading; not run.
- **Where**: `kyubi-core::storage` (`choose_secret_store`, ST-3;
  `state_key_action`, ST-8) and `kyubi-core::dirs` (`gate_open`, AG-1),
  verified, each right for its inputs; composed by `kyubi`'s `main.rs`
  (`open_accounts`, `main`) and `kyubi-matrix::storage::book`,
  unverified.
- **What goes wrong**: a development build given `--data-root X`, where
  X holds accounts whose registry is sealed under the OS keyring's state
  key and a `harness.json` put there by hand that names other
  homeservers. ST-3 chooses the fixture store, which holds no state key,
  so ST-8 answers `SetAsideRegistry`: the real registry is renamed
  aside, an empty one is made, and the gate, reading that empty
  registry, opens the endpoint under `--automation`.
  testing-and-automation.md wants the refusal "stored account outside
  the allowlist" with nothing of the root changed. No real account is
  served, since their keys stay in the keyring, but the registry is
  moved without the user asking, and a later start without the harness
  file stops because the registry does not open. The first two steps
  need no `--automation`.
- **Since**: not traced to a commit.
- **Would have caught it first**: a data-root run
  ([D](#checks-the-entries-call-for)): random data roots (accounts
  stored under the keyring's or the fixture store's key, a harness file
  absent, damaged or naming other homeservers) started with each flag
  and build kind, judged by the design's start rules: the endpoint
  starts only when every stored account is on the allowlist, and a start
  it refuses changes nothing in the root. It exists since 2026-12-23:
  `start_rules_tests` in `kyubi`, over all the roots as plain data and,
  for a development build, on disk.
- **Regression test**:
  `a_harness_file_beside_another_registry_changes_nothing`,
  `a_damaged_harness_file_is_an_error` and
  `the_gate_refuses_a_root_that_is_no_harness_before_its_accounts_are_known`
  (`kyubi`), and `a_registry_the_harness_did_not_write_is_left_as_it_is`
  (`kyubi-matrix`).
- **Fixed by**: the commit of 2026-12-22 that adds this line:
  `state_key_action` reads which store was chosen and refuses (ST-18),
  before anything in the root is created. A harness file that is there
  and does not read stops the start, and the automation gate is asked
  once before the accounts are opened, so a start it refuses for the
  root itself changes nothing there.

### B66. 2026-12-19, a panel that takes focus as it opens is drawn without the keys the window names

- **Found by**: the workspace walk ([W](#checks-the-entries-call-for)),
  by its stale-frame check, on its first runs (`on-ci` run 50482034286);
  see the check ledger's entry "the workspace walk's first findings".
- **Where**: `kyubi-ui::workspace::select` (`read_frame_keys`),
  unverified shell.
- **What goes wrong**: `render` reads the key of each bound element (the
  window bar's palette field, the status line's hints, a rail marker's,
  a row button's) through its panel's focus handle, and GPUI answers
  from the last frame drawn. A panel that opens and takes focus, such as
  the account manager from the start panel, has a handle that frame
  lacked, so the frame that shows it draws the window bar and the status
  line without their keys, and they stay missing until something else
  draws.
- **Since**: `52037da69` ("Give selected elements a named Select action,
  bound ones their shortcut").
- **Would have caught it first**: the workspace walk, judged by "the
  frame drawn equals the frame a forced full redraw draws": random
  actions, with a forced redraw compared after each. It knows nothing of
  key hints. It exists since this entry's commit.
- **Regression test**:
  `walk_tests::a_panel_opened_names_its_keys_in_the_frame_that_shows_it`,
  which fails without the fix (`on-ci` run 50525933318).
- **Fixed by**: this entry's commit: after each frame, `render`'s
  deferred step reads the keys again from the frame just drawn and asks
  for one more frame where they differ.

### B67. 2026-12-19, a press in a new-tab panel takes the keys from its filter

- **Found by**: the workspace walk ([W](#checks-the-entries-call-for)),
  by "the focused element is drawn and takes keys" (`on-ci` run
  50486196524, seed 1).
- **Where**: `kyubi-ui::workspace` (the panel body's press handling),
  unverified shell.
- **What goes wrong**: a panel's body tracks its own focus handle, and
  GPUI ends a press that no focusable child took by focusing that
  handle. In a new-tab panel the keys belong to the filter (D112), so a
  press on the panel away from the filter left the keys with an element
  that takes no typing; a timeline whose member sidebar was active kept
  the sidebar marked active while the keys went to the list, so the next
  focus sync sent them back to the sidebar.
- **Since**: not traced to one commit; it shows wherever a panel's keys
  belong to an element other than its own, the member sidebar and the
  new-tab filter (`d2db74ee0`).
- **Would have caught it first**: the workspace walk, judged by "focus
  that rests on a panel's own handle is where the panel's focus rule
  puts it", over random presses. It exists since this entry's commit.
- **Regression test**:
  `walk_tests::a_press_in_a_new_tab_panel_leaves_the_keys_with_its_filter`,
  which fails without the fix (`on-ci` run 50525933318).
- **Fixed by**: this entry's commit: after a press that leaves focus on
  the panel's own element, the panel's sidebar is no longer active and
  the keys go where `focus_target` puts them.

### B68. 2026-12-19, hint mode started while it runs leaves the keys nowhere when it ends

- **Found by**: the workspace walk ([W](#checks-the-entries-call-for)),
  by "the focused element is drawn" (`on-ci` run 50486196524, seed 9).
- **Where**: `kyubi-ui::workspace::hints` (`start_hints`), unverified
  shell.
- **What goes wrong**: `hint::Start` (or `StartSplit`,
  `link::SetTarget`, `link::ToggleFilter`) run while hint mode runs,
  from the palette or `kyubi-ctl do`, recorded hint mode's own element
  as where focus goes back. A key that ended hint mode then focused that
  element, which is no longer drawn, and every later key went nowhere
  until a press.
- **Since**: `2b2d4c7d0` ("Add hint mode: label drawn targets and run
  the typed one").
- **Would have caught it first**: the workspace walk, judged by "the
  focused element is in the frame drawn", over random actions and keys.
  It exists since this entry's commit.
- **Regression test**:
  `walk_tests::hint_mode_started_twice_goes_back_where_it_began`, which
  fails without the fix (`on-ci` run 50525933318).
- **Fixed by**: this entry's commit: a start while hint mode runs keeps
  the first start's way back.

### B69. 2026-12-19, a hover style stays drawn after the pointer leaves an element that came under it

- **Found by**: the workspace walk ([W](#checks-the-entries-call-for)),
  by its stale-frame check (`on-ci` run 50525926742, seeds 8 and 12).
- **Where**: `gpui-pre` 0.3.14, `elements/div.rs` (`Interactivity`'s
  hover listener), a dependency; seen in kyubi's navigator rows and the
  window bar's palette field.
- **What goes wrong**: an element's hover style is painted by where the
  pointer is when the frame is drawn, but repainted only when a pointer
  move finds the element's hover changed from what earlier moves saw. An
  element that comes under a resting pointer (a list that reorders or
  loses an account's rows, a press with no move before it) is drawn
  hovered while the moves saw it not hovered; when the pointer then
  leaves, no repaint comes, and the highlight stays until something else
  draws.
- **Since**: the pinned `gpui-pre` (D2); not traced upstream.
- **Would have caught it first**: the workspace walk, judged by "the
  frame drawn equals the frame a forced full redraw draws", with
  background events that move content under a resting pointer. It exists
  since this entry's commit.
- **Regression test**: none: the bug is upstream, and the walk works
  around it (a resting pointer reports where it is after each step that
  did not move it) until it is fixed.
- **Fixed by**: open; `TODO.md`, "A hover style stays drawn after the
  pointer leaves".

### B70. 2026-12-19, a press outside the palette leaves it open and the keys with nothing drawn

- **Found by**: the workspace walk ([W](#checks-the-entries-call-for)),
  by "the focused element is drawn", with 48 cases from seed 1 (`on-ci`
  runs 50527467287 and 50528681723, both mutation runs, whose mutants it
  does not touch).
- **Where**: `kyubi-ui::palette` (its press handling) and
  `kyubi-ui::workspace` (`sync_focus`), unverified shell.
- **What goes wrong**: the palette took no press outside it, so a press
  on a panel focused that panel and left the palette open, holding no
  keys. While the palette is open, `sync_focus` gives focus to no panel,
  so an edit that closed the pressed panel (`secondary-w`) left the keys
  with the closed panel's element, which no frame draws, until a press.
- **Since**: `f8e3d6f4b` ("Add the M1 shell: the GPUI workspace,
  palette, which-key and kyubi-ctl").
- **Would have caught it first**: the workspace walk, judged by "the
  focused element is in the frame drawn", over random keys and presses.
  It exists since this entry's commit.
- **Regression test**:
  `walk_tests::a_press_outside_the_palette_closes_it`.
- **Fixed by**: this entry's commit: a press outside the palette closes
  it, as `escape` does, and then acts where it fell.

### B71. 2026-12-19, a new-tab row's account marker hangs out of its row in a narrow dock

- **Found by**: the workspace walk ([W](#checks-the-entries-call-for)),
  by its paint-order check, with 200 cases from seed 2 (`on-ci` run
  50530802693, a mutation run whose mutant it does not touch).
- **Where**: `kyubi-ui::workspace::new_tab` (the rows' layout),
  unverified shell.
- **What goes wrong**: a row lays out its kind, the room's name and the
  account marker in a line, and the name took its full width. In a panel
  as narrow as the right dock the row could not hold them, and the
  marker hung past the row's right edge, its border drawn across the
  edge of the row's selection fill.
- **Since**: `e520bfdb4` ("Add the new-tab panel: secondary-t and the
  splits open it").
- **Would have caught it first**: the paint-order check ("nothing is
  painted over an element but its descendants and overlays") over random
  layout moves, as the walk runs it. It exists since this entry's
  commit.
- **Regression test**:
  `walk_tests::a_new_tab_row_keeps_its_marker_in_a_narrow_dock`.
- **Fixed by**: this entry's commit: the name gives way and is cut
  short, as the palette's entries are, and the marker keeps its width.

### B72. 2026-12-19, the navigator's filter takes the keys from a panel where it is not drawn

- **Found by**: the workspace walk ([W](#checks-the-entries-call-for)),
  by "the focused element is drawn", with 200 cases from seed 1 (`on-ci`
  run 50535500216).
- **Where**: `kyubi-ui::workspace::navigator` (`focus_nav_filter`),
  unverified shell.
- **What goes wrong**: `navigator::FocusFilter` runs from anywhere (the
  palette, `kyubi-ctl do`) and focused the navigator's filter field
  whenever one had been made, also when the navigator was closed or
  another panel had focus. The field is drawn only with its navigator,
  so the keys went into a field no frame drew, until a press.
- **Since**: `96738206b` ("Give the app the Suzuri look, its navigator
  and avatars").
- **Would have caught it first**: the workspace walk, judged by "the
  focused element is in the frame drawn", over random actions after
  layout edits. It exists since this entry's commit.
- **Regression test**:
  `walk_tests::the_navigator_filter_takes_focus_only_from_the_navigator`.
- **Fixed by**: this entry's commit: the action acts only when the
  navigator has focus, as `log::FocusFilter` waits for its log.

### B73. 2026-12-19, the keys left with an element not drawn after a zoom, a press in the corner and `secondary-c`

- **Found by**: the workspace walk ([W](#checks-the-entries-call-for)),
  by "the focused element is drawn", with 200 cases from seed 1 (`on-ci`
  run 50537484100).
- **Where**: not traced; `kyubi-ui`, unverified shell.
- **What goes wrong**: with the `kyubi` preset, after
  `workspace::FocusDock`, the keys `space l f` and `space o a` (the
  account manager), `tab_group::ToggleZoom`, a press at the window's
  top-left corner and `ctrl-c` on Linux, the focused element is not in
  the frame drawn. The shrunk walk keeps all six steps; which element
  holds focus, and why, is not yet known.
- **Since**: not traced.
- **Would have caught it first**: the workspace walk, judged by "the
  focused element is in the frame drawn". It exists since this entry's
  commit.
- **Regression test**:
  `walk_tests::the_keys_stay_with_what_is_drawn_after_a_zoom` replays
  the steps. It has never failed: the bug was gone when it was written.
- **Fixed by**: not traced. On 2026-12-23 the steps pass, also on
  `master` at eb3de89ea, and so does the walk at 200 cases from seeds 1
  and 3. Which dock the first step named is not recorded, so all three
  are tried.

### B74. 2026-12-20, an entry of the window's profile that does not parse drops every other profile's entry

- **Found by**: the `shell-reviewer` (D90), reviewing D118's 5db513b8f
  on 2026-12-20.
- **Where**: `kyubi-ui::workspace::session_file` (`OtherWindows::split`)
  and `workspace::session` (`layout_read`), unverified shell.
- **What goes wrong**: when the entry of the window's profile in
  `session/windows.enc` is not of the form, the parse returned only the
  error and dropped the other profiles' entries it had collected; the
  file was set aside and the save after it wrote the window's entry
  alone, so every other profile's layout was left only in a rejected
  copy, of which three are kept.
- **Since**: 5db513b8f.
- **Would have caught it first**: a fuzzer
  ([F](#checks-the-entries-call-for)) over files of several profiles'
  entries, some not of the form, judged by "every entry that does not
  name the window's profile is in the file the next save writes, as it
  was read". It exists in part: the `session_file` fuzz target judges
  that only for a file whose own entry parses.
- **Regression test**:
  `session_tests::an_unparsed_entry_keeps_the_other_profiles_entries`.
- **Fixed by**: this entry's commit: the error carries the other entries
  (`Unparsed`), and the save writes them back.

### B75. 2026-12-20, a profile switch saves over what it could not load, with nothing set aside

- **Found by**: the `shell-reviewer` (D90), reviewing 5db513b8f on
  2026-12-20.
- **Where**: `kyubi-ui::workspace::session` (`switch_profile_now`),
  unverified shell.
- **What goes wrong**: a switch to a profile whose entry did not load as
  written (a panel dropped, a region replaced), or that had a later
  entry of the same profile, saved at once; the dropped panels and the
  later entry were gone from the file, though a start that loses the
  same sets the file aside first (Persistence).
- **Since**: 5db513b8f.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with profile switches among its
  steps, over random saved files, judged by "everything the file held is
  in the file written or in a set-aside copy". It does not exist: the
  walk neither switches profiles nor starts from a file.
- **Regression test**:
  `session_tests::a_switch_sets_aside_what_its_save_would_lose`.
- **Fixed by**: this entry's commit: a switch whose restore is not as
  written, or that left a later entry out, sets the file aside before
  its save, as a start does.

### B76. 2026-12-20, folds, the browsed account or space and member lists are not saved without a layout edit

- **Found by**: the `shell-reviewer` (D90), reviewing 5db513b8f on
  2026-12-20.
- **Where**: `kyubi-ui::workspace::navigator` (`set_fold`, `browse_tab`,
  `reveal_focused`), `workspace::members` (`toggle_members`) and
  `workspace` (`browse_account`), unverified shell.
- **What goes wrong**: none of these changes scheduled a save, so only a
  later layout edit, the window's close or the quit saved them; a space
  folded or browsed in this run was never named by its actor before the
  quit's save, which takes the names at hand, so the next start lost it.
- **Since**: 5db513b8f.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) ending in a quit at a random step,
  through the debounced save and its Name questions, judged by "save
  then restore gives the same workspace". It exists in part: the walk
  saves, restores and saves again at its end, but through `session_file`
  with every room named by hand, so it could not see this.
- **Regression test**:
  `session_tests::what_is_open_is_saved_without_a_layout_edit`.
- **Fixed by**: this entry's commit: each of them schedules the
  debounced save an edit does (`open_state_changed`), without moving the
  layout's revision.

### B77. 2026-12-20, a restored browsing of a removed account browses a tab of another account

- **Found by**: the `shell-reviewer` (D90), reviewing 5db513b8f on
  2026-12-20.
- **Where**: `kyubi-ui::workspace::session` (`navigator_found`),
  unverified shell.
- **What goes wrong**: when the account a restore browsed was removed
  between its question and its answer, `browse_account` refused, and the
  space tab was browsed anyway on the account the navigator was still
  on, whose actor was sent another account's room key.
- **Since**: 5db513b8f.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with restore answers among its
  background events beside account removals, judged by "the navigator
  browses one of the tabs of the account it browses". It exists in part:
  the walk removes accounts between steps, but neither restores nor
  answers a restore's questions, and has no such rule.
- **Regression test**:
  `session_tests::a_restored_browsing_of_an_account_gone_browses_nothing`.
- **Fixed by**: this entry's commit: a tab is browsed only when the
  navigator is on the account afterwards.

### B78. 2026-12-20, a profile switch writes one profile's unread panel fields into another's entry

- **Found by**: the `shell-reviewer` (D90), reviewing 5db513b8f on
  2026-12-20.
- **Where**: `kyubi-ui::workspace::session` (`switch_profile_now`),
  unverified shell.
- **What goes wrong**: the fields this build does not read of each
  restored panel are kept by context key, and a view of one context per
  kind (the log, the navigator) has the same key in every profile; a
  switch kept them, so the next save wrote the first profile's fields
  into the second profile's panel of that view.
- **Since**: 5db513b8f.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with profile switches over files
  whose panels carry random unknown fields, judged by "save then restore
  gives the same workspace", each entry holding only what it was read
  with. It does not exist.
- **Regression test**:
  `session_tests::a_switch_carries_no_unread_fields_across`.
- **Fixed by**: this entry's commit: a switch clears them before the
  other profile's entry is restored.

### B79. 2026-12-20, a restored browsed space that is no longer a tab is browsed

- **Found by**: the `shell-reviewer` (D90), reviewing 5db513b8f on
  2026-12-20.
- **Where**: `kyubi-ui::workspace::session` (`navigator_found`),
  unverified shell.
- **What goes wrong**: a restored browsing was checked only for the
  account still having the room, so a space that had become a subspace,
  or that the account knows but not among its top-level joined spaces,
  was browsed as a tab the strip does not show, against RL-14.
- **Since**: 5db513b8f.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with restore answers among its
  background events, judged by RL-14 stated again in the shell: "the tab
  browsed is one of the browsed account's tabs" after every step. It
  does not exist.
- **Regression test**:
  `session_tests::a_restored_space_that_is_no_tab_is_not_browsed`.
- **Fixed by**: this entry's commit: the shell asks the core's
  `kept_tab` (`nav_tab::kept_space`), and a space that is no tab is
  browsed outside any space.

### B80. 2026-12-20, an account's least recent rooms are on no list past the first 200

- **Found by**: the one-time audit of 2026-12-16 (RL-1), filed only as a
  `TODO.md` item; the owner using the app saw it on 2026-12-20, when a
  space showed two of its rooms and none of its subspaces, and the room
  picker did not find a joined room.
- **Where**: `kyubi-matrix::account::actor` (the room list and
  `browse_tabs`), unverified shell.
- **What goes wrong**: both room-list views took matrix-sdk-ui's dynamic
  adapters with a page of 200 and never asked for another, so an account
  with more rooms lost the least recent ones from the whole list and
  from the tabs. The navigator's tree draws a space's children only from
  the listed rooms, so a quiet space lost most of its rooms and
  subspaces, though the space itself was listed.
- **Since**: 430fb1e29.
- **Would have caught it first**: library sequences
  ([R](#checks-the-entries-call-for)) over accounts of random size, some
  past the library's page and batch sizes, judged by an invariant kyubi
  relies on: every room the client holds and has not left is on the
  actor's whole list, and every child the space graph names is on it
  too. It does not exist.
- **Regression test**:
  `room_list_whole::every_room_is_listed_past_one_page`.
- **Fixed by**: this entry's commit: the views take a page no list fills
  (`WHOLE_LIST`).

### B81. 2026-12-20, a sender without a display name is labelled and announced by their user ID

- **Found by**: reading the code while building D123's sender line,
  which needed to know whether a row's `sender_name` was a display name.
- **Where**: `kyubi-ui`'s row labels (`timeline_view.rs`, `focused.rs`,
  `threads.rs`, `pins.rs`, `module_rows.rs`), the announcer and the
  reply bar, over `kyubi-matrix::account::rows::person`, unverified
  shell.
- **What goes wrong**: a row's `sender_name` is the sender's user ID
  when they set no display name, and every label, the announcer and a
  fallback row's stub text (also its `RowSnap::text`) took `sender_name`
  as it was. The user ID went into the accessibility tree, what the
  announcer says and the semantic snapshot, all of which D92 keeps free
  of identifiers.
- **Since**: D92 (2026-12-17), which took user IDs out of every label
  while rows kept naming such a sender by their ID (96738206b and
  earlier).
- **Would have caught it first**: planted data
  ([L](#checks-the-entries-call-for)): fixture accounts and senders
  without display names whose user IDs are planted, judged by no planted
  byte in an accessible label, an announcement or a snapshot. It does
  not exist.
- **Regression test**:
  `view_tests::timeline_look::a_sender_line_draws_the_user_id_after_the_name_in_monospace`
  (the label's name for such a sender, and no ID in the snapshot).
- **Fixed by**: this entry's commit, for timeline rows:
  `TimelineRow::sender_id` says whether the name is a display name, and
  labels take `accounts::sender_label`. The thread list's root and
  latest senders (`ThreadEntrySnap::root_sender`) and a reply preview's
  sender still fall back to the ID; `TODO.md`, "Identifiers in the
  monospace face: what D123 leaves open".

### B82. 2026-12-20, a timeline row's user ID stands off its display name's baseline

- **Found by**: the owner, in the installed build: the user ID after a
  sender's display name sat visibly off the name's baseline.
- **Where**: `kyubi-ui`'s `workspace/timeline_view.rs`, the sender line
  of D123, unverified shell.
- **What goes wrong**: the line aligned its texts with GPUI's
  `items_baseline`, but GPUI gives its layout engine no text baseline,
  so the engine lines up the bottoms of the items instead. The 13-pixel
  name and the 10-pixel ID inherited a line height relative to their
  sizes, so their line boxes differed in height and, bottoms aligned, so
  did their baselines; the time beside them was centred on the head
  instead.
- **Since**: D123 (`84e633f2c`, 2026-12-20).
- **Would have caught it first**: text geometry
  ([G](#checks-the-entries-call-for)): rows of texts in faces of
  different sizes, judged by every text on a line standing on one
  baseline as GPUI paints it. It did not exist.
- **Regression test**: first
  `view_tests::timeline_look::a_row_head_stands_on_one_baseline_with_the_time_at_its_right_edge`,
  which compared laid-out boxes and font metrics within half a pixel;
  replaced (see *Reopened*).
- **Fixed by**: D125 (`a1d77eb50`), in part: every text of the head had
  one line height and was moved down by the distance from its baseline
  to the lowest one, from the text system's metrics
  (`workspace/head_line.rs`). GPUI's own `TextSystem::baseline_offset`
  is not used: it takes the font metrics' descent, which is negative,
  where the shaped line GPUI paints with has it positive.
- **Reopened**: 2026-12-21, by the owner, from an ink profile of the CI
  screenshot of D125 (on-ci run 50702568170): at 820 px the name's
  baseline fell on device row 725 and the ID's and the time's on 726;
  the same one-row gap at 1500 and 560 px. Two causes: layout rounds the
  margins D125 computed (1.125 px drawn as 1), and GPUI paints from the
  shaped line's ascent and descent, which are not the font's metrics.
  The regression test passed because it had been relaxed to allow half a
  pixel for layout rounding (check-ledger entry "2026-12-21, a relaxed
  baseline test let B82 through").
- **Fixed again by**: this entry's revision (D126): each text is placed
  after shaping, so the baseline GPUI paints falls on one device pixel
  row for the whole head, from the shaped line's own metrics. Regression
  test, exact by device row at four scale factors and four text sizes:
  `view_tests::timeline_look::a_row_head_paints_one_baseline_row_with_the_time_at_its_right_edge`;
  and an ink profile of the CI screenshots.

### B83. 2026-12-20, a timeline row's user ID is cut though the row has room for it

- **Found by**: the owner, in the installed build: user IDs ended in an
  ellipsis, even a short localpart, with free space after the time.
- **Where**: `kyubi-ui`'s `workspace/timeline_view.rs`, the sender line
  of D123, unverified shell.
- **What goes wrong**: the ID was held to `max_w(relative(0.6))`, three
  fifths of the sender line. The line had no width of its own: it was as
  wide as the name and the ID it held, so the ID was held to three
  fifths of a box that existed to hold it, whatever the row's free
  space.
- **Since**: D123 (`84e633f2c`, 2026-12-20).
- **Would have caught it first**: text geometry
  ([G](#checks-the-entries-call-for)): random names, IDs and widths,
  judged by no text being cut where its whole width fits the space it is
  given. It did not exist; D123's view test checked order and face, not
  width.
- **Regression test**:
  `view_tests::timeline_look::a_user_id_is_cut_only_where_its_row_has_no_room_for_it`,
  a property over seeded draws of names, IDs and window widths.
- **Fixed by**: this entry's commit (D125): the sender line takes the
  row's free space up to the time, which stands at the right edge; the
  ID does not shrink and is held to the line less the name's least width
  and the gap, so the name gives way first and the ID only where the row
  has no room.

### B84. 2026-12-21, a dock that yields to the centre still takes its width

- **Found by**: the owner, in a CI screenshot 560 px wide: the room list
  was empty and the timeline did not widen into its place. The view test
  of D126 then failed at 640 px and 22 px a rem, where the head it
  measured was squeezed to 154 px.
- **Where**: `kyubi-ui`'s `workspace.rs`, `render_dock`, unverified
  shell.
- **What goes wrong**: the core hides every group of a dock that yields
  to the centre's least width (LT-23) or is auto-hidden without focus
  (LT-27), but `render_dock` left out only a dock marked hidden. A
  yielded dock drew its frame at its full width with nothing in it, so
  the centre had less room than LT-23 yields to give it.
- **Since**: the M1 shell and its verified layout (`f8e3d6f4b`,
  `f9081ed53`, 2026-11-30).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with window resizes among its
  steps, judged by no region drawing a frame with nothing drawn in it.
  The walk does not resize the window and has no such rule.
- **Regression test**:
  `view_tests::timeline_look::a_yielded_dock_leaves_its_width_to_the_centre`.
- **Fixed by**: this entry's commit: a dock draws its frame only when
  the core draws one of its groups.

### B85. 2026-12-21, a row head narrower than its least width draws its marks past its edge

- **Found by**: reading the layout while answering the check-ledger
  entry "2026-12-21, a row head's marks past its edge in a squeezed
  centre": nothing seen in a build.
- **Where**: `kyubi-ui`'s `workspace/timeline_view.rs`, the row head of
  D125, unverified shell.
- **What goes wrong**: the sender line's left padding (the name's least
  width and the gap, D125's exact shrink order) is a least width layout
  cannot take away, and the time and the marks do not shrink. A head
  narrower than that padding, the marks and the gap between them, as in
  a narrow split panel at a large text size, draws the time and the
  marks past the head's right edge, where the panel cuts them.
- **Since**: D125 (`a1d77eb50`, 2026-12-21).
- **Would have caught it first**: text geometry
  ([G](#checks-the-entries-call-for)) at panel widths down to the least
  a panel may have, judged by every text of a line lying within the
  line's box.
- **Regression test**: none yet.
- **Fixed by**: open; `TODO.md`, "A row head narrower than its least
  width".

### B86. 2026-12-21, a short display name is padded out to 40 px before its user ID

- **Found by**: the owner, in the installed build (`a1d77eb50`): after a
  two-character display name the user ID stood about 50 px on, not at
  the usual small gap.
- **Where**: `kyubi-ui`'s `workspace/timeline_view.rs`, the sender line
  of D125, unverified shell.
- **What goes wrong**: D125 lets the name give way down to 40 px before
  the ID is cut. The name's box carried that floor as a least width for
  every name, so a name narrower than 40 px was padded out to 40 and its
  ID drawn after the padding: a floor meant for a name being cut acted
  on names that were never cut. The ID's room was also held to the line
  less 40 px rather than less the short name, so a long ID after a short
  name was cut with room to spare.
- **Since**: D125 (`a1d77eb50`, 2026-12-21).
- **Would have caught it first**: text geometry
  ([G](#checks-the-entries-call-for)): random name lengths, judged by
  the gap between two texts of a line being the same constant whatever
  their lengths. D125's tests drew names of random length but judged
  only cutting and baselines.
- **Regression test**:
  `view_tests::timeline_look::a_user_id_follows_its_name_at_one_gap_whatever_the_name_s_length`,
  names of 1, 2, 10 and 40 characters; the cut-ID property test now
  takes the least width as 40 px or the name's own width, whichever is
  less.
- **Fixed by**: this entry's commit: the sender line is built at layout
  time, once GPUI has shaped the name, and takes the least of the name's
  width and 40 px as its least width and padding.

### B87. 2026-12-21, an account's presence dot keeps a colour from before its user ID is known

- **Found by**: the owner using the app: a small dot at the upper left
  of an account's avatar in the account rail took a colour during
  startup and kept it after the account's user ID had loaded.
- **Where**: `kyubi-ui`'s `workspace/navigator_view.rs` (the account
  rail), `workspace/identity.rs` and `workspace/avatars.rs`, unverified
  shell.
- **What goes wrong**: the dot is the presence mark (a panel of the
  account open). It was drawn in the account marker's colour, decided by
  the account's place in the registry, while the avatar, the ring and
  the indicator beside it took the user ID's colour once the account's
  own profile came in (D116), so the dot never followed. Those elements,
  and the composer's accent bar and avatar, drew the marker's colour
  until the profile came, even though the user ID was known earlier from
  the stored session, and changed colour when it came.
- **Since**: D116's elements (`eba296bcf`, 2026-12-20); the dot's colour
  is older (`96738206b`, 2026-12-17).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with an account's facts (its user
  ID from its keys, its own profile, its marker read again) among the
  background events, in any order, judged by every element coloured from
  an account being in its user ID's colour once the ID is known and
  neutral before. The walk has neither the events nor the rule; the
  order check below runs them for one account.
- **Regression test**:
  `view_tests::identity::account_colours_follow_the_user_id_in_any_order`,
  every order of the three facts, each element checked after each.
- **Fixed by**: this entry's commit (D127): the dot is an identity
  element with its own switch, the seed comes from the user ID as soon
  as either fact names it, and an account's elements are neutral until
  then.

### B88. 2026-12-21, a line feed in an identifier forges a line of its tooltip

- **Found by**: the verus-auditor's audit of component 48's restated
  spec (D89), reading the shell's call: `id_draw::tip_text`.
- **Where**: `kyubi-ui`'s `workspace/id_draw.rs`, unverified shell.
- **What goes wrong**: a tooltip that names an escaped identifier added
  a line "As written: " and the identifier's own characters. An
  identifier may hold a line feed (a room alias's localpart, or a
  historical user ID's), so the tooltip drew a second line the
  identifier wrote itself, which could read as another "As written"
  line; a bidirectional control could reorder the line.
- **Since**: D124's tooltip (`a1d77eb50`, 2026-12-21).
- **Would have caught it first**: hostile text
  ([U](#checks-the-entries-call-for)): identifiers holding controls and
  bidirectional characters through every tooltip, judged by the
  tooltip's lines being the design's and holding no control from its
  input. The tooltip's tests fed only a Cyrillic look-alike.
- **Regression test**:
  `workspace::id_draw::tests::controls_in_an_identifier_forge_no_tooltip_line`,
  a line feed, NUL, DEL and a C1 control in one identifier.
- **Fixed by**: this entry's commit (D130): the tooltip no longer writes
  the identifier out; it names each escaped character by its escape and
  its Unicode name, and every character it draws from the identifier is
  printable ASCII.

### B89. 2026-12-21, a heart sent with its emoji selector is drawn as a monochrome symbol

- **Found by**: the owner using the app on Windows: a heart reaction
  drew as a black text heart while other emoji were in colour.
- **Where**: `kyubi-ui`'s text drawing (message bodies, reaction keys,
  the reaction picker, names), unverified shell, and the bundled text
  face.
- **What goes wrong**: kyubi sends and receives the heart as
  `U+2764 U+FE0F`. Source Sans 3, the bundled text face (D91, D97), has
  its own glyph for `U+2764` and ignores the variation selector, and
  GPUI changes face only for a character the face lacks, so the heart is
  drawn from Source Sans 3. `☺`, `✔`, `‼`, `⁉`, `™`, `©`, `®`, `▶` and
  `↔` with `U+FE0F` are drawn the same way. On every system, not only
  Windows.
- **Since**: the bundled text face (D91, 2026-12-16).
- **Would have caught it first**: Unicode's emoji test list drawn
  through each text site with each emoji setting on each OS, judged by
  Unicode's presentation rules read from the shaped glyphs
  ([V](#checks-the-entries-call-for)): the heart with `U+FE0F` would be
  the first of the list's sequences drawn from a monochrome glyph. The
  check does not exist.
- **Regression test**:
  `emoji::tests::a_heart_with_its_selector_is_emoji` in `kyubi-ui`, and
  the core's component 50
  ([verification.md](verification.md#50-emoji-presentation)).
- **Fixed by**: D133's commits: the core splits text into emoji and text
  runs by Unicode's rules, and the shell draws emoji runs in an emoji
  face by name.

### B90. 2026-12-21, the line breaks between a formatted body's tags draw as empty lines

- **Found by**: the owner using the app: a notice laid out as paragraphs
  and lists, with a line break after each closing tag as Markdown
  renderers write them, showed a tall empty gap between every paragraph
  and list item, and list items opened with a space.
- **Where**: `kyubi-ui`'s `html.rs` (the parser's text) and
  `workspace/rich_rows.rs` (blocks), unverified shell.
- **What goes wrong**: a text node of only white space between two block
  elements became a block of its own holding a line break, and a line
  break inside a paragraph was drawn as one, where HTML draws neither:
  outside `pre` and `code` a run of white space is one space, and white
  space at the edges of a block is not drawn.
- **Since**: the first rich-text renderer (`4567ef1`, 2026-12-18) or
  earlier.
- **Would have caught it first**: the `formatted_body` fuzzer and the
  corpus ([F](#checks-the-entries-call-for)), judged also by a layout
  invariant that needs no expected output: no drawn block is empty or
  white space only, and no line outside a code block starts or ends with
  a space. Bodies from the Markdown renderers clients use (each writes a
  line break after its closing tags) would have tripped it at once. The
  corpus test checks the text stays within its input, not the layout;
  the invariant does not exist yet.
- **Regression test**:
  `workspace::rich_rows::tests::line_breaks_between_tags_draw_nothing`,
  and `html::tests::line_breaks_between_tags_become_one_space`.
- **Fixed by**: this entry's commit (D136): the parser collapses white
  space outside `pre` and `code`, and the renderer drops it at the edges
  of a block.

### B91. 2026-12-21, a hostile homeserver can win trust or read history through matrix-sdk 0.20.0

- **Found by**: upstream (matrix-org's advisories of 2026-12-17), seen
  in kyubi by `cargo deny` (check ledger, 2026-12-21, "cargo deny on
  matrix-sdk 0.20.0", `upstream`).
- **Where**: `matrix-sdk-crypto` and `matrix-sdk` 0.20.0 (dependencies),
  reached from `kyubi-matrix`'s account actor (emoji verification,
  `request_verification`, `recover`) and `account/links.rs`
  (`Client::create_dm`), unverified shell.
- **What goes wrong**: six defects, each needing a malicious homeserver.
  During emoji verification it can add a second master signing key to an
  identity, or swap the running verification for another
  (RUSTSEC-2026-0699, -0700), and steal the account's secrets; it can
  inject its own master key into QR verification of own devices (-0701),
  which kyubi does not offer; entering the recovery key marks the
  identity the server supplies as verified even when no private key was
  imported (-0702); a verification request in a direct room whose other
  user is not a member re-invites them with history sharing (MSC4268, on
  in kyubi), which the server can steer to share an encrypted room's
  history (-0703); and `create_room`, under `create_dm`, trusts the
  server about whether the new room is encrypted, so withholding
  `m.room.encryption` gets the first messages sent in clear (-0704).
- **Since**: the matrix-sdk family as first locked; upstream marks -0703
  as present from 0.12.0.
- **Would have caught it first**: no check kyubi runs would have come
  before upstream's. The nearest is a hostile-homeserver end-to-end run
  (family [P](#checks-the-entries-call-for) extended to a relay that
  rewrites `/keys/query`, `/sync` and to-device responses), judging that
  no identity becomes verified, no key is shared and no event leaves
  unencrypted without the step the design names; it does not exist.
  `cargo deny` caught it on the advisories' publication, as designed.
- **Regression test**: none in kyubi; upstream's tests in 0.20.1
  (`tests/integration/encryption/room_creation.rs` and the crypto
  crate's machine and verification tests).
- **Fixed by**: upstream in the matrix-sdk family 0.20.1, locked in
  `c52c382`; the commit of this entry raises the workspace requirements
  to 0.20.1 so no resolve can fall back to 0.20.0.

### B92. 2026-12-21, avatars and thumbnails are drawn jagged

- **Found by**: the owner using the app, comparing kyubi's space rail
  with a browser-based client's: kyubi's avatars had stair-stepped
  edges, broken outlines and a dark rim at transparent edges.
- **Where**: `kyubi-ui`'s `workspace/avatars.rs` and `widgets.rs`
  (`media_thumbnail`), and `kyubi-media`'s `avatar.rs`, unverified
  shell; the sampling itself is GPUI's.
- **What goes wrong**: avatars were 96-pixel PNGs handed to `img()` and
  drawn at 13 to 28 design pixels, and a module's thumbnail was drawn up
  to 240 logical pixels from whatever size it came at. GPUI 0.3.0 draws
  an image from a texture of its own size with one mip level and one
  bilinear sample per screen pixel, so shrunk by more than half, each
  screen pixel reads four of the many pixels under it, and thin lines
  and edges break up. Separately, `avatar_png` shrank in straight alpha,
  so the black of transparent pixels bled a dark rim into a transparent
  edge.
- **Since**: avatars drawn as images (D91, 2026-12-16), and the widget
  kit's thumbnail.
- **Would have caught it first**: image sampling
  ([M](#checks-the-entries-call-for)): every image a frame paints,
  judged by its texture covering its device pixels one to one, at
  several scale factors. No check read what a drawn image looks like;
  the view tests read that an avatar is there, not how it is sampled.
- **Regression test**: `sized::tests::thin_lines_shrink_to_an_even_tone`
  and `sized::tests::a_transparent_edge_draws_no_dark_fringe` in
  `kyubi-media`; `picture::tests::each_size_is_made_once` and
  `picture::tests::a_thumbnail_is_decoded_when_drawn` in `kyubi-ui`.
- **Fixed by**: this entry's commit (D143): pictures are resized on the
  CPU in premultiplied alpha to exactly the device pixels they cover,
  and painted one to one.

### B93. 2026-12-21, the OpenMoji setting draws emoji in Segoe UI Emoji on Windows

- **Found by**: the owner using the app on Windows: choosing `openmoji`
  for `appearance.emoji` changed nothing in messages or reactions.
- **Where**: the bundled OpenMoji face (`kyubi-ui`'s `assets/fonts/`),
  and every text site that names it.
- **What goes wrong**: OpenMoji 17.0.0's COLRv0 font calls its style
  "Color" and its weight-width-slope family (name 21) "OpenMoji Color".
  DirectWrite finds a face by that family, so on Windows GPUI's request
  for "OpenMoji" finds no face (`Failed to select font`, read through
  gpui 0.3.0's `DirectWriteTextSystem` on a Windows runner, 2026-12-21;
  a first fix that renamed only the style still failed there). The emoji
  runs then fall back to Segoe UI Emoji, as under `system`. Twemoji,
  which has no name 21 and whose style is "Regular", was not affected.
- **Since**: D133 (`6778612`, 2026-12-21).
- **Would have caught it first**: every family name kyubi asks for,
  resolved through each OS's own text system rather than a test
  platform's ([O](#checks-the-entries-call-for)): the `kyubi` crate's
  `faces` test now does this on Windows. The emoji test list drawn per
  setting and judged by the face of the shaped glyphs
  ([V](#checks-the-entries-call-for)) would have caught it too; it does
  not exist.
- **Regression test**:
  `faces::every_bundled_family_resolves_by_its_name` and
  `faces::an_emoji_run_is_drawn_from_the_face_asked_for` in the `kyubi`
  crate (Windows).
- **Fixed by**: this entry's commit: `scripts/rename-openmoji-font.py`
  drops names 21 and 22, calls the style "Regular", and leaves every
  other table as released.

### B94. 2026-12-21, emoji in a message without rich text ignore the emoji setting

- **Found by**: the owner using the app on Windows: switching
  `appearance.emoji` between `openmoji` and `twemoji` changed the emoji
  in display names but not in messages.
- **Where**: `kyubi-ui`'s `workspace/rich_rows.rs` (`render_rich`'s
  fallback), unverified shell; also the quoted reply line, pinned
  entries and `RowKit::reaction_row`.
- **What goes wrong**: a message with no formatted body, or one whose
  parse is not ready, is drawn as a plain string, which takes no face
  overrides, so its emoji are drawn as GPUI falls back to them (Segoe UI
  Emoji on Windows, and a heart with `U+FE0F` from Source Sans 3, as in
  B89). Most messages have no formatted body. D133's branch drew plain
  bodies through `kyubi_ui::emoji`; merging D136, which moved every body
  into `render_rich`, kept only its rich path.
- **Since**: D133 as landed (`6778612`, 2026-12-21).
- **Would have caught it first**: Unicode's emoji test list drawn
  through each text site, judged by the face of the shaped glyphs
  ([V](#checks-the-entries-call-for)), or the view test per kind of text
  site that `TODO.md`'s "Emoji in text drawn as plain strings" asks for.
  Neither exists; a merge that drops a call has nothing to fail.
- **Regression test**: none yet; the view tests of that `TODO.md` item.
- **Fixed by**: this entry's commit: the fallback, the quoted reply,
  pinned entries and `RowKit::reaction_row` draw through
  `kyubi_ui::emoji`.

### B95. 2026-12-21, a landing from a cloud session leaves the landing lock behind

- **Found by**: agents landing from cloud sessions, whose next landing
  waited for a lock nobody held.
- **Where**: `scripts/land.py`, unverified.
- **What goes wrong**: the session's git proxy refuses to delete a
  branch. `release` ignored the refusal, so `ci/landing` stayed after
  every landing, whether it succeeded or failed. The takeover of a stale
  lock also deleted it first, so from such a session it tried for ever,
  without a pause.
- **Since**: D93 (2026-12-17), which assumed a machine that can push can
  also delete.
- **Would have caught it first**: each push of the landing script
  refused in turn, judged by "it ends, and leaves no lock it does not
  name" ([K](#checks-the-entries-call-for)). It did not exist.
- **Regression test**: `test_free` in `scripts/land-test.py`, against an
  origin that refuses deletions.
- **Fixed by**: this entry's commit (D142).

### B96. 2026-12-21, a settings file that does not parse silently stops requiring Tor

- **Found by**: reading the store for the plan of settings per profile,
  account and room.
- **Where**: `kyubi-settings`' `store.rs` and `read.rs`, unverified
  shell.
- **What goes wrong**: a file with a syntax error when kyubi starts left
  its scope empty, and a key whose value had the wrong type was dropped.
  If it held `network.require_tor = true`, or excluded kyubi's windows
  from screen capture, the setting was off for that run: a `direct`
  account connected without Tor. Only `kyubi config check` said that the
  file was broken.
- **Since**: the store's first form (M3, 2026-12-01). Q390 (a), of
  2026-12-19, asked about the screen-capture half.
- **Would have caught it first**: an independent test of the resolver
  through its files ([I](#checks-the-entries-call-for)): a random store
  with one place broken, against the same store with that place
  readable, judged by "a setting is never less safe because it could not
  be read". It does not exist; `TODO.md`, "The test of what cannot be
  read".
- **Regression test**: `kyubi-settings`' `tests/unread.rs` and `kyubi`'s
  `a_settings_file_that_cannot_be_read_requires_tor`.
- **Fixed by**: this entry's commit (D147).

### B97. 2026-12-22, the settings of a linked profile directory are never read

- **Found by**: the `shell-reviewer` on the change that fixes B96, by a
  probe against the store.
- **Where**: `kyubi-settings`' `store.rs`, `subdirectories`, unverified
  shell.
- **What goes wrong**: the listing of `profiles/` and `accounts/` asked
  each entry's own type, which for a symlink is not a directory. A
  profile a dotfile manager had linked was then taken as one without a
  file, with no diagnostic, so a `network.require_tor` in it was not in
  force and its `direct` accounts connected without Tor. A linked
  settings file was read.
- **Since**: the store's first form (M3, 2026-12-01).
- **Would have caught it first**: the independent test through files
  that B96 asks for ([I](#checks-the-entries-call-for)), with each file
  and directory put in place at random as itself or through a link,
  judged by "the same settings however the files are reached".
- **Regression test**: `kyubi-settings`' `tests/unread.rs`,
  `a_name_that_leads_to_no_file_counts_as_the_safest`.
- **Fixed by**: this entry's commit.

### B98. 2026-12-22, marking a thread read ignores the room's receipt setting

- **Found by**: the `shell-reviewer`, reading every consumer of a room's
  settings for the sealed room settings (D146).
- **Where**: `kyubi-ui`'s `workspace/threads.rs`, unverified shell.
- **What goes wrong**: `threads::MarkRead` resolved
  `privacy.receipts.public` for the account, not for the room. In a room
  or space with its own `false`, and public receipts on for the account,
  it sent a public receipt. The automatic receipts asked for the room
  and were right.
- **Since**: 2026-12-18.
- **Would have caught it first**: the read scopes check
  ([J](#checks-the-entries-call-for)): a setting whose max scope is
  `room` is read for `Place::Account` only at listed sites, each with a
  reason. The registry knows every setting's scope. That lint does not
  exist yet ([TODO.md](../TODO.md)).
- **Regression test**: `kyubi-matrix`'s
  `threads::a_threads_receipt_follows_the_rooms_setting`.
- **Fixed by**: this entry's commit: the account's actor reads the
  setting for the room just before it sends, as for the automatic
  receipts.

### B100. 2026-12-21, the settings editor does not scroll

- **Found by**: the owner using the app: settings past the panel's lower
  edge could not be reached.
- **Where**: `kyubi-ui`'s `settings_editor.rs`, unverified shell.
- **What goes wrong**: the rows were drawn in a plain column in a panel
  that clips what does not fit, with neither a scroll container nor a
  list that follows the selection. In a window of ordinary height most
  settings were out of reach of the mouse, and the keys selected
  settings nobody could see.
- **Since**: the editor's first form (2026-12-01).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with one more rule: after any
  action that moves a panel's selection, the selected element's bounds
  lie within its panel's. The walk judges that the focused element is
  drawn, but clipped elements count as drawn, and it does not compare
  bounds. That rule does not exist yet.
- **Regression test**: `kyubi-ui`'s
  `view_tests/settings.rs::every_setting_is_scrolled_into_view`.
- **Fixed by**: this entry's commit: the rows are GPUI's variable-height
  `list`, which reveals the selected row.

### B105. 2026-12-22, a look-alike or a line feed in a log value is drawn as it stands

- **Found by**: the shell review (D90) of the log table, before it
  landed; no build outside the branch had it.
- **Where**: `detail_lines` and `details_shown` in `kyubi-ui`'s
  `workspace/log_view.rs`, unverified.
- **What goes wrong**: values drawn in the clear (D155) skipped the
  escapes D124 and D130 ask of every identifier. A room alias from
  another server with a Cyrillic letter or a right-to-left override read
  as another one, and a line feed in a server's error text began a line
  of the record's fields that looked like a field of its own.
- **Since**: the branch's own first draft of the table (2026-12-22).
- **Would have caught it first**: a view test that puts one hostile
  identifier (look-alikes, U+202E, a line feed) through every place that
  draws text from a server and refuses any character outside printable
  ASCII in it. It did not exist.
- **Regression test**: `a_look_alike_and_a_line_feed_are_drawn_escaped`
  in `log_view.rs`.

### B110. 2026-12-21, the log opens four lines high, and the right dock 12 em wide

- **Found by**: a view test of dragging a dock's edge (D161), which
  could not make the bottom dock smaller.
- **Where**: the built-in layouts (`kyubi-ui` `workspace/layouts.rs`),
  unverified shell.
- **What goes wrong**: the hidden right and bottom dock start at the
  least size a dock may have, 12 em and 4 lines, where the design's
  table ([ui-and-keyboard.md](ui-and-keyboard.md#regions)) has 32 em and
  12 lines. The log, which opens in the bottom dock (D108), then has
  room for its tab and its fields and hardly a record, until the dock is
  resized. The session keeps the size, so an existing window keeps its
  own.
- **Since**: `0e57705` (2026-12-18), the first `layouts.rs`.
- **Would have caught it first**: a test of each built-in layout's sizes
  against the design's table, written with the change
  ([E](#checks-the-entries-call-for)). The golden test of the default
  layout pinned the least sizes instead of asking whether they were the
  design's.
- **Regression test**: `golden_tests::the_default_layout_is_pinned`,
  whose snapshot now has the design's sizes.
- **Fixed by**: this entry's commit. The bottom dock starts at 16 lines,
  not 12, the height D155 gives the log's table, and the design's table
  now says so. D155's own rule still raises a dock that an older session
  saved at 4 lines.

### B115. 2026-12-21, most of the command palette's first entries do nothing where it is opened

- **Found by**: the owner using the app: selecting the next account from
  the palette did nothing, and opening the settings was not to be found.
- **Where**: `kyubi-ui`'s `palette.rs`, unverified shell.
- **What goes wrong**: the palette offered every action with a handler
  on the focus path. The workspace root handles most of them and ignores
  those whose panel is not focused or shown, so they ran and changed
  nothing, silently. `navigator::NextAccount` moved the navigator's
  account while the navigator was hidden. The entries were sorted by the
  action's name and only the first twelve were drawn, with no scrolling:
  `workspace::OpenSettings` stood near the end of about 320.
- **Since**: the palette's first version (M2), more with each panel.
- **Would have caught it first**: every entry offered in each state of
  the workspace, run, and judged by "the snapshot changed, an account
  was asked or something was said" (a judge for
  [W](#checks-the-entries-call-for), which runs actions at random but
  asks only that nothing breaks).
- **Regression test**: `workspace::palette_tests`: ten
  `every_entry_does_something_*` tests, and
  `the_first_entries_are_the_ones_everyone_needs`.
- **Fixed by**: this entry's commit (D165).

### B116. 2026-12-21, the command palette is as tall as the window whenever its list scrolls

- **Found by**: Claude, in screenshots of the running app under Xvfb,
  before D165's change landed.
- **Where**: `kyubi-ui`'s `palette.rs`, unverified shell.
- **What goes wrong**: the list had GPUI's `ListSizingBehavior::Infer`
  under a maximum height. The list kept to the maximum, but the box
  around it took the height of every entry, so the palette ran past the
  window's foot with nothing below the twelfth entry.
- **Since**: D165's branch; never on master.
- **Would have caught it first**: every overlay a view test or the
  workspace walk draws, judged by its bounds staying inside the window
  (a judge for [Z](#checks-the-entries-call-for), which already collects
  the overlays' bounds).
- **Regression test**:
  `workspace::palette_tests::the_palette_is_as_tall_as_what_it_shows`,
  seen to fail on the old layout.
- **Fixed by**: this entry's commit.

### B117. 2026-12-22, the palette says a theme is in use when something else holds it

- **Found by**: Claude, reading the zoom's code (D170) while merging it:
  the zoom refuses what the command line or a policy holds, and the
  theme's entries did not.
- **Where**: `kyubi-ui`'s `workspace/commands.rs`, unverified shell.
- **What goes wrong**: "Use the light theme" wrote the profile's file
  and said the light theme was in use, while a mode set on the command
  line or by a policy stayed in force.
- **Since**: D165's branch; never on master.
- **Would have caught it first**: every entry run with each setting it
  writes held by the command line, judged by "what the status line says
  is what the window has" (a judge for
  [W](#checks-the-entries-call-for)). It does not exist.
- **Regression test**: `workspace::zoom_tests`:
  `a_theme_the_command_line_holds_is_refused_and_not_written`.
- **Fixed by**: this entry's commit.

### B125. 2026-12-22, a late answer to the create or join dialog takes the focus

- **Found by**: the `shell-reviewer`, reading `3b0d8b72` before it
  landed.
- **Where**: `kyubi-ui`'s `workspace/create_join.rs`, unverified shell.
- **What goes wrong**: a join asked for in the navigator's dialog went
  on after the dialog was closed, and its answer opened the room from
  whatever panel then had the focus, which could be another account's,
  and took the focus there.
- **Since**: `3b0d8b72` (2026-12-22), never on `master`. The link flow
  in `workspace/rich_rows.rs` opens a late answer the same way and is
  older ([TODO.md](../TODO.md)).
- **Would have caught it first**: a walk over random actions of a window
  with fake accounts whose answers come at random later steps, judged by
  "the focused panel changes only in a step the user took" (D11)
  ([W](#checks-the-entries-call-for)). It does not exist.
- **Regression test**:
  `create_join_tests::a_late_answer_takes_no_focus`.
- **Fixed by**: this entry's commit.

### B126. 2026-12-22, typing an accent on macOS turns a new room's encryption off

- **Found by**: the `shell-reviewer`, reading `3b0d8b72` before it
  landed; not seen on a Mac.
- **Where**: `kyubi-ui`'s `keymap.rs`, unverified shell.
- **What goes wrong**: `alt-e` in the name's field toggled encryption,
  and option-e is the acute accent's dead key on the US and UK layouts
  (a character on others), so "Café" asked for an unencrypted room.
- **Since**: `3b0d8b72` (2026-12-22), never on `master`. `alt-n` in the
  attachment review and `alt-h` in the account form have the same shape
  ([TODO.md](../TODO.md)).
- **Would have caught it first**: the keymap's test that no chord takes
  a character `AltGr` types, walked on macOS as well, with option in
  place of `AltGr` ([O](#checks-the-entries-call-for)). It exists for
  Windows and Linux only.
- **Regression test**: none on macOS; the view test types the new chord,
  `secondary-e`.
- **Fixed by**: this entry's commit.

### B127. 2026-12-22, a space's own order goes stale when only the order changes

- **Found by**: the `shell-reviewer`, reading `3b0d8b72` before it
  landed.
- **Where**: `kyubi-matrix`'s `account/actor.rs`, unverified shell.
- **What goes wrong**: the spaces' children were read again only when
  the SDK's space filters changed, and those hold a space's rooms by
  room ID, so a room its admin moved stayed in its old place until the
  graph changed or the app started again.
- **Since**: `3b0d8b72` (2026-12-22), never on `master`.
- **Would have caught it first**: random syncs of space events into a
  started actor, judged by "what it says of the spaces is what a new
  actor over the same store says" ([R](#checks-the-entries-call-for)).
  It does not exist.
- **Regression test**:
  `room_list_whole::a_moved_child_is_listed_in_its_new_place`, in
  `kyubi-matrix`.
- **Fixed by**: this entry's commit.

### B128. 2026-12-22, a space made from the navigator is not shown

- **Found by**: an agent running the app on CI with synthetic accounts
  (`on-ci.yml`, run 50943759671), in the snapshot after creating one.
- **Where**: `kyubi-ui`'s `workspace/create_join.rs`, unverified shell.
- **What goes wrong**: the account's list has a new space before a sync
  says that it is one. The navigator took it for a room, looked for it
  on the tab of rooms outside spaces and stopped waiting, so its own tab
  was never browsed.
- **Since**: `3b0d8b72` (2026-12-22), never on `master`.
- **Would have caught it first**: the walk over random actions and
  background events ([W](#checks-the-entries-call-for)), with a room's
  facts arriving in separate steps as the SDK gives them, judged by
  "what the user made is what the navigator shows once the lists rest".
  It does not exist. The change's own view test gave the space's facts
  all at once.
- **Regression test**: `create_join_tests::a_new_space_is_browsed` and
  `a_joined_space_is_browsed_once_it_is_known_as_one`.

### B106. 2026-12-22, removing an account ends the automation endpoint's memory of it

- **Found by**: the shell review (D90) of D156.
- **Where**: `Workspace::account_homeservers` in `kyubi-ui`, unverified.
- **What goes wrong**: the endpoint asks `may_reveal` with the
  homeservers of the accounts not removed. Were an account outside the
  harness ever in the window, removing it would make the session a
  fixture one again, while the log still holds that account's records.
  The start gate keeps such an account out, so no session has met this.
- **Since**: the first endpoint that asked on each request (2026-12-05).
- **Would have caught it first**: a property test of the endpoint over
  random sequences of adding, removing and revealing, which holds that
  once a foreign account was in the window nothing is shown in clear. It
  does not exist.
- **Regression test**: `a_removed_accounts_homeserver_still_counts` in
  `view_tests/copies.rs`.
- **Fixed by**: this entry's commit.

### B107. 2026-12-22, one key of a sequence keeps the user's copies refused

- **Found by**: the shell review (D90) of D156, before it landed.
- **Where**: `handle` in `kyubi-automation`, unverified.
- **What goes wrong**: copies stayed refused while a key sequence the
  endpoint began waited for its next key. A prefix with no binding of
  its own, such as `g`, waits without a limit, so the user's own copies
  were refused until some key was pressed.
- **Since**: the branch's first draft (2026-12-22).
- **Would have caught it first**: a test that sends each prefix of the
  shipped keymap through the endpoint and requires the user's next copy
  to be made. The draft's test used only a prefix with a binding.
- **Regression test**: `keys_left_waiting_are_dropped` in
  `kyubi-automation`.
- **Fixed by**: this entry's commit.

### B108. 2026-12-22, a refused copy of the recovery key answers "failed"

- **Found by**: the shell review (D90) of D156, before it landed.
- **Where**: `copy_recovery_key` in `kyubi-ui`, unverified.
- **What goes wrong**: `do verification::CopyRecoveryKey` answered
  `Failed` where D156 says `Refused`.
- **Since**: the branch's first draft (2026-12-22).
- **Would have caught it first**: a test that runs every copy action
  while copies are withheld and requires the same answer of each.
- **Regression test**:
  `a_withheld_recovery_key_is_refused_and_an_earlier_copy_cleared` in
  `verification_tests.rs`.
- **Fixed by**: this entry's commit.

### B120. 2026-12-21, the command field's key hangs out of it at a large zoom

- **Found by**: Claude Opus 5.6 looking at a screenshot at 300 % of the
  interface zoom, before the zoom landed.
- **Where**: `kyubi-ui`'s `Workspace::render_window_bar`.
- **What goes wrong**: the bar keeps 240 units free at each end. In a
  window 1600 pixels wide at 300 % that leaves the field 160 pixels,
  which hold no word, and its key cap is drawn past its edge.
- **Since**: the window bar, for a window under about 560 pixels wide;
  the zoom (D170) made it easy to reach. Not landed with it.
- **Would have caught it first**: a child that overhangs its parent, in
  every frame drawn at random text sizes
  ([Z](#checks-the-entries-call-for)).
- **Regression test**:
  `workspace::zoom_tests::the_palette_field_keeps_its_room_at_the_largest_zoom`.
- **Fixed by**: this entry's commit: the ends give way once the field is
  160 units wide, and the field clips what does not fit.

### B121. 2026-12-21, a sender's server name runs under the time in a very narrow timeline

- **Found by**: Claude Opus 5.6 looking at screenshots of the interface
  zoom: a timeline with its member list open beside another panel, at
  150 % in a window 1600 pixels wide.
- **Where**: `kyubi-ui`'s row head (`workspace/timeline_view.rs`).
- **What goes wrong**: with about 150 text units for the timeline, the
  name is cut to its least, the user ID's server part is not cut, and it
  is drawn over the time at the row's end.
- **Since**: not looked into; it depends on the panel's width in text
  units, so the zoom makes it easier to reach and did not cause it.
- **Would have caught it first**: texts of a row's head at random panel
  widths ([G](#checks-the-entries-call-for)), with narrower panels than
  its two tests draw.
- **Regression test**: none yet.
- **Fixed by**: open, in [TODO.md](../TODO.md) ("A row's head in a very
  narrow timeline").

### B122. 2026-12-22, the zoom of a window in another profile is written to the default one

- **Found by**: Claude Opus 5.6 reading the zoom's code while merging
  D145, before the zoom landed.
- **Where**: `kyubi-ui`'s `workspace/zoom.rs`.
- **What goes wrong**: the zoom keys wrote `appearance.zoom` to the
  default profile, while the window reads its own profile's settings. In
  a window of another profile the keys changed nothing there and the
  zoom of the default profile instead.
- **Since**: the merge of the zoom (D170) with D145. Neither had it
  alone, and the merge had no conflict there. Never on master.
- **Would have caught it first**: the workspace walk over a session with
  more than one profile, judged by "an action that sets a value shows it
  in its own window" ([W](#checks-the-entries-call-for)).
- **Regression test**:
  `workspace::zoom_tests::each_profile_keeps_its_own_zoom`.
- **Fixed by**: the merge that would have brought it.

### B123. 2026-12-22, the window's own buttons stay narrow when the interface is zoomed

- **Found by**: the owner, on Windows at 200 %.
- **Where**: gpui-component's `TitleBar` in `kyubi-ui`'s
  `Workspace::render_window_bar`.
- **What goes wrong**: gpui-component 1.0.0 gives each window button a
  width of 34 pixels (`title_bar.rs`), whatever the text size, while the
  bar's height and the icons follow the zoom. At 200 % minimize and
  restore stand close together and the close button's red is a tall,
  narrow strip; at 50 % they stand far apart.
- **Since**: the interface zoom (D170). Its test of drawn sizes measured
  five parts chosen by hand, none of them a widget of gpui-component's.
- **Would have caught it first**: every element of a frame drawn at two
  zooms in a window that grows with them, judged by "each is as much
  larger as the zoom is, but for one-pixel lines"
  ([X](#checks-the-entries-call-for)). It does not exist.
- **Regression test**:
  `workspace::zoom_tests::the_windows_own_buttons_keep_their_shape_at_every_zoom`.
- **Fixed by**: this entry's commit: kyubi draws the buttons, in text
  units.

### B124. 2026-12-22, the close button on Linux skips saving the layout

- **Found by**: Claude Opus 5.6 reading gpui-component's title bar for
  B123.
- **Where**: gpui-component's `TitleBar` as `kyubi-ui` used it, where
  kyubi decorates the window itself.
- **What goes wrong**: its close button removes the window at once, and
  the save at closing (D110) hangs on `Window::on_window_should_close`,
  which only a close by the system asks. What changed since the last
  scheduled save, such as the window's size, is lost. Read in the
  source, not seen.
- **Since**: the window bar.
- **Would have caught it first**: the workspace walk with a step for
  each way to close the window, judged by "save then restore gives the
  same workspace" ([W](#checks-the-entries-call-for)).
- **Regression test**:
  `workspace::zoom_tests::the_close_button_quits_through_the_save`.
- **Fixed by**: this entry's commit: the button dispatches `app::Quit`,
  which saves.

### B111. 2026-12-22, the start panel's mark is drawn over the window bar

- **Found by**: Claude Opus 5.6 looking at a screenshot of B123's fix, a
  window of 1024 by 720 pixels at 200 % on Windows.
- **Where**: `kyubi-ui`'s `Workspace::render_start`.
- **What goes wrong**: the panel centres what it shows and neither clips
  nor scrolls it. Where the panel is lower than that, the mark runs over
  the window bar and hides a dock's button and the minimize button.
- **Since**: the start panel, for a low window; the zoom (D170) made it
  easy to reach.
- **Would have caught it first**: what is drawn over an element by
  another that is no overlay, in every frame at random window and text
  sizes, icons included ([Z](#checks-the-entries-call-for)); the check
  that exists sees quads only.
- **Regression test**:
  `workspace::zoom_tests::the_start_panel_stays_under_the_window_bar`.
- **Fixed by**: this entry's commit: the panel scrolls what does not
  fit.

### B130. 2026-12-22, somebody can stay "typing" after the timeline closed or the sync stopped

- **Found by**: the shell-reviewer's review of the change that brings
  the line in (D90, D186), before it landed.
- **Where**: `kyubi-matrix::account::actor`'s forwarding task and
  `kyubi-ui::accounts`, unverified shell.
- **What goes wrong**: the forwarding task reads each typist's name from
  the store before it sends the list. A list sent after the actor's
  empty one for a closed timeline, or after the account went offline,
  was drawn until the homeserver's next list, which may never come. A
  room the account was removed from kept its last list likewise.
- **Since**: the same change (D186).
- **Would have caught it first**: every order of the events an account
  sends for one room, with the end of the timeline and of the sync
  placed between any two, judged by "nothing of an ended timeline is
  drawn" ([C](#checks-the-entries-call-for)). It does not exist.
- **Regression test**: `typing::tests::a_list_after_the_end_is_not_sent`
  and `readers::nobody_types_in_a_room_the_account_left` in
  `kyubi-matrix`, and the last step of
  `view_tests::readers::the_typing_line_moves_nothing_and_ends_with_the_sync`.
- **Fixed by**: this entry's commit: a lock orders the end after the
  last list, the model drops a list while the account does not sync, and
  leaving the room empties the line.

### B131. 2026-12-22, naming readers can repeat without end in a very large, busy room

- **Found by**: the same review.
- **Where**: `kyubi-matrix::account::readers`, unverified shell.
- **What goes wrong**: the forwarding task took the room's sync updates
  from a channel of eight between its other work. With thousands of
  known readers one pass over their profiles outlasts eight updates; the
  loss was answered by reading every profile again, which loses the next
  ones. Rows and typing would lag behind it. Read in the source, not
  measured.
- **Since**: the same change (D185).
- **Would have caught it first**: a room of thousands of members under a
  steady stream of syncs, judged by the store reads for each update. It
  does not exist.
- **Regression test**: none for the load. The paths are covered by
  `readers::a_reader_the_sync_left_out_is_named_by_the_member_list` and
  `readers::a_reader_stands_at_the_last_message_they_read`.
- **Fixed by**: this entry's commit: a task of its own takes the updates
  and passes on only those that name a member, the forwarder answers all
  that wait in one pass, and readers no row has any more are forgotten.

### B140. 2026-12-22, a small PNG can take all memory

- **Found by**: the `shell-reviewer`, reading the image previews before
  they landed (D90).
- **Where**: `kyubi-media::decode`, unverified shell.
- **What goes wrong**: a PNG's colour profile is stored compressed, and
  `image`'s PNG decoder unpacks it while it is being made, before
  `set_limits` is called, with no limit of its own. A file of a few
  megabytes can so take gigabytes and end the process with every account
  in it. The decoded pixels were not held to `max_alloc` either:
  `DynamicImage::from_decoder` allocates them without asking (image
  0.25.10), so 8192 by 8192 pixels of 16 bits a channel take 512 MiB
  under a limit of 192. An avatar's thumbnail, which the homeserver
  sends, and a file the user attaches go through the same decoder; image
  previews would have given it any room member's file, unasked, and read
  it again from the cache at each start.
- **Since**: the first decode in `kyubi-media` (M4). Never landed for
  image previews.
- **Would have caught it first**: a fuzzer of `prepare`
  ([F](#checks-the-entries-call-for)) whose seeds hold compressed
  chunks, judged by the memory taken staying within the bounds given.
  The `attachment` target exists and judges by no panic, round trips and
  limits of what comes out, not by the memory taken.
- **Regression test**: `kyubi-media`'s
  `sized::tests::a_small_file_cannot_claim_the_memory`.
- **Fixed by**: this entry's commit: the PNG decoder is made with its
  limits, 16 MiB for what is not pixels, and an image whose pixels are
  over the bound is refused before they are allocated.

### B141. 2026-12-22, an image asked for again at once gets no answer

- **Found by**: a new test of the image previews, which timed out,
  before they landed.
- **Where**: `kyubi-matrix::account::previews`, unverified shell.
- **What goes wrong**: an ask for a preview that is already on its way
  is left to the first ask's answer. The mark that says so was taken off
  just after that answer was sent, so an ask made on reading the answer,
  as a click on a held image is, could still find the mark, be dropped,
  and never be answered: the tile would say it loads until the window
  asked again.
- **Since**: the branch's own fix for double fetches (2026-12-22).
- **Would have caught it first**: every schedule of the ask, the answer
  and the next ask ([C](#checks-the-entries-call-for)), judged by each
  ask having an answer after it.
- **Regression test**: `kyubi-matrix`'s
  `previews::a_thumbnail_that_proves_large_is_not_fetched_again_unasked`,
  which meets it on some runs only.
- **Fixed by**: this entry's commit: the mark is taken off before the
  answer is sent.

### B142. 2026-12-22, a click on an image passes over its large thumbnail

- **Found by**: two audits of the frozen spec by the `verus-auditor`, on
  Fable 5.2 and on Opus 5.6, before the image previews landed.
- **Where**: `kyubi-core::egress::preview_fetch`, verified: the spec was
  wrong and the code met it.
- **What goes wrong**: a sender's encrypted thumbnail over 8 MiB counted
  as none, on a click too. So the click downloaded the larger image, or
  nothing at all where that is over 64 MiB, while the plan puts the
  thumbnail first.
- **Since**: the first freeze of component 82 (2026-12-21). Two earlier
  audits passed it.
- **Would have caught it first**: an audit that reads each reading said
  to be "where the design is silent" against the design
  ([A](#checks-the-entries-call-for)); this one was not silent.
- **Regression test**: `lemma_pi2_large_thumbnails_in_values`, and
  `kyubi-matrix`'s `previews::a_large_thumbnail_comes_first_on_a_click`.
- **Fixed by**: the spec frozen in `ba97ed87` and its proof.

### B150. 2026-12-21, a spoiler that ends in an address is sent unhidden

- **Found by**: the `shell-reviewer` (D90), reviewing the composer's
  Markdown (D180) before it landed.
- **Where**: `kyubi_matrix::markdown`, unverified shell, over `comrak`
  1.4.0's bare links.
- **What goes wrong**: the parser takes the closing bars of
  `||https://example.org/x||` into the address, so the stretch is a link
  and no spoiler: the message goes out as typed, and a second spoiler on
  the line has its inside and outside exchanged. The composer coloured
  it as a link, which was the only warning.
- **Since**: the first commit of D180 on its branch; never on master.
- **Would have caught it first**: a word between two bars, with random
  neighbours that include addresses, judged by the rule that it is never
  in `body` (family [I](#checks-the-entries-call-for)). The property
  tests of the first version judged the `body` only against the spoilers
  the parser had found, so they could not see one it missed. It exists
  now: `markdown::tests::a_word_between_bars_is_hidden`.
- **Regression test**:
  `markdown::tests::a_spoiler_may_end_in_an_address` and the end-to-end
  `send_as` test's message.
- **Fixed by**: this entry's commit: the draft is parsed with a mark
  before the bars in an address, at the places the parser's tree gives.

### B151. 2026-12-21, a type in angle brackets loses them in a sent message

- **Found by**: the `shell-reviewer` (D90), in the same review as B150.
- **Where**: `kyubi_matrix::markdown`, unverified shell.
- **What goes wrong**: `Option<io::Error>` holds what CommonMark reads
  as an address of the scheme `io`. The sanitizer drops the target, and
  the shell wrote the text without its brackets: `Optionio::Error`.
- **Since**: as B150.
- **Would have caught it first**: the characters of the
  `formatted_body`'s text compared with the draft's, over drafts that
  hold code as people paste it (family
  [I](#checks-the-entries-call-for)). The property test compared whole
  words only, and no draft of its held a scheme in angle brackets. It
  now draws them, but still compares words.
- **Regression test**:
  `markdown::tests::a_path_in_angle_brackets_is_text`.
- **Fixed by**: this entry's commit.

### B152. 2026-12-21, a draft's own line rules and colours disagree with what is sent

- **Found by**: the `shell-reviewer` (D90), in the same review as B150.
- **Where**: `kyubi_matrix::markdown`, unverified shell.
- **What goes wrong**: four small ones. A draft past the size or span
  limit goes out as typed while the composer colours it. The shell's own
  search for quotations and code fences disagreed with the parser inside
  list items and typed HTML, and put a blank line into code. Blocks
  nested deeper than the sanitizer keeps run together. A `[1]: address`
  line defined a link, which D180 rules out.
- **Since**: as B150.
- **Would have caught it first**: the colours and the message of one
  random draft, long ones included, compared with each other (two
  outputs that must agree, family [I](#checks-the-entries-call-for)); it
  exists for the limits only, as an example test.
- **Regression test**: in `markdown::tests`,
  `a_draft_sent_as_typed_has_no_colours`,
  `code_in_a_list_keeps_its_lines`, `text_nested_too_deep_stays_apart`
  and `nothing_defines_a_link_by_reference`.
- **Fixed by**: this entry's commit: the places come from the parser's
  tree, and the colours ask whether the message goes out formatted.

### B155. 2026-12-22, the end of a long list of threads or spaces cannot be seen

- **Found by**: reading every list that scrolls, to give each a scroll
  bar (D206).
- **Where**: `kyubi-ui::workspace::threads` (the thread list) and
  `space_browser`, unverified shell.
- **What goes wrong**: both drew every entry in a column that cut off
  what passed the panel's end. Neither the wheel nor a key scrolled it,
  so `j` could select an entry that was nowhere to be seen, and the
  entries past the end could not be reached by mouse at all.
- **Since**: their first commits (M5).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) over lists longer than their
  panels, with the rule that the entry a panel says it has selected is
  drawn inside the panel. The walk's lists are short, and it has no such
  rule yet.
- **Regression test**: `view_tests/threads.rs`,
  `a_long_thread_list_shows_the_selected_entry`.
- **Fixed by**: this entry's commit: both scroll, have a scroll bar, and
  bring a selection moved by key into view (`scroll.rs`, `Scrolled`).

### B156. 2026-12-22, finding a room sends the keys to a field the create form hides

- **Found by**: the workspace walk ([W](#checks-the-entries-call-for)),
  by "the focused element is drawn", with the default cases and seed, on
  the merge of the command palette into the branch of D206: the new
  actions there changed what the seed walks.
- **Where**: `kyubi-ui::workspace::navigator` (`focus_nav_filter`),
  unverified shell.
- **What goes wrong**: the form that creates or joins a room stands
  where the navigator's filter and rooms are. With it open,
  `navigator::FindRoom` (`secondary-k`, from anywhere) and
  `navigator::FocusFilter` focused the filter all the same, so what was
  typed went into a field no frame drew.
- **Since**: `dd0428f1` ("Sort the navigator, preview its rooms, and
  create or join from it").
- **Would have caught it first**: the walk that found it, with more
  cases than a landing runs; master's own passed with the same seed.
- **Regression test**: `view_tests/navigator.rs`,
  `finding_a_room_keeps_to_an_open_form`.
- **Fixed by**: this entry's commit: while the form is open its field
  gets the keys, and what was typed in it stays.

### B165. 2026-12-22, names over quoted replies and other plain text ignore the emoji setting

- **Found by**: the owner using the app, for the names over replies;
  reading every site that draws text, for the rest.
- **Where**: `kyubi-ui`, unverified shell: about forty sites that hand a
  `div` a text as a plain string, among them the name over a reply's
  quote, room and space names in tabs and headers, topics, thread rows,
  the member list, pickers, invites, polls and the log view.
- **What goes wrong**: an emoji in such a text is drawn in the text
  face's own symbol or the system's emoji face, whatever
  `appearance.emoji` says.
- **Since**: 6778612 (D133), which left them as a `TODO.md` item.
- **Would have caught it first**: the Unicode corpus
  ([V](#checks-the-entries-call-for)) through every kind of site that
  draws text a user or a server wrote. It does not exist.
- **Regression test**:
  `view_tests::timeline_look::every_written_text_of_a_room_is_drawn_with_the_chosen_emoji`,
  for a room's timeline, header and replies; none for the other sites.
- **Fixed by**: this entry's commit.

### B166. 2026-12-22, some flags and keycaps are drawn as other emoji on Windows

- **Found by**: an agent looking at a black flag in the owner's picture
  of reactions, then a probe of DirectWrite on CI.
- **Where**: `kyubi-ui`'s bundled fonts and `emoji`, unverified shell,
  with gpui's Windows text system.
- **What goes wrong**: DirectWrite drops tag characters and `U+FE0F`
  before it applies a font's ligatures. The flags of England, Scotland
  and Wales are drawn as a black flag in every setting, and in OpenMoji
  the rainbow and pirate flags, keycaps and other sequences spelled with
  `U+FE0F` come apart into their parts.
- **Since**: 6778612 (D133).
- **Would have caught it first**: the Unicode corpus
  ([V](#checks-the-entries-call-for)) on Windows, judged by one glyph a
  sequence. It does not exist.
- **Regression test**: `an_emoji_sequence_is_drawn_as_one_glyph` in
  `crates/kyubi/tests/faces.rs`, on Windows, and
  `emoji::tests::a_flag_spelled_in_tags_keeps_its_place`.
- **Fixed by**: this entry's commit (D211).

### B167. 2026-12-22, emoji nearly touch in Twemoji

- **Found by**: the owner using the app.
- **Where**: `Twemoji.ttf`, as `scripts/build-twemoji-font.sh` built it.
- **What goes wrong**: 0.07 em stands between two emoji, about a pixel
  in a message, and as little between an emoji and a word.
- **Since**: 6778612 (D133).
- **Would have caught it first**: none; how much room looks right is
  judged by eye.
- **Regression test**: none for the look.
  `assets::tests::no_emoji_is_cut_in_a_reaction` keeps every glyph's ink
  inside its advance and a pixel.
- **Fixed by**: this entry's commit (D211).

### B168. 2026-12-22, reactions cut off the top and bottom of an emoji

- **Found by**: the owner using the app.
- **Where**: `kyubi-ui::workspace::timeline_view`, unverified shell.
- **What goes wrong**: a reaction's key stands in a box that cuts what
  is too long, as high as its text size, 11 px. An emoji of that size is
  taller in Twemoji and in Segoe UI Emoji, and loses its top and bottom
  edge. OpenMoji's tallest glyphs are cut too, though most have room.
- **Since**: not looked up.
- **Would have caught it first**: a pixel comparison of every emoji
  drawn in each box that clips with the same emoji drawn freely, the
  Unicode corpus ([V](#checks-the-entries-call-for)) judged by "no ink
  is lost". It does not exist.
- **Regression test**: `assets::tests::no_emoji_is_cut_in_a_reaction`,
  over every glyph of both bundled faces.
- **Fixed by**: this entry's commit (D211).

### B160. 2026-12-22, a side button of the mouse hands what is typed in a picker to a room

- **Found by**: Claude Opus 5.6, as the shell-reviewer of the mouse's
  side buttons (D205), before they landed.
- **Where**: `kyubi-ui`'s `workspace/history.rs`.
- **What goes wrong**: the buttons did nothing under the palette and
  under a menu, and nothing else was thought of. With the room picker or
  hint mode open, back went to another room and focused its composer:
  the rest of the picker's text landed there, and `enter` sent it. Back
  over a half-written poll in a preview replaced the preview and dropped
  the poll.
- **Since**: the side buttons. Never on master.
- **Would have caught it first**: the workspace walk with the side
  buttons among its presses, judged by "the keys stay with the layer
  drawn over the panels" ([W](#checks-the-entries-call-for)).
- **Regression test**:
  `open_by_mouse_tests::the_side_buttons_leave_the_keys_where_a_layer_has_them`.
- **Fixed by**: this entry's commit.

### B161. 2026-12-22, a side button that leads nowhere moves the keys to the composer

- **Found by**: the same review.
- **Where**: `kyubi-ui`'s `workspace/history.rs`.
- **What goes wrong**: the composer was focused whatever the jump
  answered, so a press with nowhere to go took the keys from the
  timeline's rows or a dialog's field, and the status line said that the
  jump was refused.
- **Since**: the side buttons. Never on master.
- **Would have caught it first**: the workspace walk, judged by "a
  refused action changes neither the layout nor the focus"
  ([W](#checks-the-entries-call-for)).
- **Regression test**:
  `open_by_mouse_tests::a_side_button_that_leads_nowhere_moves_no_focus`.
- **Fixed by**: this entry's commit.

### B162. 2026-12-22, a click on a room that has just left opens the selected room

- **Found by**: the same review.
- **Where**: `kyubi-ui`'s `workspace/navigator_view.rs`.
- **What goes wrong**: a click was two actions, select and open. When
  the room had left the list since the frame was drawn, the first was
  refused and the second opened the room that was selected before. Once
  a click put the keys in the composer (D205), what was typed next was
  that other room's draft, and its read receipt was sent.
- **Since**: the wrong room was shown, without focus, since a click
  opened a preview (D99); the focus and the receipt were never on
  master.
- **Would have caught it first**: the workspace walk, which removes
  records between a draw and a press, judged by "a press acts on the
  entry drawn, or on nothing" ([W](#checks-the-entries-call-for)).
- **Regression test**:
  `open_by_mouse_tests::a_click_on_a_room_that_left_opens_no_other`.
- **Fixed by**: this entry's commit.

### B163. 2026-12-22, the accounts forget which one was selected once the settings were looked at

- **Found by**: the end-to-end tier's
  `gui::the_form_for_a_new_account_logs_in`, in the first landing run
  that held D205 beside it.
- **Where**: `kyubi-ui`'s `workspace/account_manager.rs`.
- **What goes wrong**: the selected account was kept by panel. Since the
  settings and the account manager take each other's place (D205), a
  look at the settings closed the panel, and the account manager that
  came back had nothing selected: "Rename" and "Remove" asked for a
  selection that the user had made.
- **Since**: D205. Never on master.
- **Would have caught it first**: the workspace walk, judged by "going
  away from a view and coming back shows it as it was"
  ([W](#checks-the-entries-call-for)).
- **Regression test**:
  `open_by_mouse_tests::the_accounts_come_back_with_the_same_one_selected`.
- **Fixed by**: this entry's commit.

### B170. 2026-12-22, the newest emoji are drawn as text

- **Found by**: the auditor of component 50's new spec, which asked how
  the emoji only Noto and Blobmoji2 have would be told from text.
- **Where**: `kyubi-ui::emoji`, unverified shell, by way of
  `unicode-properties` 0.1.3, whose tables are Unicode 16's.
- **What goes wrong**: the 16 characters new in Emoji 17.0 and 18.0
  count as text, so they are drawn in no emoji face, whatever
  `appearance.emoji` says.
- **Since**: 6778612 (D133), known for 17.0 as a limit of the crate's
  version.
- **Would have caught it first**: the Unicode corpus
  ([V](#checks-the-entries-call-for)) made from the newest emoji test
  list. It does not exist.
- **Regression test**: `emoji::tests::the_newest_emoji_are_emoji`.
- **Fixed by**: this entry's commit (D212).

### B171. 2026-12-22, a landing taken back could push out the one that replaced it

- **Found by**: the first shared landing. A landing was withdrawn and
  started again, and the old script, stopping a minute later, moved the
  new request to master, so it was withdrawn too.
- **Where**: `withdraw` and `let_go` in `scripts/land_together.py`
  (D220), a script.
- **What goes wrong**: where branches cannot be deleted, both move the
  branch to master with `--force-with-lease` and a refspec that starts
  with `+`. Git lets the `+` overrule the lease, so the push goes
  through whatever the branch holds by then: another request, or another
  landing's lock, whose CI run would have been cancelled.
- **Since**: D220, the same day.
- **Would have caught it first**: the scripts under refused steps
  ([K](#checks-the-entries-call-for)), if another landing also acts
  between any two of a script's steps.
- **Regression test**: `test_leases` in `scripts/land-test.py`, which
  fails with the `+`.
- **Fixed by**: this entry's commit.

### B172. 2026-12-22, a CI run that lost its place held the next landing back

- **Found by**: watching a shared landing whose jobs did not start.
- **Where**: `acquire` and `let_go` in `scripts/land_together.py` and
  `acquire` in `scripts/land.py`, scripts, with the concurrency group of
  `.github/workflows/ci.yml`.
- **What goes wrong**: a push to `ci/landing` cancels the CI run of the
  commit before it, and GitHub starts the new run only when that one is
  over. A job that ignores the cancellation is ended after five minutes
  (`gui-windows`, run 51166855107), and the `gate` job, which runs
  `always()`, first waits for a free runner (ten minutes, run
  51162763926). The landing stands still for that long.
- **Since**: 2026-12-20 at the latest, with the landing lock (D93).
- **Would have caught it first**: the scripts under refused steps
  ([K](#checks-the-entries-call-for)), if a CI run that does not end
  when cancelled is one of the refusals.
- **Regression test**: `test_lock` in `scripts/land-test.py`.
- **Fixed by**: this entry's commit.

### B173. 2026-12-23, a landing imported one name twice

- **Found by**: compiling here what the next shared run would have held,
  while the run before it was on CI.
- **Where**: `merge` in `scripts/merge_records.py`, a script, for Rust
  code.
- **What goes wrong**: two features each changed `use a::B;` into an
  import of `B` and a name of their own, and the longer line sorted to
  another place. There git sees two additions and none of the base's
  lines, so the merge kept both, and `B` was imported twice, which does
  not compile. The shared run would have failed, though neither feature
  was at fault. [D223](architecture.md#decision-records)'s reason, that
  each addition stands without the other, does not hold for a name that
  both bring in.
- **Since**: 2026-12-22, with D223.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)), with the case of two features
  that import the same thing.
- **Regression test**: `test_additions` in `scripts/land-test.py`.
- **Fixed by**: this entry's commit. Imports from one path that both
  sides added at one place and that share a name become one import. An
  import that one of them has at another place of the file is still
  found only by CI.

### B174. 2026-12-23, a landing puts one entry into the check ledger several times

- **Found by**: another agent, whose shared runs failed the Markdown
  lint.
- **Where**: `merged_tree` in `scripts/land.py` and `merge` in
  `scripts/merge_records.py`, both scripts.
- **What goes wrong**: several features carried the same entry of
  [check-ledger.md](check-ledger.md), word for word, because the same
  check had failed for each. The merge of the records keeps what both
  sides added, and git sees no conflict where the copies stand at
  different places, so the shared runs 51409558722 and 51409876918 held
  the entry three times and twice. rumdl refuses a heading that is there
  twice, so such a run fails though no feature in it is at fault.
- **Since**: 2026-12-22, with [D221](architecture.md#decision-records).
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)), with the case of one entry that
  two features bring.
- **Regression test**: `test_shared_entry` in `scripts/land-test.py`.
- **Fixed by**: this entry's commit. In the records an entry with a
  heading that both sides brought stands once. If the two texts under
  one heading differ, the features conflict, and the later one waits for
  the next run instead of failing this one.

### B200. 2026-12-22, an edit opens with the text a spoiler in a link hides

- **Found by**: the `shell-reviewer` (D90), before the change landed.
- **Where**: `kyubi-ui::edit_source`, unverified shell.
- **What goes wrong**: a link whose text is its own address, and a code
  block, were compared by their text alone, so a spoiler inside one was
  lost on both sides and the message's plain text passed for the
  message. Sending the edit would have shown what it hid.
- **Since**: the same change (D250); it never reached `master`.
- **Would have caught it first**: fuzzed HTML around a spoiler
  ([F](#checks-the-entries-call-for)), judged by "masked text stays
  masked". It did not exist; the test below generates three elements
  around one.
- **Regression test**:
  `edit_source::tests::no_draft_shows_what_the_message_hides` and
  `a_spoiler_in_a_link_or_a_code_block_is_not_opened_unhidden`. The
  comparison now also reads the hidden text by itself.
- **Fixed by**: this entry's commit.

### B201. 2026-12-22, loading a layout during an edit loses the draft it put aside

- **Found by**: the `shell-reviewer` (D90), before the change landed.
- **Where**: `kyubi-ui::workspace::layouts` and `message_edit`,
  unverified shell.
- **What goes wrong**: the composer went to the new panel without its
  edit, so `enter` sent the edit as a new message, and the draft put
  aside was gone.
- **Since**: the same change (D250); it never reached `master`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with an edit and a loaded layout
  among its steps, judged by "a draft put aside comes back". The walk
  has neither yet.
- **Regression test**: `message_edit::an_edit_survives_a_loaded_layout`.
- **Fixed by**: this entry's commit.

### B202. 2026-12-22, an edit attaches to another panel's draft after a loaded layout

- **Found by**: the `shell-reviewer` (D90), before the change landed.
- **Where**: `kyubi-ui::workspace::layouts` and `message_edit`,
  unverified shell.
- **What goes wrong**: a loaded layout numbers its panels afresh, and an
  edit kept by panel number matched the new panel of that number where
  it showed the same room. `enter` would have replaced a sent message by
  an unrelated draft.
- **Since**: the same change (D250); it never reached `master`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judged by "every state kept per
  panel names a live panel" where that also asks whose state it is. It
  asks only whether the number is live.
- **Regression test**:
  `message_edit::an_edit_never_takes_another_panels_draft`.
- **Fixed by**: this entry's commit.

### B203. 2026-12-22, a composer stays "sending" after an edit's answer

- **Found by**: the `shell-reviewer` (D90), before the change landed.
- **Where**: `kyubi-ui::workspace::message_edit`, unverified shell.
- **What goes wrong**: the answer to an edit was matched by its row.
  When another edit had begun behind the first one's question, or a sync
  had given the row another key, no answer matched, and `enter` did
  nothing from then on.
- **Since**: the same change (D250); it never reached `master`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) over an account that answers late,
  judged by "once every answer came, nothing waits for one". It does not
  judge that.
- **Regression test**: `message_edit::a_late_answer_finds_its_edit` and
  `a_waiting_edit_is_the_only_one_and_goes_when_cancelled`.
- **Fixed by**: this entry's commit.

### B204. 2026-12-22, a cancelled edit is still sent by its question

- **Found by**: the `shell-reviewer` (D90), before the change landed.
- **Where**: `kyubi-ui::workspace::message_edit`, unverified shell.
- **What goes wrong**: where `composer.confirm_send` asks, cancelling an
  edit left the question, and confirming it sent the edit. An edit begun
  while a message waited there put that message aside as a draft, which
  came back after it had been sent.
- **Since**: the same change (D250); it never reached `master`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with `composer.confirm_send` on,
  judged by "what the UI claims is what is running". It does not turn
  the setting on.
- **Regression test**:
  `message_edit::a_waiting_edit_is_the_only_one_and_goes_when_cancelled`.
- **Fixed by**: this entry's commit.

### B205. 2026-12-22, turning Markdown off during an edit shows a spoiler

- **Found by**: the `shell-reviewer` (D90), before the change landed.
- **Where**: `kyubi-ui::workspace::message_edit` and
  `kyubi-matrix::account::edits`, unverified shell.
- **What goes wrong**: the text of an edit was written for the setting
  as it was when the edit began, and read by the setting of the moment
  it was sent. `||hidden||` would have gone out as typed.
- **Since**: the same change (D250); it never reached `master`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with changes of settings between
  any two steps, judged by "no hidden text leaves unhidden". It does not
  judge that.
- **Regression test**:
  `message_edits::a_waiting_message_is_edited_before_it_goes_out` and
  `message_edit::hidden_text_stays_hidden`.
- **Fixed by**: this entry's commit.

### B206. 2026-12-22, a refused edit or deletion is not to be seen, and holds back the room's messages

- **Found by**: an agent reading matrix-sdk's send queue for D251.
- **Where**: `kyubi-matrix::account::rows`, unverified shell.
- **What goes wrong**: a row gave the send state of its message alone.
  An edit the homeserver refused showed as edited, and a refused
  deletion as deleted, while the request stayed at the head of the
  room's queue: every message written after it waited, "sending", with
  no word why and no way out. A reaction, a poll answer or a thread's
  reply did the same, and no row of the timeline shows that either.
- **Since**: the first change of D250, on the same day.
- **Would have caught it first**: random faults
  ([N](#checks-the-entries-call-for)) that refuse single requests for
  good, judged by "a request that failed is named in the room that holds
  it". The family's faults end by themselves, and it does not judge
  that.
- **Regression test**:
  `message_edits::a_change_that_failed_is_sent_again_or_given_up` and
  `message_edit::what_was_not_sent_is_sent_again_or_given_up`.
- **Fixed by**: this entry's commit.

### B207. 2026-12-22, starting an account sends what failed in an earlier run, in every room

- **Found by**: the `shell-reviewer`, on D251 before it landed.
- **Where**: `kyubi-matrix::account::held`, unverified shell.
- **What goes wrong**: to say what holds a room back, the account read
  every room's send queue when it started, with
  `SendQueue::local_echoes`. The SDK makes the queue of each room for
  that, and a queue sends what it holds as soon as it is made. So what
  failed on the way in an earlier run went out at the next start, before
  its room was opened and by the store's last word on the room's
  members.
- **Since**: the second version of D251's code, on the same day; never
  on `master`.
- **Would have caught it first**: random faults
  ([N](#checks-the-entries-call-for)) over runs that stop and start
  again, judged by "a start alone sends no event". The family neither
  restarts an account with sends that failed nor judges that.
- **Regression test**:
  `outage::a_message_left_unsent_waits_for_this_runs_rooms` in
  `kyubi-e2e`, since D320 sends it once the account's rooms are known.
- **Fixed by**: this entry's commit.

### B208. 2026-12-22, a deletion that the homeserver answers with a fault holds the room back unsaid

- **Found by**: the `shell-reviewer`, reading matrix-sdk 0.20.1 for
  D251.
- **Where**: matrix-sdk's send queue (upstream): `Room::redact` sends
  with the client's own request settings, which name no limit, where an
  event is sent with `RequestConfig::short_retry`.
- **What goes wrong**: while the homeserver, or a proxy before it,
  answers 5xx or 429, the redaction is repeated for up to 15 minutes
  (`http_client/native.rs`; read, not measured). The queue is on and
  nothing has failed, so no bar says why the room's later messages stay
  "sending", and they can be neither sent nor given up.
- **Since**: deletions, D250.
- **Would have caught it first**: random faults
  ([N](#checks-the-entries-call-for)), whose 5xx answers last for random
  spans, judged by "a request that holds a room back is named in it
  within a bound".
- **Regression test**: `kyubi-matrix`'s `message_edits` tests:
  `a_deletion_that_takes_long_is_said`,
  `the_account_does_not_wait_for_a_locked_queue` and
  `a_slow_upload_is_not_said`.
- **Fixed by**: this entry's update, 2026-12-23
  ([D794](architecture.md#decision-records)): the bar says after 15
  seconds that the deletion is still on its way, and nothing of the
  account waits for a room's locked queue. The SDK repeats it as before
  (`sdk-redaction-retry` in `docs/upstream.toml`).

### B209. 2026-12-22, four slips in forwarding a message, before it landed

- **Found by**: the `shell-reviewer` (D90).
- **Where**: `kyubi-ui`'s `workspace.rs` (`focus_target`) and
  `workspace/forward.rs`, unverified shell.
- **What goes wrong**: an open attachment review took the keys back each
  time the focus was set, so that where a room asks before each send,
  `enter` and `escape` no longer reached the question, for any
  attachment. A spoiler put behind a draft with an unclosed code block
  or HTML comment would have been sent in clear, since only the text by
  itself was checked. A caption's line breaks were dropped, in a field
  of one line. And a text that waited for its room outlived the removal
  of the account it came from.
- **Since**: the change itself; none reached master.
- **Would have caught it first**: the workspace walk (family
  [W](#checks-the-entries-call-for)) with a review and the question
  before a send open at once, judged by "a question that is drawn is
  answered by the keys it names". For the spoiler, random drafts before
  a random text with a spoiler (family
  [I](#checks-the-entries-call-for)), judged by "what is hidden in the
  one is hidden in what is sent".
- **Regression test**: `kyubi-ui`'s
  `view_tests::the_question_before_an_attachment_is_answered_by_key`,
  `edit_source`'s `a_draft_may_undo_what_a_text_hides`, and
  `view_tests::forward::a_draft_does_not_undo_what_the_text_hides`,
  `a_caption_of_two_lines_stays_one` and
  `a_removed_accounts_messages_go_nowhere`.
- **Fixed by**: this entry's commit.

### B220. 2026-12-22, leaving a space can leave rooms the user was not shown

- **Found by**: reading matrix-sdk 0.20.1's `Room::leave` for the design
  of [D281](architecture.md#decision-records).
- **Where**: `kyubi-matrix::account::spaces`, which left a space with
  the SDK's `LeaveSpaceHandle::leave`; the cause is matrix-sdk
  (upstream).
- **What goes wrong**: `Room::leave` also leaves every room it reaches
  by `predecessor` in `m.room.create`, a field the room's creator writes
  and nothing checks. So leaving a space could end memberships of rooms
  that its question did not list.
- **Since**: M6's space browser, 2026-12-04.
- **Would have caught it first**: random calls through the real library
  ([R](#checks-the-entries-call-for)) over rooms with random create
  events, judged by "a call about one room changes no other room". It
  does not exist.
- **Regression test**: `kyubi-matrix`'s
  `leaving_a_space_follows_no_predecessor`,
  `leaving_follows_no_predecessor` and
  `declining_follows_no_predecessor`, which fail when every room is left
  with the SDK, and `kyubi-e2e`'s `a_named_predecessor_is_never_left`.
- **Fixed by**: this entry's commit (D281).

### B221. 2026-12-22, the navigator's selection moves to another room by itself

- **Found by**: the `shell-reviewer`, on D280's change.
- **Where**: `kyubi-ui::workspace::navigator`, unverified shell.
- **What goes wrong**: the selection is a place in the list. A room that
  comes in above it, or a new message that reorders the list, puts
  another room under it, and `enter`, a report or an answer to an
  invitation is then about that room. An answer would have joined or
  declined the wrong invitation.
- **Since**: M3's navigator, 2026-12-01.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with a list reorder between a
  selection and a key, judged by "the room acted on is the room last
  chosen".
- **Regression test**:
  `an_answer_never_goes_to_an_invitation_that_moved_in`, for the answers
  alone.
- **Fixed by**: this entry's commit, for accepting, declining and
  withdrawing, which are refused then. The rest on 2026-12-25, by the
  commit that builds D824: the selection stays on its room (`kept_row`,
  NV-9), tested by `the_selection_stays_on_its_room`. The refusal stays
  for a room that left the list.

### B222. 2026-12-22, an accepted invitation is told as refused

- **Found by**: the `shell-reviewer`, on D280's change, before it
  landed.
- **Where**: `kyubi-matrix::account::membership`, unverified shell.
- **What goes wrong**: the SDK's join goes on after the homeserver let
  the account in, and answers with the error of marking a direct chat or
  taking the shared history. The window then said that the invitation
  was not accepted. A fault of the server's own (5xx) was told as a
  refusal too.
- **Since**: never landed.
- **Would have caught it first**: random faults on the requests of one
  ask ([N](#checks-the-entries-call-for)), judged by "what the window
  says agrees with the server's membership".
- **Regression test**: `a_join_that_succeeded_is_never_told_as_refused`
  and `a_server_fault_is_not_a_refusal`.
- **Fixed by**: this entry's commit.

### B223. 2026-12-22, an invitation that is taken back becomes a composer

- **Found by**: the `shell-reviewer`, on D280's change, before it
  landed.
- **Where**: `kyubi-ui::workspace::membership`, unverified shell.
- **What goes wrong**: a panel took a room its account's list does not
  hold as joined, so the page of an invitation that was taken back
  turned into an empty timeline with a composer, and `a`, which accepted
  a moment before, went to that composer. The page also kept the first
  inviter when another member invited again.
- **Since**: never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with rooms that leave the list,
  judged by "a panel has a composer only for a room the account has
  joined".
- **Regression test**: `an_invitation_that_changes_is_followed`.
- **Fixed by**: this entry's commit.

### B224. 2026-12-23, a member list asks a server about an unanswered invitation

- **Found by**: the `shell-reviewer`, on D282's change, as a doubt; a
  test then showed it.
- **Where**: `kyubi-matrix::account::members`, unverified shell.
- **What goes wrong**: a member list opened for a room the account is
  only invited to, as one that comes back with a saved window can be,
  was read through the SDK's `Room::members`. Where the invitation says
  that the room's history can be read by anybody or by those invited,
  which is for its sender to write, the SDK asks the homeserver for the
  members (`Room::sync_members`, matrix-sdk 0.20.1). The user had
  pressed nothing.
- **Since**: the member list (landed before 2026-12-22).
- **Would have caught it first**: random calls through the real library
  ([R](#checks-the-entries-call-for)), judged by "a read about a room
  the account has yet to join sends no request".
- **Regression test**: `kyubi-matrix`'s
  `an_invitation_says_what_the_device_knows_of_its_sender`.
- **Fixed by**: this entry's commit.

### B225. 2026-12-23, a sender stays verified after their identity changed

- **Found by**: the `shell-reviewer`, on D282's change, before it
  landed.
- **Where**: `kyubi-ui::workspace::membership`, unverified shell.
- **What goes wrong**: an open invitation was read again only when the
  account's rooms changed. When the sender's cross-signing identity was
  replaced, the page went on saying that the account had verified them.
- **Since**: never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with changed identities among its
  background events, judged by "what a page states is what the account
  holds".
- **Regression tests**: `kyubi-matrix`'s
  `an_invitation_says_that_a_verified_senders_identity_changed`, and
  `kyubi-ui`'s `changes_during_a_read_are_read_once_after_it`.
- **Fixed by**: this entry's commit.

### B226. 2026-12-23, an invitation's answers are dropped or taken for others

- **Found by**: the `shell-reviewer`, on D282's change, before it
  landed.
- **Where**: `kyubi-ui::workspace::membership`, unverified shell.
- **What goes wrong**: each change of the rooms sent a further read, and
  only the answer to the newest counted, so while a busy account synced
  the page stayed empty and the reads piled up. The reads were numbered
  from one again after a page closed, so an answer to the closed page
  could pass for the newest of the page opened since.
- **Since**: never landed.
- **Would have caught it first**: every order of the answers and the
  changes ([C](#checks-the-entries-call-for)), judged by the result of
  the same steps one after another.
- **Regression tests**: `changes_during_a_read_are_read_once_after_it`
  and `an_answer_to_a_closed_page_is_dropped`.
- **Fixed by**: this entry's commit.

### B227. 2026-12-23, the name of a shared room is drawn whole

- **Found by**: the `shell-reviewer`, on D282's change, before it
  landed.
- **Where**: `kyubi-matrix::account::membership`, unverified shell.
- **What goes wrong**: D282 cuts every name on an invitation's page, and
  the names of the rooms shared with the sender were not cut. A room's
  name is text somebody else wrote, as long as they like.
- **Since**: never landed.
- **Would have caught it first**: hostile text through every drawn text
  ([U](#checks-the-entries-call-for)).
- **Regression test**: `kyubi-matrix`'s
  `an_invitation_says_that_a_verified_senders_identity_changed`.
- **Fixed by**: this entry's commit.

### B180. 2026-12-22, the keys are lost once a broadcast is confirmed

- **Found by**: the `shell-reviewer`, on D132's shell, before it landed.
- **Where**: `kyubi-ui::workspace::broadcast`, unverified shell.
- **What goes wrong**: after `/broadcast --open` asked and the user said
  yes, the question went away with the focus. Keys went nowhere, and
  neither the *Stop* button nor its key reached the window, while two
  accounts were sending.
- **Since**: never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with a broadcast's question
  answered between two steps, judged by "the focused element is drawn
  and takes keys".
- **Regression test**: `after_a_flags_question_the_keys_go_back`.
- **Fixed by**: this entry's commit.

### B181. 2026-12-22, rooms a broadcast left out are forgotten

- **Found by**: the `shell-reviewer`, on D132's shell, before it landed.
- **Where**: `kyubi-ui::workspace::broadcast`, unverified shell.
- **What goes wrong**: when a broadcast was sent again while one account
  was offline, that account's rooms left the list of rooms not reached,
  and the status line ended with "Sent to 1 room". What a flag left out
  was said only while the run lasted. A removed account's rooms stayed
  named.
- **Since**: never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with sends that fail and accounts
  that go offline, judged by "what the UI claims is what is running":
  every room of a broadcast has the message or is named as not reached.
- **Regression test**: `a_room_left_out_of_a_retry_is_not_forgotten` and
  `what_a_flag_leaves_out_is_said_at_the_end`.
- **Fixed by**: this entry's commit.

### B182. 2026-12-22, a broadcast sent again can reach a room twice

- **Found by**: the `shell-reviewer`, on D132's shell, before it landed.
- **Where**: `kyubi-matrix::account::broadcast` and
  `kyubi-ui::workspace::broadcast`, unverified shell.
- **What goes wrong**: when a send failed and the store then refused to
  take the message out of the room's queue, the window offered to send
  it again. That started the queue with both copies in it.
- **Since**: never landed.
- **Would have caught it first**: random faults on the requests of one
  ask ([N](#checks-the-entries-call-for)), with store errors among them,
  judged by "a room gets a message once".
- **Regression test**: `a_message_that_may_still_go_is_not_sent_again`
  and `a_failed_send_says_what_became_of_its_message`.
- **Fixed by**: this entry's commit.

### B183. 2026-12-23, a message whose account stops is reported as not sent and goes out later

- **Found by**: the `shell-reviewer`, on D232's shell.
- **Where**: `kyubi-ui::workspace::broadcast`, unverified shell.
- **What goes wrong**: an account that stops while a message to several
  rooms is on its way, as "Require Tor" stops it, keeps the message in
  its queue and sends it at its next start. The status line said "Not
  sent" and offered to send it again, so the room could get it twice.
- **Since**: the commit that built D132.
- **Would have caught it first**: random faults on the requests of one
  ask ([N](#checks-the-entries-call-for)), with stops and starts of the
  account among them, judged by "what is reported as not sent is never
  sent".
- **Regression test**: `a_message_that_may_still_go_is_not_sent_again`.
- **Fixed by**: this entry's commit.

### B184. 2026-12-23, an upload under way outlives "Require Tor"

- **Found by**: the `shell-reviewer`, on D232's shell, by reading
  matrix-sdk 0.20.1. Reproduced on 2026-12-23: a file of 16 MiB left the
  machine whole after the setting was turned on.
- **Where**: `kyubi-matrix::account::actor` (`serve`) and matrix-sdk's
  send queue, unverified shell.
- **What goes wrong**: when an account on a direct route is stopped
  while it uploads a file, the queue takes no further request, but the
  one it is sending goes on, over the old route, until it ends or its
  tries run out. D322 promises that the connection ends at once.
- **Since**: attachments and D322 were both on `master`.
- **Would have caught it first**: a run in which settings that refuse a
  route change at random while accounts send
  ([N](#checks-the-entries-call-for)), judged at the relay by "no byte
  leaves over a route the settings refuse".
- **Regression test**:
  `require_tor::requiring_tor_cuts_an_upload_under_way` in
  `kyubi-matrix`, which fails without the fix.
- **Fixed by**: the commit that adds this line: each account runs on a
  tokio runtime of its own, which ends with its actor and takes every
  task and connection of the account with it
  ([D233](architecture.md#decision-records)).

### B185. 2026-12-23, what the SDK begins after a login outlives "Require Tor"

- **Found by**: the `shell-reviewer`, on D233's shell, by reading
  matrix-sdk 0.20.1.
- **Where**: `kyubi-matrix::account::adding`, unverified shell.
- **What goes wrong**: the SDK sets up encryption in a task of its own
  after a login. "Require Tor" turned on during that setup ended the
  wait for the task, not the task, which went on over the direct route.
- **What would have found it**: the end-to-end run that turns settings
  of the network route on at random while accounts log in and send
  ([N](#checks-the-entries-call-for)), as for B184.
- **Regression test**:
  `adding::requiring_tor_ends_what_the_sdk_began_after_the_login` in
  `kyubi-matrix`.
- **Fixed by**: the commit that adds this line: a login's client lives
  on a runtime of its own, which ends before the login does
  ([D233](architecture.md#decision-records)).

### B186. 2026-12-23, a stopping account may start a send queue again

- **Found by**: the `verus-auditor`, on the spec of component 91; the
  task that follows the queues was found by then reading the actor.
- **Where**: `kyubi-matrix::account::actor`, unverified shell.
- **What goes wrong**: an account that stops switched its send queues
  off while the waits for a broadcast's messages and the task that
  follows the queues still ran. A send that failed in that moment was
  taken out of its queue, against
  [D232](architecture.md#decision-records), and its queue started again,
  so the next message in it could go out from an account told to stop.
  Found by reading; not reproduced, since the moment is a few
  milliseconds long.
- **Since**: the broadcast's text part, and for the task that follows
  the queues since D250.
- **Would have caught it first**: the end-to-end run that turns settings
  of the network route on at random while accounts log in and send
  ([N](#checks-the-entries-call-for)), as for B184, judged by "no
  request begins after the stop". It does not exist.
- **Regression test**:
  `actor_timelines::a_stopped_account_keeps_a_broadcasts_message` in
  `kyubi-matrix`, for the message and the stopped queue, and
  `a_stop_while_a_message_is_taken_out_starts_no_queue` for the moment
  itself.
- **Fixed by**: the commit that adds this line: the waits ask whether
  their account stops before they act on a report and before they start
  a queue, and the task that follows the queues ends before they are
  switched off.

### B187. 2026-12-23, a file forwarded to several rooms goes after its review was closed

- **Found by**: the `shell-reviewer`, before the change landed.
- **Where**: `kyubi-ui`, `workspace::attachment_review` and
  `workspace::broadcast`, unverified shell.
- **What goes wrong**: "Send to N rooms" copied the file and its caption
  and then asked the accounts for their rooms, which takes up to 3 s
  where one is stuck. Meanwhile the review stayed open and took keys:
  closed, it did not stop the file, and a caption changed there was
  lost.
- **Since**: D235's first commit, which never reached `master`. From the
  picker of rooms it could not happen, since that covers the review.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with accounts that answer late,
  judged by "what the user closed or took back sends nothing".
- **Regression test**: `forward_several::`
  `a_file_whose_review_is_closed_goes_nowhere` in `kyubi-ui`.
- **Fixed by**: the commit that adds this line: the review is held as it
  is from the press on, and closing it ends the send.

### B188. 2026-12-23, a ticked room whose account goes offline looks unticked and still counts

- **Found by**: the `shell-reviewer`, before the change landed.
- **Where**: `kyubi-ui`, `workspace::broadcast`, unverified shell.
- **What goes wrong**: the list a message is forwarded from drew the box
  empty, as for any room that cannot receive, while the room stayed
  among the ticked ones. It could not be unticked, and got the message
  if its account was back in time.
- **Since**: D235's first commit, which never reached `master`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with accounts that go offline
  between two steps, judged by "the boxes drawn as ticked are the rooms
  the button counts".
- **Regression test**: `forward_several::`
  `a_ticked_room_that_goes_offline_can_be_unticked` in `kyubi-ui`.
- **Fixed by**: the commit that adds this line: the box shows the tick
  and the reason, and takes the tick away.

### B189. 2026-12-23, a message deleted while the send-as question is open is forwarded

- **Found by**: the `shell-reviewer`, before the change landed.
- **Where**: `kyubi-ui`, `workspace::forward` and
  `workspace::broadcast`, unverified shell.
- **What goes wrong**: the text was copied before the question that asks
  whether several accounts may send, which can stay open for as long as
  the user likes. A message deleted or edited by then went out as it had
  been. "Back" also looked for the message at its old place in the
  timeline, so older messages that had come before it lost the ticks.
- **Since**: D235's first commit, which never reached `master`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with messages deleted and edited
  between two steps, judged by "what is sent is what a panel shows when
  it is sent".
- **Regression test**: `forward_several::`
  `the_message_is_looked_at_again_after_the_question` in `kyubi-ui`.
- **Fixed by**: the commit that adds this line: the row is found by its
  key and read again before the first send.

### B230. 2026-12-22, a confirmation given before the findings are known counts

- **Found by**: the audit of the core's specs of 2026-12-16
  ([AT-2](audits/2026-12-16-core-specs/AT.md)), an open `TODO.md` item
  until now.
- **Where**: `kyubi-ui`'s `workspace/attachment_review.rs`, unverified
  shell.
- **What goes wrong**: `alt-c` pressed while the file is still being
  processed confirms whatever is found afterwards, so a file goes out
  with things its sender was never shown.
- **Since**: the first review dialog (M6 R5-A, 2026-12-07).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with the processing step ending
  between any two keys, judged by "a key acts on nothing that is not
  drawn". The walk opens no review dialog yet.
- **Regression test**: `kyubi-ui`'s `view_tests::attaching`.
- **Fixed by**: this entry's commit (D290).

### B231. 2026-12-22, a file read in part is reported as read whole

- **Found by**: the audit of 2026-12-16
  ([AT-4](audits/2026-12-16-core-specs/AT.md)), an open `TODO.md` item
  until now.
- **Where**: `kyubi-media`'s `inventory.rs`, unverified shell.
- **What goes wrong**: the parsers of HEIC, AVIF, PDF and ZIP (so of
  Office files) read some of what such a file can hold, and a file in
  which they found nothing was sent without a question.
- **Since**: the processing step (2026-12-07).
- **Would have caught it first**: independent tests
  ([I](#checks-the-entries-call-for)): a marked string planted at every
  place the format's specification has for text, judged by "a file that
  still holds the string is not reported clean". It does not exist.
- **Regression test**: `pipeline::a_partly_read_file_is_asked_about`.
- **Fixed by**: this entry's commit (D290): such a file always has one
  finding of a part kyubi cannot read.

### B232. 2026-12-22, the review dialog's caption field cannot be seen

- **Found by**: an agent looking at the running app.
- **Where**: `kyubi-ui`'s `workspace/attachment_review.rs`, unverified
  shell.
- **What goes wrong**: the caption field has no border, no background
  and no hint, so an empty one is a blank strip and nothing says that a
  caption can be written.
- **Since**: the first review dialog (M6 R5-A, 2026-12-07).
- **Would have caught it first**: a pixel check over every drawn text
  field, empty and without the keys, judged by "something is painted
  inside its bounds". It does not exist, and no family asks for it yet:
  one entry.
- **Regression test**: none for the look.
- **Fixed by**: this entry's commit.

### B233. 2026-12-22, closing a panel keeps the file it was about to send

- **Found by**: an agent reading code (2026-12-07), an open `TODO.md`
  item until now.
- **Where**: `kyubi-ui`'s `workspace/attachment_review.rs`, unverified
  shell.
- **What goes wrong**: closing a timeline whose review dialog is open
  drops the dialog without telling the account, which keeps the
  processed file in memory until it stops.
- **Since**: the first review dialog (M6 R5-A, 2026-12-07).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judged by "every state kept per
  panel names a live panel", were the accounts' own state counted too.
- **Regression test**: `kyubi-ui`'s `view_tests::attaching`.
- **Fixed by**: this entry's commit.

### B234. 2026-12-22, attaching a small PNG can take gigabytes of memory

- **Found by**: the `shell-reviewer`, on the change that builds D290.
- **Where**: `kyubi-media`'s `process::animated`, unverified shell.
- **What goes wrong**: whether a PNG moves is asked of a decoder made
  without limits, and making it unpacks the file's colour profile: 3 MB
  took 3 GB, and 15 MB would end the process. B140 fixed the decoders of
  received pictures and missed this one.
- **Since**: the processing step (2026-12-07).
- **Would have caught it first**: the fuzzers
  ([F](#checks-the-entries-call-for)) with a bound on the memory a run
  may take beside its input, which they do not have.
- **Regression test**: clippy refuses `PngDecoder::new`, which has no
  limits, anywhere in the workspace (`clippy.toml`).
- **Fixed by**: this entry's commit.

### B235. 2026-12-22, `Send` acts on another panel's attachment

- **Found by**: the `shell-reviewer`, on the change that builds D290.
- **Where**: `kyubi-ui`'s `workspace/attachment_review.rs` and
  `workspace/send_as.rs`, unverified shell.
- **What goes wrong**: a file whose reading ends after the user went on
  to another panel gave its caption the keys, while the actions went to
  the focused panel's dialog: a caption typed for one file, and the
  other file sent.
- **Since**: the first review dialog (M6 R5-A, 2026-12-07).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with files that arrive late,
  judged by "the focused element is in the focused panel". It opens no
  review dialog yet.
- **Regression test**:
  `attaching::a_late_file_does_not_take_the_keys_of_another_panel`.
- **Fixed by**: this entry's commit.

### B236. 2026-12-22, a choice changed while a send waits is ignored

- **Found by**: the `shell-reviewer`, on the change that builds D290.
- **Where**: `kyubi-ui`'s `workspace/attachment_review.rs` and
  `workspace/send_as.rs`, unverified shell.
- **What goes wrong**: while the question "Send as ...?" waits, the
  dialog could still be changed. Unticking "Keep the file's name" there
  showed the neutral name, and the answer sent the original one.
- **Since**: the first review dialog (M6 R5-A, 2026-12-07).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judged by "what the UI claims is
  what is running": the name last shown is the name sent.
- **Regression test**:
  `attaching::what_waits_for_a_confirmation_is_what_the_dialog_shows`.
- **Fixed by**: this entry's commit: the dialog is held until the send
  is answered.

### B237. 2026-12-22, a file dropped during a send disappears

- **Found by**: the `shell-reviewer`, on the change that builds D290.
- **Where**: `kyubi-ui`'s `workspace/attachment_review.rs` and
  `workspace/send_as.rs`, unverified shell.
- **What goes wrong**: the answer to a send closed whatever dialog its
  panel had, so a file attached meanwhile went away without a word, and
  its processed copy stayed in memory. A send to an account that had
  stopped left its dialog waiting for good.
- **Since**: the first review dialog (M6 R5-A, 2026-12-07).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with sends answered late, judged
  by "a dialog closes only when its own send went or its user closed
  it".
- **Regression test**: `attaching::a_send_under_way_keeps_its_dialog`.
- **Fixed by**: this entry's commit.

### B238. 2026-12-22, an MP3 or Ogg file cannot be sent

- **Found by**: the `shell-reviewer`, on the change that builds D290.
- **Where**: `kyubi-ui`'s `workspace/attachment_review.rs` and
  `workspace/send_as.rs`, unverified shell.
- **What goes wrong**: a strip leaves something in these files that is
  to be confirmed, and the dialog offered a confirmation only for files
  left as they were. It failed closed.
- **Since**: an earlier commit of the same change; never on master.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)), had the dialog been tried with
  each outcome of the processing step.
- **Regression test**:
  `attaching::what_a_strip_leaves_can_be_confirmed`.
- **Fixed by**: this entry's commit.

### B239. 2026-12-22, the open palette names the keys of a panel that has closed

- **Found by**: the workspace walk ([W](#checks-the-entries-call-for)),
  by its stale-frame check, run on this branch merged with the features
  that were landing. The bug was on master before; new actions change
  which ones the walk's fixed seed picks.
- **Where**: `kyubi-ui`'s `palette.rs` and `workspace/select.rs`,
  unverified shell.
- **What goes wrong**: the palette names each entry's key as bound at
  the element that had the focus when it opened. When that element's
  panel closed, or another panel took the focus, while the palette was
  open, the entries went on naming its keys, or lost them in the frame
  after, although the chosen action runs in the panel that has the focus
  by then.
- **Since**: `52037da69` ("Give selected elements a named Select action,
  bound ones their shortcut").
- **Would have caught it first**: the workspace walk, had it run more
  than its fixed cases: the steps are a press, a split, the palette and
  a close.
- **Regression test**:
  `walk_tests::the_palette_names_the_keys_of_the_panel_that_has_the_focus`,
  which fails without the fix.
- **Fixed by**: this entry's commit: each frame gives an open palette
  the focused panel's element where its own is not in that panel, and is
  drawn once more when that element was not drawn before.

### B240. 2026-12-22, a save replaces a file nobody was asked about

- **Found by**: the `shell-reviewer` (D90) and the `verus-auditor`
  (D89), reading saving (D300) before it landed.
- **Where**: `kyubi-ui::workspace::media`, unverified shell, and
  `gpui_platform_macos` 0.3.0's `prompt_for_new_path`.
- **What goes wrong**: a path from the save dialog was always written
  over what was there. Two saves under one name whose dialogs both
  closed before the first file was written left only the second. And
  from macOS 15 on, GPUI takes the last extension off a name such as
  `page.html.h` after the dialog has asked, so a sender could have
  `page.html` written, and over an earlier one.
- **Since**: fb4d6b4a, never on `master`.
- **Would have caught it first**: interleavings of saves
  ([C](#checks-the-entries-call-for)), judged by "every file that was
  there, or that a save reported, is there with its bytes". It does not
  exist. For GPUI's part, only reading its source.
- **Regression test**: `a_save_replaces_only_what_was_asked_about` and
  `a_name_loses_nothing_in_macos_dialog`.
- **Fixed by**: this entry's commit.

### B241. 2026-12-22, keys go to what the media viewer covers

- **Found by**: the `shell-reviewer` (D90), reading and trying the media
  viewer (D301) before it landed.
- **Where**: `kyubi-ui::workspace::media_viewer`, unverified shell.
- **What goes wrong**: `shift-f10` and hint mode worked under the open
  viewer. *Reply* from that menu gave the focus to the composer, which
  the viewer hid, and the menu acted on the selected message, not on the
  image shown. After a hint was pressed no key reached the viewer.
- **Since**: fb4d6b4a, never on `master`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judged by "the element with the
  focus is not painted over". The walk does not exist.
- **Regression test**: `nothing_under_the_viewer_takes_the_keys`.
- **Fixed by**: this entry's commit.

### B242. 2026-12-22, quitting during a save leaves half a file

- **Found by**: the `shell-reviewer` (D90), reading saving (D300) before
  it landed.
- **Where**: `kyubi-platform::received`, unverified shell.
- **What goes wrong**: the process ends while a background thread writes
  the file beside its place, so `kyubi-<number>.part` stays there with
  what was decrypted.
- **Since**: 9417b0f5, never on `master`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with a quit between any two steps,
  judged by "the folder holds whole files alone". It does not exist.
- **Regression test**: `an_abandoned_write_leaves_nothing`. A crash
  still leaves the part.
- **Fixed by**: this entry's commit.

### B243. 2026-12-22, the media viewer closes or stays when it should not

- **Found by**: the `shell-reviewer` (D90), reading and trying the media
  viewer (D301) before it landed.
- **Where**: `kyubi-ui::workspace::media_viewer`, unverified shell.
- **What goes wrong**: a click on the preview that stands in for a
  loading image closed the viewer, and so did the second click of the
  double click that opened it. When the room's timeline was made anew,
  the viewer kept its message's old key: it lost the sender's name,
  could not step or save, and stayed when the message was deleted.
- **Since**: fb4d6b4a, never on `master`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with rebuilt timelines and double
  clicks, judged by "what an open overlay names exists". It does not
  exist.
- **Regression test**: `a_click_while_it_loads_keeps_the_viewer`; none
  for the key, which `carry_keys` now moves with the others.
- **Fixed by**: this entry's commit.

### B244. 2026-12-22, a space before a received file's name hides that it begins with a full stop

- **Found by**: the `verus-auditor` (D89), who doubted a reading of
  AT-36; a run of Windows' save dialog then showed it.
- **Where**: `kyubi_core::attachment::saved_name` (AT-27, AT-36),
  verified; the rule was wrong, not its proof.
- **What goes wrong**: Windows' dialog drops spaces from the start of
  the name it is offered. A text sent as `.yarnrc.yml` behind a space
  keeps its name in the core and is saved as `.yarnrc.yml`, which a
  program reads without anyone opening it.
- **Since**: 1299661f (D300).
- **Would have caught it first**: hostile names
  ([U](#checks-the-entries-call-for)) put through each system's own save
  dialog, judged by "the dialog answers the name it was offered". It
  does not exist.
- **Regression test**: `at36_the_designs_cases`, and AT-40's proof.
- **Fixed by**: this entry's commit (D302).

### B245. 2026-12-22, a received file's name can choose the folder it is saved in on Windows

- **Found by**: the `verus-auditor` (D89), from a bug Firefox had; a run
  of Windows' save dialog then showed it.
- **Where**: `kyubi_core::attachment::saved_name` (AT-27), verified; the
  rule was wrong, not its proof.
- **What goes wrong**: the dialog puts the values of environment
  variables into the name it is offered. `%APPDATA%.txt` is saved as
  `Roaming.txt` in the folder above that one, not in the folder shown,
  if the user accepts the name.
- **Since**: 1299661f (D300).
- **Would have caught it first**: the same check as B244's.
- **Regression test**: `at36_the_designs_cases`, and AT-41's proof.
- **Fixed by**: this entry's commit (D302).

### B246. 2026-12-23, the media viewer blinks when the image replaces its preview

- **Found by**: the owner using the app; cause read in the source.
- **Where**: `kyubi-ui::workspace::media_viewer` and
  `kyubi-ui::picture`, unverified shell.
- **What goes wrong**: when the whole image came, the viewer dropped the
  preview and drew the image, which was first resized to the window off
  the main thread. Until that was done, a few frames for a photo, it
  drew nothing. The same blank frame came before the preview of an image
  no row had drawn yet. A preview whose sender declared no size, or the
  size before the photo was turned upright, also stood at another size
  than its image.
- **Since**: 1299661f (D301).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judged by "a part of the window
  that showed an image shows one in every frame until what it shows
  changes". It judges quads and text, and hears nothing of images.
- **Regression test**: `view_tests::media`'s
  `no_frame_is_without_an_image`, which draws a frame after every task,
  and `view_place`'s `a_thumbnail_has_its_images_size`.
- **Fixed by**: this entry's commit: the image is resized before it
  takes the preview's place.

### B247. 2026-12-25, a message in the media viewer makes the image jump

- **Found by**: the owner using the app; cause read in the source.
- **Where**: `kyubi-ui::workspace::media_viewer`, unverified shell.
- **What goes wrong**: the viewer drew the status line's text in a line
  of its own under the image. When a file was saved, the line came and
  the image was fitted to less room; some seconds later it went and the
  image grew again.
- **Since**: 1299661f (D301); that it went by itself, since D420.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judged by "a message that comes
  or goes by itself changes the bounds of no element but its own".
- **Regression test**: `view_tests::media`'s
  `a_message_moves_nothing_in_the_viewer`.
- **Fixed by**: this entry's commit: the message lies over the image.

### B250. 2026-12-22, a lost answer let OAuth pass for the only login

- **Found by**: the verus-specifier, reading the caller of AA-11's
  function before the change landed.
- **Where**: `kyubi-matrix`'s `login::offered`, unverified shell, on the
  branch that brought logins through the browser.
- **What goes wrong**: a `GET /login` that failed was read as a server
  without single sign-on. A server that offers both logins was then
  taken for one that offers only OAuth, and a user who agreed to that
  told it that they run kyubi without need.
- **Since**: never on `master`.
- **Would have caught it first**: random faults on a login's requests
  ([N](#checks-the-entries-call-for)), judged by "OAuth registers only
  with a server whose list of logins has been read". It does not exist
  for logins.
- **Regression test**:
  `a_lost_answer_about_single_sign_on_leads_to_no_registration`, in
  `kyubi-matrix`'s `it::adding`.
- **Fixed by**: this feature's commit (D311).

### B251. 2026-12-22, another user of the computer could take the browser's answer

- **Found by**: the `shell-reviewer`, before the landing.
- **Where**: `kyubi-matrix`'s `account/adding.rs`, unverified shell, on
  matrix-sdk's `utils::local_server`.
- **What goes wrong**: the SDK's listener ends with the first request it
  hears. kyubi then listened again on the same port 100 ms later.
  Another user of the computer could send that first request, take the
  port in the gap and receive the login token of a single sign-on.
- **Since**: never on `master`.
- **Would have caught it first**: a hostile local peer
  ([P](#checks-the-entries-call-for)) that sends requests to every port
  the app listens on and tries to bind each, judged by "a port the app
  told somebody of is its own until it is done with it". It does not
  exist.
- **Regression test**: `it::adding`'s
  `single_sign_on_completes_on_the_loopback_address` and `kyubi-net`'s
  `the_port_is_kept_through_every_request`.
- **Fixed by**: this feature's commit (D311).

### B252. 2026-12-22, a silent OAuth server held a login for good

- **Found by**: the `shell-reviewer`, before the landing.
- **Where**: `kyubi-matrix`'s `account/login.rs` and the actor's
  sign-out, unverified shell.
- **What goes wrong**: matrix-sdk sends OAuth requests without a time
  limit. A server that took the code and never answered held the login,
  which a stop cannot drop there, and one that never answered a sign-out
  held the account's actor.
- **Since**: never on `master`.
- **Would have caught it first**: random stalls on a login's requests
  ([N](#checks-the-entries-call-for)), judged by "every login ends
  within its bound". It does not exist for logins.
- **Regression test**: `it::adding`'s
  `an_oauth_server_that_never_answers_ends_the_add`; the sign-out has
  none.
- **Fixed by**: this feature's commit. A running account's refresh of
  its tokens is still open ([TODO.md](../TODO.md), "What the login form
  still lacks").

### B253. 2026-12-22, an added account stayed hidden while Tor was away

- **Found by**: the `shell-reviewer`, before the landing.
- **Where**: `kyubi-matrix`'s `account/adding.rs`, unverified shell.
- **What goes wrong**: if Tor went away right after a login, the window
  got the new account only once Tor was back. Until then the form looked
  like a login that failed, and another try would have added a second
  device.
- **Since**: never on `master`.
- **Would have caught it first**: random cuts of the helper during a
  login ([N](#checks-the-entries-call-for)), judged by "an account in
  the registry is in the window". It does not exist for logins.
- **Regression test**: `tor_login`'s
  `a_kept_account_is_there_while_it_waits_for_tor`.
- **Fixed by**: this feature's commit (D312).

### B254. 2026-12-22, the login form gave wrong reasons

- **Found by**: the `shell-reviewer`, before the landing.
- **Where**: `kyubi-matrix`'s `AddError::failure`, unverified shell.
- **What goes wrong**: a login token that was too old was told as a
  refused password, a refused OAuth code as no answer, and a proxy that
  does not run as a homeserver that does not exist.
- **Since**: never on `master`.
- **Would have caught it first**: each fault of
  [N](#checks-the-entries-call-for) at each step of a login, judged by
  "the reason names the class of the fault". It does not exist for
  logins.
- **Regression test**: `it::adding`'s `a_refused_answer_is_told_as_one`
  and `a_bad_proxy_and_a_missing_helper_send_nothing`.
- **Fixed by**: this feature's commit (D310).

### B255. 2026-12-22, an OAuth login wrote its device ID to a detailed log

- **Found by**: the `shell-reviewer`, before the landing.
- **Where**: `kyubi`'s `logs.rs`, unverified shell.
- **What goes wrong**: matrix-sdk's `info` record of an OAuth login has
  the new device's ID in its `scopes` field, which the layer did not
  drop. The default filter leaves the record out; a user's own may not.
- **Since**: never on `master`, which had no OAuth logins.
- **Would have caught it first**: a run of every login with the log at
  its most detailed, judged by "none of the account's own identifiers is
  in it" ([I](#checks-the-entries-call-for)). It does not exist.
- **Regression test**: `the_sdks_device_id_and_key_fields_are_dropped`.
- **Fixed by**: this feature's commit (D78).

### B260. 2026-12-16, marking a thread read sends a public receipt from a room set to private

- **Found by**: the one-time audit of the core's specifications
  ([S](audits/2026-12-16-core-specs/S.md), S-1), by reading.
- **Where**: `kyubi-ui`'s mark-read action and `kyubi-matrix`'s receipt
  path for a thread, unverified shell.
- **What goes wrong**: the setting `privacy.receipts.public` was looked
  up for the account and not for the room. With public receipts on for
  the account and off for one room, marking a thread of that room read
  told its members so.
- **Since**: the first thread receipts; not traced to a commit.
- **Would have caught it first**: random values of one setting at every
  scope and random actions in rooms and threads, judged by the receipt
  type that reaches the mock server against a second, plain resolution
  of the setting (family [I](#checks-the-entries-call-for)). It does not
  exist.
- **Regression test**: `kyubi-matrix`'s `threads` and `receipts` tests
  with a room that differs from its account.
- **Fixed by**: this entry's commit: every lookup says the room and
  whether it is for a thread (`LookupFor`).
- **Also**:
  [B98](#b98-2026-12-22-marking-a-thread-read-ignores-the-rooms-receipt-setting)
  is the same bug, found and fixed the same day on another branch. This
  entry's fix stands in the code, with both branches' tests.

### B261. 2026-12-16, a `[thread]` block of a settings file never applies

- **Found by**: the same audit, S-2, by reading.
- **Where**: `kyubi`'s and `kyubi-matrix`'s settings lookups, unverified
  shell.
- **What goes wrong**: the shell never told the resolver that a lookup
  is for a thread, so what a user wrote under `[thread]`, such as
  private receipts for threads alone, was read, shown in the editor and
  ignored.
- **Since**: the first condition blocks.
- **Would have caught it first**: for each condition the design names, a
  random settings file that uses it and a panel for which it holds,
  judged by the value the shell reads (family
  [I](#checks-the-entries-call-for)). It does not exist.
- **Regression test**: `kyubi-settings`'
  `a_thread_block_decides_for_threads_alone` and `kyubi-matrix`'s
  receipt test in a thread.
- **Fixed by**: this entry's commit.

### B262. 2026-12-16, a vote can drop an earlier answer of the same poll

- **Found by**: the same audit ([P](audits/2026-12-16-core-specs/P.md),
  P-4), by reading.
- **Where**: `kyubi-matrix::account::polls`, unverified shell.
- **What goes wrong**: when an answer's echo or the end of a back-fill
  arrived, it left the notes before the poll's published state held it.
  A second toggle in that gap read neither, and sent a ballot without
  the first answer, which replaces it (D67).
- **Since**: the first multiple-choice polls.
- **Would have caught it first**: every schedule of a vote, an echo and
  a back-fill over one poll (family [C](#checks-the-entries-call-for)),
  judged by the rule that a ballot holds each answer toggled on and not
  off again.
- **Regression test**: `kyubi-matrix`'s
  `an_echo_moves_its_answer_from_the_notes_to_what_is_published`.
- **Fixed by**: this entry's commit: taking a note and publishing what
  it says happen under one lock.

### B263. 2026-12-16, a link to a room's alias opens another room that only claims it

- **Found by**: the same audit ([N](audits/2026-12-16-core-specs/N.md),
  N-3), by reading.
- **Where**: `kyubi-matrix::account::links`, unverified shell.
- **What goes wrong**: a joined room whose `m.room.canonical_alias`
  named an alias, as its main or an alternative one, opened for a link
  to that alias, whoever the alias belongs to. Anyone who can set a
  room's aliases could have links to another room land in theirs.
- **Since**: the first Matrix links.
- **Would have caught it first**: rooms that claim random aliases beside
  a directory that says whose they are, judged by the directory (family
  [I](#checks-the-entries-call-for)). It does not exist.
- **Regression test**: `kyubi-matrix`'s `tests/links.rs`.
- **Fixed by**: this entry's commit: an alias a joined room claims is
  asked of the account's homeserver when the link is followed, and only
  the room it names is held.

### B264. 2026-12-16, removing an account does not warn of lost keys when backup is off

- **Found by**: the same audit ([D](audits/2026-12-16-core-specs/D.md),
  D-2), by reading.
- **Where**: `kyubi-matrix::account::removal`, unverified shell.
- **What goes wrong**: recovery that is set up counted as keys that can
  be had again. With key backup switched off it brings back the
  account's identity and no room key, so the last device's history was
  lost without the warning.
- **Since**: the first account removal.
- **Would have caught it first**: every state of recovery and of backup
  through the SDK, judged by whether a new device can read an old
  message (family [I](#checks-the-entries-call-for)). It does not exist.
- **Regression test**: `kyubi-matrix`'s removal test over each pair of
  states.
- **Fixed by**: this entry's commit.

### B265. 2026-12-16, a sticker or a poll the key pool decrypts disappears

- **Found by**: the same audit ([K](audits/2026-12-16-core-specs/K.md),
  K-4), by reading.
- **Where**: `kyubi-matrix::account::key_pool` and its rows, unverified
  shell.
- **What goes wrong**: a pooled event that is no `m.room.message` had no
  content a row could show, so its row left the timeline: with the pool
  on, less was shown than the "unable to decrypt" row it replaced.
- **Since**: the first key pool.
- **Would have caught it first**: every event type a timeline shows,
  sent encrypted to a room where the pool alone has the key, judged by
  the number of rows with the pool on and off (family
  [I](#checks-the-entries-call-for)). It does not exist.
- **Regression test**: `kyubi-matrix`'s pool tests of a sticker and a
  poll.
- **Fixed by**: this entry's commit: the row shows the event's fallback
  text and says who decrypted it.

### B266. 2026-12-16, turning "require Tor" on leaves accounts connected without it

- **Found by**: an agent reading the code, when the setting was first
  read; recorded in `TODO.md`.
- **Where**: `kyubi-ui` and the account manager of `kyubi-matrix`,
  unverified shell.
- **What goes wrong**: the setting was read when kyubi started. Turned
  on later, it left `direct` and `proxy` accounts syncing over the real
  address, and let another be added, until kyubi was restarted. The
  first fix left four gaps, which the `shell-reviewer` (D90) found
  before it landed: a login already under way went on, a stop waited
  behind the command being carried out, the zoom and other writes
  outside the settings editor did not have the setting read again, and
  the status line claimed a disconnection for accounts that were signed
  out.
- **Since**: the setting's first reading (2026-12-16).
- **Would have caught it first**: the workspace walk with settings
  writes among its steps, judged by "what the UI claims is what is
  running" (family [W](#checks-the-entries-call-for)). Settings writes
  are not among its steps yet.
- **Regression test**: `kyubi-ui`'s `view_tests/require_tor.rs`,
  `kyubi-matrix`'s `restore::requiring_tor_ends_a_login_under_way` and
  `kyubi-e2e`'s
  `outage::a_stop_ends_an_account_in_the_middle_of_a_request`.
- **Fixed by**: this entry's commit (D322).

### B267. 2026-12-16, a thread reply that is no message skips the thread's notification rule

- **Found by**: the same audit ([M](audits/2026-12-16-core-specs/M.md),
  M-4), by reading.
- **Where**: `kyubi-matrix::account::notify`, unverified shell.
- **What goes wrong**: the thread of a flagged event was read from
  `m.room.message` alone. A reply that did not decrypt, a sticker or a
  poll in a thread the user muted notified all the same.
- **Since**: the first thread rules.
- **Would have caught it first**: replies of every type in threads of
  every subscription, judged by the core's thread rule over the relation
  read from the raw event (family [I](#checks-the-entries-call-for)). It
  does not exist.
- **Regression test**: `kyubi-matrix`'s
  `the_thread_of_a_reply_is_read_whatever_its_type` and
  `notify::facts::a_thread_reply_that_does_not_decrypt_is_put_to_the_thread_rules`.
- **Fixed by**: this entry's commit.

### B268. 2026-12-16, a message from an own account that has not started yet notifies

- **Found by**: the same audit, M-3, by reading.
- **Where**: `kyubi-matrix::account::notify`, unverified shell.
- **What goes wrong**: the list of the user's own accounts held those
  whose actors ran. One still starting, or offline on Tor, was missing,
  so what it had sent from another device notified as a stranger's.
- **Since**: the first desktop notifications.
- **Would have caught it first**: random orders in which a profile's
  accounts start and receive each other's messages, judged by the rule
  that no own message notifies (family
  [I](#checks-the-entries-call-for)). It does not exist.
- **Regression test**: `kyubi-matrix`'s notification tests of an own
  account that never started.
- **Fixed by**: this entry's commit: the list is the manager's, of every
  account of the profile.

### B269. 2026-12-16, on Linux a notification's text can hold a link, and a second one stands beside the first

- **Found by**: the same audit, M-1 and M-2, by reading.
- **Where**: `kyubi-ui`'s notifier over GPUI 0.3.0's Linux backend,
  unverified shell.
- **What goes wrong**: two things. A message's text and its sender's
  name went to the notification server as they were, where the
  freedesktop.org specification reads the body as markup: a sender could
  put a link with any label, or an image, into a notification. And when
  a second account received the event of a notification already shown,
  the merged one was posted beside the first, since GPUI gives the
  server no ID to replace.
- **Since**: the first desktop notifications.
- **Would have caught it first**: for the markup, hostile names and
  texts judged at the operating system's border and not only where kyubi
  draws (family [U](#checks-the-entries-call-for)); for the second
  notification, the notifier's own tests against a notification server
  on each OS (family [O](#checks-the-entries-call-for)). Neither exists.
- **Regression test**: `kyubi-matrix`'s `nt26_a_body_reads_as_itself`
  and `nt26_a_link_in_a_body_is_shown_and_not_made`; and `kyubi-ui`'s
  notifier test of a merge.
- **Fixed by**: this entry's commit: the core escapes the body where the
  desktop reads markup (NT-26, D321), and a merge posts nothing where it
  cannot replace.

### B270. 2026-12-22, a media preview setting of a wrong JSON type never reaches kyubi, so media loads

- **Found by**: a test, through matrix-sdk's mock server, of the repair
  of B61.
- **Where**: matrix-sdk-base 0.20.1,
  `response_processors/account_data/{room,global}.rs`: an account-data
  event that ruma does not deserialize is logged and not stored. ruma
  reads `media_previews` and `invite_avatars` as optional text.
- **What goes wrong**: a value that is neither text nor `null`, such as
  `false`, makes the SDK drop the whole event. Kyubi reads the event as
  not there, or as the one it held before, and `on` lets media load,
  where the Matrix specification counts an unrecognised value as `off`.
  B61's repair covers what the store holds: `null`, unknown text and
  failed reads.
- **Since**: the first media rules; B61 described the same input as if
  it reached them.
- **Would have caught it first**: the independent test B61 asks for
  ([I](#checks-the-entries-call-for)), run through the SDK's sync and
  not over parsed values.
- **Regression test**: none yet.
- **Fixed by**: open; `TODO.md` "A malformed media preview setting never
  reaches kyubi".

### B271. 2026-12-22, a layout edit with nothing to do loses what could be redone

- **Found by**: the one-time audit of the core's specifications
  ([L1-17](audits/2026-12-16-core-specs/L1.md)) and, for two of the
  edits, the audit of the repair (D89).
- **Where**: `kyubi-core::layout` (verified): `resize`, `resize_toward`,
  `restore`, `equalize`, `set_dock_visibility`, `collapse`,
  `close_other_tabs`, `close_others`, `link` and `move_panel`.
- **What goes wrong**: a call that leaves the arrangement as it is, such
  as equalizing equal groups, pointing a link at the group it names or
  narrowing a group at its least width, added an undo step that does
  nothing and emptied the redo stack.
- **Since**: the first version of each edit. The specification asked for
  the push, so the proof held the code to it.
- **Would have caught it first**: the audit of a frozen specification
  ([A](#checks-the-entries-call-for)), which came after these were
  proved. A walk of random edits that judges "undo changes something"
  would have found it too.
- **Regression test**: `kyubi-ui`'s `tests/layout/refusals.rs`, the
  cases of calls with nothing to do.
- **Fixed by**: the commit of this entry.

### B272. 2026-12-22, a timeline's first thread covers another conversation, and its place is guessed from the focus

- **Found by**: the one-time audit of the core's specifications
  ([L1-14 and L1-15](audits/2026-12-16-core-specs/L1.md)).
- **Where**: `kyubi-core::layout` (verified): `open` with
  `OpenKind::Thread`; and `kyubi-ui`'s `workspace/threads.rs`
  (unverified), which set the thread place.
- **What goes wrong**: with two conversations side by side, `t` in one
  opened the thread as a tab over the other, where the design puts it
  beside its timeline. The shell then linked the timeline to whichever
  group had the focus, also when the thread was open already elsewhere,
  the timeline was in a dock or the open had been refused, so later
  threads went there. Undoing the open took two steps.
- **Since**: not known; before the first commit of the clone at hand
  (2026-12-20).
- **Would have caught it first**: independent tests of the layout
  ([I](#checks-the-entries-call-for)): random workspaces and thread
  opens, judged by the design's sentence that a thread opens in a new
  group beside its timeline, and that no other group changes. The tests
  that exist checked where a thread lands against LT-16's default
  target, as the specification had it.
- **Regression test**: `tests/layout/thread_places.rs` in `kyubi-ui`;
  the lemmas `lemma_lt30_the_first_thread_*` state the rule.
- **Fixed by**: the core's `open` makes the split and the link in one
  edit ([D330](architecture.md#decision-records)), in the commit that
  proves the thread place; the shell no longer links.

### B273. 2026-12-22, thread tabs that do not replace open a thread twice and fill docks

- **Found by**: the one-time audit of the core's specifications
  ([L1-16](audits/2026-12-16-core-specs/L1.md)).
- **Where**: `kyubi-ui`'s `workspace/threads.rs` (unverified), which
  decided where the thread goes, outside the core (D15).
- **What goes wrong**: with `threads.open_in = "tab"` and
  `threads.tab_replaces` off, `t` on a thread that is open made a second
  panel of it instead of focusing the first, and `t` in a docked
  timeline put the thread in the dock.
- **Since**: not known; before the first commit of the clone at hand
  (2026-12-20).
- **Would have caught it first**: the random walk of the workspace
  ([W](#checks-the-entries-call-for)) with random values of the two
  settings, judging that no two panels show one context after an open
  and that an open adds nothing to a dock. The walk exists but takes
  neither setting.
- **Regression test**: `tests/layout/thread_places.rs` in `kyubi-ui`.
- **Fixed by**: the shell calls the core's `open_thread_tab(.., false)`,
  proved in the commit that proves the thread place
  ([D330](architecture.md#decision-records)).

### B274. 2026-12-23, closing a dock's last panel shows a dock the user has hidden

- **Found by**: the audit (D89) of the frozen specification of what a
  layout edit leaves alone (its entry in
  [verification-ledger.md](verification-ledger.md)).
- **Where**: `kyubi-core::layout` (verified): `close` and every edit
  that closes by its rules, through `focus_after_removal`.
- **What goes wrong**: when the focused dock loses its last panel, focus
  went to the most recent tab group of any region. When that group was
  in a dock hidden since, the dock was shown again: closing the right
  dock could open the left one.
- **Since**: the first version of `close`. The design's sentence said
  "the most recent live group", so the proof held the code to it; the
  design's other rules that choose a group (`focus_move`, a restored
  session) pass over hidden docks.
- **Would have caught it first**: independent tests of the layout
  ([I](#checks-the-entries-call-for)): random workspaces with hidden
  docks and random closes, judged by the rule that only an edit that
  names a dock, or puts something into it, shows it. The tests that
  exist do not judge which docks are shown.
- **Regression test**: `tests/layout/frames.rs` in `kyubi-ui`: a close,
  a removed account and a load. The lemmas
  `lemma_lt23_no_close_shows_a_dock` and
  `lemma_lt4_a_closed_dock_passes_over_a_hidden_one_in_values` state the
  rule.
- **Fixed by**: `close` passes over groups in hidden docks, in the
  commit that proves what a layout edit leaves alone.

### B275. 2026-12-23, merging a group shows another conversation than the one being read

- **Found by**: the same audit, on Q632, which the specifier had raised
  from the one-time audit's [L1-12](audits/2026-12-16-core-specs/L1.md).
- **Where**: `kyubi-core::layout` (verified): `merge` and
  `merge_previous`, `ctrl-w m`.
- **What goes wrong**: `ctrl-w m` in a group puts its tabs into the
  group before it, whose own tab stayed in front. The user then faced a
  conversation they were not looking at, and kyubi sent its read
  receipts, since it had focus.
- **Since**: the first version of `merge`. Neither the design nor the
  contract said which tab is in front.
- **Would have caught it first**: independent tests of the layout
  ([I](#checks-the-entries-call-for)): random workspaces and edits that
  only move panels, judged by the rule that the panel the user was in is
  still the focused one, as long as it is open.
- **Regression test**: `tests/layout/frames.rs` in `kyubi-ui`. The lemma
  `lemma_lt26_a_merge_shows_the_same_panel_in_values` states the rule.
- **Fixed by**: `merge` brings the tab in front along
  ([D331](architecture.md#decision-records)), in the commit that proves
  what a layout edit leaves alone.

### B276. 2026-12-23, the text of a style sheet inside an SVG is shown in a message

- **Found by**: the one-time audit of the core's specifications
  ([RT-8](audits/2026-12-16-core-specs/RT.md)), by reading the parser.
- **Where**: `kyubi-ui::html`, `tag_name`, unverified shell.
- **What goes wrong**: a formatted message with
  `<svg><style>.a{fill:red}</style></svg>hi` reads ".a{fill:red}hi". The
  shell named the element `svg:style`, and the core drops the content of
  `style` and `script` only. Nothing ran and nothing was fetched.
- **Since**: not known; before the first commit of the clone at hand
  (2026-12-20).
- **Would have caught it first**: the fuzzer of formatted bodies
  ([F](#checks-the-entries-call-for)), judging that no text between
  `<style>` and its end is in the output, in any namespace. The corpus
  that has this rule held no SVG with either element.
- **Regression test**: the case "script and style inside SVG and MathML"
  in `html/corpus.rs`.
- **Fixed by**: the shell names the two alike in every namespace, in
  this entry's commit.

### B277. 2026-12-23, a zoomed group and an auto-hide dock leave or take room they should not

- **Found by**: the one-time audit of the core's specifications
  ([L2-4](audits/2026-12-16-core-specs/L2.md)), by reading the shell.
- **Where**: `kyubi-ui::workspace`, `render`, `render_dock` and
  `render_node`, unverified shell.
- **What goes wrong**: three things the core decides were drawn
  otherwise. A group zoomed in a split kept its share, with empty bands
  where the others had been. An auto-hide dock, or one a narrow window
  has no room for, pushed the centre aside while it had the focus, and
  should lie over its edge. A collapsed group kept its whole share
  behind the words "2 tabs", and should be a strip.
- **Since**: the first workspace (M2).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judging after each draw that
  every dock's bounds are what `dock_extents` says and that the groups
  drawn fill the rest. It judged no bounds until this entry's commit,
  and does since (`arranged`).
- **Regression test**: `extents_tests`, five of them.
- **Fixed by**: `render` asks `dock_extents` for each dock, draws a
  zoomed group alone and a collapsed one as a strip, in this entry's
  commit.

### B278. 2026-12-23, back goes to a tab the user did not come from

- **Found by**: the same audit
  ([L1-23](audits/2026-12-16-core-specs/L1.md)), as an effect nothing
  showed yet; since back and forward have keys (D205) it shows.
- **Where**: `kyubi-ui::workspace::select`, `activate_panel`, unverified
  shell.
- **What goes wrong**: from room C, a click on the tab of room A in
  another group whose tab in front is room B goes to A, and back then
  goes to B, which the user never chose, and only after it to C. The
  shell focused the group first, which records its tab in front as gone
  to, and then chose the tab.
- **Since**: the first tabs that could be pressed (M2).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judging that back after any one
  action returns to the panel that had the focus before it.
- **Regression test**:
  `extents_tests::back_after_a_chosen_tab_goes_to_where_one_was`.
- **Fixed by**: the tab is chosen before its group is focused, in this
  entry's commit.

### B279. 2026-12-23, the form for a new account leaves the switcher open

- **Found by**: the workspace walk ([W](#checks-the-entries-call-for)),
  with `SEED=303 WALK_CASES=600`. Three steps after shrinking.
- **Where**: `kyubi-ui::workspace::add_account`, `open_add_form`,
  unverified shell.
- **What goes wrong**: `account_manager::Add`, run while the switcher or
  the palette is open, as the automation endpoint can, gives the keys to
  the form's first field and leaves the overlay open. While one is open
  the workspace gives focus to no panel, so with a new tab over the form
  the keys stay with a field that is not drawn, and typing goes nowhere.
- **Since**: the form for a new account beside the palette (D165).
- **Would have caught it first**: the workspace walk (W), which found
  it.
- **Regression test**:
  `walk_tests::the_form_for_a_new_account_closes_the_switcher`.
- **Fixed by**: the form closes an open palette before it takes the
  keys, in this entry's commit.

### B280. 2026-12-22, after the mute dialog is opened over a menu, no panel has the keys

- **Found by**: the implementer, driving the running app with
  `kyubi-ctl`, before the feature landed.
- **Where**: `kyubi-ui::workspace::quiet` and `context_menu`, unverified
  shell.
- **What goes wrong**: the dialog, opened by its action while a context
  menu was open, took the menu's focus handle as the one to give the
  focus back to. The menu was gone by then, so after the dialog closed
  no panel had the focus, and actions of a panel did nothing until a
  click.
- **Since**: the first draft of the quiet dialog, never on master.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), had it opened every kind of
  overlay over every other, judged by its rule that some panel has the
  keys once no overlay is open. The walk opens no quiet dialog yet.
- **Regression test**: `quiet_tests::the_dialog_gives_way`.
- **Fixed by**: this entry's commit: `leave_overlay` closes an open menu
  or dialog and gives the focus back before another one opens.

### B281. 2026-12-22, an answer about one account opens another's settings

- **Found by**: the `shell-reviewer` (D90), reading the code, before the
  feature landed.
- **Where**: `kyubi-ui::workspace::quiet`, unverified shell.
- **What goes wrong**: the button of "Does this room notify?" opened the
  settings editor by the focused panel's account, which the editor's
  opening knows for a timeline and the navigator alone. Asked from a
  thread or a member list, it opened the window's settings, where a
  change reaches every account. In thread and event panels the question
  itself left out the selected message and answered for the room.
- **Since**: the first draft of the feature, never on master.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with two accounts and every kind
  of panel, judged by "what an action opens belongs to the account of
  the panel it was run in" (D11). It does not judge that.
- **Regression test**: `quiet_tests::accounts_are_quiet_apart` and
  `a_message_is_asked_about_where_it_is_shown`.
- **Fixed by**: this entry's commit: the button opens the settings of
  the account the answer is about, and the question names the timeline
  that shows the message.

### B282. 2026-12-22, a late answer takes the keys, and an ended mute holds again unseen

- **Found by**: the `shell-reviewer` (D90), reading the code, before the
  feature landed.
- **Where**: `kyubi-ui::workspace::quiet`, unverified shell.
- **What goes wrong**: the answer to "Does this notify?" waits behind
  what the account's actor is doing. When it came, its dialog took the
  keys from wherever they were, so an `enter` meant for a message could
  press its first button. Also, with the clock set back after a mute had
  ended, the mute silenced again while no mark showed it; and a removed
  account's mutes stayed in the counts.
- **Since**: the first draft of the feature, never on master.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with an actor that answers after a
  random number of steps, judged by "the focus moves only on a user's
  action", and with a clock that is set back, judged by "what silences a
  room is marked on it". The walk has neither.
- **Regression test**: `quiet_tests::a_late_answer_leaves_the_keys`, the
  end of `a_mute_ends_by_itself` and of `accounts_are_quiet_apart`.
- **Fixed by**: this entry's commit.

### B290. 2026-12-22, a space set read-only still lets its list of rooms be changed

- **Found by**: the `shell-reviewer`, before the change landed.
- **Where**: `kyubi_matrix::account::read_only`, unverified shell.
- **What goes wrong**: the gate read `composer.read_only` for a space as
  for a room. A room's lookup reads the tables of the spaces above it
  and its own `rooms` table, never its `spaces` table, so a value the
  user set on the space counted for the rooms in it and not for the
  space: a room could be added to it and people invited to it, which its
  members see.
- **Since**: 26934319, the first version of the gate (D350), never on
  master.
- **Would have caught it first**: an independent test (family
  [I](#checks-the-entries-call-for)) of each reader of a room-scope
  setting through the real settings store, with the value set at random
  in the profile's, account's, spaces' and room's tables, judged by the
  order of the scopes in [configuration.md](configuration.md). The
  change's own test had a route that answered by room ID, and so could
  not tell the two lookups apart.
- **Regression test**:
  `read_only::a_space_is_asked_about_as_a_space_too` in `kyubi-matrix`
  and `resolve::space_values_take_the_spaces_own_table` in
  `kyubi-settings`.
- **Fixed by**: this entry's commit.

### B300. 2026-12-22, a search panel could show another account's results

- **Found by**: the `shell-reviewer`, before the message search landed.
- **Where**: `kyubi-ui::workspace::search`, unverified shell.
- **What goes wrong**: an account's search was numbered by its panel,
  and results were given to the panel of that number, whatever account
  sent them. A loaded layout numbers its panels afresh, so results of an
  ended search that were still on their way could reach another
  account's search panel, which would show them.
- **Since**: the message search (D360), never on master.
- **Would have caught it first**: an actor whose events come late, in
  any order with the workspace's edits, over two accounts
  ([C](#checks-the-entries-call-for)), judged by "what a panel shows
  came from its own account". It does not exist.
- **Regression test**:
  `view_tests::search::results_of_another_search_are_not_shown`.
- **Fixed by**: this entry's commit: a search's number is never used
  again, and results are taken only from the panel's account.

### B301. 2026-12-22, a late answer takes the focus to a message found

- **Found by**: the `shell-reviewer`, before the message search landed.
- **Where**: `kyubi-ui::workspace::search`, and `open_focused` in
  `focused`, unverified shell.
- **What goes wrong**: opening a message found asks the account where it
  is. When the answer came after the user had gone elsewhere, the focus
  went to the message all the same, and what was being typed with it.
  With the search closed meanwhile, the account asked its homeserver for
  the surroundings of a message no panel showed.
- **Since**: the message search (D360), never on master. `open_focused`
  asked without a panel since event panels were built (D68).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with an account whose answers come
  some steps late, judged by "focus moves only on a user's step". The
  walk's fake account answers at once.
- **Regression test**:
  `view_tests::search::a_late_answer_moves_no_focus`.
- **Fixed by**: this entry's commit. Going to a pinned message and
  following a link to one have the same weakness: `TODO.md`, "Late
  answers that move the focus".

### B302. 2026-12-22, loading older messages for a search was not bounded

- **Found by**: the `shell-reviewer`, before the message search landed.
- **Where**: `kyubi-matrix::account::search`, unverified shell.
- **What goes wrong**: pages that brought only messages the store
  already held counted as read from the store, and so not against the
  ten a request may ask for. matrix-sdk 0.20.1 also asks the homeserver
  for such pages: after a room's timeline was reset, and where every
  message of a page is the account's own. One asking could then page
  through all the known history.
- **Since**: the message search (D360), never on master.
- **Would have caught it first**: random `/messages` answers, repeated
  and overlapping ones among them, to the real library
  ([R](#checks-the-entries-call-for)), judged by a budget of requests
  for each asking. It does not exist.
- **Regression test**:
  `search::a_request_for_older_messages_is_bounded`.
- **Fixed by**: this entry's commit: a page counts unless the store kept
  the same chunks before and after it.

### B303. 2026-12-22, a screen reader is not told which result is selected

- **Found by**: the accessibility contract of another branch, run over
  the search's view tests before either landed.
- **Where**: `kyubi-ui::workspace::search`, unverified shell.
- **What goes wrong**: `j` and `k` move the selection while the focus
  stays on the panel, and the selected row did not claim to be the
  focused one (`aria_active_descendant`), so nothing was spoken.
- **Since**: the message search (D360), never on master.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with a screen reader connected,
  judged by "the selection the keys move is spoken". That rule comes
  with the accessibility contract.
- **Regression test**:
  `view_tests::search::a_slash_searches_the_room_and_the_keys_walk_what_is_found`.
- **Fixed by**: this entry's commit.

### B304. 2026-12-22, the room info's member count is missing for a screen reader

- **Found by**: the same run as B303.
- **Where**: `kyubi-ui::workspace::room_info`, unverified shell.
- **What goes wrong**: the "Members" button and the line that counts the
  members had one element ID and one `accessibility_id`. A release build
  drops the second node, so the count was not read out.
- **Since**: the room info (D362), never on master.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with a screen reader connected:
  GPUI itself panics at a doubled node in a debug build.
- **Regression test**:
  `view_tests::search::a_long_room_info_scrolls_by_key`.
- **Fixed by**: this entry's commit: the lines have IDs of their own.

### B310. 2026-12-22, closing the palette leaves the keys on the panel

- **Found by**: the `shell-reviewer`, reading the quick switcher (D370),
  whose key works in text and closes it again.
- **Where**: `kyubi-ui::workspace`, `close_palette_to_run`, unverified
  shell.
- **What goes wrong**: the palette opened from a composer and closed
  gives the focus to the timeline panel and not to the composer. What is
  typed next runs as bare keys: with a message selected, `l`, `h` and
  `d` react to it.
- **Since**: the first palette; the composers' keys since D101 made it
  matter.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judged by "what opens over the
  window and is dismissed leaves the focus where it was". The walk
  exists; it does not judge that.
- **Regression test**:
  `view_tests::switcher::its_key_closes_it_and_changes_from_the_palette`.
- **Fixed by**: this entry's commit (D370).

### B311. 2026-12-22, the switcher goes to what is no longer there

- **Found by**: the `shell-reviewer`, in the quick switcher (D370)
  before it landed.
- **Where**: `kyubi-ui::workspace::switcher`, `go_to`, unverified shell.
- **What goes wrong**: the list is gathered when it opens. A space of an
  account removed since is still offered; choosing it does not move the
  navigator to that account, and the space's key is then sent to the
  account the navigator shows, where it means another space or none. A
  room left since opens as an empty timeline.
- **Since**: the switcher; never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), whose background events between
  two steps include the removal of an account.
- **Regression test**:
  `view_tests::switcher::a_place_that_is_gone_is_refused`.
- **Fixed by**: this entry's commit (D370).

### B312. 2026-12-22, an `enter` held in the switcher sends the draft it leads to

- **Found by**: the `shell-reviewer`, in the quick switcher (D370)
  before it landed.
- **Where**: `kyubi-ui::workspace::held_keys`, unverified shell.
- **What goes wrong**: repeats were dropped only while the key ran a
  binding that acts once a press, and only with the same modifiers. Held
  `secondary-enter` opens the room, and once the modifier is let go the
  repeats are plain `enter` in its composer: the draft that waited there
  is sent. With `shift` they break lines in it.
- **Since**: the held keys' rule; the switcher is the first list whose
  `enter` ends in a composer.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), were a held key with changing
  modifiers among its steps, judged by "one press sends at most what was
  asked for when it went down".
- **Regression test**:
  `view_tests::switcher::a_held_enter_does_not_send_the_draft_it_leads_to`.
- **Fixed by**: this entry's commit (D370).

### B313. 2026-12-22, the switcher's first frame names none of its keys

- **Found by**: the workspace walk ([W](#checks-the-entries-call-for)),
  once other work was merged that changed where its fixed seed leads;
  three steps after shrinking.
- **Where**: `kyubi-ui::palette`, `render_ways`, unverified shell.
- **What goes wrong**: the keys under the switcher's list are looked up
  where its field was drawn last. The frame before the first had none,
  so the line shows `#` and `@` alone until something draws again.
- **Since**: the switcher; never landed. B66 is the same defect in the
  window bar.
- **Would have caught it first**: the workspace walk (W), which found
  it.
- **Regression test**:
  `walk_tests::the_switcher_names_its_keys_in_the_frame_that_shows_it`.
- **Fixed by**: this entry's commit (D370).

### B314. 2026-12-22, a button under the pointer's first move is not drawn hovered

- **Found by**: the workspace walk ([W](#checks-the-entries-call-for)),
  by its stale-frame check, with seeds 1 and 3 and 200 cases; the same
  on `master` at c5ab9159.
- **Where**: seen in the navigator's space rail, the create-or-join
  button; the cause is not traced.
- **What goes wrong**: a window's first pointer move, to the button's
  left edge, leaves the frame as it was, where a full redraw draws the
  button hovered.
- **Since**: not traced.
- **Would have caught it first**: the workspace walk (W), which found it
  once it ran with more seeds than its fixed one.
- **Regression test**:
  `walk_tests::a_space_rail_tile_shows_the_pointer_as_it_comes`, written
  for
  [B347](#b347-2026-12-22-the-space-rail-does-not-show-what-the-pointer-is-over).
- **Fixed by**: B347's commit: the same missing ID on the tiles of the
  space rail. Seeds 1 and 3 pass at 200 cases since (2026-12-23).

### B315. 2026-12-22, the palette names the keys of a panel that is gone

- **Found by**: the workspace walk ([W](#checks-the-entries-call-for)),
  on the landing's own commit: another feature beside this one changed
  where its fixed seed leads. Five steps after shrinking.
- **Where**: `kyubi-ui::palette`, `render_entry`, unverified shell.
- **What goes wrong**: an entry's key is looked up where the focus was
  before the palette opened, in the frame before. When that panel closes
  behind the open palette, as an action of the automation endpoint can
  do, the rows keep its keys until something draws again.
- **Since**: the palette's keys (D165); the same kind as B66 and B313.
- **Would have caught it first**: the workspace walk (W), which found
  it.
- **Regression test**:
  `walk_tests::the_palette_drops_the_keys_of_a_panel_that_closes_behind_it`.
- **Fixed by**: this entry's commit (D370).

### B320. 2026-12-22, adding a room to a space also changes the room, unasked

- **Found by**: the reading behind Q146 (2026-12-06) and the audit of
  2026-12-16 (RL-2, `docs/audits/2026-12-16-core-specs/RL.md`); recorded
  here when it was fixed.
- **Where**: `kyubi_matrix::account::space_edits`, unverified shell,
  through matrix-sdk-ui 0.20.0's `add_child_to_space` and
  `remove_child_from_space`.
- **What goes wrong**: wherever the account's level in the room allows
  it, an add also writes the room's `m.space.parent`, and a removal
  clears it. The room's members and their servers read there which space
  the room now belongs to. The dialog said nothing of it.
- **Since**: the actor's side of the edits (2026-12-05).
- **Would have caught it first**: random calls of the actor's commands
  against a mock homeserver, judged by "every state event sent is one
  the core's permit names" (family [R](#checks-the-entries-call-for)).
  It does not exist.
- **Regression test**: `kyubi-matrix`'s
  `space_edits::a_home_space_is_written_only_when_asked_for`.
- **Fixed by**: this entry's commit: the actor sends each event itself,
  the parent only where the user ticked the option (D81, D381).

### B321. 2026-12-22, a space's tab lists every space's rooms, or none, while the SDK replaces its lists

- **Found by**: the audit of 2026-12-16 (RL-6); read in the source, not
  seen in the app.
- **Where**: `kyubi_matrix::account::actor`, unverified shell.
- **What goes wrong**: matrix-sdk-ui 0.20.0 replaces the space lists
  with a clear and an append. Where two batches carry them, the filter
  of the browsed tab is set from the empty lists in between.
- **Since**: the navigator's tabs (D38).
- **Would have caught it first**: the library's own sequences of diffs
  cut into batches at random places, judged by "the tab's rooms are
  those of the lists before or after" (family
  [R](#checks-the-entries-call-for)). It does not exist.
- **Regression test**:
  `actor::space_lists::tests::the_tabs_keep_their_lists_while_these_are_replaced`.
- **Fixed by**: this entry's commit: the core's `strip_after` (RL-20)
  says when the lists are whole.

### B322. 2026-12-22, an edit of a space is offered on power levels that were not read

- **Found by**: the audit of 2026-12-16 (RL-8).
- **Where**: `kyubi_matrix::account::space_edits`, unverified shell.
- **What goes wrong**: when a room's power levels cannot be read, the
  account's facts for the edit are built from Matrix's defaults, and an
  edit the homeserver refuses is offered.
- **Since**: the actor's side of the edits (2026-12-05).
- **Would have caught it first**: any fallible call failing at any call
  under the workspace walk (family [W](#checks-the-entries-call-for)),
  judged by "what the UI offers is what the account may do". The walk's
  accounts are fakes, so it does not reach the actor.
- **Regression test**: `space_edits::unread_power_levels_offer_no_edit`.
- **Fixed by**: this entry's commit: levels that cannot be read give no
  level, which asks for the highest (RL-18), and one read serves both.

### B323. 2026-12-22, a removed account stays marked as joined in a space browser

- **Found by**: the audit of 2026-12-16 (RL-5).
- **Where**: `kyubi-ui`'s `workspace/space_edit.rs`, unverified shell.
- **What goes wrong**: the rows of an open space browser go on naming an
  account that was removed from kyubi among those that joined a room.
- **Since**: the rows' marks (2026-12-05).
- **Would have caught it first**: the workspace walk (family
  [W](#checks-the-entries-call-for)), which removes accounts between
  steps, judged by "every account a snapshot names is one the window
  has". That judge does not exist.
- **Regression test**:
  `view_tests::spaces::a_removed_account_is_named_joined_on_no_row`.
- **Fixed by**: this entry's commit.

### B324. 2026-12-22, a thread list that cannot be opened leaves its user waiting

- **Found by**: an agent reading the code (2026-12-16), then the
  `shell-reviewer` (D90) for the second half.
- **Where**: `kyubi_matrix::account::threads` and `kyubi-ui`'s
  `workspace/threads.rs`, unverified shell.
- **What goes wrong**: a thread list asked for in a room the account's
  client does not hold gets no answer, so a move to the next unread
  thread waits until the user leaves the panel. And a list that was
  refused is never asked for again by a later press.
- **Since**: the thread list (2026-12-03).
- **Would have caught it first**: the workspace walk (family
  [W](#checks-the-entries-call-for)) with an account that refuses any
  command, judged by "a press asks an account, changes the snapshot or
  says something". The walk's accounts refuse nothing.
- **Regression test**: `kyubi-matrix`'s
  `threads::an_unknown_rooms_list_fails`, and `kyubi-ui`'s
  `view_tests::threads::a_list_that_fails_at_once_drops_the_waiting_move`
  and `a_press_after_a_refused_list_asks_again`.
- **Fixed by**: this entry's commit.

### B325. 2026-12-22, three slips in the change that fixes B320 to B324, before it landed

- **Found by**: the `shell-reviewer` (D90).
- **Where**: `kyubi-ui`'s `workspace/threads.rs` and `space_edit.rs`,
  and `kyubi_matrix::account::space_edits`, unverified shell.
- **What goes wrong**: a thread list asked for again kept saying that
  its first page had ended, so a move was answered from an empty list.
  An account's answer about a room to add, coming after the user had
  dropped that room, was taken for the next one. And an account's level
  that dropped after the dialog opened was not looked at again before
  the event was sent.
- **Since**: the change itself; none reached master.
- **Would have caught it first**: the workspace walk (family
  [W](#checks-the-entries-call-for)) with answers that arrive any number
  of steps after their question. The walk's accounts answer at once or
  not at all.
- **Regression test**: `kyubi-ui`'s
  `view_tests::threads::a_list_asked_for_again_is_waited_for` and
  `view_tests::spaces::a_late_answer_about_a_room_the_user_dropped_adds_nothing`,
  and `kyubi-matrix`'s
  `space_edits::a_level_that_dropped_since_the_permit_sends_nothing`.
- **Fixed by**: this entry's commit.

### B326. 2026-12-22, a space may be added to itself

- **Found by**: the audit of 2026-12-16 (RL-10), as a doubt; then an
  agent using the app, where a query for a room took the space.
- **Where**: `kyubi-ui`'s `workspace/space_edit.rs`, unverified shell.
- **What goes wrong**: the room picker of `spaces::AddChild` lists the
  space it adds to. Choosing it sends an `m.space.child` event that
  names the space itself, which the SDK leaves out of its graph, so
  nothing seems to happen while every other client reads it.
- **Since**: the picker (2026-12-05).
- **Would have caught it first**: the audit did (family
  [A](#checks-the-entries-call-for)).
- **Regression test**: `kyubi-ui`'s
  `view_tests::spaces::the_offer_names_the_editor_and_the_picker_adds_through_it`,
  whose picker is given the space among the account's rooms.
- **Fixed by**: this entry's commit: the picker leaves the space out.

### B216. 2026-12-22, a message's buttons cover its shield and its time

- **Found by**: the owner, using the app.
- **Where**: `kyubi-ui`'s `workspace/timeline_view.rs`, unverified
  shell.
- **What goes wrong**: the buttons that a message shows under the
  pointer (D206) stood at its right edge, over its notes and its time
  (D138), and took the pointer from them. So the reason of a red shield,
  which only its tooltip gives by mouse, could hardly be read.
- **Since**: the buttons under the pointer (2026-12-22, D206); a
  selected message's before them.
- **Would have caught it first**: the paint order check
  ([Z](#checks-the-entries-call-for)), had it held for these buttons
  too: it lets an overlay stand over anything, and they are marked as
  one.
- **Regression test**: `kyubi-ui`'s
  `mouse_tests::a_messages_buttons_leave_its_marks_alone`.
- **Fixed by**: this entry's commit: the buttons stand before the marks,
  which they neither cover nor take the pointer from.

### B217. 2026-12-23, the window bar's field covers the mark and the buttons

- **Found by**: an agent looking at the running app at small window
  sizes.
- **Where**: `kyubi-ui`'s `workspace/chrome.rs` and
  `workspace/navigator_view.rs`, unverified shell.
- **What goes wrong**: the field in the window bar is laid over the bar,
  centred, and keeps 210 units for its words. In a narrow window, or at
  a high zoom, that is more than the bar's ends leave, so it covered the
  name, the settings button and part of the dock buttons, and took their
  clicks. In a low window the words of an empty room list were drawn
  over the list of what is on screen below them.
- **Since**: 2026-12-20 (22209379), both.
- **Would have caught it first**: the paint order check
  ([Z](#checks-the-entries-call-for)), had the walk drawn a window this
  small and read text as well as quads.
- **Regression test**: `kyubi-ui`'s
  `zoom_tests::the_bars_field_covers_nothing_in_a_narrow_window`; none
  for the list's words.
- **Fixed by**: this entry's commit: where there is no room to centre
  it, the field stands between the ends and the name is left out; the
  list cuts what it has no room for.

### B218. 2026-12-23, the open tab is past the end of its tab bar

- **Found by**: an agent looking at the running app with three tabs in a
  narrow panel.
- **Where**: `kyubi-ui`'s `workspace/chrome.rs`, unverified shell.
- **What goes wrong**: a tab bar with more tabs than it has room for
  scrolls, but only by the wheel. A panel opened or chosen by key, from
  the menu or from a button had its tab out of sight, so the bar showed
  no tab as the open one.
- **Since**: 2026-12-20 (22209379).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judged by "the shown tab of every
  group is drawn within its bar".
- **Regression test**: `kyubi-ui`'s
  `view_tests::navigator::the_shown_tab_is_in_view`.
- **Fixed by**: this entry's commit: the bar follows the shown tab when
  it changes, when a tab comes or goes, and when the width does.

### B219. 2026-12-23, the inbox's selected room cannot be muted

- **Found by**: an agent looking at the running app.
- **Where**: `kyubi-ui`'s `workspace/quiet.rs`, unverified shell.
- **What goes wrong**: muting, taking a mute off and "Why?" take the
  room of the focused panel or the navigator's selected one. In the
  inbox, which came at the same time, and in a room's info and its
  search they said "no room is selected" with a room selected in plain
  sight.
- **Since**: the inbox (D430) and the room info and search (D360, D362),
  2026-12-22.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judged by "an action the palette
  lists for a room acts on the selected row's room in every view that
  selects one".
- **Regression test**: `kyubi-ui`'s
  `view_tests::inbox::the_selected_rows_room_is_muted`.
- **Fixed by**: this entry's commit.

### B460. 2026-12-23, a narrow space browser covers the space's name

- **Found by**: an agent looking at the running app with the browser in
  half of a split.
- **Where**: `kyubi-ui`'s `workspace/space_rows.rs`, unverified shell.
- **What goes wrong**: the account that the space is browsed as kept its
  whole width in the header. In a narrow panel it lay over "Add a room",
  and the space's name had no room at all.
- **Since**: the browser's header (D263, 2026-12-22).
- **Would have caught it first**: the paint order check
  ([Z](#checks-the-entries-call-for)), had the walk drawn this view in a
  narrow panel and read text as well as quads.
- **Regression test**: `kyubi-ui`'s
  `view_tests::spaces::the_account_covers_nothing_in_a_narrow_header`.
- **Fixed by**: this entry's commit: the account is its avatar and its
  ID, which gives way to the name, and its tooltip says it whole.

### B461. 2026-12-23, an identifier cut short shows no ellipsis

- **Found by**: an agent looking at the running app.
- **Where**: `kyubi-ui`'s `workspace/space_rows.rs` and
  `workspace/switcher.rs`, unverified shell.
- **What goes wrong**: GPUI 0.3.0 looks for the place to cut a line in
  the face of the element around the text (`elements/text.rs`,
  `line_wrapper`), and not in that of the part it cuts. An identifier is
  drawn in the monospace face (D123), which is wider, so the line was
  cut too late and ended at the edge in the middle of a letter, as if
  the identifier were whole.
- **Since**: the quick switcher (D370) and the space browser's rows
  (D263), both 2026-12-22.
- **Would have caught it first**: a check of every frame a view test
  draws: no line of text is wider than the element that cuts it.
- **Regression test**: none.
- **Fixed by**: this entry's commit: `navigator_view::id_line` gives the
  element the identifier's face. A line that mixes words and identifiers
  can still be cut late.

### B462. 2026-12-23, room info and the attachment review lose their text in a narrow panel

- **Found by**: an agent looking at the running app in a narrow panel
  and at a high zoom.
- **Where**: `kyubi-ui`'s `workspace/room_info.rs` and
  `workspace/attachment_review.rs`, unverified shell.
- **What goes wrong**: room info kept 200 units for what a line asks and
  gave the answer the rest, which was none. The attachment review kept
  its lines beside the picture, a word to a line and the user ID broken
  inside, so that "Send" was below the panel's edge.
- **Since**: room info (D362) and the attachment review (D290),
  2026-12-22.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) in a narrow panel, judged by "no
  text that a view gives an accessible label is drawn with no width".
- **Regression test**: `kyubi-ui`'s
  `view_tests::attaching::the_lines_go_under_the_picture_in_a_narrow_panel`
  for the review; none for room info.
- **Fixed by**: this entry's commit: the answer and the lines go under
  what they stood beside.

### B463. 2026-12-23, a space browser comes back from a restart as a tab that says "Unavailable view"

- **Found by**: an agent restarting the running app with one open.
- **Where**: `kyubi-ui`'s `workspace/session.rs`, unverified shell.
- **What goes wrong**: the saved layout names the browser's account and
  not its space, so a restore cannot open it. Each start brings back a
  tab that can only be closed.
- **Since**: saved window layouts (D110, 2026-12-19), known then and
  listed in `TODO.md`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with a save and a restore as one
  of its steps, judged by "every panel comes back with the kind it had,
  or is left out by a written rule".
- **Regression test**: `kyubi-ui`'s
  `session_tests::a_space_browser_comes_back`.
- **Fixed by**: this entry's commit: the file names the space, and the
  panel waits for its account and for the spaces feature (D490).

### B464. 2026-12-23, after a restart the navigator forgets the space it browsed

- **Found by**: an agent restarting the running app: in three of four
  starts the navigator showed the rooms outside any space.
- **Where**: `kyubi-ui`'s `workspace/session.rs`, unverified shell.
- **What goes wrong**: the account answers which saved rooms it has
  before it sends its spaces. The saved space was then no tab yet, so
  the restored browsing was given up, and the next save forgot it.
- **Since**: the restored browsing (D118), 2026-12-19. `TODO.md` named
  the order as possible and untested on a live account.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with an account's messages in
  every order they can come in, judged by "a save after a restore names
  the space the file named, while the account still has it".
- **Regression test**: `kyubi-ui`'s
  `session_tests::the_navigators_folds_and_space_come_back`.
- **Fixed by**: this entry's commit: the space waits for the account's
  spaces, and the core's `kept_tab_after` says when they have come.

### B465. 2026-12-23, the shown tab has no X, because the bar cuts it off

- **Found by**: an agent looking at a space browser it had just opened.
- **Where**: `kyubi-ui`'s `scroll.rs` (`Strip`), unverified shell.
- **What goes wrong**: a tab bar brings the shown tab into view when the
  tab opens. The tab grows when its name comes, a moment later, and its
  end, with the X, is then past the bar's.
- **Since**: B218's fix.
- **Would have caught it first**: the same check as B218, with an
  account that answers late.
- **Regression test**: `kyubi-ui`'s
  `view_tests::navigator::the_shown_tab_is_in_view`.
- **Fixed by**: this entry's commit: the bar looks again when a tab has
  another width.

### B466. 2026-12-23, the Manage view cuts choices off, and a heading stands on a note

- **Found by**: an agent looking at the running app with the Manage view
  in half a window.
- **Where**: `kyubi-ui`'s `workspace/manage_view.rs`, unverified shell.
- **What goes wrong**: a long answer to "Who can join" ran past the
  panel's edge, without an ellipsis. "Only admins can change this",
  under a line, was laid out below the line's own height, so the next
  section's heading followed it without a gap.
- **Since**: the Manage view (D470), 2026-12-23.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) in a narrow panel, judged by "no
  text runs past its panel's edge, and no two lines of a list overlap".
- **Regression test**: `kyubi-ui`'s
  `view_tests::moderation::a_narrow_manage_view_shows_its_lines_whole`.
- **Fixed by**: this entry's commit: a choice wraps, and the note stands
  under its row instead of in it.

### B467. 2026-12-23, the completion list cuts names that would fit

- **Found by**: an agent looking at the running app with a timeline in
  half a window.
- **Where**: `kyubi-ui`'s `workspace/timeline_view.rs`, unverified
  shell.
- **What goes wrong**: the list over the composer was as wide as the
  text field, which three buttons narrow, so a user ID was cut to its
  first letters although half the panel beside the list was free.
- **Since**: completion in the composer (D410), 2026-12-23.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with a judgement that no text is
  shortened while its panel has room for it.
- **Regression test**: none: the width is one line of layout.
- **Fixed by**: this entry's commit: the list is as wide as the
  composer, up to its own limit.

### B468. 2026-12-23, "On screen" changes its order when a tab opens

- **Found by**: an agent looking at the running app, whose list of two
  panels turned round when a search opened on the left.
- **Where**: `kyubi-ui`'s `workspace/navigator_view.rs`, unverified
  shell.
- **What goes wrong**: the list was in the order the panels were made
  in, not in the order they stand in on the screen.
- **Since**: the navigator's list of what is on screen.
- **Would have caught it first**: a property test that compares each
  list of panels with the core's `reading_order` after random layout
  edits.
- **Regression test**: `kyubi-ui`'s
  `view_tests::navigator::on_screen_is_in_reading_order`.
- **Fixed by**: this entry's commit: the groups are listed in reading
  order.

### B469. 2026-12-23, a tab cuts its account's user ID without saying so

- **Found by**: an agent looking at the running app with a search of
  every room beside other tabs.
- **Where**: `kyubi-ui`'s `workspace/chrome.rs`, unverified shell.
- **What goes wrong**: the tabs of a search of every room, of an
  account's settings and of its verification ended in the user ID, which
  the tab's greatest width cut off in the middle, without an ellipsis.
  Two accounts with a long common beginning looked the same.
- **Since**: tabs that name an account in words (D92).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judged by "text that is cut ends
  in an ellipsis".
- **Regression test**: `kyubi-ui`'s
  `view_tests::navigator::an_accounts_view_has_its_avatar_on_its_tab`.
- **Fixed by**: this entry's commit: the tab leads with the account's
  avatar and names only the view. The tooltip has the ID.

### B330. 2026-12-22, a recovery key can be lost before anyone saw it

- **Found by**: an agent reading the code, while it built the identity
  reset.
- **Where**: `kyubi-ui::workspace::verification`, unverified shell.
- **What goes wrong**: the user sets up recovery and closes the
  verification panel before the account answers, which takes as long as
  the backup's upload. The new recovery key then arrives for an account
  with no open panel, and the next frame drops it with everything else
  no panel shows. Recovery is on, and nobody ever saw its key. The first
  fix left half of it, which the `shell-reviewer` found before it
  landed: a panel that is a tab behind another counted as having shown
  the key, so closing that tab dropped it.
- **Since**: the panel's first version (2026-12-07).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with an actor that answers late: a
  panel closed between a command and its answer, judged by "what an
  account gives out once is shown before it is dropped". The walk has no
  such late answers.
- **Regression test**:
  `identity_reset_tests::a_recovery_key_that_comes_late_waits_for_its_panel`,
  `a_tab_behind_another_has_not_shown_the_key` and
  `a_waiting_key_outlives_a_panel_opened_behind`.
- **Fixed by**: this entry's commit: the key is kept until a panel on
  screen has shown it; a notice says where it waits, and the navigator's
  banner too.

### B331. 2026-12-22, an account removed during an identity reset counts as having its recovery key

- **Found by**: the `shell-reviewer` (D90), reviewing the identity reset
  before it landed.
- **Where**: `kyubi-matrix`'s `account/actor.rs`, `read_key_loss`,
  unverified shell.
- **What goes wrong**: the reset's last step sets recovery up again, and
  the SDK says `Enabled` before that call returns the new key, or though
  it fails afterwards. "Remove account" then reads that recovery is set
  up and does not warn that the encrypted history is lost, while nobody
  holds the key.
- **Since**: the reset's first version; never landed.
- **Would have caught it first**: random faults at the harness relay
  ([N](#checks-the-entries-call-for)) during a reset, judged by
  "recovery counts as set up only when a key that was given out opens
  it".
- **Regression test**: the T1a test
  `a_reset_that_stops_goes_on_where_it_stopped` reads it at the stopped
  last step.
- **Fixed by**: this entry's commit: while a reset runs, recovery counts
  as not set up.

### B332. 2026-12-22, a panel closed during an identity reset forgets the reset

- **Found by**: the `shell-reviewer` (D90), reviewing the identity reset
  before it landed.
- **Where**: `kyubi-ui::workspace::verification`, unverified shell.
- **What goes wrong**: a panel drawn between the user's confirmation and
  the account's first report marks a reset's end as seen, though none
  was said. With the panel then closed, each later report is dropped by
  the next frame. The panel opened again asks for no password and offers
  no second try, while the account waits for either.
- **Since**: the reset's first version; never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with an actor that answers late,
  as for B330, judged by "a panel opened again says what the account
  said last".
- **Regression test**:
  `identity_reset_tests::a_panel_closed_during_a_reset_shows_it_when_opened_again`.
- **Fixed by**: this entry's commit: an end counts as seen only once
  there is one and a panel on screen has said it, and each new report
  starts over.

### B333. 2026-12-22, an identity reset loses the new identity's private keys

- **Found by**: the T1a test of a whole reset, run six at a time.
- **Where**: matrix-sdk-crypto 0.20.1,
  `IdentityManager::check_private_identity`, reached by `kyubi-matrix`'s
  `account/identity_reset.rs`, unverified shell.
- **What goes wrong**: the server answers a `/keys/query` just before it
  takes the reset's new keys, and the SDK handles that answer just after
  it stored them. It takes the old identity in it for a newer one and
  clears the new private keys. The account then has a new identity that
  no device holds the keys of, and the reset ends as failed. Nothing was
  deleted, and another reset repairs it.
- **Since**: the reset's first version; never landed.
- **Would have caught it first**: an end-to-end test repeated under load
  before its feature is called done, which is how it was found.
- **Regression test**:
  `e2ee::a_reset_gives_a_new_identity_and_deletes_nothing_before_it`,
  under load;
  `e2ee_mock::a_reset_waits_for_the_approval_and_can_be_cancelled`
  checks that sync rests.
- **Fixed by**: this entry's commit narrows it: sync rests while new
  keys are offered, and one key query of the account's own, and at least
  a second, comes first. A task of the SDK's that outlives sync, and an
  encrypted send, can still ask at that moment, and nothing can wait for
  either, so closing it for good takes a change there.

### B334. 2026-12-22, a recovery key made right after a start recovers nothing

- **Found by**: the same runs as B333.
- **Where**: `kyubi-matrix`'s `account/actor.rs`, `enable_recovery`,
  unverified shell, and matrix-sdk 0.20.1's `Recovery::setup`.
- **What goes wrong**: a client that starts makes a key backup by itself
  where the server has none. Setting recovery up in the same second made
  another one, wrote its key to secret storage and gave the recovery key
  out; the client's own backup then replaced it. Recovering with that
  key fails with an inconsistent backup key.
- **Since**: the actor's first recovery command (M2).
- **Would have caught it first**: as for B333, on the existing recovery
  tests, each of which sets recovery up right after a login.
- **Regression test**: as for B333.
- **Fixed by**: this entry's commit: setting recovery up, using a
  recovery key, making a new one and a reset first wait until the
  client's own work at its start has ended.

### B335. 2026-12-22, an account stopped right after its sync started never stops

- **Found by**: the same runs as B333, once a reset stopped sync and
  started it again.
- **Where**: matrix-sdk-ui 0.20.0's `SyncService::stop`, reached by
  `kyubi-matrix`'s `account/actor.rs`, unverified shell.
- **What goes wrong**: the encryption's sync loop subscribes to its stop
  channel only when it is first polled. A stop sent before that is lost,
  and the stop waits for ever. The workaround of 2026-12-12 covered the
  room list's loop and took for granted that the encryption's had run by
  then; a stop 4 ms after a start showed that it had not.
- **Since**: that workaround; before it, the actor's first version.
- **Would have caught it first**: as for B333, on a test that starts and
  stops an account at once.
- **Regression test**: as for B333.
- **Fixed by**: this entry's commit: `AccountSync` never stops the
  service sooner than half a second after it started it. No test shows
  it without load.

### B336. 2026-12-22, a device recovered with the key sometimes still counts as unverified

- **Found by**: the same runs as B333, in about one of thirty.
- **Where**: matrix-sdk-crypto 0.20.1's handling of `/keys/query`
  answers and matrix-sdk 0.20.1's `SecretStore::import_secrets`, reached
  by `kyubi-matrix`'s `account/actor.rs`, `recover`, unverified shell.
- **What goes wrong**: two things, told apart on 2026-12-23. The cause
  of B333 on another path: recovery signs the device and reads it back
  signed, and an answer to an older key query, handled last, puts the
  unsigned device back into the store. Or the signature is not on the
  server at all: a recovery right after the sign-in signed the device
  while its own keys were still being uploaded, and reported success.
  Kyubi shows the device as unverified, and refuses to send encrypted.
  Asking again heals the first and not the second.
- **Since**: the actor's first recovery command (M2).
- **Would have caught it first**: as for B333, on the recovery tests; it
  needs an assertion that the recovered device reads as verified.
- **Regression test**:
  `e2ee::a_device_that_an_old_answer_made_unverified_heals` and
  `e2ee::a_device_whose_signature_was_lost_signs_itself`, which provoke
  the two and fail without the request; and the end of
  `e2ee::a_reset_gives_a_new_identity_and_deletes_nothing_before_it`.
- **Fixed by**: the commit of D393.

### B337. 2026-12-23, a second kyubi on the same data deletes keys of the first

- **Found by**: the shell-reviewer's review of the passphrase fallback,
  before it landed.
- **Where**: `kyubi-matrix`'s `storage/key_file.rs`,
  `PassphraseStore::change`, unverified shell.
- **What goes wrong**: `keys.enc` was read once and each write replaced
  it from memory. A second kyubi, open since before an account was
  added, wrote its old copy at its own next login, tried or done, and
  the account's store key was gone.
- **Since**: the first version of D392's store; never on master.
- **Would have caught it first**: a test, for every store with several
  writers, that two open handles write in turn and at once and nothing
  either wrote is lost.
- **Regression test**:
  `storage::key_file::tests::a_second_kyubi_loses_none_of_the_firsts_keys`.
- **Fixed by**: the commit that brought D392.

### B338. 2026-12-23, an old passphrase window shuts out accounts added meanwhile

- **Found by**: the same review.
- **Where**: `kyubi-matrix`'s `storage/key_file.rs`,
  `PassphraseStore::create_with`, and `kyubi`'s `unlock`, unverified
  shell.
- **What goes wrong**: the core was asked whether a new passphrase may
  be asked for when the window opened, and not again when it was given.
  With the window left open, a keyring started and an account added by
  another kyubi, submitting it made a `keys.enc` that every later start
  used and that opens nothing.
- **Since**: the first version of D392's window; never on master.
- **Would have caught it first**: a check that a core answer about the
  disk is asked again under a lock where the shell acts on it, which a
  test finds by changing the root while the window is open.
- **Regression test**:
  `storage::key_file::tests::no_file_is_made_beside_accounts_of_a_keyring`.
- **Fixed by**: the commit that brought D392.

### B339. 2026-12-23, asking for the own keys again could ask nothing

- **Found by**: the same review, by reading; not reproduced.
- **Where**: `kyubi-matrix`'s `account/actor/own_keys.rs`, unverified
  shell.
- **What goes wrong**: the request was made only if the store had the
  device unsigned, and the core decides by `verification_state`, which
  matrix-sdk 0.20.1 sets some requests after it writes the store
  (`encryption/mod.rs`, `update_state_after_keys_query`). A connection
  lost between the two left the store signed and the state unverified,
  and every request then ended without asking.
- **Since**: the first version of D393's request; never on master.
- **Would have caught it first**: a rule that the step which acts on a
  decision reads the fact the decision was made from, and no other.
- **Regression test**: none: the moment between the two is inside the
  SDK.
- **Fixed by**: the commit that brought D393.

### B340. 2026-12-22, the same announcement twice is spoken once

- **Found by**: an agent reading the source, while feeding failed sends
  to the announcer.
- **Where**: `kyubi-ui::workspace::announcer`, unverified shell.
- **What goes wrong**: the announcer writes "Message not sent" into its
  live region, and a second failed send writes the same words. GPUI
  hands AccessKit an unchanged node, and AccessKit's adapters tell a
  screen reader of a live region only when its name changes
  (accesskit_windows 0.34.0, `adapter.rs`; accesskit_atspi_common
  0.19.1, `node.rs`), so the second failure is silent. Two messages in a
  row from one sender were too, when no other text came between them.
- **Since**: the announcer's first commit (2026-12-05).
- **Would have caught it first**: the accessibility contract
  ([Y](#checks-the-entries-call-for)) judged by "each announcement the
  core makes changes the live region's text".
- **Regression test**:
  `live_region::tests::the_same_words_again_are_a_change`.
- **Fixed by**: this entry's commit.

### B341. 2026-12-22, a screen reader is not told what the arrow keys chose

- **Found by**: the accessibility contract, on its first run over the
  view tests.
- **Where**: `kyubi-ui`, unverified shell: the command palette, the room
  picker, a new tab, the navigator while its filter has the keys, the
  members, the log's records and fields, the accounts, the verification
  flows, the thread list, the rows of a thread and of an event's panel,
  the leave question, the pinned events, a setting's list of values and
  every context menu.
- **What goes wrong**: the focus stays on the list's container, or in
  the text field that steers the list, while the arrow keys move its
  selection. The selected entry did not claim to be the focused one
  (`aria_active_descendant`), as a timeline's, the navigator's and the
  settings' did, so a screen reader said nothing as the selection moved:
  its user could not know which command enter would run.
- **Since**: each view's first commit.
- **Would have caught it first**: the accessibility contract
  ([Y](#checks-the-entries-call-for)), which found it.
- **Regression test**: the contract, held by every view test from now
  on; `contract_tests` checks the rule itself.
- **Fixed by**: this entry's commit.
- **Once more**: the profile switcher (D240), written beside that work,
  had it too. Found on 2026-12-22, before it landed, by holding the
  stage's tests to the contract as well, which they are from now on.

### B342. 2026-12-22, hint mode's labels have no name

- **Found by**: the accessibility contract in the workspace walk, after
  one step.
- **Where**: `kyubi-ui::workspace::hints`, unverified shell.
- **What goes wrong**: each hint is an element of role `Label` with an
  accessible label and no value. AccessKit's adapters name a `Label` by
  its value and not by its label, so a screen reader finds a nameless
  element where the letters to type stand.
- **Since**: hint mode's first commit (2026-12-05).
- **Would have caught it first**: the accessibility contract
  ([Y](#checks-the-entries-call-for)), which found it. The live-window
  contract test (`kyubi-e2e/tests/a11y.rs`) reads GPUI's label and not
  the adapter's name.
- **Regression test**: the contract over the hint tests and the walk.
- **Fixed by**: this entry's commit.

### B343. 2026-12-22, a field of a log record cannot be chosen by a click

- **Found by**: the accessibility contract in the workspace walk, in 300
  walks of another seed than CI's.
- **Where**: `kyubi-ui::workspace::log_view`, unverified shell.
- **What goes wrong**: the fields of the selected record are a list
  whose cursor `l` and `h` move and whose value a copy takes. A field
  said it could be selected and had no Click, so neither the mouse nor a
  screen reader could put the cursor on it.
- **Since**: the detail's first commit.
- **Would have caught it first**: the accessibility contract
  ([Y](#checks-the-entries-call-for)), which found it.
- **Regression test**:
  `view_tests::log_view::a_field_is_selected_by_its_place`, and the
  contract over that test's frames.
- **Fixed by**: this entry's commit, with the action `log::SelectField`.

### B344. 2026-12-22, a failed send is spoken only in a timeline or a thread

- **Found by**: the `verus-auditor`, reading the caller of AN-11, before
  it reached master.
- **Where**: `kyubi-ui::workspace::announcer`, unverified shell.
- **What goes wrong**: the design has a failed send and a lost Tor
  connection spoken for the focused panel's account. The shell gave the
  core a focus only for a timeline and a thread, so with the navigator,
  the settings, the members or any other panel of the account focused,
  neither was said, and nothing said it later.
- **Since**: the announcer's first commit (2026-12-05), which had only
  messages to say; it mattered from the commit that feeds it failed
  sends on, which landed with the fix.
- **Would have caught it first**: a test of the core's caller over every
  panel kind, judged by "the focus the core is given has the account the
  panel names" ([W](#checks-the-entries-call-for), what is running
  agrees with what the UI shows). It does not exist.
- **Regression test**:
  `view_tests::announcements::a_panel_without_a_room_hears_its_accounts_failures`.
- **Fixed by**: this entry's commit.

### B345. 2026-12-22, the pending-keys overlay ignores the chosen theme

- **Wrong**: the overlay that lists what a pending key sequence leads to
  was drawn in the operating system's light or dark theme, whatever
  `appearance.mode` says: with kyubi set to dark on a light system, a
  white sheet opened over a dark window. It read `current_mode`, which
  dates from before the setting existed.
- **Found by**: reading every place that makes the theme's tokens, while
  adding the high-contrast themes.
- **Would have been found by**: a check that no view of the window draws
  a colour that is not of the theme in use
  ([W](#checks-the-entries-call-for), what is running agrees with what
  the UI shows), run with the setting against the system's appearance.
  It does not exist.
- **Regression test**:
  `palette_tests::the_contrast_entry_saves_it_and_draws_in_it`.
- **Fixed by**: this entry's commit. The workspace hands the overlay its
  own tokens, and the palette and the room picker too, which had drawn
  in the default identity colours whatever `appearance.expand_palette`
  says.

### B346. 2026-12-23, the list of pending keys sometimes does not open on Windows

- **Wrong**: after `g`, or any key that begins a longer sequence, the
  overlay that lists what may follow should open after 300 ms. On
  Windows it now and then never did, and the sequence ran out a second
  later. A timer woke the overlay, which then read a second clock to ask
  whether the 300 ms were over. Windows may fire a timer a little early:
  5 of 300 thread-pool timers of 300 ms fired up to 0.23 ms early on the
  CI machine (on-ci run 51222107596, 2026-12-23). The overlay counted
  whole milliseconds, so 299.9 was too early, and nothing asked again.
- **Found by**: `gui-windows` on master (run 51213287486), whose
  accessibility check waited ten seconds for the overlay; the same
  commit had passed before it landed.
- **Would have been found by**: the workspace walk
  ([W](#checks-the-entries-call-for)) with timers that fire a random
  moment before their time by the clock, judged by the overlay being
  open whenever keys have been pending for longer than its delay. The
  test platform's timers are exact, so no view test can see it.
- **Regression test**:
  `palette_tests::the_pending_keys_are_listed_when_the_delay_is_over`
  holds the overlay to the timer alone: under the test platform's clock,
  which the old code did not read, it never opened.
- **Fixed by**: this entry's commit. The timer's end is the delay's end,
  and no clock is read beside it. The announcer's timer reads one too,
  and asks again when it is woken early.

### B347. 2026-12-22, the space rail does not show what the pointer is over

- **Found by**: the workspace walk ([W](#checks-the-entries-call-for))
  with another seed (`SEED=77`, `WALK_CASES=300`), by its stale-frame
  check, once B315 was fixed.
- **Where**: `kyubi-ui::workspace::navigator_view` (`render_space_tab`),
  unverified shell.
- **What goes wrong**: as in B3. The tile inside a tab of the space rail
  has the hover's background and no ID, and GPUI repaints a hover only
  of an element that has one, so a home, direct messages or space tab
  lights up under the pointer only when something else draws.
- **Would have caught it first**: the walk, which did. A pointer of the
  default seed's 24 cases does not rest on the rail.
- **Regression test**:
  `walk_tests::a_space_rail_tile_shows_the_pointer_as_it_comes`.
- **Fixed by**: this entry's commit. The other 32 hovers of the
  interface were read: each is on an element with an ID.

### B348. 2026-12-22, a screen reader cannot press the window's buttons on Windows

- **Found by**: the accessibility contract in the view tests on Windows,
  in the landing's CI run 51183706071.
- **Where**: `kyubi-ui::workspace::window_buttons`, unverified shell.
- **What goes wrong**: on Windows the system carries out a press of
  minimize, maximize and close, by asking which button is under the
  pointer. A screen reader presses a button by name, from no place in
  the window, and the buttons had no Click, so it could name them and
  not press them.
- **Since**: the window bar's own buttons (2026-12-22), and
  gpui-component's before them.
- **Would have caught it first**: the accessibility contract
  ([Y](#checks-the-entries-call-for)), which found it. Linux draws the
  buttons only where the window manager does not, which no view test
  has.
- **Regression test**: the contract, over every view test on Windows.
- **Fixed by**: this entry's commit: a reader's press does what the
  button does on Linux, and gives a maximized window its size back,
  which GPUI's `zoom_window` does not do on Windows.

### B349. 2026-12-23, high contrast draws a picture's options faint while it sends

- **Wrong**: the review of a picture draws its options at half strength
  while the picture is being sent, also in the high-contrast themes,
  which draw nothing fainter than its token
  ([D400](architecture.md#decision-records)). The review and the themes
  were built side by side and landed in one run.
- **Found by**: searching the landing's commit for faint drawing.
- **Would have been found by**: a check of every frame, in a
  high-contrast theme, that no element that holds text is drawn at less
  than full strength ([W](#checks-the-entries-call-for)). In its place a
  test reads the sources: an element's `opacity` takes the theme's word
  (`Tokens::fade`). It is written for what is known, so another way to
  draw faint escapes it.
- **Regression test**: `a11y::tests::a_faded_element_asks_the_theme`.
- **Fixed by**: this entry's commit.

### B99. 2026-12-22, a restored room settings editor is opened a second time instead of focused

- **Found by**: the `shell-reviewer` on the change that adds the editor.
- **Where**: `kyubi-ui`'s `workspace/settings.rs`, `settings_facts`.
- **What goes wrong**: a room's settings are opened while a restored
  editor of the same room still waits for its account. Two context keys
  then stand for one editor, and the lookup took either. After one of
  the two panels closed, opening the settings again could make a new
  panel beside the one that shows them.
- **Since**: the editor of one room's settings (D146). Never on master.
- **Would have caught it first**: the workspace walk over a restored
  session whose accounts answer between any two steps, judged by "an
  open of what a panel shows adds no panel"
  ([W](#checks-the-entries-call-for)).
- **Regression test**:
  `workspace::session_tests::a_rooms_settings_editor_is_restored`.
- **Fixed by**: this entry's commit: the lookup prefers the key a panel
  shows, as the other views' does.

### B175. 2026-12-22, an account's late answer lands in another room's settings editor

- **Found by**: the `shell-reviewer` on the change that adds the editor.
- **Where**: `kyubi-ui`'s `workspace/room_settings.rs`.
- **What goes wrong**: a change to a room's settings is out when another
  layout is loaded, whose panel of the same number is another room's
  editor. The answer was shown there, and let a second change of that
  editor pass while its first was out.
- **Since**: the editor of one room's settings (D146). Never on master.
- **Would have caught it first**: the workspace walk with an account's
  answers arriving between any two steps and layouts loaded among them,
  judged by "what an account answers changes only the panel that asked"
  ([W](#checks-the-entries-call-for)).
- **Regression test**: `workspace::room_settings_tests`'s
  `a_late_answer_reaches_no_other_editor`.
- **Fixed by**: this entry's commit: an answer goes to the editor that
  asked, or nowhere.

### B176. 2026-12-22, a room's settings editor opens on an old report

- **Found by**: the `shell-reviewer` on the change that adds the editor.
- **Where**: `kyubi-ui`'s `workspace/room_settings.rs`, `drop_reports`.
- **What goes wrong**: an editor closed before its account's report
  came. The report was kept, was not made again when settings changed,
  and was shown when the room's editor next opened, until the account
  answered. A checkbox turned over then would have written the opposite
  of the old value.
- **Since**: the editor of one room's settings (D146). Never on master.
- **Would have caught it first**: the workspace walk, judged by "state
  kept for a view goes with its last panel"
  ([W](#checks-the-entries-call-for)), which its check of state by panel
  number does not cover for state kept by room.
- **Regression test**:
  `workspace::room_settings_tests::an_old_report_is_not_shown`.
- **Fixed by**: this entry's commit.

### B177. 2026-12-22, a reset says a room has no settings of its own when an old table still sets some

- **Found by**: the `shell-reviewer` on the change that adds the editor,
  which also found that a refused change closed the field and lost what
  was typed.
- **Where**: `kyubi-ui`'s `workspace/room_settings.rs` and
  `settings_editor.rs`.
- **What goes wrong**: a reset takes the room out of the sealed file. A
  table for it in the account's settings file, written by hand, then
  applies again, and the editor said that nothing was set for the room.
- **Since**: the editor of one room's settings (D146). Never on master.
- **Would have caught it first**: tests of the editor written from
  configuration.md's sentence on old tables
  ([E](#checks-the-entries-call-for)), judged by "what the editor says
  is set agrees with the report's layers".
- **Regression test**: `workspace::room_settings_tests`'s
  `a_reset_tells_of_an_old_table` and
  `a_refused_change_keeps_what_was_typed`.
- **Fixed by**: this entry's commit.

### B190. 2026-12-22, a second click on the profile's chip opens the switcher again

- **Found by**: the view test of the switcher with the mouse
  ([check-ledger.md](check-ledger.md)).
- **Where**: `kyubi-ui`'s `stage.rs`, unverified shell.
- **What goes wrong**: the press of a click on the chip closed the open
  switcher, as a press outside it does, and the click then opened it
  again. The first fix remembered the press in a flag that a press over
  the switcher never cleared, so the third click did nothing.
- **Since**: the profile switcher (D240). Never on master.
- **Would have caught it first**: the workspace walk with the mouse,
  judged by "a button that opens something closes it when pressed again"
  ([W](#checks-the-entries-call-for)); the walk does not cover overlays
  of the stage yet.
- **Regression test**:
  `workspace::stage_tests::the_switcher_with_the_mouse`.
- **Fixed by**: this entry's commit.

### B191. 2026-12-22, an account moved back to a profile it had left empty is not browsed

- **Found by**: an agent looking at the running app.
- **Where**: `kyubi-ui`'s `workspace.rs`, `take_listing`, unverified
  shell.
- **What goes wrong**: a profile whose last account left kept browsing
  that account's empty slot. When an account came to it later, the
  navigator showed no rooms until the account was clicked.
- **Since**: moving an account to another profile (D242). Never on
  master.
- **Would have caught it first**: the workspace walk with accounts that
  come and go, judged by "the navigator browses a live account while
  there is one" ([W](#checks-the-entries-call-for)).
- **Regression test**: `workspace::stage_tests`'s
  `the_navigator_leaves_an_account_that_is_gone`.
- **Fixed by**: this entry's commit.

### B192. 2026-12-22, a moved account runs without its own settings until a restart

- **Found by**: the `shell-reviewer` on the profile switcher (D240 to
  D242).
- **Where**: `kyubi-ui`'s `workspace/staged.rs`, `part_with`, unverified
  shell.
- **What goes wrong**: Moving an account emptied its slot as a removal
  does, which also makes the settings store forget the account's own
  file. The client built in the new profile then took the profile's
  values for `network.direct.ipv4_only`, `encryption.send_to` and
  `encryption.receive_from`, which may be looser: a direct account kept
  to IPv4 could connect over IPv6.
- **Since**: the same change. Never on master.
- **Would have caught it first**: random sequences of moves, removals
  and settings writes, judged by "an account's resolved settings are
  those of its files and its profile, as a fresh start would read them"
  ([W](#checks-the-entries-call-for)). Not built.
- **Regression test**:
  `workspace::stage_tests::a_moving_account_keeps_its_settings_and_leaves_nothing`.
- **Fixed by**: this entry's commit.

### B193. 2026-12-22, an account waiting for its start delay connects after its profile was disconnected

- **Found by**: the `shell-reviewer` on the profile switcher (D240 to
  D242).
- **Where**: `kyubi-matrix`'s `account/manager.rs`, `deactivate`,
  unverified shell.
- **What goes wrong**: With delays within a profile on, an account's
  stop waits for a delay of its own. One that had not started yet was
  asked to stop only after that delay, so its start delay could end
  first, and it connected although its profile had been disconnected.
- **Since**: the same change. Never on master.
- **Would have caught it first**: runs of accounts under random
  activations and disconnects at a homeserver that only counts, judged
  by "no request of a profile's accounts comes after its disconnect
  except from one that was running" ([T](#checks-the-entries-call-for)).
  Not built.
- **Regression test**:
  `restore::a_waiting_account_never_starts_after_a_disconnect_or_a_quit`.
- **Fixed by**: this entry's commit.

### B194. 2026-12-22, a room-list change that arrives while an account moves panics

- **Found by**: the `shell-reviewer` on the profile switcher (D240 to
  D242).
- **Where**: `kyubi-ui`'s `workspace.rs`, `account_event`, unverified
  shell.
- **What goes wrong**: The slot of an account that moves is emptied
  before its actor has ended. A change to its room list that was still
  on its way was applied to the emptied list, and an index past its end
  panics; a notification would still have been shown by the old profile.
- **Since**: the same change. Never on master.
- **Would have caught it first**: the workspace walk with an account
  that moves and events that arrive in between, judged by no panic
  ([W](#checks-the-entries-call-for)). Not built.
- **Regression test**:
  `workspace::stage_tests::a_moving_account_keeps_its_settings_and_leaves_nothing`.
- **Fixed by**: this entry's commit.

### B195. 2026-12-22, an account can start while kyubi quits

- **Found by**: the `shell-reviewer` on the profile switcher (D240 to
  D242).
- **Where**: `kyubi-ui`'s `stage.rs`, `quit` and `moved`, unverified
  shell.
- **What goes wrong**: A quit with several profiles stopped the accounts
  there were when it began. One whose move ended after that, one whose
  profile was listed only then and one that waited for its start delay
  still started, and nobody asked them to stop.
- **Since**: the same change. Never on master.
- **Would have caught it first**: the same runs as for B193 with a quit
  at a random moment ([T](#checks-the-entries-call-for)). Not built.
- **Regression test**:
  `restore::a_waiting_account_never_starts_after_a_disconnect_or_a_quit`
  for the account manager's side; none for the window's, whose tests
  have no account manager.
- **Fixed by**: this entry's commit.

### B196. 2026-12-22, two quick switches open the window to capture over an excluded profile's last frame

- **Found by**: the `shell-reviewer` on the profile switcher (D240 to
  D242).
- **Where**: `kyubi-ui`'s `stage.rs`, `change`, unverified shell.
- **What goes wrong**: A switch away from a profile excluded from screen
  capture keeps the window hidden until the next profile was drawn. A
  second switch before that frame looked only at the profiles it left
  and entered, and opened the window while the first one's frame was
  still on screen. Windows only.
- **Since**: the same change. Never on master.
- **Would have caught it first**: random switches between profiles with
  and without exclusion and frames drawn between some of them, judged by
  "the window is open to capture only when the profile of the last frame
  drawn allows it" ([W](#checks-the-entries-call-for)). Not built.
- **Regression test**:
  `workspace::stage_tests::a_quick_second_switch_keeps_the_window_hidden`.
- **Fixed by**: this entry's commit.

### B197. 2026-12-22, asking again to move or disconnect while something is sent goes wrong

- **Found by**: the `shell-reviewer` on the profile switcher (D240 to
  D242).
- **Where**: `kyubi-ui`'s `stage.rs`, `move_account` and `unload`,
  unverified shell.
- **What goes wrong**: A move to a new profile made the profile before
  it asked whether to stop what was being sent, so asking again was
  refused because the name was taken. And one question was kept for both
  a move and a disconnect, for any length of time, so that the answer to
  one passed for the other.
- **Since**: the same change. Never on master.
- **Would have caught it first**: view tests written from D242's
  sentences by someone who did not write the code
  ([E](#checks-the-entries-call-for)), judged by "a refusal changes
  nothing". Not built.
- **Regression test**:
  `workspace::stage_tests::a_move_asks_while_something_is_sent`.
- **Fixed by**: this entry's commit.

### B198. 2026-12-22, a settings write in one profile clears another profile's notifications

- **Found by**: the `shell-reviewer` on the profile switcher (D240 to
  D242).
- **Where**: `kyubi-ui`'s `workspace/notifier.rs`, unverified shell.
- **What goes wrong**: Every connected profile looks at the settings
  after a write. One that has notifications off cleared the
  application's whole notification history each time, that of the other
  profiles too.
- **Since**: the same change. Never on master.
- **Would have caught it first**: random settings writes over several
  profiles, judged by "a write changes nothing of a profile whose
  resolved settings it leaves as they were"
  ([W](#checks-the-entries-call-for)). Not built.
- **Regression test**: none: the history is the operating system's,
  which the view tests do not have.
- **Fixed by**: this entry's commit.

### B199. 2026-12-22, a window speaks of another profile's accounts

- **Found by**: the `shell-reviewer` on the profile switcher (D240 to
  D242).
- **Where**: `kyubi-ui`'s `workspace/room_settings.rs`, unverified
  shell.
- **What goes wrong**: The notice that an account's room settings could
  not all be read, and the command to discard them, came in every
  connected profile's workspace, also for an account of another profile.
- **Since**: the same change. Never on master.
- **Would have caught it first**: the workspace walk over two profiles,
  judged by "what one profile's account says changes nothing in
  another's workspace" ([W](#checks-the-entries-call-for)). Not built.
- **Regression test**: none of its own; `workspace::room_settings`' test
  of lost settings covers the window's own accounts.

### B178. 2026-12-22, the one scope of a room's settings editor is a tab that nothing can press

- **Found by**: the accessibility contract held over every frame of the
  view tests, which another thread was landing in the same run.
- **Where**: `kyubi-ui`'s `settings_editor/render.rs`, `tabs`.
- **What goes wrong**: the editor of a room or a space changes one
  scope, and drew it as the selected one of a list of tabs. A screen
  reader offered it to be selected, the pointer turned into a hand over
  it, and neither did anything.
- **Since**: the editor of one room's settings (D146). Never on master.
- **Would have caught it first**: the accessibility contract
  ([Y](#checks-the-entries-call-for)), which found it.
- **Regression test**: `workspace::room_settings_tests`, whose every
  frame the contract checks.
- **Fixed by**: this entry's commit: a lone scope is a plain label.

### B350. 2026-12-22, an emoji on Linux is a black outline where another installed font has it

- **Found by**: an agent looking at the emoji picker in the running app,
  in a container with DejaVu Sans and Noto Color Emoji installed.
- **Where**: `kyubi_ui::emoji` against `gpui_renderer_wgpu` 0.3.0's
  `load_family`.
- **What goes wrong**: `load_family` skips a face without a glyph for
  `m`. Noto Color Emoji has none, so the family the text asks for (D133)
  is not found, and the characters go to the first installed face that
  has them. Of the picker's first eighteen emoji eleven were outlines,
  as they are in messages and reactions.
- **Since**: D133 (2026-12-21) on Linux; gpui 0.3.0.
- **Would have caught it first**: the same tests on every system
  ([O](#checks-the-entries-call-for)), judged by "the family a text asks
  for resolves there": it does not on Linux, where that test reads the
  font files and not GPUI's answer.
- **Regression test**: none yet.
- **Fixed by**: open, with the bundled faces on macOS and Linux
  ([TODO.md](../TODO.md)).

### B351. 2026-12-22, a message found while a word is composed throws the word away

- **Found by**: the `shell-reviewer`'s review of D410 to D412.
- **Where**: `kyubi_ui::workspace::drafts`, unverified shell.
- **What goes wrong**: a stored draft answers a message that loads while
  an IME composition is open. The composer was marked to take the whole
  draft when the composition ends, though only the message it answers
  had changed, and then took the half-composed text in place of what was
  composed.
- **Since**: the change under review; it never reached `master`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with compositions among its input,
  judged by "what was typed is in the composer". It has none.
- **Regression test**:
  `drafts::a_found_message_leaves_a_composition_alone`.
- **Fixed by**: this entry's commit.

### B352. 2026-12-22, a reply that waits for the user comes back as a plain message, and a draft can go out twice

- **Found by**: the same review.
- **Where**: `kyubi_ui::workspace::send_as` and `drafts`.
- **What goes wrong**: sending took the reply target out of the
  composer, and the draft, which is the room's since D412, was stored
  and shown elsewhere without it: after a quit behind the question of
  `composer.confirm_send`, or a failed send of a closed panel, the reply
  went out as no reply. Whether a draft was being sent was known to its
  panel only, so another panel of the room could send it again.
- **Since**: the change under review; it never reached `master`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with two panels of one room and
  answers that come late, judged by "a message goes out once, with the
  target its composer showed". It does not judge that.
- **Regression test**:
  `drafts::a_reply_that_waits_for_the_user_stays_a_reply` and
  `drafts::a_draft_is_sent_once`.
- **Fixed by**: this entry's commit.

### B353. 2026-12-22, a mention taken out of an edit still notifies a person whose ID holds a slash

- **Found by**: the same review.
- **Where**: `kyubi_matrix::account::mentions::of_edit`.
- **What goes wrong**: whether the old text showed a mention was looked
  up as the user ID in the HTML, but a link escapes more than that
  looked for, such as the `/` in IDs that bridges make. Such a person
  counted as mentioned without the text showing it, and stayed.
- **Since**: the change under review; it never reached `master`.
- **Would have caught it first**: independent tests
  ([I](#checks-the-entries-call-for)) over every kind of user ID the
  core's parser takes, through the core's own link writer.
- **Regression test**:
  `mentions::an_edit_keeps_the_mentions_its_text_did_not_show`.
- **Fixed by**: this entry's commit.

### B354. 2026-12-22, a caption does not say whom it mentions

- **Found by**: the same review.
- **Where**: `kyubi_matrix::account::attachments::upload`.
- **What goes wrong**: D410 has every message carry `m.mentions`, so
  that other clients do not search its text for their user's name. An
  attachment's caption had none.
- **Since**: the change under review; it never reached `master`.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)), written over every way to send
  text and not the composer's alone.
- **Regression test**:
  `attachments::a_caption_is_the_body_and_a_kept_name_the_filename`.
- **Fixed by**: this entry's commit.

### B355. 2026-12-22, a restored reply to a message of another account's keys fails without asking

- **Found by**: the same review.
- **Where**: `kyubi_ui::workspace::send_as`.
- **What goes wrong**: a reply that a stored draft brings back was not
  confirmed (D46), the actor refuses it, and the panel only said that
  the send failed, each time. Choosing Reply on the message again was
  the way out.
- **Since**: the change under review; it never reached `master`.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): the comment beside the code
  promised the question, and no test asked for it.
- **Regression test**: `drafts::a_kept_reply_to_a_pooled_message_asks`.
- **Fixed by**: this entry's commit.

### B356. 2026-12-22, a quit right after sending brings the sent message back as a draft

- **Found by**: the same review.
- **Where**: `kyubi_ui::workspace::drafts::save_drafts_now`.
- **What goes wrong**: closing the window waited for the writes it
  began, and not for those that were with the account's actor already.
  The removal of a sent draft could be lost, and the message shown as a
  draft after the restart.
- **Since**: the change under review; it never reached `master`.
- **Would have caught it first**: interleavings
  ([C](#checks-the-entries-call-for)) of the window's close with an
  actor that is slow, judged by "what was sent is no draft".
- **Regression test**: `drafts::a_closing_window_stores_its_drafts`.
- **Fixed by**: this entry's commit.

### B357. 2026-12-22, a skin tone beside an emoji the system's font lacks is a coloured square

- **Found by**: looking at the picker in the running app on Linux.
- **Where**: `kyubi_ui::emoji_table::toned`.
- **What goes wrong**: the two thumb signs of Emoji 18 in a skin tone
  came out as a yellow hand from a bundled face and a brown square from
  the system's, over the neighbouring cells. In the same look a toned
  emoji had lost its short code in the menu and in the picker's last
  line.
- **Since**: the change that brought the tones; it never reached
  `master`.
- **Would have caught it first**: the Unicode corpus
  ([V](#checks-the-entries-call-for)) with each toned sequence in the
  system face, judged by one glyph for one emoji.
- **Regression test**:
  `emoji_table::tests::a_tone_goes_on_the_emoji_that_have_it` and
  `completion::a_skin_tone_by_key_and_by_mouse`.
- **Fixed by**: this entry's commit: the characters new in Emoji 17 and
  18 stay plain. A toned one that somebody else sends still comes out so
  where the font lacks it.

### B358. 2026-12-23, a message begun to several rooms while one is edited sends the edited text and empties the edit

- **Found by**: reading, while drafts were fitted to both features.
- **Where**: `kyubi-ui::workspace::broadcast`, unverified shell, never
  in a release: the two features met on `ci/landing`.
- **What goes wrong**: the composer holds the message being edited, and
  the broadcast takes it for a draft. The old message goes to the ticked
  rooms, and the edit stays open with nothing in it.
- **Since**: message edits and messages to several rooms first ran
  together (2026-12-23).
- **Would have caught it first**: the workspace walk with both actions
  in it, judged by "a composer that edits a message is emptied only by
  the edit's end". It does not exist.
- **Regression test**:
  `view_tests::message_edit::an_edit_is_not_broadcast`.
- **Fixed by**: this entry's commit: it is refused until the edit ends.

### B359. 2026-12-23, a narrow panel leaves the composer no room for its text

- **Found by**: CI's `gui-windows` on a landing, at hint mode, which
  labels nothing that has no width; its screen is 1024 pixels wide.
- **Where**: `kyubi-ui`'s `workspace/timeline_view.rs`, unverified
  shell.
- **What goes wrong**: the avatar, the marks and three buttons beside
  the text field keep their width and the field gives way to them. In a
  panel of some 180 pixels, one of four side by side in such a window,
  nothing is left of it: what is typed cannot be seen.
- **Since**: the composer's emoji button (D411), which took the last 35
  pixels; on master since 2026-12-23. No landing waits for
  `gui-windows`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), which resizes the window, judged
  by "a text field that is drawn has room for some letters". It does not
  judge that.
- **Regression test**:
  `view_tests::composer::a_narrow_composer_keeps_its_field`.
- **Fixed by**: this entry's commit: the text field keeps a least width,
  and the buttons go under it where they do not fit beside it. The
  composer's menu holds them too.

### B420. 2026-12-22, a failed move of an account is not marked as a failure

- **Found by**: reading the profile switcher (D240 to D242) beside the
  new status bar (D420).
- **Where**: `kyubi-ui`'s `stage.rs`, unverified shell.
- **What goes wrong**: "The account was not moved" and "Moved, and not
  connected" went to the status line as plain texts. The automation
  endpoint counted neither as a failure, and the status bar would take
  them away after a few seconds, as it does what went well.
- **Since**: the profile switcher. Never on master.
- **Would have caught it first**: the workspace walk with fallible calls
  that fail, judged by "after a call that failed, the line holds a text
  marked as a failure" ([W](#checks-the-entries-call-for)).
- **Regression test**: `workspace::stage_tests`'
  `a_failed_move_is_told_as_a_failure`.
- **Fixed by**: this entry's commit.

### B421. 2026-12-26, the answer to "keys may be lost" is the key that asked

- **Found by**: the shell review before the landing (D90), before anyone
  could run it.
- **Where**: `kyubi-ui`'s `stage/switcher.rs` and `stage/work.rs`,
  unverified shell.
- **What goes wrong**: "Delete profile" warned that an account may lose
  its encrypted history, and the same row or `enter` pressed again
  deleted the profile. A double click or a held key was enough, before
  the warning could be read.
- **Since**: the first build of D243 and D244; never on master.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with one more rule: no key or
  press repeated on the spot confirms a question it opened.
- **Regression test**:
  `profile_work_tests::an_account_that_stays_keeps_the_profile`.
- **Fixed by**: this entry's commit.

### B422. 2026-12-26, whether a profile is built on another is known from the start only

- **Found by**: the shell review before the landing (D90), before anyone
  could run it.
- **Where**: `kyubi-settings`'s `profiles.rs`, unverified shell.
- **What goes wrong**: An `extends` written into a settings file while
  kyubi ran was not seen, so the profile it names could be deleted, and
  the other one lost its base at the next start. One taken out was still
  refused, with advice that did not help.
- **Since**: the first build of D243 and D244; never on master.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with settings files edited between
  any two steps.
- **Regression test**: `what_a_file_says_since_the_start_counts_too` in
  `kyubi-settings`'s `tests/profiles.rs`.
- **Fixed by**: this entry's commit.

### B423. 2026-12-26, a deletion disconnects a profile under a login that runs

- **Found by**: the shell review before the landing (D90), before anyone
  could run it.
- **Where**: `kyubi-ui`'s `stage/work.rs`, unverified shell.
- **What goes wrong**: A login begun while an account was signed out
  outlived the profile, which came back at the next start with that
  account and default settings.
- **Since**: the first build of D243 and D244; never on master.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with logins that end late among
  its background events.
- **Regression test**:
  `profile_work_tests::a_login_that_runs_keeps_the_profile`.
- **Fixed by**: this entry's commit.

### B424. 2026-12-26, a rename that is taken back leaves the label changed behind a link

- **Found by**: the shell review before the landing (D90), before anyone
  could run it.
- **Where**: `kyubi-ui`'s `stage/work.rs`, unverified shell.
- **What goes wrong**: Where the settings folder or file is a link, the
  copy leads to the same file, and the new label was written into it.
  After a registry that could not be written, the profile kept its name
  and lost its label.
- **Since**: the first build of D243 and D244; never on master.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with links in the settings folder
  and a failing registry.
- **Regression test**: none: a test cannot make the registry refuse a
  write and still be read.
- **Fixed by**: this entry's commit.

### B425. 2026-12-26, a deletion finds out only half way that an account cannot be signed out

- **Found by**: the shell review before the landing (D90), before anyone
  could run it.
- **Where**: `kyubi-ui`'s `stage/work.rs`, unverified shell.
- **What goes wrong**: The keys were read when the account's row was
  answered and not when the deletion was asked for, and a question open
  about an account, or a removal in another profile, was not looked at.
  The run then stopped after earlier accounts were gone.
- **Since**: the first build of D243 and D244; never on master.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with facts of the accounts that
  change between any two steps.
- **Regression test**:
  `profile_work_tests::an_account_that_stays_keeps_the_profile` for the
  keys; none for the open question.
- **Fixed by**: this entry's commit.

### B426. 2026-12-26, a settings folder copied but not readable stays behind

- **Found by**: the shell review before the landing (D90), before anyone
  could run it.
- **Where**: `kyubi-settings`'s `profiles.rs`, unverified shell.
- **What goes wrong**: A copy that had its new name and could not be
  read was reported as not made, so nothing took it away. A folder's
  permissions were not copied either.
- **Since**: the first build of D243 and D244; never on master.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with a file system that fails at
  any call.
- **Regression test**:
  `a_copy_is_closed_as_the_folder_is_and_goes_if_it_cannot_be_read` in
  `kyubi-settings`'s `tests/profiles.rs`.
- **Fixed by**: this entry's commit.

### B360. 2026-12-22, a refusal stands in the status bar long after its cause

- **Found by**: the owner, who asked for work on the bar, and an agent
  that used the app and reported what stood in it.
- **Where**: `kyubi-ui::workspace`, unverified shell.
- **What goes wrong**: a message stays until the next action that edits
  something. After `enter` on a filter that matches no room, "Refused:
  no room selected" stands over the panel's name while the filter is
  cleared, rooms are read and time goes by.
- **Since**: the status line's first version.
- **Would have caught it first**: an idle run judged by "what the window
  says is true now": after each action, let an hour pass and compare the
  bar with that of a fresh window over the same state. It does not
  exist.
- **Regression test**:
  `view_tests::status_bar::a_message_leaves_after_its_time_and_a_failure_stays`.
- **Fixed by**: this entry's commit (D420).

### B361. 2026-12-22, the status bar draws the names the code has for an account's state

- **Found by**: an agent reading the code for D420.
- **Where**: `kyubi-ui::workspace::chrome`, unverified shell.
- **What goes wrong**: an account that does not sync is drawn with its
  state's name in the code, such as `soft_logged_out` or
  `waiting_for_tor`, which tells the user neither what is wrong nor what
  to do.
- **Since**: not looked up.
- **Would have caught it first**: a walk through every state of every
  view model, judged by "no drawn text holds an underscore between two
  letters" outside messages, identifiers and code. It does not exist.
- **Regression test**: none of its own; the words are a match over every
  state in `workspace/status_bar.rs`, and
  `view_tests::status_bar::accounts_speak_up_only_with_something_to_say`
  checks when one is drawn.
- **Fixed by**: this entry's commit (D420).

### B210. 2026-12-22, a click on a listed thread does nothing

- **Found by**: an agent looking through the running app with
  `kyubi-ctl` and a mouse.
- **Where**: `kyubi-ui`'s `workspace/threads.rs`, unverified shell.
- **What goes wrong**: an entry of the thread list took the pointer's
  press only to select itself. Nothing on the panel opened the selected
  thread, so without the keyboard no listed thread could be read.
- **Since**: the thread list (2026-12-03).
- **Would have caught it first**: the workspace walk with presses on
  whatever is drawn ([W](#checks-the-entries-call-for)), judged by "what
  `enter` does on a list's selected entry, some press on the entry does
  too". The walk presses, but has no such rule.
- **Regression test**: `kyubi-ui`'s
  `a_click_opens_a_listed_thread_and_its_label_names_no_user_id`.
- **Fixed by**: this entry's commit.

### B211. 2026-12-22, a listed thread's label and snapshot hold a user ID

- **Found by**: an agent reading code, for the redrawn thread list. It
  was known: B81 left it open.
- **Where**: `kyubi-matrix::account::threads` and `kyubi-ui`'s
  `workspace/threads.rs`, unverified shell.
- **What goes wrong**: where whoever started a thread, or answered it
  last, has no display name, the actor sent their user ID as the name.
  The entry's label, which other programs can read, and the snapshot
  then carried it, against D92 and D25.
- **Since**: the thread list (2026-12-03).
- **Would have caught it first**: planted data
  ([L](#checks-the-entries-call-for)): a session whose members have no
  display names, judged by "no label holds a planted identifier". It
  does not exist.
- **Regression test**: the same test as B210's.
- **Fixed by**: this entry's commit.

### B212. 2026-12-22, a thread's root says "0 replies"

- **Found by**: an agent looking through the running app with
  `kyubi-ctl`, after a restart.
- **Where**: matrix-sdk 0.20.1 (upstream), as `kyubi-matrix` uses it.
- **What goes wrong**: the event cache keeps a count of its own for each
  thread and makes it 0 when it first hears of the thread, as when one
  is opened. It counts again only when a synced reply or a reload
  touches the thread, not when the room is read back, and the timeline
  takes that count over all others. So a thread with three replies said
  that it had none, beside a thread list that said three.
- **Since**: upstream behaviour (`event_cache/caches/thread/state.rs`,
  read 2026-12-22).
- **Would have caught it first**: random sequences of library calls
  ([R](#checks-the-entries-call-for)): open a thread, read back, sync
  and restart in any order, judged by "a root's count is no less than
  the replies held". It does not exist.
- **Regression test**: `kyubi-matrix`'s
  `a_root_counts_the_replies_read_back_after_its_thread_was_opened`.
- **Fixed by**: this entry's commit: the actor counts the replies the
  account holds itself and takes the larger number. A thread whose
  replies are not held has no number.

### B213. 2026-12-22, "Unpin" in a message's menu unpins another message

- **Found by**: an agent reading code, for the redrawn pinned list.
- **Where**: `kyubi-ui`'s `workspace/pins.rs`, unverified shell.
- **What goes wrong**: while the pinned list was shown with an entry
  selected, `pins::Unpin` always took that entry. The menu of a message
  in the timeline selects its message and runs the same action, so it
  took the pin off the list's entry and left the message pinned.
- **Since**: the messages' menu (2026-12-22, D161).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with menus opened on whatever is
  drawn, judged by "a menu's entry acts on what the menu is of". The
  walk has no such rule.
- **Regression test**: `kyubi-ui`'s
  `unpin_acts_on_the_message_chosen_last`.
- **Fixed by**: this entry's commit.

### B720. 2026-12-23, a key pressed out of habit changes the setting that a message's link opened

- **Found by**: the `shell-reviewer`, on the links to settings before
  they landed (D710).
- **Where**: `kyubi-ui`'s `settings_editor` and `workspace/settings.rs`,
  unverified shell.
- **What goes wrong**: a link to a web page asks first and `enter`
  answers. A link to a setting asked nothing and selected the setting,
  so `enter` pressed at once switched it, and the second click of a
  double click could land on its control. Whoever wrote the message
  chose which setting that was.
- **Since**: `2ebbee3f`, unlanded.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with links to settings among its
  messages, judged by the settings files: a setting changes only by an
  input made after the frame that showed it had stood for a time a
  person can react in. The walk has neither.
- **Regression test**: `kyubi-ui`'s `view_tests/setting_links.rs`, and
  `tests/core/link_guard.rs` for the rule (component 141).
- **Fixed by**: this entry's commit.

### B721. 2026-12-23, opening a setting from a link drops a question that waits for an answer

- **Found by**: the `shell-reviewer`, in the same review as B720.
- **Where**: `kyubi-ui`'s `workspace/settings.rs`, unverified shell.
- **What goes wrong**: the settings can take the place of the room last
  looked at. A dialog or a question open in that room, such as a poll
  half written, went with it, by a click on somebody else's message.
- **Since**: `2ebbee3f`, unlanded.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judged by "a question or a dialog
  goes only by its answer, its own close, or the panel's close by the
  user". The walk does not judge that.
- **Regression test**: `kyubi-ui`'s
  `setting_links::a_question_is_not_replaced`.
- **Fixed by**: this entry's commit.

### B722. 2026-12-23, the tooltip of one link stays while the pointer is on the next

- **Found by**: an agent moving the pointer between two links of one
  message in the running app, for the screenshots of D710.
- **Where**: `kyubi-ui`'s `rich_rows::render_rich`, unverified shell,
  with GPUI 0.3's `InteractiveText`, which builds a tooltip when the
  pointer comes to rest on a text and keeps it until the pointer leaves
  the text.
- **What goes wrong**: the tooltip shows where a link leads. With two
  links in one paragraph, the address of the first stayed on screen
  while the pointer was on the second, so a sender could put a harmless
  one before the one they wanted clicked. A web link still showed its
  own address in the question that a click asks.
- **Since**: the tooltips of links in a message's text; not looked up.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with several links in a text,
  judged by the tooltip drawn being the one of what is under the
  pointer. The walk has no such messages and does not judge tooltips.
- **Regression test**: `kyubi-ui`'s
  `view_tests::links::a_tooltip_stays_with_its_link`.
- **Fixed by**: this entry's commit: the text is another element for
  each link under the pointer.

### B723. 2026-12-25, a link's tooltip stays on "Loading the message…"

- **Found by**: an agent looking at the real window with a homeserver,
  before the feature landed.
- **Where**: `kyubi-ui`'s `workspace/link_tips.rs`, unverified shell.
- **What goes wrong**: the account answers what a link names, and tells
  of later changes on another channel. A change told before the first
  answer was taken found no link to read again, so the tooltip kept what
  the answer said, "Loading the message…", and the homeserver was not
  asked. It happened at nearly every first look at a message that the
  device does not hold.
- **Since**: the tooltips of D713, not on master.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), with the account's answers held
  back between any two steps: what is drawn agrees with what the account
  says once everything has arrived.
- **Regression test**:
  `view_tests::link_tips::a_change_before_the_first_answer_is_read`.
- **Fixed by**: this entry's commit.

### B724. 2026-12-26, an invitation after the click has the other accounts ask about a stranger

- **Found by**: the `shell-reviewer`, before the landing (D90).
- **Where**: `kyubi-ui`'s `workspace/shared_rooms.rs`, unverified shell.
- **What goes wrong**: the profile's other accounts ask nothing about
  somebody that a link named and the panel's account has not met (D714).
  They did ask once that account learnt of a room it shares with them.
  Who sent the link can bring the made-up person into a room of the
  reader's right after the click, and so learn what the rule hides: that
  a second account, on that person's server, belongs to the reader.
- **Since**: the profile links of D714, not on master.
- **Would have caught it first**: an independent test of the rule
  ([I](#checks-the-entries-call-for)) over random orders of clicks,
  invitations and refreshes: other accounts ask only at an act of the
  user, about somebody who was met when it was done.
- **Regression test**:
  `view_tests::shared_rooms::nobody_else_asks_about_a_stranger`.
- **Fixed by**: this entry's commit.

### B725. 2026-12-26, a message of hundreds of links keeps its card asking

- **Found by**: the `shell-reviewer`, before the landing (D90).
- **Where**: `kyubi-ui`'s `workspace/link_tips.rs`, unverified shell.
- **What goes wrong**: what 256 links name was kept, and all of it
  dropped for the next. The card of a message with more asked for the
  dropped ones at its next frame, dropped others with their answers, and
  so on for as long as it was open. The account did little else.
- **Since**: the tooltips of D713, not on master.
- **Would have caught it first**: rate budgets on what a window asks its
  accounts while nothing happens ([S](#checks-the-entries-call-for)),
  over messages of any size.
- **Regression test**:
  `view_tests::link_tips::a_message_of_many_links_is_looked_at_once`.
- **Fixed by**: this entry's commit.

### B726. 2026-12-26, a link is asked about after the setting forbids it

- **Found by**: the `shell-reviewer`, before the landing (D90).
- **Where**: `kyubi-ui`'s `workspace/link_tips.rs` and `kyubi-matrix`'s
  `account/quotes.rs`, unverified shell.
- **What goes wrong**: whether the homeserver may be asked for what a
  link names was kept with what it names. After the user set
  `privacy.tooltips.look_up` to `never`, the next tooltip of a link
  looked at before could still have a message asked for. After the
  account left the room of the message it could, too.
- **Since**: the tooltips of D713, not on master.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with a change of settings among
  its steps: what a window asks for is what the settings of that moment
  let it.
- **Regression tests**: `view_tests::link_tips`'
  `a_change_of_the_settings_drops_what_links_were_said_to_name` and
  `kyubi-matrix`'s
  `quotes::a_linked_message_of_a_room_left_since_is_not_asked_for`.
- **Fixed by**: this entry's commit.

### B727. 2026-12-26, a tooltip has the backup asked for a key

- **Found by**: the `shell-reviewer`, before the landing (D90).
- **Where**: `kyubi-matrix`'s `account/quotes.rs`, unverified shell.
- **What goes wrong**: a message that a link names was told to the key
  pool as an undecryptable row. Under
  `encryption.backup_download = once-and-per-message` its key was then
  asked of the backup, also where the homeserver may not be asked for
  what the link names. The request names the key's session, and so says
  which message it is about.
- **Since**: the tooltips of D713, not on master.
- **Would have caught it first**: an independent test
  ([I](#checks-the-entries-call-for)) of the sentence that a look asks
  nothing, over messages in every state and every value of the settings
  that let an account ask by itself.
- **Regression test**: `kyubi-matrix`'s
  `quotes::a_look_asks_for_no_key_where_it_may_not`.
- **Fixed by**: this entry's commit.

### B728. 2026-12-26, a tooltip loads a picture under another room's settings

- **Found by**: the `shell-reviewer`, before the landing (D90).
- **Where**: `kyubi-matrix`'s `account/links.rs` and `kyubi-ui`'s
  `workspace/link_tips.rs`, unverified shell.
- **What goes wrong**: a person's name and picture may come from a
  direct chat with them, where the link's room has none. The picture was
  loaded as one of the link's room, so that the settings of the chat,
  which may hold pictures back, did not count.
- **Since**: the tooltips of D713, not on master.
- **Would have caught it first**: a rule over the sources: a picture is
  asked for with the room it was read from. No family fits yet; the lint
  for settings read in too broad a place looks at the setting only.
- **Regression tests**: `kyubi-matrix`'s
  `quotes::a_linked_messages_sender_is_named_from_the_links_room` and
  `view_tests::link_tips::a_link_to_a_person_shows_them`.
- **Fixed by**: this entry's commit.

### B729. 2026-12-26, setting up recovery beside a sync can stop an account's encryption

- **Found by**: a new test that makes a key backup while its account
  syncs, which hung in about one run of eight.
- **Where**: matrix-sdk-crypto 0.20.1, `backups/mod.rs`, `sign_backup`,
  and `machine/mod.rs`, `outgoing_requests`. Kyubi calls the first when
  it sets up recovery (`kyubi-matrix`'s `account/identity_reset.rs`,
  `set_up_recovery`), without a time limit.
- **What goes wrong**: `sign_backup` holds the private identity and
  waits for the store's cache. `outgoing_requests` holds the cache and
  waits for the private identity. Once a third task waits to write to
  the cache, no new reader gets it, and all of them wait for good: the
  backup is never made, and the account uploads no keys until Kyubi
  starts again. The order of the locks is read from the source; that it
  is what happened is inferred from the requests in a run that hung,
  which end before the one that makes the backup.
- **Since**: not looked for in older releases.
- **Would have caught it first**: every schedule of the tasks that share
  the store ([C](#checks-the-entries-call-for)).
- **Regression test**: none.
- **Fixed by**: open: `TODO.md`, "Setting up recovery can wait forever".

### B1136. 2026-12-26, the key in a link's tooltip is blank

- **Found by**: a rule over the sources that a waiting feature adds,
  `a11y::tests::every_icon_has_a_colour`, run on both together.
- **Where**: `kyubi-ui`'s `workspace/link_tips.rs`, unverified shell.
- **What goes wrong**: the icon beside the account whose keys decrypted
  a linked message draws nothing; its words are there. GPUI draws an
  icon only in a colour set on the icon itself.
- **Since**: the tooltips of D713, not on master.
- **Would have caught it first**: that rule. No family fits, since
  nothing is run.
- **Regression test**: the same.
- **Fixed by**: this entry's commit.

### B215. 2026-12-22, a quick click on a link does nothing

- **Found by**: an agent clicking a link in the running app with a
  synthetic pointer, on Linux.
- **Where**: `kyubi-ui`'s `workspace/rich_rows.rs`, unverified shell,
  through GPUI 0.3.0's `InteractiveText::on_click`.
- **What goes wrong**: `InteractiveText` starts to listen for the
  button's release in the frame drawn after the press. A press and a
  release that arrive within one frame, as a tap on a touchpad may,
  opened no link, revealed no spoiler and opened no summary.
- **Since**: links drawn by `InteractiveText` (2026-12-20).
- **Would have caught it first**: library sequences
  ([R](#checks-the-entries-call-for)) of pointer events sent with no
  frame between them, against "a click does the same however quick".
  GPUI's test clicks draw a frame after the press.
- **Regression test**: `kyubi-ui`'s `view_tests/message_text.rs`, the
  click without a frame between press and release.
- **Fixed by**: this entry's commit: the row listens for both itself.

### B370. 2026-12-22, marking a room read hides a message that arrives meanwhile

- **Found by**: the shell review
  ([D90](architecture.md#decision-records)) of the inbox, before it
  landed.
- **Where**: `kyubi-ui`'s `workspace/inbox.rs`, unverified shell.
- **What goes wrong**: when the receipts of a room were out, every
  message held of it was taken out of the inbox, one that arrived during
  the request too, which no receipt covers. In "Mark all read" the
  accounts wait for their turns, so the span was minutes, not seconds.
- **Since**: the inbox; never landed.
- **Would have caught it first**: a property test of the inbox over
  random interleavings of arrivals, receipts, marks and answers, judged
  by "a message leaves only where a receipt covers it". It does not
  exist.
- **Regression test**: `marking_a_room_read_asks_its_own_account` and
  `a_message_that_arrives_before_the_turn_stays_unread`.
- **Fixed by**: this entry's commit (D431).

### B371. 2026-12-22, "Mark all read" lets two accounts send at once

- **Found by**: the shell review
  ([D90](architecture.md#decision-records)) of the inbox, before it
  landed.
- **Where**: `kyubi-ui`'s `workspace/inbox.rs`, unverified shell.
- **What goes wrong**: the gaps lay between the starts of the accounts'
  runs, so an account with many rooms was still sending when the next
  one began, which links the two (D11). A second "Mark all read" could
  start beside the first.
- **Since**: the inbox; never landed.
- **Would have caught it first**: a mock homeserver for each account
  that answers slowly, and a check over every fan-out that no two
  accounts' requests overlap. It does not exist; the view test's
  accounts never answered.
- **Regression test**: `marking_all_read_asks_first_and_takes_turns`.
- **Fixed by**: this entry's commit (D431).

### B372. 2026-12-22, one message dated years ahead hides a room's later ones

- **Found by**: the shell review
  ([D90](architecture.md#decision-records)) of the inbox, before it
  landed.
- **Where**: `kyubi-matrix::account::notify`, unverified shell.
- **What goes wrong**: the inbox compares messages with receipts by the
  time the sender's server gave. Reading a message dated in the future
  set a receipt that no later message was newer than, so all of them
  counted as read until kyubi was restarted.
- **Since**: the inbox; never landed.
- **Would have caught it first**: a fuzzer over the events a server may
  send, their times included, judged by "a new message that notifies is
  listed". It does not exist.
- **Regression test**: `a_date_in_the_future_reads_no_later_message`.
- **Fixed by**: this entry's commit (D430).

### B373. 2026-12-22, a mention is shown under an account it does not mention

- **Found by**: a run of the live app with two accounts in one room.
- **Where**: `kyubi-core::inbox::note_added`, verified: IB-2 itself was
  wrong ([110](verification.md#110-the-inbox)).
- **What goes wrong**: a message two accounts receive was held under the
  one that heard of it first, whatever came later. Where it mentions the
  other one, no mention was shown, and the message left the inbox when
  the first account read the room. Which account hears first differs
  from message to message.
- **Since**: the inbox; never landed.
- **Would have caught it first**: a property test of the inbox over one
  event that arrives at several accounts in every order, judged by "a
  mention of any account is shown as one". It does not exist (owed, row
  "The inbox" of *Property tests in the shell*).
- **Regression test**: `lemma_ib2_in_values` and
  `a_mention_is_listed_under_the_account_it_mentions`.
- **Fixed by**: this entry's commit (D430).

### B374. 2026-12-22, a room marked read keeps its count

- **Found by**: a run of the live app.
- **Where**: `kyubi-matrix::account::mark_read`, unverified shell.
- **What goes wrong**: the room's receipt named the newest event the
  account held. Where that was a reply in a thread, matrix-sdk 0.20.1
  did not find it among the room's events outside threads, and the
  room's count and mentions stayed.
- **Since**: the inbox; never landed.
- **Would have caught it first**: a test of every way to mark something
  read against the mock homeserver that sends the receipt back and looks
  at the count, not only at the request. It exists now for this one.
- **Regression test**: `a_reply_that_is_newest_keeps_no_count`.
- **Fixed by**: this entry's commit (D431).

### B375. 2026-12-22, a mention taken over moves an older one out of the inbox

- **Found by**: the verus-auditor, reading the changed IB-2.
- **Where**: `kyubi-core::inbox::note_added`, verified: the rule again
  ([110](verification.md#110-the-inbox)).
- **What goes wrong**: an account that hears of one event twice, first
  without its text and then as a mention, had it moved to the front of
  its messages, ahead of ones it received later. The inbox counts a
  room's unread messages from the front, so an older unread mention
  could count as read.
- **Since**: the fix of B373; never landed.
- **Would have caught it first**: the property test B373 names, with one
  account that receives the event twice and other messages between.
- **Regression test**: `lemma_ib2_in_values`.
- **Fixed by**: this entry's commit (D430).

### B376. 2026-12-22, of several messages at once only the newest is heard of

- **Found by**: a run of the live app, looking at the inbox.
- **Where**: the room list's subscription, matrix-sdk-ui 0.20.1
  `DEFAULT_LIST_TIMELINE_LIMIT` (1), which kyubi leaves as it is.
- **What goes wrong**: in a room that no panel shows, several messages
  that arrive between two sync answers come as the newest alone. The
  others raise no notification, are not in the inbox, and the room's
  count is short by them. Of three messages sent at once, the one in the
  middle, a mention, was missed in three runs of three.
- **Since**: the first notifications; the inbox shows it.
- **Would have caught it first**: an end-to-end test that sends a burst
  to a room that is not open and counts what is notified of.
- **Regression test**: `kyubi-matrix`, `notify.rs`,
  `what_a_sync_answer_left_out_is_reported_before_the_newest` and the
  tests beside it. The end-to-end test is open ([TODO.md](../TODO.md)).
- **Fixed by**: the account asks for what a cut sync answer left out
  ([D432](architecture.md#decision-records), NT-27 to NT-29).

### B377. 2026-12-23, a link to a message further back goes nowhere

- **Found by**: a run of the live app, opening a message of the inbox
  131 messages back.
- **Where**: `kyubi-matrix::account::links::locate`, unverified shell,
  and `reach` beside it, which never landed without the fix.
- **What goes wrong**: matrix-sdk-ui 0.20.1 can hold more items of a
  live timeline than it has handed to its subscribers, and
  `Timeline::items` returns them all. A message among those was said to
  be loaded, under a row the window did not have. A link to it (D68)
  selected nothing and opened nothing. From the inbox, the room stayed
  at its newest message and was then marked read.
- **Since**: links to messages (D68).
- **Would have caught it first**: a property test of the actor that
  opens timelines over event caches of any length and checks that every
  row key an answer names is among the rows the events have built. It
  does not exist (owed).
- **Regression test**: `kyubi-matrix`, `actor_timelines.rs`,
  `a_message_is_reached_only_once_its_row_is_here`.
- **Fixed by**: this entry's commit (D435): both ask what a subscriber
  sees, and a message that is not found or not shown is said to be so.
  The review of it found two more ways to the same end, never landed: a
  way that ended before its new panel was laid out, which then started
  at its newest message (`a_split_at_an_older_message_starts_there`),
  and one that went on loading after the user had left
  (`going_elsewhere_calls_the_way_to_a_message_off`).

### B378. 2026-12-23, the inbox offers to look further back in a room just read

- **Found by**: a run of the live app that started with the room open.
- **Where**: `kyubi-matrix::account::look`, `Walk::judge`, unverified
  shell.
- **What goes wrong**: a look through a room went on until it had found
  as many messages as the homeserver counted before it began. Where the
  user read the room meanwhile, those were not to be found any more: all
  requests were used up, and "There may be older unread messages" stayed
  under a room with none.
- **Since**: the look for older messages (D434); never landed.
- **Would have caught it first**: a test over a scripted homeserver that
  puts a receipt between any two steps of a look and compares the end
  with a look begun after the receipt. It does not exist (owed).
- **Regression test**: `kyubi-matrix`, `looks.rs`,
  `a_look_ends_once_the_user_reads_the_room`.
- **Fixed by**: this entry's commit (D434): the count is not relied on
  once the account's receipts have moved.

### B379. 2026-12-23, the search for older unread messages passes some over

- **Found by**: the `shell-reviewer` (D90), reading the code; not seen.
- **Where**: `kyubi-matrix::account::look` and `notify`, unverified
  shell.
- **What goes wrong**: five ways to miss a message that waits, or to
  take one for read. A look went on from the oldest event the shared
  event cache had, so it never saw what an open timeline had loaded
  meanwhile. A mention whose key was not here yet was dropped. A look
  that waited its turn counted a message that came since among those the
  homeserver had counted, and ended before the older one. A vote on a
  poll in a thread, and a reaction taken back, read the main timeline. A
  room whose newest event the event cache did not hold yet was judged by
  an older one.
- **Since**: the look for older messages (D434); never landed. The vote
  also read messages that arrive while Kyubi runs; never landed either.
- **Would have caught it first**: the test B378 names, with an open
  timeline, late keys and new messages among the steps, that compares
  what the inbox lists with what is unread in the whole history. It does
  not exist (owed).
- **Regression test**: `kyubi-matrix`, `looks.rs`,
  `what_a_timeline_loaded_meanwhile_is_not_passed_over`,
  `a_look_that_waited_its_turn_is_not_misled` and
  `a_vote_in_a_thread_reads_nothing_outside_it`; `notify.rs`,
  `a_mention_that_waited_is_not_lost_for_want_of_its_key`. The last way
  has none: the mock server's cache does not lag.
- **Fixed by**: this entry's commit (D434).

### B980. 2026-12-26, a topic's link to an own account asks without saying so

- **Found by**: reading, while D950 (topics with links) was merged with
  D821 (a question before one own account reaches another), before D950
  landed.
- **Where**: `kyubi-ui`'s `workspace/link_opener.rs`, `account_of`,
  unverified shell.
- **What goes wrong**: the question looked for its account in panels
  that show messages alone, so in the room info and the Manage view it
  asked about a new chat without the warning that the other side is one
  of the user's own accounts.
- **Since**: the merge itself; it never landed.
- **Would have caught it first**: The workspace walk, with links to own
  accounts in every view that draws formatted text: each asks as a
  message does. ([W](#checks-the-entries-call-for)); the family's check
  is not built.
- **Regression test**: `a_topics_link_names_an_own_account`.
- **Fixed by**: this entry's commit: the account is the panel's,
  whatever the panel shows.

### B380. 2026-12-22, a stopped account's profile request goes on

- **Found by**: the `shell-reviewer` (D90), reading the code; not seen.
- **Where**: `kyubi-matrix::account::person`, `Follower`, unverified
  shell.
- **What goes wrong**: the requests of a person view ran in tasks of
  their own, which the follower's end only told to end. `People::stop`
  waited for the follower alone, so it could return while a request
  still held the account's client, and the store stayed open behind an
  account that said it had stopped.
- **Since**: the person view (D440); never landed.
- **Would have caught it first**: interleavings
  ([C](#checks-the-entries-call-for)) of an account's commands and its
  requests, judged by "once stopped, nothing holds the client". It does
  not exist.
- **Regression test**: `person::a_stopped_account_has_no_request_left`
  in `kyubi-matrix`.
- **Fixed by**: this entry's commit: the follower runs the requests
  itself, and they end with it.

### B381. 2026-12-22, a banner held back cannot be loaded

- **Found by**: the `shell-reviewer` (D90), reading the code.
- **Where**: `kyubi-ui::workspace::person`, `person_banner` and
  `view_person_picture`, unverified shell.
- **What goes wrong**: a banner that the settings hold back or that did
  not load is not drawn at all, and `v` loads it only beside a picture
  that waits too. With a picture that is shown, or none, nothing loads
  it, by mouse or by key.
- **Since**: the person view (D440); never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), by "what is drawn agrees with
  each panel's `Snapshot`", which says `held`. It judges no picture's
  state yet, and its accounts answer no picture with "held".
- **Regression test**:
  `view_tests::person::a_banner_held_back_is_loaded_by_click_and_by_key`.
- **Fixed by**: this entry's commit: a button where the banner would be,
  and `person::LoadBanner`.

### B382. 2026-12-22, opening somebody does not ask while they are being read

- **Found by**: the `shell-reviewer` (D90), reading the code.
- **Where**: `kyubi-ui::workspace::person`, `open_person`, unverified
  shell.
- **What goes wrong**: a person view that came back with its window asks
  the homeserver nothing, and one the user opens does. When the user
  opened the same person before the account had read them from its
  store, or after it had not known them, nothing was asked, and the view
  stayed without a profile until a refresh.
- **Since**: the person view (D440); never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), which lets an account answer
  between any two steps, judged by a rule it does not have: the same
  user actions ask an account for the same things whenever its answers
  arrive.
- **Regression test**:
  `session_tests::a_restored_person_view_asks_the_server_nothing` and
  `view_tests::person::opening_somebody_again_asks_what_was_not_asked`.
- **Fixed by**: this entry's commit.

### B383. 2026-12-23, a profile's requests wait for a read of the store

- **Found by**: the `shell-reviewer` (D90), reading the code.
- **Where**: `kyubi-matrix`'s `account/person.rs`, the follower and the
  looker, unverified shell.
- **What goes wrong**: a request was put among those the task waits for
  and went out only when the task waited again, after it had read what
  the store has of every joined room. With a slow disk or many rooms the
  first account's requests left seconds late, at the turn of the next
  account, so two accounts asked about one person at about the same
  time.
- **Since**: 72c035bf; that two accounts asked, only with D442.
- **Would have caught it first**: account timing
  ([T](#checks-the-entries-call-for)): two accounts, one action, a store
  read of random length, judged by the instants their requests leave.
- **Regression test**:
  `account::person::tests::a_request_does_not_wait_for_the_store`.
- **Fixed by**: this entry's commit.

### B384. 2026-12-23, drawing shared rooms has several accounts ask for pictures

- **Found by**: the `shell-reviewer` (D90), reading the code.
- **Where**: `kyubi-ui`'s `workspace/shared_rooms.rs`, unverified shell.
- **What goes wrong**: a room only another account is in was drawn with
  that account's picture of it, which has it asked for. A profile view
  that came back with its window, or an account that joined the profile,
  so had several accounts ask their homeservers within a second, for
  nothing the user did.
- **Since**: D442's view; never landed.
- **Would have caught it first**: account timing
  ([T](#checks-the-entries-call-for)), over every request and not only
  the ones the view means to make.
- **Regression test**:
  `view_tests::shared_rooms::drawing_the_rooms_has_no_other_account_ask`.
- **Fixed by**: this entry's commit.

### B385. 2026-12-23, a refresh loses the names of devices asked for before

- **Found by**: the `shell-reviewer` (D90), reading the code.
- **Where**: `kyubi-ui`'s `workspace/shared_rooms.rs`,
  `others_take_turns`, unverified shell.
- **What goes wrong**: when the user asked for the devices and then
  refreshed the view before they came, nobody was asked what the devices
  are called.
- **Since**: D442's view; never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), which lets an account answer
  between any two steps, by the rule B382 asks for.
- **Regression test**:
  `view_tests::shared_rooms::names_are_asked_for_when_the_devices_have_come`.
- **Fixed by**: this entry's commit.

### B390. 2026-12-22, the activity dot and the open lock stand on two lines

- **Found by**: the owner using the app.
- **Where**: `kyubi-ui`'s `workspace/navigator_view.rs`, unverified
  shell.
- **What goes wrong**: the marks at the end of the navigator's rows have
  their right edges on one line and not their middles, so the dot of one
  row (7 px wide) stands 2 px to the right of the open lock (11 px) of
  another, and a count's middle further to the left.
- **Since**: the lock's first drawing.
- **Would have caught it first**: a geometry check
  ([G](#checks-the-entries-call-for)) over rows of random states: marks
  that hold the same place in the rows of one list have their middles on
  one line. It exists for the texts of a row only.
- **Regression test**:
  `view_tests::identity::the_marks_at_the_end_of_the_rows_line_up`.
- **Fixed by**: this entry's commit (D451).

### B391. 2026-12-22, a new room order lets an answer go to an invitation that moved in

- **Found by**: the `shell-reviewer`, before the space orders of D450
  landed; the same slip in the older code was seen while fixing it.
- **Where**: `kyubi-ui`'s `workspace/nav_style.rs`, unverified shell.
- **What goes wrong**: when another entry has moved under the
  navigator's selection, the next answer to an invitation is refused
  once. A change of the order selected the entry again as if the user
  had chosen it, which cleared that note, so accepting or declining
  could answer an invitation the user never selected. The order button
  did so since D175; with D450 a report from the account would have done
  it with no action of the user's.
- **Since**: the order button (D175).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with invitations and spaces among
  its fixture rooms, judged by "an answer to an invitation goes to the
  entry the user last selected". The walk exists; its fixture has no
  invitation, and it does not judge that.
- **Regression test**:
  `view_tests::space_order::an_order_that_arrives_chooses_no_entry`.
- **Fixed by**: this entry's commit.

### B392. 2026-12-22, taking away a room setting that is not sealed says it was done

- **Found by**: the `shell-reviewer`, before the way back of D450
  landed.
- **Where**: `kyubi-settings`' `rooms.rs`, unverified shell.
- **What goes wrong**: a value in a plain `rooms` or `spaces` table of
  the account's settings file, from before the values were sealed, is
  not in the sealed text. Taking it away changed nothing and was
  answered as done, and the value went on applying.
- **Since**: the sealed room settings (D146).
- **Would have caught it first**: a round trip over random plain and
  sealed tables and edits ([F](#checks-the-entries-call-for)): after an
  edit that is answered as done, the section holds what was asked for,
  or no value after a removal. It does not exist.
- **Regression test**: `kyubi-settings`' `rooms.rs`,
  `a_space_s_own_order_is_not_the_one_it_takes`.
- **Fixed by**: this entry's commit: such a removal is refused, with
  where the value is.

### B393. 2026-12-23, an invitation in a room's history reads as a join

- **Found by**: the `verus-auditor`, reading the shell around RO-9
  before the senders of D452 landed.
- **Where**: `kyubi-matrix`'s `account/latest.rs`, unverified shell.
- **What goes wrong**: matrix-sdk also takes an invitation of the
  account itself, as when its request to join is accepted, for a room's
  latest message. The navigator's line called every membership event of
  the account a join. With D452's names it would have said that the
  inviter joined.
- **Since**: the preview rows (D175).
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)) over each kind of event the SDK's
  filter lets through. There was none for a membership event.
- **Regression test**: `kyubi-matrix`'s `account/latest.rs`,
  `a_member_event_is_told_of_whom_it_is_about`.
- **Fixed by**: this entry's commit: such an event is an invitation,
  which names nobody.

### B394. 2026-12-25, the settings take the navigator to the room beside them

- **Found by**: `the_navigator_goes_to_the_room_that_is_opened`, a new
  view test, before the change landed.
- **Where**: `kyubi-ui::workspace::navigator`, unverified shell.
- **What goes wrong**: with `navigator.follow_open_room` on and two
  rooms side by side, opening the settings in one group shows the other
  group's room in the navigator, and closing them goes back. The shell
  passed the room last looked at as the open one while a view without a
  room had the focus.
- **Since**: never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with the setting on, judged by
  "the navigator moves by itself only to the focused panel's room".
- **Regression test**: the test that found it.
- **Fixed by**: this entry's commit.

### B395. 2026-12-26, a gap stands behind a sender's name that is cut

- **Found by**: the owner, in the navigator's preview rows on Windows.
- **Where**: `kyubi-ui::workspace::nav_style`, unverified shell; the
  inbox draws the same line.
- **What goes wrong**: where the sender's name is cut with an ellipsis,
  the message begins up to a few letters later. A flex row gives a cut
  name all the width it may take, two fifths of the line, and the cut
  name is narrower. An emoji of several characters makes it worse, since
  GPUI counts each of them as wide as an emoji when it cuts.
- **Since**: 5dcae9139 (D452).
- **Would have caught it first**: rows of random names
  ([G](#checks-the-entries-call-for)), judged by "a text begins where
  the one before it ends".
- **Regression test**:
  `a_long_sender_leaves_the_message_the_larger_part`.
- **Fixed by**: this entry's commit: the line lays the name out first
  and begins the message where its last glyph ends (`sender_line.rs`).

### B396. 2026-12-26, a message in a space itself is not to be found

- **Found by**: the owner, who saw that Kyubi seemed unable to show what
  is written in a space, and the code read for it.
- **Where**: `kyubi-ui::workspace::navigator`, `space_mark`, and
  `labels::row_badge`, unverified shell.
- **What goes wrong**: an unread message in a space itself marks neither
  the space's tab nor its row, though the taskbar and the notifications
  count it, and no action of the navigator opens it.
- **Since**: M3's navigator (D38).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judged by "every room with
  something unread marks something on screen, and a press from there
  reaches it".
- **Regression test**: `a_spaces_own_messages_count_in_its_marks`,
  `keys_open_a_spaces_messages` and `clicks_open_a_spaces_messages`.
- **Fixed by**: this entry's commit (D454).

### B400. 2026-12-23, the menu offers flags for a flag given twice

- **Found by**: the property test of the command language, against a
  reader written from the design (`command_rules_tests`).
- **Where**: `kyubi-core::command::place_at`, verified (CL-13).
- **What goes wrong**: at the end of `/ban -ra -rb`, where `-r` takes
  one value and already has it, the place is still a flag being typed,
  and the menu offers the flags not given. The design has nothing
  complete behind a mistake, as the core answers for `-ra -r=b`. Running
  the command refuses it either way.
- **Since**: the frozen spec of component 114 (2026-12-22): the clause
  for a letter with its value in the same word does not ask whether the
  flag was given.
- **Would have caught it first**: this test, had it run on the stubs'
  specification before the proof.
- **Regression test**: `command_rules_tests` takes either answer until
  the fix.
- **Fixed by**: nothing yet; an open item in [TODO.md](../TODO.md).

### B401. 2026-12-23, a late question takes the keys while the user writes

- **Found by**: the independent review of the slash commands before
  their landing (D90).
- **Where**: `kyubi-ui::workspace::people_commands`, `room_commands` and
  `acting`, unverified shell.
- **What goes wrong**: `/ban`, `/msg` and `/join` ask the account first.
  Their question, or the room they opened, came with the answer and took
  the keys wherever the panel was still focused, so a `y` in the next
  message banned somebody, and an `enter` started a chat.
- **Since**: this branch.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) over a fake account that holds
  answers back, judged by "a key goes where the frame before showed the
  caret, unless the user moved it". It does not exist.
- **Regression test**: `a_late_question_leaves_the_keys`.
- **Fixed by**: this entry's commit.

### B402. 2026-12-23, two questions in one panel

- **Found by**: the same review.
- **Where**: the same.
- **What goes wrong**: `/leave` could open its question over the one of
  `/ban` and the other way round. Only one of them is drawn, and `y`
  answers that one, while the other waits unseen and takes the next.
- **Since**: this branch.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judged by "a question that takes
  keys is drawn"; its rule covers what is drawn, not what waits. The
  commands are not among its steps.
- **Regression test**: `one_question_waits_at_a_time`.
- **Fixed by**: this entry's commit.

### B403. 2026-12-23, a command behind a space goes to several rooms as text

- **Found by**: the same review.
- **Where**: `kyubi-ui::workspace::broadcast`, unverified shell.
- **What goes wrong**: `/leave #room` behind a space is refused as a
  message, but opening the picker with it in the composer sent it to
  every room that was ticked. The check stood in the composer's send
  alone.
- **Since**: this branch.
- **Would have caught it first**: an independent test
  ([I](#checks-the-entries-call-for)) that feeds one set of drafts to
  every way a draft leaves the composer, judged by D460's "a command is
  never sent as text". It does not exist.
- **Regression test**: `a_command_behind_a_space_is_not_broadcast`.
- **Fixed by**: this entry's commit.

### B404. 2026-12-23, a flag behind a room's new topic becomes part of it

- **Found by**: the same review.
- **Where**: the tables of `/topic` and `/roomname` in
  `kyubi-ui::workspace::command_table`, unverified data for a verified
  reader.
- **What goes wrong**: `/topic Tools --in #garden:example.org` gave this
  room the topic `Tools --in #garden:example.org`, at once and for
  everybody to see. The table read the text as a message, whose dashes
  are its own.
- **Since**: this branch.
- **Would have caught it first**: the property test of the command
  language over the tables that exist
  ([I](#checks-the-entries-call-for)), judged by "a flag's name behind
  the text is refused by every command that acts on rooms or people". It
  draws tables of its own.
- **Regression test**: `a_flag_behind_a_topic_is_refused`.
- **Fixed by**: this entry's commit.

### B405. 2026-12-23, the draft of a command that failed is gone

- **Found by**: the same review.
- **Where**: `kyubi-ui::workspace::room_commands` and `people_commands`,
  unverified shell.
- **What goes wrong**: `/join` and `/msg` left the composer before their
  answer, so a message written behind `/msg` was lost where the chat was
  declined, could not be started, or the panel had moved on. A command
  about people was lost where another was still under way.
- **Since**: this branch.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): the design says that a command
  that could not be carried out stays, and only refusals before the
  first request were tested.
- **Regression test**: `a_command_that_fails_stays_in_the_composer`.
- **Fixed by**: this entry's commit.

### B406. 2026-12-23, the end of a run takes the keys from the palette

- **Found by**: the same review.
- **Where**: the same.
- **What goes wrong**: when the last room of a run was left or joined,
  the composer took the focus from whatever had it: the palette, a menu,
  or another profile's workspace in the same window.
- **Since**: this branch.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) over a fake account that holds
  answers back; its rule "the focused element is drawn and takes keys"
  is broken here. The commands are not among its steps.
- **Regression test**: `the_end_of_a_run_leaves_the_palette_open`.
- **Fixed by**: this entry's commit.

### B407. 2026-12-23, a mistyped address in the status line and the snapshot

- **Found by**: the same review.
- **Where**: `kyubi-ui::workspace::slash`, unverified shell.
- **What goes wrong**: a name no command has was repeated as typed, so
  `/@carol:example.org` put a user ID in a label and in the snapshot
  (D92).
- **Since**: this branch.
- **Would have caught it first**: planted data
  ([L](#checks-the-entries-call-for)) in what is typed, not only in what
  a server sends. It does not exist.
- **Regression test**: `a_name_that_may_be_an_address_is_not_repeated`.
- **Fixed by**: this entry's commit.

### B408. 2026-12-23, leaving several rooms stops at the one it was typed in

- **Found by**: the same review.
- **Where**: `kyubi-ui::workspace::room_commands`, unverified shell.
- **What goes wrong**: `/leave` of this room and others closed this
  room's panel, and the question with it, which stopped the rest. The
  status bar called that done.
- **Since**: this branch.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with commands among its steps,
  judged by "what was agreed to is done or named as not done".
- **Regression test**: `the_room_of_the_question_is_left_last`.
- **Fixed by**: this entry's commit.

### B409. 2026-12-23, `tab` offers nothing behind `/dm`

- **Found by**: the same review.
- **Where**: `kyubi-ui::workspace::completion`, unverified shell.
- **What goes wrong**: whether the caret is still in the command's name
  was told by the length of its main name, so behind a shorter other
  name, such as `/dm` for `/msg`, `tab` offered nobody.
- **Since**: this branch.
- **Would have caught it first**: the property test of completion
  ([I](#checks-the-entries-call-for)) over the other names of the
  commands as well.
- **Regression test**: `a_command_completes_and_explains_itself`.
- **Fixed by**: this entry's commit.

### B410. 2026-12-23, a member list keeps people who were just removed

- **Found by**: looking at the app against the local homeserver: four
  people were removed from a space at once, the server had done all
  four, and the open list still showed two of them.
- **Where**: `kyubi_matrix::account::members`, unverified shell.
- **What goes wrong**: an open list is read again from the SDK's store
  when the sync brings a change of a member. Sliding sync sends a room
  that no panel has open one event at a time, and members only as their
  events come, so of several changes between two answers some never
  arrive. The SDK (matrix-sdk 0.20.1) does not count the members as
  missing then, so not even `members::Refresh` asked the server.
- **Since**: the members view that follows its room. One change at a
  time, as another client makes them, hardly ever shows it.
- **Would have caught it first**: a comparison of what a view shows with
  what the server holds after a burst of changes
  ([W](#checks-the-entries-call-for), what is running agrees with what
  the UI shows), over the end-to-end harness. It does not exist.
- **Regression test**: `a_refreshed_list_has_what_the_sync_left_out` in
  `kyubi-matrix/tests/members.rs`, and
  `view_tests::moderation::a_question_closes_when_all_that_can_be_done_is`.
- **Fixed by**: this entry's commit, for `Refresh` and for what the
  account does itself: it asks the server for the members. A burst that
  others make is still missed until then ([TODO.md](../TODO.md)).

### B411. 2026-12-23, five slips in the Manage view, before it landed

- **Found by**: the same look at the app.
- **Where**: `kyubi-ui::workspace::manage_view`, unverified shell.
- **What goes wrong**: a click into a text field selected its line and
  gave the keys back to the panel, so what was typed next ran the view's
  keys; the bar with "Save" came up over the line just changed; and the
  first mark in a member list moved the whole list down under the
  pointer. The question before a save drew the choices above it as one
  word each, so the page jumped; and typing a server's name took the
  entries without it off the list, so the button beside the field was
  gone from under the pointer.
- **Since**: this branch.
- **Would have caught it first**: a view test that clicks into every
  text field drawn and types, judged by where the text lands and by
  whether what was drawn beside the field is still there. It does not
  exist.
- **Regression test**:
  `view_tests::moderation::a_change_keeps_the_manage_view_open` for the
  first and `nothing_moves_as_a_name_is_typed_or_a_save_asks` for the
  last two; the others were looked at again.
- **Fixed by**: this entry's commit.

### B412. 2026-12-23, an act or an edit judged by what was so before a pause

- **Found by**: the shell review of the branch, before it landed.
- **Where**: `kyubi_matrix::account::moderation` and `room_admin`,
  unverified shell.
- **What goes wrong**: a homeserver that wanted a pause was waited for
  and the same request sent again, so a power level somebody else set
  meanwhile was written over, and a request to join that was granted
  meanwhile was turned down, which removed the person. A setting such as
  the name was compared with the client's store, which a sync may not
  have brought up to date.
- **Since**: this branch.
- **Would have caught it first**: randomised peers
  ([P](#checks-the-entries-call-for)), with peers that change the same
  room while kyubi waits, judged by "no change of a peer is undone that
  the user was not shown". It does not exist.
- **Regression test**: `a_level_changed_during_a_pause_stays`,
  `somebody_let_in_meanwhile_is_not_turned_down` and
  `a_setting_is_compared_with_the_homeservers` in
  `kyubi-matrix/tests/moderation.rs`.
- **Fixed by**: this entry's commit: after each pause it is read and
  judged again.

### B413. 2026-12-23, a save did more than its question said

- **Found by**: the same review.
- **Where**: `kyubi-ui::workspace::manage` and `manage_view`, and
  `kyubi_matrix::account::room_admin`, unverified shell.
- **What goes wrong**: letting the members of a space in named no space,
  and the account chose which when it wrote the rule, so a space joined
  since was let in too. Of the servers a list shut out in the other
  rooms of a space, only the number of rooms was said.
- **Since**: this branch.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with a judge that compares each
  command that changes a room with the text drawn when the user agreed:
  every room, person and server in it is named or counted there. That
  judge does not exist.
- **Regression test**: `a_join_rule_names_the_rooms_it_lets_in`,
  `the_servers_of_other_rooms_are_named_too`, and
  `a_join_rule_lets_in_the_rooms_shown` in `kyubi-matrix`.
- **Fixed by**: this entry's commit.

### B414. 2026-12-23, an act on marked members takes somebody else

- **Found by**: the same review.
- **Where**: `kyubi-ui::workspace::members`, unverified shell.
- **What goes wrong**: when everyone marked left the list before the
  act, no mark was left, and an act without marks takes the selected
  member. The question named the wrong person; a lifted ban or an
  invitation of one person has no question.
- **Since**: this branch.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), whose background events change
  the members, with a judge that an act's people are those shown as
  chosen when the user last chose. That judge does not exist.
- **Regression test**: `marks_that_went_act_on_nobody`.
- **Fixed by**: this entry's commit.

### B415. 2026-12-23, runs of moderation nobody could see or stop

- **Found by**: the same review.
- **Where**: `kyubi-ui::workspace::acting` and `manage`, unverified
  shell.
- **What goes wrong**: an act on many people with `--yes` was drawn only
  once it was over, so that it could not be stopped, and another act was
  refused meanwhile without a sign of the first. A dry run went on
  asking the homeserver about each person after its question was closed.
- **Since**: this branch.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) over a fake account that holds
  answers back, judged by "whatever is under way has a control that
  stops it, and what nobody waits for is stopped". It does not exist.
- **Regression test**: `a_run_can_be_seen_and_stopped` and
  `a_look_nobody_waits_for_is_stopped`.
- **Fixed by**: this entry's commit.

### B416. 2026-12-23, an invitation sent again and again, or not at all

- **Found by**: the same review.
- **Where**: `kyubi_matrix::account::moderation`, unverified shell, over
  matrix-sdk 0.20.1.
- **What goes wrong**: the SDK repeats a request by itself after a fault
  of the homeserver's, and kyubi repeated the whole, so one invitation
  or lifted ban could be many requests, and a stop came only between
  them. Where the keys of the earlier messages could not be shared the
  invitation never went out, and the user was told only that it failed
  (Q70).
- **Since**: this branch.
- **Would have caught it first**: a faulty-network run
  ([N](#checks-the-entries-call-for)) that counts the requests of each
  user action and judges by "one act is one request, and a stop ends
  it". It exists for the sync only.
- **Regression test**:
  `an_invitation_and_a_lifted_ban_are_one_request_each` and
  `an_invitation_can_go_without_the_history` in `kyubi-matrix`, and
  `an_invitation_goes_without_the_history`.
- **Fixed by**: this entry's commit.

### B417. 2026-12-23, fields that say one thing and hold another

- **Found by**: the same review.
- **Where**: `kyubi-ui::workspace::manage` and `acting`, unverified
  shell.
- **What goes wrong**: a room name with a line break counted as changed
  as soon as the view opened, since a field of one line drops the break,
  and saving anything else renamed the room. A text that is no power
  level left the one before it in force, so agreeing gave a level the
  field did not show. A server list that could not be read dropped the
  user's changes to it.
- **Since**: this branch.
- **Would have caught it first**: hostile text
  ([U](#checks-the-entries-call-for)) put in every value a field is
  filled with, judged by "a view just opened has no changes"; and, for
  the other two, the workspace walk with failed reads among its events.
  Neither covers these fields.
- **Regression test**: `a_name_with_a_line_break_is_no_change`,
  `a_text_that_is_no_level_gives_none` and
  `a_failed_read_keeps_the_changes_to_the_servers`.
- **Fixed by**: this entry's commit.

### B418. 2026-12-23, a loaded layout keeps the question about a person

- **Found by**: another feature's session, reading what opening a layout
  leaves behind.
- **Where**: `kyubi-ui::workspace::layouts` (`forget_panels`),
  unverified shell.
- **What goes wrong**: a loaded layout numbers its panels afresh, and
  the question before somebody is removed or banned kept its panel's
  number. It was then drawn over whichever room had that number, which
  may be another account's. Agreeing still acted in the room it was
  asked for.
- **Since**: this branch.
- **Would have caught it first**: the workspace walk with the question
  among its state and a layout loaded among its steps, judged by
  "nothing kept by a panel's number outlives a load". The walk's check
  asks only that the number is one of an open panel, which it can be.
- **Regression test**: `a_loaded_layout_closes_the_question`.
- **Fixed by**: this entry's commit.

### B430. 2026-12-23, a capital sharp s keeps two names of one layout apart

- **Found by**: writing the second check of component 116 (D77): asked
  of every character, whether it folds as its upper and its lower case
  do.
- **Where**: `kyubi-ui`'s `workspace/saved_layouts.rs`, `folded`,
  unverified shell.
- **What goes wrong**: names were compared after each character went to
  upper case and then to lower case. A sharp s goes to two s that way,
  and its capital (U+1E9E), which has no upper case but itself, to one
  sharp s. So "STRAẞE" and "straße" were two layouts, against D480's
  rule that names differ in more than the case of their letters.
- **Since**: the change itself; it never reached master.
- **Would have caught it first**: the independent test did (family
  [I](#checks-the-entries-call-for)).
- **Regression test**: `workspace::saved_layout_name_tests`'
  `every_character_folds_as_its_cases_do` and
  `case_alone_keeps_no_names_apart`.
- **Fixed by**: this entry's commit: a name goes to lower case first.

### B431. 2026-12-23, a space tab's hover comes late or stays

- **Found by**: the workspace walk ([W](#checks-the-entries-call-for)),
  run longer than CI runs it (`SEED=3 WALK_CASES=120`) for the saved
  layouts.
- **Where**: `kyubi-ui`'s `workspace/navigator_view.rs`, unverified
  shell.
- **What goes wrong**: as B3. The tile inside a space's tab has a hover
  style and no id, so GPUI keeps no hover state for it: the pointer
  moves onto it, or off it, and the highlight changes only when
  something else draws.
- **Since**: the space tabs; on master.
- **Would have caught it first**: the walk did. Its 24 walks per CI run
  had not put the pointer from outside onto a tab that is not selected.
- **Regression test**: the walk, with two moves onto such a tab at its
  start (`the_pointer_on_a_space_tab_draws_it`).
- **Fixed by**: this entry's commit: the tile has an id.

### B432. 2026-12-23, a zoomed group of a split fills its own share alone

- **Found by**: an agent using the app through `kyubi-ctl` and the
  mouse, checking the saved layouts.
- **Where**: `kyubi-ui`'s `workspace.rs`, `render`, unverified shell.
- **What goes wrong**: a zoom (`ctrl-w o`, "Zoom" in a tab's menu) is to
  show one group alone, filling the window (D17). The other groups and
  the docks went, but the zoomed one kept its share of the split it
  stands in, beside an empty half. A zoomed dock group kept the dock's
  size beside an empty centre.
- **Since**: not traced; on master.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) judged by "no region draws a frame
  with nothing drawn in it", asked of each cell of a split as well as of
  each region.
- **Regression test**: `kyubi-ui`'s
  `workspace::layouts_tests::a_zoomed_group_fills_the_window`.
- **Fixed by**: this entry's commit: a zoomed group is drawn in the
  centre's place, and nothing else is.

### B433. 2026-12-23, a send's answer reaches the panel that has the number now

- **Found by**: the shell-reviewer
  ([D90](architecture.md#decision-records)), over the saved layouts.
- **Where**: `kyubi-ui`'s `workspace/send_as.rs` and
  `workspace/threads.rs`, unverified shell.
- **What goes wrong**: a send waits for its account's answer, which was
  then applied to the panel of the same number. A layout that opens
  numbers its panels afresh (LT-12), so an answer that came after it
  went to another panel, which could be another room's or another
  account's. The question of `composer.confirm_send` appeared there, and
  confirming it sent the message from that panel; a draft with the same
  text was emptied; and the panel the message came from said "sending"
  for good once its workspace came back.
- **Since**: the presets of 2026-12-12; on master. The saved layouts
  made it easier to meet.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), if its actor answered a send
  after other steps and it judged that a waiting send is in a panel of
  the room it was written in.
- **Regression test**: `workspace::layout_swap_tests`'
  `an_answer_goes_to_the_panel_it_was_sent_from`,
  `an_answer_follows_a_draft_that_was_carried`,
  `a_send_whose_panel_closed_says_it_did_not_go_out` and
  `a_thread_keeps_its_reply`.
- **Fixed by**: this entry's commit: each send has a number of its own,
  its panel holds it, and the answer finds the panel by it, in the
  workspace shown or in the previous one.

### B434. 2026-12-23, a question stays on the number of a panel that is gone

- **Found by**: reading the shell's other waiting tasks after B433.
- **Where**: `kyubi-ui`'s `workspace/layouts.rs`, `rich_rows.rs`,
  `members.rs`, `attachment_review.rs`, `pins.rs`, `threads.rs`,
  `account_manager.rs` and `removal.rs`, unverified shell.
- **What goes wrong**: as B433, for what is not a send. The invite
  dialog, the question before leaving a room, the dialog that creates or
  joins one and the state of a log panel stayed when a layout opened,
  and were drawn in the panel that had the number then. An account's
  answer that a link or a direct chat needs a yes asked it in that
  panel, whose account could be another. A file chosen for one room
  opened its review in another. What was read of one account before its
  removal could answer for another's dialog. An open context menu, whose
  entries act on a message by its panel's number, stayed too, and so did
  the question how long to mute a room for (both seen once other work
  was merged; the walk's seed 3 found the menu, by the focus it held on
  nothing drawn).
- **Since**: each part; on master.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)), with those answers coming late,
  judged by "state tied to a selection refers to what is selected".
- **Regression test**: `workspace::layout_swap_tests`'
  `no_question_goes_to_another_panel` for the invite dialog and a link,
  and `a_pasted_picture_a_menu_and_a_question_stay_behind`; the others
  have none of their own.
- **Fixed by**: this entry's commit: a load forgets those dialogs, and a
  task that waits holds the load its panel is of, or checks that the
  dialog is still the one it began for.

### B435. 2026-12-23, the previous layout comes back without all it had

- **Found by**: the shell-reviewer
  ([D90](architecture.md#decision-records)).
- **Where**: `kyubi-ui`'s `workspace/layouts.rs` and
  `workspace/session.rs`, unverified shell.
- **What goes wrong**: with the same room focused in both workspaces,
  going back put the draft of the one left over the draft of the one
  opened. A reply being written in a thread was lost with the first
  layout opened. A panel that this build cannot show, closed in the
  previous workspace, came back from there as a start panel.
- **Since**: the change itself; it never reached master.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)), judged by a rule it does not have
  yet: opening the previous layout twice changes no draft.
- **Regression test**: `workspace::layout_swap_tests`'
  `two_drafts_of_one_room_are_both_kept`, `a_thread_keeps_its_reply` and
  `a_closed_panel_comes_back_in_the_previous_layout`.
- **Fixed by**: this entry's commit: a draft goes along only to a panel
  that has none, threads keep their replies, and what a workspace was
  loaded with is kept as long as the workspace.

### B436. 2026-12-23, a layout is saved as it is once its rooms have names

- **Found by**: the shell-reviewer
  ([D90](architecture.md#decision-records)).
- **Where**: `kyubi-ui`'s `workspace/saved_layouts.rs`,
  `save_layout_as`, unverified shell.
- **What goes wrong**: saving asks the accounts for the names of rooms
  not saved before, and described the workspace after their answers. An
  edit or another layout meanwhile was what got saved, over the layout
  the user had agreed to replace; a list opened meanwhile closed; and a
  second press of `enter` asked whether to replace what the first saved.
- **Since**: the change itself; it never reached master.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)), with an account that names its
  rooms late, judged by "save then restore gives the same workspace".
- **Regression test**: `workspace::layout_swap_tests`'
  `a_save_keeps_what_was_open_when_it_was_asked_for`.
- **Fixed by**: this entry's commit: the workspace is described when the
  user asks, and one save waits at a time.

### B437. 2026-12-23, an account leaves too much behind, or goes too soon

- **Found by**: the shell-reviewer
  ([D90](architecture.md#decision-records)).
- **Where**: `kyubi-ui`'s `workspace/saved_layouts.rs`,
  `workspace/session_file.rs` and `stage.rs`, unverified shell.
- **What goes wrong**: the drafts of an account that left stayed in
  memory with the previous workspace, though its panels had closed. A
  layout of a later form that names the account under another key than
  `account` kept naming it. And an account that was to move lost its
  panels in every kept layout before it had moved, so a move that failed
  brought it back without them.
- **Since**: the change itself; it never reached master.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): D480 says each of the first two,
  and a failed move was not among its cases.
- **Regression test**: `workspace::layout_swap_tests`'
  `an_account_that_left_leaves_no_draft` and
  `an_account_goes_from_a_later_form`, and `workspace::stage_tests`'
  `a_kept_layout_loses_an_account_once_it_has_moved`.
- **Fixed by**: this entry's commit.

### B438. 2026-12-23, a rename that is not kept says it is done

- **Found by**: the shell-reviewer
  ([D90](architecture.md#decision-records)).
- **Where**: `kyubi-ui`'s `workspace/saved_layouts.rs`, `rename_layout`
  and `delete_layout`, unverified shell.
- **What goes wrong**: while saving is off, because the file could not
  be read, a layout was renamed or deleted in memory alone and the
  status bar said so; the next start had it back. Saving one was refused
  as it should be.
- **Since**: the change itself; it never reached master.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)), which asked this of saving alone.
- **Regression test**: `workspace::layout_swap_tests`'
  `nothing_changes_while_the_file_cannot_be_written`.
- **Fixed by**: this entry's commit.

### B439. 2026-12-23, a row of the list acts on another layout of its name

- **Found by**: the shell-reviewer
  ([D90](architecture.md#decision-records)).
- **Where**: `kyubi-ui`'s `workspace/layout_list.rs`, unverified shell.
- **What goes wrong**: every row acted by its layout's name. Of two with
  one name in a damaged file, the row of the second renamed and deleted
  the first. A layout whose name a later version of kyubi takes for a
  preset could not be opened, renamed or deleted at all.
- **Since**: the change itself; it never reached master.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)):
  [verification.md §116](verification.md#116-names-of-saved-layouts)
  says that such a layout is reached by its row.
- **Regression test**: `workspace::layout_swap_tests`'
  `a_row_acts_on_its_own_layout`.
- **Fixed by**: this entry's commit: the actions take the row's place
  beside the name, which counts while the layout there has that name.

### B440. 2026-12-22, a message read with another account's key shows its spoiler

- **Found by**: an agent reading the source, while asking what the key
  pool would have to give for such a message to be forwarded (D252).
- **Where**: `kyubi-matrix::key_pool::PooledContent`, unverified shell.
- **What goes wrong**: the pool kept a message's plain `body` alone, and
  its row has no source. The window hides a spoiler only where it sees
  the formatted body, so the row, its label, the snapshot and a quote of
  it gave the hidden text in the clear. The message also lost its
  formatting and its links' texts.
- **Since**: the key pool's first rows; the rule that a body never
  stands in for a message with a spoiler came with the masking of
  spoilers.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) over rows of every provenance,
  judged by "what a row says is the same whoever's key decrypted it".
- **Regression test**:
  `key_pool::tests::a_pooled_message_keeps_what_hides_its_spoiler` and
  `view_tests::rich::a_pooled_message_hides_its_spoiler`.
- **Fixed by**: this entry's commit. The review of it found two things
  the fix would have brought: the message's links would have acted for
  an account that could not read it, so they are refused, and the
  window's cache of parsed bodies kept the text after the pool was
  turned off, so it now drops a body with its last row.

### B441. 2026-12-22, a reply's quote and a thread's summary show a spoiler

- **Found by**: the `shell-reviewer`, reviewing the fix of B440.
- **Where**: `kyubi-matrix::account::rows::reply` and
  `account::threads`, unverified shell.
- **What goes wrong**: the quote over a reply, a thread's summary under
  its first message, the thread list and a thread panel's head take the
  message's plain `body`, which holds a spoiler's text in the clear.
- **Since**: spoilers are masked in the message's own row since D136's
  formatted bodies; these places were not moved over.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with a spoiler among its messages,
  judged by "no text drawn or in the snapshot holds a spoiler that no
  panel revealed".
- **Regression test**:
  `account::rows::tests::a_quoted_message_never_gives_its_spoiler`.
- **Fixed by**: this entry's commit: they all take `quoted_text`, which
  says "Message with a spoiler" instead. The message search showed it
  too (B442).

### B442. 2026-12-22, a search result shows a spoiler

- **Found by**: an agent, listing every place that takes a message's
  plain body after B441.
- **Where**: `kyubi-matrix::account::search`, unverified shell.
- **What goes wrong**: a result shows a part of the message's plain
  `body` or caption, which holds a spoiler's text in the clear, and a
  search for a hidden word finds and marks it.
- **Since**: the message search (D360).
- **Would have caught it first**: as B441.
- **Regression test**:
  `account::search::tests::a_result_never_gives_a_spoiler`.
- **Fixed by**: this entry's commit: a message that may hold a spoiler
  is searched and shown as the sanitizer reads its formatted body, with
  "[Spoiler]" for each.

### B443. 2026-12-23, the text of an edit is sent to other rooms

- **Found by**: an agent, reading what the message to several rooms
  (D132) and editing (D250) do to one composer, when both were checked
  for landing in one run.
- **Where**: `kyubi-ui`'s `workspace/broadcast.rs`, unverified shell.
- **What goes wrong**: while an edit is open, `broadcast::Open` takes
  its text as a draft, sends it to the rooms picked as a new message,
  and empties the composer with the edit still open, where the next
  `enter` asks to delete the message.
- **Since**: the two features, which landed together.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with every named action in every
  state of a composer, judged by "the text of an edit is sent as an edit
  or not at all".
- **Regression test**:
  `view_tests::message_edit::an_edit_goes_to_no_other_room`.
- **Fixed by**: the composer's stored drafts (D410 to D412), which
  refuse it for want of a draft; this entry's commit adds the test.

### B450. 2026-12-23, a verification's replies wait up to 30 seconds

- **Found by**: the T1a test
  `sas_verification_between_two_users_verifies_both_identities`, which
  failed once in a run of all encryption tests, and a capture of the
  requests between kyubi and tuwunel.
- **Where**: matrix-sdk 0.20.1, `SlidingSync::send_sync_request`, and
  kyubi's verification with another user, which rested on it.
- **What goes wrong**: the replies the SDK makes while the room list's
  sync handles a message (the SAS key, the signature of the other user's
  identity) are sent only around a request of the encryption's sync,
  which is mostly in a long poll then. The user waits half a minute at
  the emoji, or before the other user reads as verified.
  [Q125](open-questions.md#settled-by-a-test-or-prototype) had seen the
  wait and blamed the server.
- **Since**: verification with another user (2026-12-02).
- **Would have caught it first**: a limit on the time from one step of a
  flow to the next in the T1a tests, instead of 150 seconds allowed for
  a wait nobody had explained.
- **Regression test**: `kyubi-e2e`'s
  `e2ee::a_ready_that_comes_before_its_key_is_read_again`, which fails
  without the fix for the last step's reply each time, and for the
  others in about every second run; without it, 11 of 17 runs of the
  two-user test took 35 seconds or more, and with it none of 72 took
  more than 13.
- **Fixed by**: the commit that brought D394.

### B451. 2026-12-23, a "ready" that comes before its key is never noticed

- **Found by**: a stress run of the same test: 2 of 25 runs, with B450
  fixed, stood still at "waiting for the request to be ready", and a
  capture of one more showed the message and its key arriving on two
  connections within a millisecond.
- **Where**: matrix-sdk-base 0.20.1,
  `response_processors/e2ee/decrypt.rs`, and kyubi's verification with
  another user.
- **What goes wrong**: the SDK hands a message to its verification only
  while it handles the sync response that brings it. The other side's
  first message under a new room key can be handled before the key; it
  decrypts later for the timeline alone, and the flow stands still until
  it expires. [Q247](open-questions.md#waiting-on-upstream) knew the
  same for a request.
- **Since**: verification with another user (2026-12-02).
- **Would have caught it first**: fault injection that delays each of an
  account's two syncs in turn ([Relay](testing-and-automation.md)), run
  over every encryption test.
- **Regression test**: `kyubi-e2e`'s
  `e2ee::a_ready_that_comes_before_its_key_is_read_again`, which holds
  the encryption's sync back and fails without the fix each time.
- **Fixed by**: the commit that brought D394, for a flow that runs, and
  the one that brought D395, for a request.

### B452. 2026-12-23, every step of a verification asked for all devices

- **Found by**: the review of D394, by reading; then measured through
  the test relay: 15 requests in one flow.
- **Where**: `kyubi-matrix`'s `account/actor/sync.rs`, unverified shell.
- **What goes wrong**: each short sync was a new connection, and
  matrix-sdk 0.20.1 marks every user it tracks as out of date before a
  connection's first request with the encryption extension
  (`SlidingSync::generate_sync_request`). An account in large encrypted
  rooms asked for thousands of users' devices at each step.
- **Since**: the first version of D394; never on master.
- **Would have caught it first**: a count of each kind of request in the
  T1a tests, with a limit for each.
- **Regression test**: `kyubi-e2e`'s
  `e2ee::a_ready_that_comes_before_its_key_is_read_again`, which allows
  five and sees one or two.
- **Fixed by**: the commit that brought D394.

### B453. 2026-12-23, a second reading that failed was not repeated

- **Found by**: the same review, by reading; not reproduced.
- **Where**: `kyubi-matrix`'s `account/crypto.rs`, unverified shell.
- **What goes wrong**: the room's last events were read again once for
  each key. If that request failed or took over ten seconds, nothing
  asked again, since the key comes once, and the flow stood still as in
  B451. It was also read for keys that came in time, whose answer could
  empty the room's open timeline.
- **Since**: the first version of D394; never on master.
- **Would have caught it first**: fault injection that refuses each
  request a feature makes, once, and expects the feature to end well.
- **Regression test**: none yet; `TODO.md` names it.
- **Fixed by**: the commit that brought D394.

### B454. 2026-12-23, a Tor bridge that comes back ended a rest from sync

- **Found by**: the same review, by reading; not reproduced.
- **Where**: `kyubi-matrix`'s `account/actor/bridge.rs`, unverified
  shell.
- **What goes wrong**: while a reset of the identity offers the new
  keys, sync rests, so that no older answer about keys comes in between
  (B333). The restart timer respected that; a bridge that came back
  started sync at once.
- **Since**: D390.
- **Would have caught it first**: a rule that sync starts through one
  function, which knows whether it rests.
- **Regression test**: none: it needs a Tor bridge that goes and comes
  back within a reset.
- **Fixed by**: the commit that brought D394; both starts now ask
  `Actor::start_waits`.

### B455. 2026-12-23, reading a room again could cancel a verification

- **Found by**: the audit of the first specification of KV-18, by
  reading the SDK; not reproduced.
- **Where**: `kyubi-matrix`'s `account/crypto.rs`, unverified shell.
- **What goes wrong**: a late key had the room's last 16 events read
  again. A request among them that had ended less than ten minutes ago
  was new to the SDK, which had forgotten it, and cancels every other
  flow with that user when a new request comes: the flow the reading was
  to help.
- **Since**: the first version of D394; never on master.
- **Would have caught it first**: a model of what the SDK does with
  every event a request brings, not only with the one it was made for.
- **Regression test**: `kyubi-e2e`'s
  `e2ee::a_request_that_comes_before_its_key_is_shown`, which fails when
  the reading begins 20 events back; KV-20 and KV-21 of the verified
  core.
- **Fixed by**: the commit that brought D395.

### B456. 2026-12-23, a late message could be taken as read too early

- **Found by**: the review of D395, by reading; not reproduced.
- **Where**: `kyubi-matrix`'s `account/late.rs`, unverified shell.
- **What goes wrong**: three gaps in what the account remembered. A step
  that a reading brought while its own key was still missing counted as
  read, and was not read again when that key came. Every step under a
  key counted as late, also those in time, and each needless reading has
  the SDK renew the account's room key. And the keys were not taken in
  while a reading waited for the network, though the SDK keeps only ten
  arrivals, so a new request's key could be dropped.
- **Since**: the first version of D395; never on master.
- **Would have caught it first**: unit tests of what the shell remembers
  between two looks, written with the type and not after a review.
- **Regression test**: `kyubi-matrix`'s `account/late_tests.rs`.
- **Fixed by**: the commit that brought D395.

### B457. 2026-12-23, a device added while an account starts stays unknown

- **Found by**: `kyubi-e2e`'s `e2ee` tests, repeated before a landing: a
  verification request from a new device was never shown, twice in a
  row. The same time-out had stopped landings on 2026-12-21 and
  2026-12-22 and was put down to a slow key query (Q247).
- **Where**: matrix-sdk 0.20.1, `sliding_sync/mod.rs`. A first request
  has no `pos`, so its answer names no changed devices; the SDK marks
  every tracked user as out of date instead, and asks for their keys
  beside that request, not after its answer.
- **What goes wrong**: a device whose keys reach the server after the
  key query's answer and before the first sync answer is in neither. In
  three traced runs that gap was 0.2 to 0.7 s; over Tor it is longer.
  Kyubi does not know the device until the user's devices change again:
  its verification requests are dropped, and it gets no room keys from
  this account.
- **Since**: sliding sync in the SDK; kyubi since its first sync.
- **Would have caught it first**: randomised peers
  ([P](#checks-the-entries-call-for)), many at a time, with a new device
  that logs in as an account starts.
- **Regression test**:
  `e2ee::a_device_added_while_an_account_starts_is_known`, in which a
  relay keeps both syncs back while the other device logs in.
  `kyubi-e2e`'s two tests of verifying an own device still have the
  server announce the devices again where a request was lost.
- **Fixed by**: the commit that brought D396, for the user's own
  devices. Another user's device that is added in the gap is known once
  that user's devices change again.

### B458. 2026-12-23, a Tor account does not count as online again when its helper comes back

- **Found by**: the verus-auditor's reading of the callers while it
  audited the specification of D396.
- **Where**: `kyubi-matrix`'s `account/actor/bridge.rs`, unverified
  shell.
- **What goes wrong**: the core is told that the account is online again
  when its state comes back from an error, and at a run's first sync
  answer. An account that waited for Tor goes through neither: it starts
  again and syncs. A device that had spent both requests of D393 while
  the helper was gone stayed unverified until the next start, and with
  D396 the question that the outage cut off would not be asked again.
- **Since**: D393's request (2026-12-23), on master for a few hours.
- **Would have caught it first**: a faulty network
  ([N](#checks-the-entries-call-for)) that takes in the Tor helper's
  end, judged by "every return of the connection is followed by one
  question for the own keys".
- **Regression test**: `kyubi-e2e`'s
  `tor_login::a_returned_helper_brings_the_account_online_again`.
- **Fixed by**: the commit that brought D396.

### B459. 2026-12-23, a signed-out account asks for its own keys, and one that restarts unseen does not

- **Found by**: the shell review of D396's code (D90).
- **Where**: `kyubi-matrix`'s `account/actor.rs` and its `restart.rs`,
  unverified shell.
- **What goes wrong**: two states of the account were not looked at.
  When the server rejected the token while the wait before a question
  ran, the question still went out, once, with the rejected token, where
  a signed-out account sends nothing more (AS-2). And when an answer
  from before a failure was handled after it, the account showed as
  syncing while its service was down; the restart that followed then did
  not count as coming online, so the question could go out before the
  new connection had begun (B457 again). The second was found by
  reading, and needs two tasks to step in the wrong order.
- **Since**: D393's request (2026-12-23), on master for a few hours.
- **Would have caught it first**: every interleaving of the state's
  reports with the actor's timers ([C](#checks-the-entries-call-for)),
  judged by "nothing leaves a signed-out account".
- **Regression test**: `kyubi-e2e`'s
  `outage::a_signed_out_account_is_not_started_again` counts the key
  queries too. The second part has none: the order of the two tasks
  cannot be forced from outside.
- **Fixed by**: the commit that brought D396.

### B470. 2026-12-23, a list's scroll bar is as long as its frame after its width changes

- **Found by**: the workspace walk ([W](#checks-the-entries-call-for)),
  with `SEED=505 WALK_CASES=400`. Four steps after shrinking.
- **Where**: `kyubi-ui::scroll`, `list_scroll_bar`, unverified shell.
- **What goes wrong**: a list whose rows have heights of their own, such
  as a conversation or the settings, forgets every height while it is
  laid out at a new width. The bar guesses the heights not known, but
  had asked before the layout, so that frame drew it as if only the rows
  in view were there: far too long, until something drew again.
- **Since**: the scroll bars (D206).
- **Would have caught it first**: the workspace walk (W), which found
  it.
- **Regression test**:
  `walk_tests::a_list_at_a_new_width_keeps_its_scroll_bar`.
- **Fixed by**: the bar, laid out after the list, asks once more, in
  this entry's commit.

### B471. 2026-12-23, the first notice that the window is hidden from capture stands where nobody sees it

- **Found by**: the `verus-auditor` ([A](#checks-the-entries-call-for)),
  reading the callers of the screen-capture notices' spec (SC-7); not
  run on Windows.
- **Where**: `kyubi-ui`, `Stage::new` and `Workspace::apply_capture`;
  unverified shell.
- **What goes wrong**: a window opens with the workspace of no profile
  and switches to the profile of the launch before it draws. The notice
  that the window is hidden from screenshots, and which setting shows
  it, was put in the first one's status line and counted as shown, so on
  Windows a launch with a profile never showed it. D42 asks for it the
  first time.
- **Since**: the profile switcher (D240).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with profile switches among its
  steps and the outcome of each platform call given by the test, judged
  by "what is said once per process was drawn once". It takes no such
  step.
- **Regression test**:
  `stage_tests::the_first_hidden_notice_goes_with_the_window`.
- **Fixed by**: a workspace that leaves the window with the notice still
  standing gives it back, and the next hidden one shows it, in this
  entry's commit.

### B472. 2026-12-23, several accounts' rooms opened together ask for their first messages together

- **Found by**: the D90 shell review of the queue of turns
  (`shell-reviewer`, Opus 5.6, 2026-12-23, finding 2), by reading; not
  run.
- **Where**: `kyubi-matrix`, `account/actor.rs`, where a timeline is
  opened and in `refill`; `kyubi-ui` sends `Command::OpenTimeline` for
  every panel in one handler (`workspace/saved_layouts.rs`). Unverified
  shell.
- **What goes wrong**: a layout opened again with rooms of two accounts
  that no panel showed has both actors load the first screen in one
  instant. Where the event cache does not hold the rows, two homeservers
  get a request at the same moment, on one user action (D11).
- **Since**: not traced.
- **Would have caught it first**: the account-timing run
  ([T](#checks-the-entries-call-for)) with layouts opened among its
  actions. It does not exist.
- **Regression test**: none; the fix is open.
- **Fixed by**: open: TODO.md "Requests of a workspace that pass no
  queue of turns".

### B473. 2026-12-23, a click in an event panel asked for older messages without the queue knowing

- **Found by**: the same review, finding 1, before the change landed.
- **Where**: `kyubi-ui`, `workspace/focused.rs`, `select_event_row`;
  unverified shell.
- **What goes wrong**: the request went at once, as a press's should,
  but the queue of turns was not told, so another account's could follow
  it at any distance.
- **Since**: the first version of the queue's caller (never landed).
- **Would have caught it first**: the same run, with clicks on rows
  among its actions. The function that sends is now private to the
  queue's module, so the compiler finds the next one.
- **Regression test**: `a_press_in_an_event_panel_is_noted`.
- **Fixed by**: "Give every request for older rows its turn in one
  queue" (2026-12-23).

### B474. 2026-12-23, the snapshot names accounts, rooms and people in panel titles

- **Found by**: the second check of AG-8
  (`planted_tests::no_reply_carries_planted_text_without_its_permit`),
  at its first run.
- **Where**: `kyubi-automation`, `convert_node`; unverified shell.
- **What goes wrong**: a panel's title became a length marker only for a
  timeline and a settings editor. The thread, thread list, member,
  management, search, room information, person, verification and source
  panels name an account, and most a room or a person, and their titles
  stood in every `snapshot`, with no reveal permit asked. By reading,
  the event panel and the space browser too. Every session is a fixture
  session today, so no real name left.
- **Since**: each of those panels; none was added to the list of two.
- **Would have caught it first**: planted data
  ([L](#checks-the-entries-call-for)), which did.
- **Regression test**: the same test.
- **Fixed by**: this entry's commit. The workspace says which titles are
  a view's own (`PanelSnap::plain_label`), and any other is masked, so a
  new kind of panel is masked until somebody says otherwise.

### B475. 2026-12-23, the snapshot repeats the first word of a draft that begins with a slash

- **Found by**: the same test, at the same run.
- **Where**: `kyubi-automation`, `command_snapshot`; unverified shell.
- **What goes wrong**: with `/budget-q3 more` in a composer, the
  snapshot's `command.problem` said that there is no command
  `/budget-q3`: B58's text by another way. B407 had kept back only names
  that may be an address.
- **Since**: the slash commands (D460, 2026-12-23).
- **Would have caught it first**: planted data
  ([L](#checks-the-entries-call-for)), which did.
- **Regression test**: the same test.
- **Fixed by**: this entry's commit: what is wrong with a command is
  shown under the permit for a snapshot's text, else as a length marker.

### B480. 2026-12-23, a word that nothing completes keeps the window busy

- **Found by**: running the commands in the app: `kyubi-ctl keys enter`
  behind `/ban @*:example.org` did not come back for 30 seconds.
- **Where**: `kyubi-ui::workspace::completion`, unverified shell.
- **What goes wrong**: while the caret stood behind a word that could be
  completed and that nothing matched, such as `/topic` or a pattern,
  every frame looked it up again and counted the data as changed. The
  window was never idle for the automation, and a room with many members
  was searched in every frame.
- **Since**: the completion menu (D410, 2026-12-23).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with a rule "two frames in a row
  without an event between them leave the revision as it is", over
  drafts of every kind. It has no such rule.
- **Regression test**:
  `a_word_nothing_completes_leaves_the_window_idle`.
- **Fixed by**: this entry's commit.

### B490. 2026-12-23, a draft is lost when the account stops while the first one is written

- **Found by**: `message_edits::drafts_given_before_a_stop_are_written`
  on Windows, in the CI run of another change's landing.
- **Where**: `kyubi-matrix`'s `account/drafts.rs` and the end of its
  actor, unverified shell.
- **What goes wrong**: a stop drops the command being carried out. A
  draft whose store was being read for the first time was kept nowhere
  else, so it was not written and its answer never came. Where it was
  the only one, the last words typed before a profile was disconnected
  or the app closed were gone at the next start.
- **Since**: stored drafts (D412).
- **Would have caught it first**: every interleaving of a command with
  the stop that drops it ([C](#checks-the-entries-call-for)). The test
  below runs them all for this one: it drops the write at each point
  where it waits.
- **Regression test**: `account::drafts::tests`'
  `a_draft_cut_short_is_written_at_the_end`.
- **Fixed by**: this entry's commit: a draft stays in the store's line
  until its write has ended, and the end of the account writes the rest.

### B109. 2026-12-23, the log says a receipt was sent when none was

- **Found by**: the owner, reading the log viewer.
- **Where**: `kyubi-matrix`'s `account/receipts.rs`, unverified shell.
- **What goes wrong**: every automatic receipt or typing notice that was
  carried out without an error was logged as `account.receipt_sent`,
  also where no request went out, because the receipt would not have
  moved on or typing notices are off. Only a field, `sent: false`, said
  so. The end of a typing notice, which is a request, had `sent: false`
  too. What was sent was right throughout.
- **Since**: the first automatic receipts (D61).
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)), had they held what a command
  reports against the requests the mock server received, and not only
  the requests.
- **Regression test**: `receipts::sent_is_said_of_requests_alone`.
- **Fixed by**: this entry's commit: `account.receipt_sent` is logged of
  requests alone, and `account.receipt_not_needed`, at `debug`, of the
  rest.

### B491. 2026-12-23, a refused edit of the layout names itself in code

- **Found by**: an agent looking at the running app.
- **Where**: `kyubi-ui`'s `Workspace::edited`, unverified shell.
- **What goes wrong**: the status bar said "Refused: LastExpanded" where
  the last open group was to be collapsed, and so for each of the
  layout's 23 refusals. The words for them existed and nothing showed
  them.
- **Since**: layout edits (M2).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judged by "no text on screen is a
  name from the code".
- **Regression test**: `kyubi-ui`'s
  `view_tests::navigator::a_refused_layout_edit_says_why_in_words`.
- **Fixed by**: this entry's commit, which also words the refusals for
  readers who do not know the layout's parts.

### B492. 2026-12-23, a space's name pushes the account under the header's buttons

- **Found by**: an agent looking at the running app in a small window.
- **Where**: `kyubi-ui`'s `Workspace::browser_header`, unverified shell.
- **What goes wrong**: in a panel about 250 px wide the space's name
  kept its whole width, and the account's picture beside it lay under
  "Add a room". B460's fix let the account's ID give way, and nothing
  else.
- **Since**: B460's fix.
- **Would have caught it first**: a check of text geometry
  ([G](#checks-the-entries-call-for)) at random panel widths, judged by
  "what gives way first does".
- **Regression test**: `kyubi-ui`'s
  `view_tests::spaces::the_account_covers_nothing_in_a_narrow_header`,
  at a narrower width.
- **Fixed by**: this entry's commit: the name is cut short too.

### B493. 2026-12-23, a dock's button does nothing in a small window

- **Found by**: an agent looking at the running app in a small window.
- **Where**: `kyubi-ui`'s handler of `workspace::ToggleDock` and the
  window bar, unverified shell.
- **What goes wrong**: in a window too small for the dock beside the
  centre, and for an auto-hide dock in any window, the button changed
  only what is stored. Nothing on screen changed, and the button was lit
  for a dock that nobody saw.
- **Since**: the yielding docks (LT-23).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) at random window sizes, judged by
  "a press on a dock's button changes whether the dock is drawn".
- **Regression test**: `kyubi-ui`'s
  `view_tests::marks::a_dock_s_button_shows_and_hides_it_at_any_width`.
- **Fixed by**: this entry's commit: the core decides by what is drawn
  (LT-59, D491).

### B494. 2026-12-23, leaving a space with a screen reader connected stops a development build

- **Found by**: the `gui` tier on Linux, run on CI before a landing; it
  never reached `master`.
- **Where**: `kyubi-ui`'s `Workspace::browser_header`, unverified shell.
- **What goes wrong**: the header's new "Leave" button and the leave
  question had the same element ID. GPUI stops a development build over
  it once a screen reader is connected, and in a release build drops one
  of the two from the accessibility tree without a word.
- **Since**: the space browser's buttons, in the same landing.
- **Would have caught it first**: the accessibility contract, which
  every view test holds, had the button been drawn. A module's buttons
  are drawn only where its actions exist, and `kyubi-ui`'s unit tests
  link no module, so no view test had ever drawn one.
- **Regression test**: `kyubi-ui`'s
  `view_tests::spaces::the_questions_stand_beside_the_headers_buttons`.
- **Fixed by**: this entry's commit: the button has a name of its own,
  and in unit tests a stand-in takes the place of a module's missing
  action (`questions::module_action`), so that such buttons are drawn
  there. That showed two smaller faults, fixed too: the thread list's
  chosen filter was a button nothing could press, and a space browser
  still named its selected row while a question held the keys.

### B495. 2026-12-23, a narrow new tab names every account and no room

- **Found by**: an agent looking at the running app in a small window.
- **Where**: `kyubi-ui`'s `Workspace::render_place`, unverified shell.
- **What goes wrong**: in a list of places of several accounts, each
  entry keeps the account's user ID whole and gives the place's name
  what is left. In a panel about 300 px wide a name was cut after a few
  letters, and a direct message's was only an ellipsis.
- **Since**: the new-tab view's entries are the switcher's (D268).
- **Would have caught it first**: a check of random texts at random
  panel widths ([G](#checks-the-entries-call-for)), judged by "a name is
  not cut while anything of less weight beside it is whole".
- **Regression test**: `kyubi-ui`'s
  `view_tests::new_tab::an_account_gives_way_to_a_place_s_name`.
- **Fixed by**: this entry's commit: the account is cut first, down to
  its swatch and the start of its name.

### B496. 2026-12-23, a long room ID leaves its "!" alone on a line

- **Found by**: an agent looking at the running app in a small window.
- **Where**: `kyubi-ui`'s `Workspace::info_name`, unverified shell.
- **What goes wrong**: a line may break behind a "!", so where the ID of
  a room of version 12, 44 characters long, did not fit its line, the
  "!" stood alone on the first line, and the last characters often took
  a third.
- **Since**: the room info view (D362).
- **Would have caught it first**: a check of random texts at random
  panel widths ([G](#checks-the-entries-call-for)), judged by "a text
  takes no more lines than its characters need".
- **Regression test**: `kyubi-ui`'s
  `view_tests::links::a_long_room_id_starts_beside_its_sigil`.
- **Fixed by**: this entry's commit: the "!" is drawn as a piece of its
  own, and the rest wraps beside it.

### B497. 2026-12-23, the poll dialog offers to let each person select no answer

- **Found by**: an agent using the running app.
- **Where**: `kyubi-ui`'s `workspace/poll_dialog.rs`, unverified shell.
- **What goes wrong**: "Fewer" went down to 0 answers, and "More" past
  as many as the poll has. The core refused such a poll (PL-17), but
  only when it was sent.
- **Since**: the poll dialog.
- **Would have caught it first**: random presses in a dialog, judged by
  the core's check of the draft never failing for a reason that a button
  brought about ([W](#checks-the-entries-call-for)). The walk opens no
  poll dialog.
- **Regression test**: `kyubi-ui`'s
  `poll_dialog_tests::a_poll_is_written_with_the_mouse_alone`.
- **Fixed by**: the new form of
  [D1050](architecture.md#decision-records), which replaced the dialog:
  the core says how many may be chosen (PO-8 of
  [verification.md §181](verification.md#181-the-poll-form)).

### B498. 2026-12-23, the keys select an entry of a tall menu that is not in sight

- **Found by**: an agent using the running app in a low window.
- **Where**: `kyubi-ui`'s `workspace/context_menu.rs`, unverified shell.
- **What goes wrong**: a menu taller than the window scrolls with the
  wheel, but the arrow keys did not scroll it. `up` in a tab's menu
  selected "Leave room" below the window's edge, and `enter` would have
  run what nobody saw.
- **Since**: the context menus.
- **Would have caught it first**: the workspace walk at small window
  sizes with a menu open, judged by "the entry a panel says it has
  selected is drawn inside its panel"
  ([W](#checks-the-entries-call-for)). It asks that of panels only.
- **Regression test**: `kyubi-ui`'s
  `context_menu_tests::a_tall_menu_scrolls_with_the_keys`.
- **Fixed by**: this entry's commit.

### B499. 2026-12-23, a narrow composer names an address nobody has

- **Found by**: an agent looking at the running app in a low window.
- **Where**: `kyubi-ui`'s `workspace/id_draw.rs` (`wrapped`), unverified
  shell.
- **What goes wrong**: GPUI looks for the place to cut a line in the
  face around the text, not in the text's own. In the narrower sans face
  a monospace localpart seemed to fit, got no ellipsis and lost its last
  characters at the edge. The composer's hint, which says who sends,
  read `@kyubi-a-3b37727:…` for `@kyubi-a-3b377272:…`.
- **Since**: identifiers that wrap whole (D130). `id_line` had the same
  flaw and was corrected alone.
- **Would have caught it first**: a view test at many widths, with a
  monospace face wider than the sans face, that asks of every cut text
  whether its ellipsis is inside its box
  ([W](#checks-the-entries-call-for)). The tests' platform gives all
  faces one width.
- **Regression test**: `kyubi-ui`'s
  `timeline_look::a_cut_address_in_the_composer_s_hint_says_so`.
- **Fixed by**: this entry's commit.

### B500. 2026-12-23, "Open the setting" opens the settings, but not at that setting

- **Where**: `kyubi-ui`'s `workspace/quiet.rs`, unverified shell.
- **What goes wrong**: the button of "Does this room notify?" that leads
  to the setting that decided (D342) opens the account's settings at
  their first row. It sent the selection as a GPUI action, which goes to
  what the last frame drew, and the settings it had just opened were not
  drawn yet, so nothing took it.
- **Found by**: pressing the button in the running app while checking
  the notification levels (D500). Its test looked only at which panel
  had the focus.
- **Would have caught it first**: the workspace walk (family W) with a
  rule that a choice in a dialog does what its words say: after "Open
  the setting" the focused editor's snapshot has that key selected.
- **Fixed by**: the choice selects the setting in the editor itself; the
  tests of both dialogs now ask which setting is selected, and all fail
  without the fix.

### B501. 2026-12-23, a message deleted within seconds still notifies

- **Found by**: the shell-reviewer, reading the change of D503.
- **Where**: `kyubi-matrix`'s `account/missed.rs`, unverified shell.
- **What goes wrong**: after a sync answer that was cut short, a room's
  new messages wait up to 10 seconds for what was left out (D432). One
  deleted in that time was reported all the same, with its text at
  `full`.
- **Since**: D432 (2026-12-22).
- **Would have caught it first**: the interleavings
  ([C](#checks-the-entries-call-for)) of the report loop: a deletion
  between any two steps of a message on its way to a notification leaves
  no notification.
- **Regression test**: `kyubi-matrix`'s
  `a_message_deleted_while_it_is_held_back_is_not_reported`.
- **Fixed by**: a deletion also drops the messages that wait.

### B502. 2026-12-23, a notification that says "Name:" and nothing else

- **Found by**: the shell-reviewer, reading the change of D503.
- **Where**: `kyubi-core`'s `notify`, verified: the specification let an
  empty text through (NT-2, NT-21).
- **What goes wrong**: at `notifications.content = full` a message whose
  key has not come yet, a sticker or a poll notifies with the sender's
  name, a colon and no text.
- **Since**: NT-21 for encrypted rooms, which nothing switched on before
  D503; NT-2 for stickers and polls.
- **Would have caught it first**: the independent tests
  ([I](#checks-the-entries-call-for)), with events of every type made
  through the real library: no posted text is empty or ends in a colon.
- **Regression test**: `kyubi-ui`'s
  `a_strange_name_and_an_unknown_text_leave_a_plain_notification`.
- **Fixed by**: NT-30: such an event says "New message".

### B503. 2026-12-23, a sender's name can add lines to a notification

- **Found by**: the shell-reviewer, reading the change of D503.
- **Where**: `kyubi-ui`'s `workspace/notifier.rs`, unverified shell.
- **What goes wrong**: a display name with a line break or a direction
  control reached the notification as it was, so it could add a line or
  turn the text around. Everywhere else such names are cleaned.
- **Since**: the first notifications.
- **Would have caught it first**: the hostile text
  ([U](#checks-the-entries-call-for)), with posted notifications among
  the sites it goes through.
- **Regression test**: as for B502.
- **Fixed by**: the name goes through `plain_name`, like the room's.

### B504. 2026-12-26, a message on screen notifies the desktop

- **Found by**: the owner, using kyubi.
- **Where**: `kyubi-ui`'s `workspace/notifier.rs`, unverified shell, and
  the design, which did not name the case.
- **What goes wrong**: a message in the room that is open and focused,
  in the window the user is typing in, was shown as a desktop
  notification too, with its sound.
- **Since**: the first notifications (D62, 2026-12-05).
- **Would have caught it first**: the workspace walk with messages that
  arrive between its steps ([W](#checks-the-entries-call-for)), judged
  by "nothing is posted of a message whose row the active window draws".
  The walk does not judge what is posted.
- **Regression test**: `a_message_on_screen_does_not_notify` and the
  other tests of `view_tests/sight.rs`.
- **Fixed by**: this entry's commit (D508).

### B505. 2026-12-26, a reply to a namesake is a mention

- **Found by**: the owner, using kyubi: a reply to somebody of the same
  name on another homeserver was marked as a mention.
- **Where**: `kyubi-matrix`'s `account/everyone.rs`, unverified shell,
  and matrix-sdk's push actions, which it took as they are.
- **What goes wrong**: older clients put the answered message, with the
  user ID of who wrote it, before a reply's own text, and do not say
  whom they mention. The push rules then look for the account's name in
  all of that text. So the reply was marked, counted and notified as a
  mention, and stood in the inbox; a keyword in the answered message did
  the same.
- **Since**: the first version that showed mentions.
- **Would have caught it first**: messages made at random as old and new
  clients write them (replies with and without the quote, edits,
  threads, `m.mentions` or none) between accounts with alike names,
  judged by whom the generator addressed.
  ([I](#checks-the-entries-call-for)).
- **Regression test**: `kyubi-matrix`'s
  `everyone::tests::what_a_reply_quotes_is_no_mention` and
  `notify::facts::a_reply_to_a_namesake_is_no_mention`.
- **Fixed by**: this entry's commit: the rules are asked about the
  reply's own text, unless it answers the account (D509).

### B510. 2026-12-23, a room shows no packs that another room's request brings

- **Found by**: the `shell-reviewer` (D90), before the feature landed.
- **Where**: `kyubi-matrix`'s `account/image_packs.rs`, unverified
  shell.
- **What goes wrong**: two rooms of one space are shown at once, and
  each asks for its image packs. The first request names the space, so
  the second leaves it out, and the space's older-named packs were told
  to the first room alone. In the second its reactions had no name until
  a picker opened there.
- **Since**: image packs (D511), not landed before.
- **Would have caught it first**: every order of two rooms' loads,
  judged by the lists of the same loads one after another
  ([C](#checks-the-entries-call-for)). It does not exist.
- **Regression test**:
  `image_packs::rooms_that_share_packs_share_the_request`.
- **Fixed by**: this entry's commit: requests of one account go one
  after another, and a room is answered again when any of its places
  changed, whoever asked.

### B511. 2026-12-23, image packs stay incomplete after the account connects

- **Found by**: the `shell-reviewer` (D90), before the feature landed.
- **Where**: `kyubi-matrix`'s `account/image_packs.rs` and `kyubi-ui`'s
  `workspace/custom_emoji.rs`, unverified shell.
- **What goes wrong**: a restored panel draws a custom reaction before
  its account is connected. The request failed and counted as asked for
  ten minutes, and the interface did not ask again once the account
  synced, since it had an answer from the store.
- **Since**: image packs (D511), not landed before.
- **Would have caught it first**: random faults on an account's
  connection, judged by what is shown once they stop
  ([N](#checks-the-entries-call-for)). It exists for messages only.
- **Regression test**:
  `image_packs::an_account_that_is_away_does_not_ask` and `kyubi-ui`'s
  `packs_are_asked_for_again_after_a_sync`.
- **Fixed by**: this entry's commit: an account that is not connected
  asks nothing, and the interface asks again after each sync.

### B512. 2026-12-23, a reaction that is nearly a picture's address is shown as it is

- **Found by**: the `shell-reviewer` (D90), before the feature landed.
- **Where**: `kyubi-ui`'s `workspace/custom_emoji.rs`, unverified shell.
- **What goes wrong**: a reaction whose key begins with `mxc:` but is no
  valid address, such as one with a file extension, was drawn, spoken
  and offered in the palette as it is, with the name of a homeserver in
  it. The palette hid such keys before.
- **Since**: in the label and the pill, since reactions are drawn; in
  the palette, custom reactions (D510), not landed before.
- **Would have caught it first**: random reaction keys, valid addresses
  with a character changed among them, judged by the rule that no label
  holds an address ([I](#checks-the-entries-call-for)). It does not
  exist.
- **Regression test**: `a_custom_reaction_is_called_by_its_name`.
- **Fixed by**: this entry's commit: any key that begins with `mxc:` is
  called "custom emoji".

### B513. 2026-12-23, a sticker that waits for an answer is lost with its layout

- **Found by**: the `shell-reviewer` (D90), before the feature landed.
- **Where**: `kyubi-ui`'s `workspace/threads.rs`, unverified shell.
- **What goes wrong**: a sticker taken in a thread waits for the
  question about its root, and another saved layout is opened, which
  gives the thread's panel a new number. The sticker kept the old one,
  and where `composer.confirm_send` asked as well, it was dropped as if
  its panel had closed.
- **Since**: stickers (D512), not landed before.
- **Would have caught it first**: the workspace walk with a question
  open while a layout loads, judged by every state kept per panel naming
  a live one ([W](#checks-the-entries-call-for)). The walk does not send
  stickers.
- **Regression test**: none; the match that moves what waits now names
  every kind, so that a new one does not compile without an answer.
- **Fixed by**: this entry's commit.

### B514. 2026-12-23, a message with a custom emoji is forwarded without its formatting

- **Found by**: the `shell-reviewer` (D90), before the feature landed.
- **Where**: `kyubi-ui`'s `edit_source.rs`, unverified shell.
- **What goes wrong**: a forwarded message gives its custom emoji by
  name, and the draft was then compared with a message that has the
  picture. It never matched, so the plain body was taken, and a message
  that also has a spoiler was refused.
- **Since**: the comparison (D252); before D510 an emoji counted as an
  image, which failed in the same way.
- **Would have caught it first**: random messages made into a draft and
  back, judged by getting the same message or, where it is forwarded,
  the same text ([F](#checks-the-entries-call-for)). It does not exist.
- **Regression test**: `a_custom_emoji_is_a_unit_again`, which forwards
  each case too.
- **Fixed by**: this entry's commit.

### B515. 2026-12-23, a custom emoji stands behind others when its name is typed

- **Found by**: an agent using the running app, before the feature
  landed.
- **Where**: `kyubi-ui`'s `workspace/custom_emoji.rs` and its callers,
  unverified shell.
- **What goes wrong**: "mint" in the emoji picker chose Unicode's
  badminton, whose name holds the word, over the pack's emoji of that
  name, and `enter` reacted with it.
- **Since**: custom emoji in the picker (D512), not landed before.
- **Would have caught it first**: no general check; it takes someone to
  say which match is best.
- **Regression test**: `workspace::custom_emoji::tests`' test of what is
  found.
- **Fixed by**: this entry's commit.

### B516. 2026-12-23, settling a merge hangs on a line of imports with a glob

- **Found by**: an agent merging the commit on `ci/landing` ahead of its
  own landing.
- **Where**: `IMPORT` in `scripts/merge_records.py`, a script, which
  `scripts/land.py` runs on every request.
- **What goes wrong**: the pattern tried every way to cut a line of
  names into parts, so on the last line of an import from `gpui`,
  `div, list, prelude::*, uniform_list,`, it ran for longer than anyone
  waits. A request with such a conflict would have held a shared run
  back.
- **Since**: imports are settled (D223).
- **Would have caught it first**: F, with random lines of Rust given to
  `merge` under a limit of time; the fuzzers take no script.
- **Regression test**: `test_additions` in `scripts/land-test.py`.
- **Fixed by**: this entry's commit: a line has one way to be cut.

### B517. 2026-12-23, asking for a message's emoji fetches one that a spoiler hides

- **Found by**: the shell-reviewer, reading the change before it landed.
- **Where**: `Block::emoji` in `kyubi-ui`'s `workspace/rich_rows.rs`,
  unverified shell.
- **What goes wrong**: `g e` on a message with a custom emoji in a
  masked spoiler asked the account for its picture, and dropped it from
  the list only then. The homeserver learned that the message was looked
  at, and the card said nothing of it.
- **Since**: the card of a message's emoji (D514), not landed before.
- **Would have caught it first**: a property test over the commands a
  fake account gets: whatever the keys do, no picture is asked for that
  no frame draws.
- **Regression test**:
  `view_tests::custom_emoji::a_custom_emoji_is_asked_for_when_it_is_drawn`.
- **Fixed by**: this entry's commit.

### B518. 2026-12-23, taking back a reaction of two forms can stop half-way or send one

- **Found by**: the shell-reviewer, reading the change before it landed.
- **Where**: `press_reaction` in `kyubi-matrix`'s `account/actor.rs`,
  unverified shell.
- **What goes wrong**: the forms were taken back one after the other,
  each waiting for the homeserver. The reaction stood on the row until
  the last went, so that a second click, meant to help, sent it anew; a
  timeline that was emptied in between ended the press as done with a
  form left; and the step that was to undo a wrong send could send
  another.
- **Since**: merged reactions (D513), not landed before.
- **Would have caught it first**: a mock-server test with a homeserver
  that is slow and refuses, for every action of several requests
  ([E](#checks-the-entries-call-for)).
- **Regression test**:
  `readers::a_form_that_is_not_taken_back_is_shown_again` in
  `kyubi-matrix`.
- **Fixed by**: this entry's commit: all forms go together.

### B519. 2026-12-25, a habit makes every room's emoji packs be asked for

- **Found by**: the shell-reviewer, reading the change before it landed.
- **Where**: `used_entry` in `kyubi-ui`'s
  `workspace/quick_reactions.rs`, unverified shell.
- **What goes wrong**: a most used reaction that is a custom emoji asked
  for the packs as a drawn custom reaction does. Opening a menu, the
  media viewer or the palette in any room then made the account ask its
  homeserver, for something nobody had set and no message showed.
- **Since**: the quick reactions (D515), not landed before.
- **Would have caught it first**: the property test B517 names, over the
  commands a fake account gets: nothing is asked for that no frame
  draws.
- **Regression test**:
  `view_tests::custom_emoji::the_quick_reactions_are_the_user_s`.
- **Fixed by**: this entry's commit: they are looked up in what the
  account holds. A custom emoji the user put in their own list still
  asks, and D515 says so.

### B520. 2026-12-23, a jump over messages that were never drawn does not show the message

- **Found by**: a view test written with D520 (a jump up to a reply's
  original).
- **Where**: `kyubi-ui`'s scrolling to a selected row, unverified shell,
  over GPUI's `ListState::scroll_to_reveal_item`.
- **What goes wrong**: the list counts a row it has not measured as
  having no height. A jump down over such rows therefore stops short,
  and the message gone to stays below the view.
- **Since**: the first jumps to a loaded message (M2).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judged by "after a selection
  moves, the selected row is on screen".
- **Regression test**: `kyubi-ui`'s `view_tests::reading`, whose jumps
  each ask which messages are on screen.
- **Fixed by**: this entry's commit: a row that is not measured is
  placed in the view, not revealed.

### B521. 2026-12-23, an event panel loads a room back to its first message

- **Found by**: an agent looking at the running app, after a click on
  the quote of a message that was not loaded.
- **Where**: `kyubi-ui`'s `FocusedPanel`, unverified shell.
- **What goes wrong**: where the panel's messages fit its view, the list
  held the day divider at the top in its place when older messages came
  in below it. The view therefore stayed at the start, which asks for
  older messages, page after page, until the room had no more. The
  message the panel was opened for was far below by then.
- **Since**: event panels (D68).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) over a room of many pages, judged
  by "an app nobody touches stops asking the homeserver".
- **Regression test**: `kyubi-ui`'s
  `view_tests::focused::older_rows_do_not_move_a_panel_its_rows_fit`.
- **Fixed by**: this entry's commit: the panel keeps the first message
  in its place, not the divider.

### B522. 2026-12-23, `g u` overlooks what another client marked as read

- **Found by**: an agent looking at the running app: a room read in
  another client opened at its end, as if it had no receipt.
- **Where**: `kyubi-matrix`'s `account/unread.rs`, unverified shell, as
  it used matrix-sdk-ui 0.20.1.
- **What goes wrong**: a timeline that leaves out thread replies looks
  for the account's receipt among those of the main timeline alone.
  Clients also send receipts for all threads at once. One of those on a
  message that is not loaded was not found, and the account seemed to
  have read nothing.
- **Since**: `g u` (2026-12-22).
- **Would have caught it first**: independent tests
  ([I](#checks-the-entries-call-for)): random receipts of the account,
  public and private, for the main timeline and for all threads, on
  loaded messages and others, judged by "the later one counts".
- **Regression test**: `kyubi-matrix`'s
  `account::unread::tests::a_receipt_for_all_threads_counts_for_the_room`.
- **Fixed by**: this entry's commit, which reads the store's receipts of
  both kinds.

### B523. 2026-12-23, an open room outside the list's first twenty takes the night's messages for new arrivals

- **Found by**: the `shell-reviewer`; it never reached `master`.
- **Where**: `kyubi-matrix`'s `account/heard.rs`, unverified shell.
- **What goes wrong**: a room that is open when Kyubi starts was to wait
  for the account's first sync answer before it asks where its receipt
  stands. That answer is about the first twenty rooms of the list, and
  the open rooms come with the next one. A room further down was let go
  too early, followed the messages of the night and marked them read.
- **Since**: the wait itself, in the same landing.
- **Would have caught it first**: randomised peers
  ([P](#checks-the-entries-call-for)) over a restart: an account of many
  rooms, messages in random ones while Kyubi is closed, judged by "no
  receipt goes out for a message that was not on screen".
- **Regression test**: `kyubi-matrix`'s
  `unread::a_room_from_the_last_run_is_answered_for_as_it_is_now`, and
  `account::heard::tests`.
- **Fixed by**: this entry's commit.

### B524. 2026-12-23, a reply counts as having read all above it

- **Found by**: the `shell-reviewer`, in matrix-sdk-ui's source.
- **Where**: `kyubi-matrix`'s `account/unread.rs`, unverified shell.
- **What goes wrong**: matrix-sdk-ui counts the account's own message as
  a receipt. Who answered the tenth of a hundred new messages and came
  back later was led to the end of the room by `g u`. With D520 the room
  would have opened there, and the automatic receipt marked the other
  ninety read.
- **Since**: `g u` (2026-12-22).
- **Would have caught it first**: independent tests
  ([I](#checks-the-entries-call-for)), as for B522, with messages of the
  account's own among the random ones.
- **Regression test**: `kyubi-matrix`'s
  `account::unread::tests::an_own_message_is_no_receipt`.
- **Fixed by**: this entry's commit, which goes by the receipts that
  clients sent, in the order of the loaded events.

### B525. 2026-12-23, a room opened from the inbox for a deleted message sends no receipts

- **Found by**: the `shell-reviewer`; it never reached `master`.
- **Where**: `kyubi-ui`'s `workspace/inbox.rs`, unverified shell.
- **What goes wrong**: the room waits for the message before it sends a
  receipt. The row of a deleted one cannot be selected, so the wait did
  not end until the user scrolled or selected something. Opening another
  message meanwhile left the first room waiting too.
- **Since**: the wait itself, in the same landing.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with deletions among its
  background events, judged by "a room whose newest message is on screen
  in the focused panel gets its receipt".
- **Regression test**: `kyubi-ui`'s
  `view_tests::inbox::a_room_stops_waiting_for_a_message_that_cannot_be_gone_to`
  and one in `view_tests::reading`.
- **Fixed by**: this entry's commit.

### B526. 2026-12-23, a sticker does not bring the view to the end

- **Found by**: the `shell-reviewer`.
- **Where**: `kyubi-ui`'s `workspace/stickers.rs`, unverified shell.
- **What goes wrong**: a message sent from further up goes to the end,
  where it appears; a sticker did not. One sent while the first new
  message was looked for did not end the search either, which then moved
  the view away.
- **Since**: stickers (D510).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judged by "whatever is sent from
  a composer has the same effect on the view".
- **Regression test**: `kyubi-ui`'s
  `view_tests::custom_emoji::a_sticker_brings_the_view_to_the_end`.
- **Fixed by**: this entry's commit.

### B527. 2026-12-23, the line is lost where the receipt's row comes after the room was opened

- **Found by**: the independent property test of component 119 (check
  ledger, 2026-12-23, `reading_tests`); it never reached `master`.
- **Where**: `kyubi_core::reading`, verified: the specification said it.
- **What goes wrong**: a receipt named at a row that has not come yet
  was held as if that row were loaded. Once the reader had scrolled and
  the row came, there was neither a line nor a button to the first new
  message.
- **Since**: the first freeze of the component, in the same landing.
- **Would have caught it first**: this test
  ([I](#checks-the-entries-call-for)), which did.
- **Regression test**: `kyubi-ui`'s `reading_tests`, a case of its own
  and the random runs.
- **Fixed by**: this entry's commit.

### B528. 2026-12-23, `reason::Leave` takes the keys from a new tab's filter

- **Found by**: the workspace walk, on the merge of two landings.
- **Where**: `kyubi-ui`'s `workspace/reason_field.rs`, unverified shell.
- **What goes wrong**: the action that leaves a question's field for a
  reason gave the keys to the focused panel wherever they were. Run by
  name in a new tab, it took them from the filter, and what was typed
  next went nowhere.
- **Since**: reasons for leaving and joining, earlier the same day.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), which did, once another feature's
  actions had changed which ones its fixed seed picks.
- **Regression test**: `kyubi-ui`'s
  `workspace::walk_tests::leaving_a_reason_that_is_not_there_moves_no_keys`.
- **Fixed by**: this entry's commit: it moves the keys only out of the
  field.

### B529. 2026-12-23, a room opened soon after a start shows its end for ten seconds

- **Found by**: a look at the running app; it never reached `master`.
- **Where**: `kyubi-matrix`'s `account/heard.rs`, unverified shell.
- **What goes wrong**: a room opened in the first seconds after a start
  waits until sync has spoken of it (B523). Opened after the first two
  answers, it waited for a third, on the ground that the homeserver is
  asked again when a room is opened. A homeserver without news keeps
  that answer back, so the room stood at its newest message until the
  limit of ten seconds, and only then went to the unread line.
- **Since**: the wait itself, in the same landing.
- **Would have caught it first**: randomised peers
  ([P](#checks-the-entries-call-for)) over a restart, as for B523, also
  judged by where a room stands a second after it was opened. The
  harness's homeserver long-polls; the mock server answers at once.
- **Regression test**: `account::heard::tests`,
  `a_room_two_answers_do_not_speak_of_has_nothing_new`.
- **Fixed by**: this entry's commit.

### B530. 2026-12-23, settings written during a switch of profiles let the window be captured too early

- **Found by**: the shell-reviewer, on the change that reads saved files
  again (D533).
- **Where**: `Workspace::read_settings_again`, unverified shell.
- **What goes wrong**: a switch away from a profile hidden from screen
  capture keeps the window hidden until a frame of the next one is
  drawn. A write of the settings in between asked the next profile's own
  setting at once, while the hidden profile's last frame was still on
  screen.
- **Since**: the switcher (D240). Before D533 only a write from within
  kyubi in the same two frames could do it.
- **Would have caught it first**: W, with settings writes among its
  random steps and what `capture::apply` was asked for last as its
  oracle.
- **Regression test**:
  `stage_tests::a_quick_second_switch_keeps_the_window_hidden`.
- **Fixed by**: this entry's commit.

### B531. 2026-12-23, one settings file that cannot be opened keeps every other from being read again

- **Found by**: the shell-reviewer.
- **Where**: `Settings::look` and `Watcher::new`, unverified shell.
- **What goes wrong**: a look ended at the first file it could not open,
  and a watch at the first directory, so a `network.require_tor` turned
  on in one profile's file was not heard while another's was broken.
- **Since**: D533, not landed before.
- **Would have caught it first**: F, random damage to the files of
  several scopes, where a scope whose own file is sound must hold what
  the file says.
- **Regression test**: `a_file_that_cannot_be_opened_holds_up_no_other`
  and `a_directory_that_is_not_there_ends_no_watch` in
  `crates/kyubi-settings/tests/look.rs`.
- **Fixed by**: this entry's commit.

### B532. 2026-12-23, the status line repeats what a settings file says

- **Found by**: the shell-reviewer.
- **Where**: `kyubi_ui::live_files`, unverified shell.
- **What goes wrong**: the message about a mistake was the reader's own,
  which quotes the key as written, and a key may be a user or room ID.
  The status line is in the automation's snapshot, which holds none.
- **Since**: D533, not landed before.
- **Would have caught it first**: L, with settings files that hold
  planted IDs at every place of a key and a value.
- **Regression test**:
  `live_files_tests::a_saved_file_is_read_again_and_a_mistake_is_said`.
- **Fixed by**: this entry's commit.

### B533. 2026-12-23, no saved file is read again on the first start of all

- **Found by**: an agent editing the files of a running app, before
  landing D533.
- **Where**: `kyubi_ui::live_files::install`, unverified shell.
- **What goes wrong**: the first start makes `<config>` while it writes
  the schemas, after the watch was asked for. Only directories that are
  there are watched, so none was, and nothing said so: an empty list
  looked like the list before.
- **Since**: D533, not landed before.
- **Would have caught it first**: D, with a file saved after each start
  and its value expected in the running app.
- **Regression test**: `edit_settings` in
  `crates/kyubi-e2e/tests/gui.rs`.
- **Fixed by**: this entry's commit.

### B540. 2026-12-23, an account that connects directly is said to use new Tor circuits

- **Found by**: the `shell-reviewer`, before the landing of D540 to
  D544; it never reached `master`.
- **Where**: `kyubi-ui`'s `workspace::reroute`, unverified shell.
- **What goes wrong**: "Connect as before", and another address for the
  same kind of connection, were announced as "through new Tor circuits",
  since the text was guessed from the connection's kind being the same.
- **Since**: the first version of the account's page, the same day.
- **Would have caught it first**: none: that a sentence is true is
  judged by who wrote it. The change's own tests (E) had not read it.
- **Regression test**: `kyubi-ui`'s `workspace::account_page_tests`:
  `a_new_actor_is_told_as_what_it_is_for`.
- **Fixed by**: this entry's commit: the text follows what was asked
  for.

### B541. 2026-12-23, the devices listed are not the selected account's

- **Found by**: the `shell-reviewer`, before the landing of D540 to
  D544; it never reached `master`.
- **Where**: `kyubi-ui`'s `workspace::account_manager`, unverified
  shell.
- **What goes wrong**: with one account's devices listed, an action that
  named another account selected that one and left the list, whose "Sign
  out all others" still meant the first.
- **Since**: the first version of the account's page, the same day.
- **Would have caught it first**: a workspace walk
  ([W](#checks-the-entries-call-for)) over an account manager, judged by
  "what a panel shows and what its buttons act on is one account". The
  walk does not judge that.
- **Regression test**: `kyubi-ui`'s `workspace::account_page_tests`:
  `the_list_is_the_selected_accounts`.
- **Fixed by**: this entry's commit: every selection drops another
  account's list.

### B542. 2026-12-23, an account left stopped starts in the open by itself

- **Found by**: the `shell-reviewer`, before the landing of D540 to
  D544; it never reached `master`.
- **Where**: `kyubi-matrix::account::{restart, manager}`, unverified
  shell.
- **What goes wrong**: an account whose change from `direct` could not
  be written stays stopped (AE-3). Moving it to another profile, also in
  vain, or connecting its profile again started it directly.
- **Since**: the first version of the account's page, the same day.
- **Would have caught it first**: a workspace walk
  ([W](#checks-the-entries-call-for)) with writes that fail, judged by
  AE-3 over every start and not only the restart's own.
- **Regression test**: `kyubi-matrix`'s `tests/edit_account.rs`:
  `a_connection_that_cannot_be_written_leaves_the_account_stopped`.
- **Fixed by**: this entry's commit: the manager holds such accounts for
  as long as it runs, and lists them as stopped.

### B543. 2026-12-23, `network.require_tor` misses an account between two actors

- **Found by**: the `shell-reviewer`, before the landing of D540 to
  D544; it never reached `master`.
- **Where**: `kyubi-matrix::account::restart` and `kyubi-ui`'s
  `workspace::require_tor`, unverified shell.
- **What goes wrong**: a restart kept the settings it began with. Turned
  on while the old actor ended, the setting stopped only that one, and
  the next connected without Tor until another setting was written.
- **Since**: the first version of the account's page, the same day.
- **Would have caught it first**: an interleaving test
  ([C](#checks-the-entries-call-for)) of a settings write and a restart,
  judged by NP-4.
- **Regression test**: `kyubi-matrix`'s `tests/edit_account.rs`:
  `require_tor_reaches_an_account_that_restarts`.
- **Fixed by**: this entry's commit: the restart hears of it, and the
  window checks each new actor.

### B544. 2026-12-23, a deactivation that was sent is forgotten with its panel

- **Found by**: the `shell-reviewer`, before the landing of D540 to
  D544; it never reached `master`.
- **Where**: `kyubi-ui`'s `workspace::deed_dialog`, unverified shell.
- **What goes wrong**: closing the panel, or `escape` in the moment
  before the actor said that the request was out, dropped the question.
  Its end was never told, and the account could be restarted or removed
  under it.
- **Since**: the first version of the account's page, the same day.
- **Would have caught it first**: a workspace walk
  ([W](#checks-the-entries-call-for)) that closes panels between a
  request and its answer, judged by "every request that cannot be taken
  back has an outcome that is told" (AE-10).
- **Regression test**: `kyubi-ui`'s `workspace::account_page_tests`:
  `a_yes_cannot_be_taken_back`, `a_request_outlives_its_panel`.
- **Fixed by**: this entry's commit: the window keeps what is out by
  itself, from the yes on, and the actor counts as busy.

### B545. 2026-12-23, an account that is being removed can be started again

- **Found by**: the `shell-reviewer`, before the landing of D540 to
  D544; it never reached `master`.
- **Where**: `kyubi-ui`'s `workspace::reroute`, unverified shell.
- **What goes wrong**: "Connect as before" by name did not ask whether
  something else was changing the account, so that an actor could start
  on stores that a removal was deleting.
- **Since**: the first version of the account's page, the same day.
- **Would have caught it first**: a workspace walk
  ([W](#checks-the-entries-call-for)) that runs every action while a
  removal runs, judged by "one act on an account at a time".
- **Regression test**: `kyubi-ui`'s `workspace::account_page_tests`:
  `an_unsettled_account_opens_nothing`,
  `an_actor_for_a_removed_account_is_stopped`.
- **Fixed by**: this entry's commit: it is refused, and an actor that
  comes too late is stopped.

### B546. 2026-12-23, an account without a network waits for its list of devices

- **Found by**: the `shell-reviewer`, before the landing of D540 to
  D544; it never reached `master`.
- **Where**: `kyubi-matrix::account::actor`, unverified shell.
- **What goes wrong**: before the devices were asked for, the actor's
  own loop asked the server a second question, whose answer nobody used,
  with the SDK's retries. Offline, an account without a cross-signing
  identity did nothing else until that gave up.
- **Since**: the first version of the account's page, the same day.
- **Would have caught it first**: a faulty network
  ([N](#checks-the-entries-call-for)) with random commands, judged by "a
  command that needs no server is answered within its bound".
- **Regression test**: none: the question is gone.
- **Fixed by**: this entry's commit: nothing about the devices is
  awaited in the loop.

### B547. 2026-12-23, a refusal for what is still being sent is remembered for ever

- **Found by**: the `shell-reviewer`, before the landing of D540 to
  D544; it never reached `master`.
- **Where**: `kyubi-ui`'s `workspace::reroute`, unverified shell.
- **What goes wrong**: the first try to reconnect an account that is
  sending is refused, and the second goes ahead. The second could come
  hours later, while something else was being sent.
- **Since**: the first version of the account's page, the same day.
- **Would have caught it first**: none that is general: the design gives
  the time limit for a profile's end, and one sentence did not say it
  for this.
- **Regression test**: none.
- **Fixed by**: this entry's commit: the limit of 30 s that `stage.rs`
  has.

### B548. 2026-12-26, a device's name cannot be cleared, and the refusal does not say what to do

- **Found by**: the owner, using the app.
- **Where**: `kyubi-matrix`'s `account::device::rename_step` and the
  account manager's rename dialog, unverified shell.
- **What goes wrong**: "Rename" with nothing in the field answers
  "Device not renamed: the name is empty". The rule behind it (D23) is
  about names kyubi would send by itself; the user is given no way to do
  what they asked for, nor told of one.
- **Since**: 2026-12-07, the first version of the dialog.
- **Would have caught it first**: a walk through each refusal with the
  question "what does the user do next?", as
  [D200](architecture.md#decision-records) asks of a UI change.
- **Regression test**: `a_devices_name_is_taken_away_after_a_question`
  in `kyubi-ui` and `a_name_is_taken_away_as_far_as_the_server_can` in
  `kyubi-matrix`.
- **Fixed by**: this entry's commit
  ([D545](architecture.md#decision-records)).

### B549. 2026-12-26, the end of a rename asks another account's homeserver for its devices

- **Found by**: the `shell-reviewer`, before the landing of D545.
- **Where**: `kyubi-ui`'s `workspace::account_manager::renamed`,
  unverified shell.
- **What goes wrong**: a rename is sent for one account, its dialog
  closed, and another account's devices are opened in the same panel.
  When the rename is over the panel asks for the list it shows, which is
  the other account's. That homeserver gets a request right after the
  first one's last, which ties the two accounts in time (D11).
- **Since**: 2026-12-23, the list of devices (D543).
- **Would have caught it first**: a random run of the window's steps
  over two accounts that counts each account's commands: an answer for
  one gives the other none.
- **Regression test**: `a_rename_asks_no_other_account_for_its_list`.
- **Fixed by**: this entry's commit.

### B550. 2026-12-23, the palette lists commands that have nothing to do with what is typed, before the one meant

- **Found by**: the owner, using the app: `logs` listed "Open accounts"
  and "Add an account" before "Open the log", and eight commands without
  a log after it.
- **Where**: `kyubi-ui::palette`, unverified shell, in what it asked of
  `keys::rank`, which is verified and did as specified.
- **What goes wrong**: a command was matched letter by letter over its
  title, its hidden words, its group and its action's name as one
  string. A few letters are scattered over most such strings, many of
  them score the same, and equal scores stand in the table's order.
- **Since**: the palette's table (D165, 2026-12-22), whose hidden words
  made the strings long.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)), had they asked, for each word of
  each title in the table, that a command with the word in its title
  comes first and that every command listed has the word. They asked for
  the first entry of eight chosen queries.
- **Regression test**:
  `palette_tests::a_word_lists_only_the_commands_that_have_it`, and
  `command_search_tests`.
- **Fixed by**: this entry's commit (D550, component 122).

### B551. 2026-12-23, a name typed in full is listed after names that only have its letters

- **Found by**: the owner, using the `@` menu, who asked for exact
  matches first.
- **Where**: `keys::rank` in `kyubi-core`, verified, whose specification
  said so (KT-11), and what `kyubi-ui`'s lists made of it.
- **What goes wrong**: a letter gave one point, one beside the letter
  before it two and one at the start three, whatever stood between them.
  `ann` scored the same for "Ann" and "Annette", and the start of a
  second word no more than a part inside one. In the `@` menu every name
  with the letters anywhere stood before the person whose user ID was
  typed in full, and in the switcher before a room's alias; a "#" or an
  emoji before a name took its start away.
- **Since**: KT-11 (2026-11-29).
- **Would have caught it first**: a table of the design's sentences in
  values ([V](#checks-the-entries-call-for)) with an exact name, a
  longer one and a scattered one in one list. The specification had no
  sentence about any of the three.
- **Regression test**: `name_rank_tests` and the view tests
  `people_stand_by_fit_and_then_by_who_wrote_last` and
  `rooms_stand_by_fit_and_then_by_the_last_message`.
- **Fixed by**: D551 (KT-23 to KT-27) and this entry's commit.

### B560. 2026-12-23, `ctrl-w enter` in the composer's Normal mode sends the draft

- **Found by**: the `shell-reviewer`, before Vim's modes landed.
- **Where**: `kyubi-ui::keymap` and `workspace/vim.rs`, unverified
  shell.
- **What goes wrong**: `ctrl-w` waits for the key of a window command.
  GPUI runs a key that completes no sequence by itself, so `enter` sent,
  `escape` cancelled the edit or the reply, and `a` went to Insert. The
  engine drops such keys behind its own commands (VI-1).
- **Since**: the branch of Vim's modes (D560), which never landed so.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) under Vim's keys, pressing the
  beginning of a sequence and any key, judged by: a key that completes
  no command sends nothing and leaves the draft and the mode. The walk
  has only the presets' keys.
- **Regression test**:
  `view_tests::vim::a_key_that_ends_no_sequence_does_nothing`.
- **Fixed by**: this entry's commit.

### B561. 2026-12-23, `vim::Press` with several keys goes on in a field that lost the keyboard

- **Found by**: the `shell-reviewer`, before Vim's modes landed.
- **Where**: `kyubi-ui::workspace::vim`, unverified shell.
- **What goes wrong**: the action found its field once. With text of
  another profile's account on the clipboard, `p enter` opened the
  question of D351 and then sent the draft without waiting for the
  answer; `k x` went to the messages and deleted a character behind
  them. `kyubi-ctl do` and a user's keymap reach it.
- **Since**: the branch of Vim's modes (D560), which never landed so.
- **Would have caught it first**: two outputs that must agree
  ([W](#checks-the-entries-call-for)): random keys pressed one by one,
  and the same given to `vim::Press` at once, leave the same workspace.
  It does not exist.
- **Regression test**:
  `view_tests::vim::press_stops_where_the_keys_would_leave` and
  `view_tests::wrong_account::vims_put_asks_and_registers_stay_an_accounts`.
- **Fixed by**: this entry's commit.

### B562. 2026-12-23, `ctrl-w` in Insert closes the tab with `composer_only`

- **Found by**: the `shell-reviewer`, before Vim's modes landed.
- **Where**: `kyubi-ui::keymap`, unverified shell.
- **What goes wrong**: on Windows and Linux, over the `kyubi` preset
  with `keymap.modal_scope` at `composer_only`, the preset's binding of
  `ctrl-w` was bound after the mode's and won: the tab closed where a
  word should have been deleted.
- **Since**: the branch of Vim's modes (D560), which never landed so.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)), had they pressed each key of the
  table of modes in both scopes. They looked for the row in the table.
- **Regression test**: `view_tests::vim::composer_only_has_the_modes`.
- **Fixed by**: this entry's commit.

### B563. 2026-12-23, a draft given to a composer while an input method composes is taken back

- **Found by**: the `shell-reviewer`, before Vim's modes landed.
- **Where**: `kyubi-ui::workspace::vim`, unverified shell.
- **What goes wrong**: the note that a field was given another draft was
  used up by a frame in which an input method composed, and the modes
  learned nothing of the draft. When the composition ended in Normal,
  they put back the text before it: that of an edit just cancelled, say.
- **Since**: the branch of Vim's modes (D560), which never landed so.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with Vim's keys and compositions
  among its steps, judged by: what the modes hold equals what the field
  holds. The walk has neither.
- **Regression test**:
  `view_tests::vim::a_draft_given_while_composing_is_new`.
- **Fixed by**: this entry's commit.

### B564. 2026-12-25, two refusals name a key that the default keymap has not

- **Found by**: reading, while the modules' `space` sequences were moved
  to the Vim keys (D564).
- **Where**: `kyubi-ui`, `workspace/pins.rs` and
  `workspace/space_edit.rs`, unverified shell.
- **What goes wrong**: going to a pinned message with the list closed
  says "show the pinned messages first (space o p)", and removing a
  suggested child of another space names `space o b`. Without Vim keys
  the first sequence does nothing.
- **Since**: D119 (2026-12-20), which took the `space` sequences out of
  the default preset.
- **Would have caught it first**: a test over every text the interface
  shows that names a key: the key is bound in the keymap in force, or
  the text takes it from there, as the tooltips do. It does not exist.
- **Regression test**: none; neither text names a key any more.
- **Fixed by**: this entry's commit.

### B565. 2026-12-26, a change of the keymap's settings does nothing until the next start

- **Found by**: the owner, who chose Vim's keys in the settings.
- **Where**: `kyubi-ui`'s `keymap.rs` and `kyubi`'s `main.rs`,
  unverified shell.
- **What goes wrong**: the settings and the file show the new value, and
  the keys stay as they were. Nothing in the settings says that it takes
  a restart; the design's document did.
- **Since**: D50's preset setting, 2026-12-07.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with a change of any setting among
  its steps, judged by: what the settings claim is what is running.
- **Regression test**:
  `keymap::live::tests::a_changed_preset_binds_what_a_start_binds` and
  `view_tests::vim::the_modes_come_and_go_with_the_preset`.
- **Fixed by**: this entry's commit (D565).

### B566. 2026-12-26, letters and `ctrl-w` still act in the `standard` preset

- **Found by**: the owner: `t` on a message opened a thread, and
  `ctrl-w` waited for one of Vim's window keys.
- **Where**: the feature modules' bindings of `kyubi-feature-threads`,
  `-spaces` and `-polls`, and `kyubi-ui`'s `keymap.rs`, unverified
  shell.
- **What goes wrong**: the preset is described as one without bare
  letters, but only the core's table was held to it. `shift-l` in the
  space browser asked to leave a space, and `q` closed a thread.
- **Since**: the modules' first keys, 2026-12-06; Q202 and Q203 had
  asked about them.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): the preset's rule read against
  every binding, whoever makes it. The test of 2026-12-07 read the
  core's table alone.
- **Regression test**: `standard_has_no_bare_key_and_no_sequence` in
  `crates/kyubi/src/features.rs`.
- **Fixed by**: this entry's commit (D568).

### B567. 2026-12-26, with Vim's keys a text field keeps the window keys away

- **Found by**: the owner.
- **Where**: `kyubi-ui`'s `keymap.rs` and `workspace/new_tab.rs`,
  unverified shell.
- **What goes wrong**: once a filter or a search has the keyboard,
  `ctrl-w` and `ctrl-u` do what the preset below had for them or
  nothing. In a new tab `escape` led nowhere, so the window keys were
  out of reach until another panel was clicked.
- **Since**: D560, 2026-12-23; the new tab's part since D105.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) under Vim's keys, judged by:
  wherever it ends, a few presses of `escape` lead to where `ctrl-w`
  leads.
- **Regression test**: the walk itself (`has_a_way_out`), and
  `view_tests::vim::a_new_tabs_filter_is_left_for_its_list`.
- **Fixed by**: this entry's commit (D567).

### B568. 2026-12-26, a dock's keys look past the group its rooms open in

- **Found by**: the verus-auditor, on the specification of where text
  typed outside a field goes (SL-14), before that landed.
- **Where**: `kyubi-ui`'s `workspace/history.rs` (`group_of_tabs`) and
  `workspace/navigator.rs` (`room_in_view`), unverified shell.
- **What goes wrong**: with a dock linked to a tab group (D17), the tab
  keys pressed in the dock moved through the tabs of the group that had
  the focus last, and the navigator marked that group's room as the one
  in view, while the rooms it opens go to the linked group.
- **Since**: the tab keys and the mark in the navigator themselves; only
  a layout with such a link shows it.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with links between panels, judged
  by: what a dock's key acts on is in the group its rooms open in.
- **Regression test**:
  `view_tests::standard::a_linked_dock_types_where_its_rooms_open`, by
  the same function.
- **Fixed by**: this entry's commit: `opens_in` answers for the tab
  keys, the mark and typed text alike.

### B569. 2026-12-27, the hints' labels outlive a press and lose the keys

- **Found by**: the random walk of the workspace, in a landing run with
  the features that were tried beside each other
  ([check ledger](check-ledger.md), 2026-12-27, "the random walk with
  the Vim preset in a landing run").
- **Where**: `kyubi-ui`'s `workspace/hints.rs`, unverified shell.
- **What goes wrong**: a press while hint mode's labels are up left them
  up. What opened next gave the keys back to them when it closed, and
  `escape` then gave the keys to what had them when the labels came, a
  panel that the press had replaced: no key worked until the next press.
  The overlay also took every press for itself, so a press on a text
  field did not go to the field.
- **Since**: hint mode (D122).
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)), had it refused a frame in which
  nothing has the keys. It does now.
- **Regression test**: `kyubi-ui`'s
  `walk_tests::a_press_ends_the_hints_and_leaves_a_way_out`.
- **Fixed by**: this entry's commit: a press ends the hints first, the
  overlay takes no press, and keys go back only to what is drawn.

### B1350. 2026-12-27, a menu gives the keys to a tab that is hidden by then

- **Found by**: the random walk of the workspace, over 120 seeds after
  the repair of B626 and B569.
- **Where**: `kyubi-ui`'s `workspace/context_menu.rs` and
  `workspace/quiet.rs`, unverified shell.
- **What goes wrong**: with a menu open over a new tab, `ctrl-tab` or
  another key shows the next tab under it. When the menu closed, it gave
  the keys back to the field of the tab before, which no frame draws, so
  no key worked until the next press. The dialog for quiet hours and
  mutes closes in the same way.
- **Since**: the menus and that dialog.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)) with more seeds than the one that
  CI runs.
- **Regression test**: `kyubi-ui`'s
  `walk_tests::a_menu_gives_the_keys_to_the_tab_that_is_shown_now`. The
  dialog has none of its own.
- **Fixed by**: this entry's commit: both give the keys back only to
  what is drawn, and else to the focused panel.

### B1351. 2026-12-27, a search opened over a list cannot be left by `escape`

- **Found by**: the random walk of the workspace, over 160 seeds after
  the repair of B1350.
- **Where**: `kyubi-ui`'s `workspace/search.rs`, unverified shell.
- **What goes wrong**: a search opened while the list of layouts or the
  palette is open left that list open. While one is open the workspace
  gives the keys to no panel, so `escape` in the search's field did
  nothing, and with Vim's keys no window key could be reached.
- **Since**: the search panel (D360).
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)) with more seeds than the one that
  CI runs.
- **Regression test**: `kyubi-ui`'s
  `walk_tests::a_search_closes_the_list_it_was_opened_over`.
- **Fixed by**: this entry's commit: a search closes the list first.

### B1352. 2026-12-27, a panel that goes can still keep the keys

- **Found by**: the random walk of the workspace on Windows, seed 29 of
  60, on the repair of B626.
- **Where**: `kyubi-ui`'s `workspace.rs`, unverified shell.
- **What goes wrong**: as B626, more rarely. When GPUI said that the
  focus was lost, the workspace asked whether anything has it. Something
  can hold the handle of the element that went for a moment longer, so
  the workspace left the keys with an element that no frame draws.
- **Since**: the repair of B626.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)) with more seeds than the one that
  CI runs.
- **Regression test**: `kyubi-ui`'s
  `walk_tests::keys_that_a_gone_panel_still_holds_go_to_another`.
- **Fixed by**: this entry's commit: the workspace asks whether what has
  the focus is drawn.

### B570. 2026-12-23, one HTML tag in a Markdown file holds a thread up for 44 seconds

- **Found by**: a hostile file among the change's own tests, before it
  landed (check ledger, 2026-12-23, "hostile Markdown files").
- **Where**: `kyubi-matrix::markdown_file`, unverified shell, in what it
  counted for `markdown_view`, which is verified.
- **What goes wrong**: the bound on raw HTML counted tags. html5ever
  compares each attribute of a tag with all before it, so one tag with
  52,000 attributes was one piece and took 44 s.
- **Since**: the function's first version, the same day.
- **Would have caught it first**: a fuzzer
  ([F](#checks-the-entries-call-for)) over Markdown up to 256 KiB with a
  bound on the time of one input. It does not exist; the fuzzers judge
  no panic, round trips and limits.
- **Regression test**: `markdown_file`'s test of hostile files, which
  bounds the time of each.
- **Fixed by**: this entry's commit: a tag with more than 100 spaces,
  slashes and quotes counts as that many pieces.

### B571. 2026-12-23, the images of a Markdown file leave no trace

- **Found by**: an agent looking at a document in the running app,
  before it landed.
- **Where**: `kyubi-ui`'s `rich_rows::document`, unverified shell.
- **What goes wrong**: the sanitizer keeps an image whose address is a
  homeserver's and drops any other with its description, as a message
  needs. A file's images are all elsewhere, so none was mentioned,
  though D571 says that an image shows its description.
- **Since**: the module's first version, the same day.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)), had they gone through D571
  sentence by sentence.
- **Regression test**:
  `rich_rows::document::tests::a_document_is_drawn_in_bounded_parts`.
- **Fixed by**: this entry's commit.

### B572. 2026-12-23, a Markdown file of one paragraph stops the window for seconds

- **Found by**: an agent timing hostile files in the running app, before
  it landed: 3.5 s for 255 kB in a development build.
- **Where**: `kyubi-ui`'s `rich_rows::document`, unverified shell.
- **What goes wrong**: the list draws only the blocks in sight, but a
  block is laid out whole on the window's thread, and one block can be
  the whole file.
- **Since**: the module's first version, the same day.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)), had they bounded the size of what
  one item of the list draws. The view tests draw hostile files, but
  with a text system that measures nothing.
- **Regression test**:
  `rich_rows::document::tests::a_document_is_drawn_in_bounded_parts`.
- **Fixed by**: this entry's commit: a paragraph over 8 KiB and a block
  of code over 32 KiB are drawn in parts. A single link or table cell of
  that size is still one part.

### B573. 2026-12-23, markup in quoted values leads the bounds of a Markdown file astray

- **Found by**: the `shell-reviewer`, before it landed.
- **Where**: `kyubi-matrix::markdown_file` and `kyubi-ui`'s
  `rich_rows::document`, unverified shell.
- **What goes wrong**: the count of a file's HTML reads every `<`. An
  end tag inside a quoted value closes nothing for html5ever and made
  the depth too small. A `<` inside a value began the count of a tag's
  parts anew, so B570's fix was walked round. And a table was one item
  of the list however many cells it had, up to about 30,000.
- **Since**: the first versions of both, the same day.
- **Would have caught it first**: a fuzzer
  ([F](#checks-the-entries-call-for)) over Markdown with a bound on time
  and memory, as for B570. It does not exist.
- **Regression test**:
  `html::tests::a_bound_changes_nothing_or_gives_up`, the new files in
  `markdown_file::tests::hostile_files_are_read_in_time` and
  `rich_rows::document::tests::a_long_table_is_drawn_in_parts`.
- **Fixed by**: this entry's commit: the parser is stopped by the nodes
  it has made and by the time, whatever the count said, and a table is
  drawn in parts.

### B580. 2026-12-23, a small picture somebody sends can take gigabytes and end kyubi

- **Found by**: the `shell-reviewer`, on the change that shows metadata
  (D580). On `master` the preview of an image reached it too, which
  reads the orientation from the same block.
- **Where**: `kyubi-media`'s readers of EXIF, unverified shell, through
  `kamadak-exif` 0.6.2, which has no limits.
- **What goes wrong**: a block of 64 KB may name millions of entries,
  since its directories may overlap, and any number of entries may point
  at the same bytes, each getting a copy. An allocation that fails
  aborts the process.
- **Since**: the strip of attachments, and the previews (D190).
- **Would have caught it first**: a fuzzer
  ([F](#checks-the-entries-call-for)) of the preview's decoder, judged
  by the memory it may take for its input's size. The `attachment`
  target runs over these readers, but random bytes hardly make
  directories that overlap, and it has only the fuzzer's own limit.
- **Regression test**: `kyubi-media`'s
  `a_block_that_would_fill_the_memory_is_refused`, and `exif_block`'s
  property tests.
- **Fixed by**: this entry's commit: every block is walked first, and
  one that names more than 4,096 entries or 1 MiB of values is not read.

### B581. 2026-12-23, a picture of many small parts takes minutes to list

- **Found by**: the `shell-reviewer`, on the change of D580.
- **Where**: `kyubi-media`'s `parts`, `inventory` and `traces`,
  unverified shell.
- **What goes wrong**: for each part of a file all the parts were
  searched, or the file was copied once more. A file of some megabytes
  can have a million parts.
- **Since**: the strip of attachments, for files the user picks; D580
  would have let other people's files reach it.
- **Would have caught it first**: a fuzzer
  ([F](#checks-the-entries-call-for)) that repeats parts of valid files,
  judged by a limit on the time for the input's size.
- **Regression test**: `kyubi-media`'s
  `a_file_of_many_parts_is_read_quickly`.
- **Fixed by**: this entry's commit: one pass over the parts.

### B582. 2026-12-23, the library that reads a video logs where it was taken

- **Found by**: the `shell-reviewer`, on the change of D580.
- **Where**: `nom-exif`, as `kyubi-media`'s `inventory` calls it. It
  writes what it parses through `tracing` at the debug level, the
  coordinates included.
- **What goes wrong**: with debug records on, reviewing a video before
  sending it put its coordinates into kyubi's log.
- **Since**: the inventory of videos in the review of attachments.
- **Would have caught it first**: planted data
  ([L](#checks-the-entries-call-for)): a session with every level on,
  judged by "no record carries a planted byte".
- **Regression test**: `kyubi-media`'s `nothing_of_a_file_is_logged`.
- **Fixed by**: this entry's commit: the parsers run with no subscriber.

### B583. 2026-12-23, a deleted picture of the user's own is still downloaded

- **Found by**: the `shell-reviewer`; it never reached `master`.
- **Where**: `kyubi-matrix`'s `account/file_facts.rs`, unverified shell.
- **What goes wrong**: a picture whose message was deleted while it
  waited for its check was downloaded all the same.
- **Since**: the same change (D581).
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): D581 has the rules asked again
  after the wait, and no test deleted the message meanwhile.
- **Regression test**: `kyubi-matrix`'s `file_facts`, a deleted picture.
- **Fixed by**: this entry's commit.

### B584. 2026-12-23, the window and the account disagree on whether a file's details are open

- **Found by**: the `shell-reviewer`; it never reached `master`.
- **Where**: `kyubi-matrix`'s `account/file_facts.rs` and `kyubi-ui`'s
  `workspace/file_facts.rs`, unverified shell.
- **What goes wrong**: an answer to an earlier look, taken before the
  details were opened, took their contents away again; and closing them
  was not told to the account, which went on reading that file.
- **Since**: the same change (D580).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with answers that arrive late, by
  "what is drawn agrees with the panel's `Snapshot`".
- **Regression test**: `kyubi-matrix`'s `file_facts` (a look goes by
  whether the details are open now) and `kyubi-ui`'s
  `the_details_open_by_key_and_close_again`.
- **Fixed by**: this entry's commit.

### B585. 2026-12-23, the user's own pictures are fetched although they are here

- **Found by**: the `shell-reviewer`; it never reached `master`.
- **Where**: `kyubi-matrix`'s `account/file_facts.rs`, unverified shell.
- **What goes wrong**: a picture sent encrypted from this computer was
  fetched back to be checked, and one of a type kyubi cannot read was
  fetched again after every start. Each is a request that a homeserver
  can tell kyubi by (D23).
- **Since**: the same change (D581).
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): D581 says a picture is fetched
  once, and the tests tried it for an unencrypted JPEG alone.
- **Regression test**: `kyubi-matrix`'s `file_facts`, an encrypted
  picture sent from here and an unreadable one.
- **Fixed by**: this entry's commit.

### B586. 2026-12-23, reading a saved file's metadata could fail the save

- **Found by**: the `shell-reviewer`; it never reached `master`.
- **Where**: `kyubi-matrix`'s `account/downloads.rs`, unverified shell.
- **What goes wrong**: a file was read for its metadata before it was
  handed to the save, so a parser that panicked lost the file, and a
  large one was copied in memory.
- **Since**: the same change (D580).
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)), with a damaged file saved while
  its details are open.
- **Regression test**: none for the panic, which no input is known to
  cause; the order is in the code's comment.
- **Fixed by**: this entry's commit: the file is made ready first, and a
  panic in a parser counts as "cannot be read".

### B587. 2026-12-23, a file's details open out of sight

- **Found by**: an agent looking at the running app; it never reached
  `master`.
- **Where**: `kyubi-ui`'s `workspace/file_facts.rs`, unverified shell.
- **What goes wrong**: under a tall picture the details opened below the
  edge of the panel, and `g m` seemed to do nothing. GPUI's
  `Window::request_autoscroll` is no way out: its list then lays out its
  rows twice in one frame, and a development build stops at a duplicate
  accessibility node.
- **Since**: the same change (D580).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), had it a rule that what an action
  opened is in view.
- **Regression test**: `kyubi-ui`'s
  `opened_details_are_scrolled_into_view`.
- **Fixed by**: this entry's commit.

### B588. 2026-12-23, in a narrow panel a file's details are cut into single letters

- **Found by**: an agent looking at the running app; it never reached
  `master`.
- **Where**: `kyubi-ui`'s `workspace/file_facts.rs`, unverified shell.
- **What goes wrong**: with two panels side by side the kinds kept their
  width, and each value stood beside its box, one letter to a line.
- **Since**: the same change (D580).
- **Would have caught it first**: a check of text geometry
  ([G](#checks-the-entries-call-for)) at random panel widths, judged by
  "every text of a line lies within the line's box".
- **Regression test**: `kyubi-ui`'s
  `a_narrow_panel_draws_values_under_their_kinds`.
- **Fixed by**: this entry's commit: a value goes under its kind.

### B589. 2026-12-23, without random bytes a file stays unsent and nobody says why

- **Found by**: the shell-reviewer (D90), before landing; it never
  reached `master`.
- **Where**: `kyubi-ui`'s `workspace/attachment_review.rs` and
  `workspace/broadcast.rs`, unverified shell.
- **What goes wrong**: with `random` chosen and no random bytes from the
  system, the review dialog said "Ready to send" and the send was
  refused by the account. In a send to several rooms such a room was
  said to refuse what the file holds, and could not be tried again. The
  file never went out under another name (AT-46).
- **Since**: the same change (D583).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with every fallible dependency
  failing in turn, the system's random bytes among them.
- **Regression tests**: `kyubi-ui`'s
  `a_file_without_random_bytes_is_not_sent_at_random` and
  `a_file_goes_to_several_rooms_under_the_name_chosen`.
- **Fixed by**: this entry's commit: both places say that there is no
  random name, and the room can be tried again.

### B590. 2026-12-23, a second press on "Restore the default" empties the rooms' own values

- **Found by**: the `shell-reviewer` (D90), before the feature landed.
- **Where**: `kyubi-ui`'s `workspace/privacy.rs`, unverified shell.
- **What goes wrong**: a setting is less safe for the account and in
  single rooms. "Restore the default" was the first thing to do about it
  and "Reset the rooms" the second, so once the default was back the
  second had become the first: another `enter`, or the second click of a
  double one, took every room's own value out, which nothing brings
  back.
- **Since**: the privacy dashboard (D590), not landed before.
- **Would have caught it first**: the workspace walk with settings that
  rooms change too, pressing a key twice, judged by a new rule: a second
  press of a key never does more than the first said
  ([W](#checks-the-entries-call-for)). The walk has neither.
- **Regression test**: `a_less_safe_setting_goes_back_to_its_default`.
- **Fixed by**: this entry's commit: resetting the rooms is never the
  first way.

### B591. 2026-12-23, the dashboard ignores what the store hears of devices after a check

- **Found by**: the `shell-reviewer` (D90), before the feature landed.
- **Where**: `kyubi-ui`'s `workspace/privacy.rs`, unverified shell.
- **What goes wrong**: once the homeserver was asked, its list of
  devices stood until the next check. A device signed in later was
  missing, a renamed one kept its old name, and one that lost its
  signature still counted as signed.
- **Since**: the privacy dashboard (D590), not landed before.
- **Would have caught it first**: random changes of the store between
  checks, judged by "the list is the one a window opened now would make"
  ([W](#checks-the-entries-call-for)). It does not exist.
- **Regression test**: `the_store_goes_on_after_a_check` and
  `kyubi-matrix`'s `the_list_follows_the_store`.
- **Fixed by**: this entry's commit: the list follows what changed in
  the store since it was asked for.

### B592. 2026-12-23, a display name that could not be read is compared with nothing, silently

- **Found by**: the `shell-reviewer` (D90), before the feature landed.
- **Where**: `kyubi-matrix`'s `account/avatars.rs` and `linked.rs`,
  unverified shell.
- **What goes wrong**: the name is read once, when the account starts.
  Where that failed, no account was found to share it, and the dashboard
  did not say that it had not looked.
- **Since**: the privacy dashboard (D590), not landed before.
- **Would have caught it first**: random faults while accounts start,
  judged by "once they stop, every name is known or said to be unknown"
  ([N](#checks-the-entries-call-for)). The runs look at messages only.
- **Regression test**: `a_check_records_the_name` and
  `what_is_not_known_is_said`.
- **Fixed by**: this entry's commit: a check reads the name again, and
  the dashboard says which names it does not know.

### B593. 2026-12-23, a change in another profile does not reach the dashboard

- **Found by**: the `shell-reviewer` (D90), before the feature landed.
- **Where**: `kyubi-ui`'s `workspace/privacy.rs`, unverified shell.
- **What goes wrong**: an account of another profile starts, leaves or
  gets rooms after the list was made. The findings across profiles, and
  their number in the status bar, stayed as they were until something
  changed in the window's own profile.
- **Since**: the privacy dashboard (D590), not landed before.
- **Would have caught it first**: the workspace walk over two profiles
  with events of both, judged by "the list is the one a window opened
  now would make" ([W](#checks-the-entries-call-for)). The walk has one
  profile.
- **Regression test**: `a_change_is_heard_once`; that the window listens
  has no test, since the windows of the view tests have no account
  manager.
- **Fixed by**: this entry's commit: windows hear of every change of
  what accounts have in common.

### B594. 2026-12-23, a room that was joined by an invitation is not compared

- **Found by**: the `shell-reviewer` (D90), before the feature landed.
- **Where**: `kyubi-ui`'s `workspace/privacy.rs`, unverified shell.
- **What goes wrong**: the rooms were compared again when there were
  more or fewer of them. An accepted invitation changes a room that is
  already listed.
- **Since**: the privacy dashboard (D590), not landed before.
- **Would have caught it first**: the workspace walk, which accepts
  invitations, judged as for B593 ([W](#checks-the-entries-call-for)).
  It does not judge the dashboard.
- **Regression test**: `a_room_that_was_joined_is_compared`.
- **Fixed by**: this entry's commit: what counts is which rooms are
  joined.

### B595. 2026-12-23, a slow check brings back a time zone that was taken off

- **Found by**: the `shell-reviewer` (D90), before the feature landed.
- **Where**: `kyubi-ui`'s `workspace/privacy.rs`, unverified shell.
- **What goes wrong**: a check waits for three answers. The profile's
  was read before the user took the time zone off and told after it, so
  the finding came back until the next check.
- **Since**: the privacy dashboard (D590), not landed before.
- **Would have caught it first**: every order of a check's and a
  removal's answers, judged by the order they were asked in
  ([C](#checks-the-entries-call-for)). It does not exist.
- **Regression test**:
  `a_late_answer_does_not_bring_the_time_zone_back`.
- **Fixed by**: this entry's commit: a check that was under way at the
  removal says nothing of the time zone.

### B596. 2026-12-23, a button on a finding that has just left acts on the finding selected before

- **Found by**: the `shell-reviewer` (D90), before the feature landed.
- **Where**: `kyubi-ui`'s `workspace/privacy.rs`, unverified shell.
- **What goes wrong**: a button selects its line and then acts on the
  selection. Where the line had left since the last frame, the selection
  was refused and stayed on the line before, which was then dismissed,
  fixed or checked.
- **Since**: the privacy dashboard (D590), not landed before.
- **Would have caught it first**: the workspace walk with the list
  changing between a frame and a press, judged by "a press acts on
  nothing that is not drawn" ([W](#checks-the-entries-call-for)). The
  walk does so in other views, and this one has no findings there.
- **Regression test**: `a_press_on_a_line_that_left_acts_on_nothing`.
- **Fixed by**: this entry's commit: a refused selection selects
  nothing.

### B597. 2026-12-23, rooms are said to follow the account again and do not

- **Found by**: the `shell-reviewer` (D90), before the feature landed.
- **Where**: `kyubi-ui`'s `workspace/privacy_settings.rs`, unverified
  shell.
- **What goes wrong**: a room has a less safe value among its sealed
  settings and another in a text file or under a condition. Resetting
  took the first out and reported success, and the second still held.
- **Since**: the privacy dashboard (D590), not landed before.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)), had they given one room two
  values.
- **Regression test**: `a_room_that_keeps_another_value_is_not_reset`.
- **Fixed by**: this entry's commit: such a room counts among those that
  have to be changed by hand.

### B598. 2026-12-23, an edited connection does not reach the dashboard

- **Found by**: reading the merge of two features (the privacy dashboard
  and the account manager's editing), before the dashboard landed.
- **Where**: `kyubi-matrix`'s `account/restart.rs`, unverified shell.
- **What goes wrong**: the user gives an account another connection. An
  open dashboard, and the number in the status bar, still say that the
  account shares an address with another, until something else changes.
- **Since**: the merge of the privacy dashboard (D590) with the editing
  of accounts (D541), not landed before.
- **Would have caught it first**: the workspace walk with a step that
  edits an account's connection, judged by "the list is the one a window
  opened now would make" ([W](#checks-the-entries-call-for)). The walk
  has no such step.
- **Regression test**:
  `a_changed_connection_is_heard_by_the_privacy_dashboard`.
- **Fixed by**: this entry's commit: the restart says that what accounts
  have in common may have changed.

### B599. 2026-12-23, hint mode takes the keys from a dialog's field

- **Found by**: the workspace walk ([W](#checks-the-entries-call-for)),
  in the merge of the privacy dashboard with other features, whose new
  actions gave its fixed seed other steps.
- **Where**: `kyubi-ui`'s `workspace/hints.rs`, unverified shell.
- **What goes wrong**: hint mode begins in the navigator, and the dialog
  that creates or joins a room opens there while the labels are shown.
  Cancelling hint mode gives the keys to the navigator's own element, so
  what is typed does not reach the dialog's field.
- **Since**: the dialog (D177), which came after hint mode.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)), with more seeds.
- **Regression test**:
  `hint_mode_gives_the_keys_to_a_dialog_that_opened_meanwhile`.
- **Fixed by**: this entry's commit: hint mode asks the panel's rule who
  takes the keys.

### B610. 2026-12-23, the latest reply under a message names its writer by user ID

- **Found by**: an agent looking at the running app.
- **Where**: `kyubi-matrix`'s `ReadBy`, unverified shell.
- **What goes wrong**: the line under a thread's first message said
  "@name:server: text" where every message by the same person showed
  their display name. A sync brings the profiles of those who wrote
  messages it shows, and a thread's replies are not among them.
- **Since**: threads (M6).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judged by "one person has one
  name in a frame".
- **Regression test**: `kyubi-matrix`'s
  `readers::the_latest_to_reply_in_a_thread_is_named_by_the_member_list`.
- **Fixed by**: this entry's commit: the writer is asked of the store's
  member list, as readers are, and named anew when it changes.

### B611. 2026-12-23, after a restart a thread is gone from under its first message

- **Found by**: an agent looking at the running app.
- **Where**: `kyubi-matrix`'s `Roots`, unverified shell, over matrix-sdk
  0.20.1.
- **What goes wrong**: a message with a thread showed "3 replies" until
  Kyubi was started again, and then nothing, so that the thread could
  only be found in the list of threads. The SDK's event cache takes the
  server's summary off an event before it stores it, and makes none of
  its own for the threads it reads back.
- **Since**: threads (M6).
- **Would have caught it first**: random sequences of library calls
  ([R](#checks-the-entries-call-for)) with a restart among them, judged
  by "a room read back from the store has the rows it had".
- **Regression test**: `kyubi-matrix`'s
  `threads::a_root_without_its_summary_shows_the_replies_held`.
- **Fixed by**: this entry's commit: a message without a summary shows
  the replies the store holds.

### B612. 2026-12-23, a room opened at start shows the replies in threads among its messages

- **Found by**: an agent looking at the running app, in about one start
  of four.
- **Where**: `kyubi-matrix`'s actor, unverified shell.
- **What goes wrong**: a window opens its rooms at start. Where that
  came before the account had learned from its server that the threads
  module is active, the room listed every reply in a thread as a message
  of its own, with a quote and "in thread", until it was closed and
  opened again. Turning the module on or off left open rooms as they
  were too.
- **Since**: threads (M6).
- **Would have caught it first**: a check of interleavings
  ([C](#checks-the-entries-call-for)): a room opened before and after
  the module's answer has the same rows.
- **Regression test**: `kyubi-matrix`'s
  `readers::an_open_room_follows_the_threads_module`.
- **Fixed by**: this entry's commit: the actor builds the open rooms'
  timelines again when the answer changes.

### B613. 2026-12-23, a thread opened from a zoomed room gets too little of it

- **Found by**: the verus-auditor, reading the caller of RB-7; it never
  reached `master`.
- **Where**: `kyubi-ui`'s `Workspace::thread_share`, unverified shell.
- **What goes wrong**: the width a thread gets beside its room was
  reckoned from the width the room was drawn at. A zoomed room is drawn
  over its neighbours' place too, and opening the thread ends the zoom:
  of a room 500 px wide the thread got 212, though the list of threads
  the rest was kept for did not fit either way.
- **Since**: the same change (D613).
- **Would have caught it first**: a check of geometry at random window
  widths and layouts ([G](#checks-the-entries-call-for)), judged by "a
  new split gives neither side less than its least width while the other
  has more".
- **Regression test**: `kyubi-ui`'s
  `view_tests::room_sidebar::a_thread_from_a_zoomed_room_halves_it`.
- **Fixed by**: this entry's commit: a zoomed room's thread gets half.

### B614. 2026-12-23, in a thread opened again a deletion or an edit reaches another message

- **Found by**: the shell-reviewer, reading reactions in threads (D614).
- **Where**: `kyubi-matrix`'s `Keys::row`, unverified shell, over
  matrix-sdk-ui 0.20.1.
- **What goes wrong**: a row's key came from the item's number in its
  timeline. A thread closed and opened again gets a new timeline, which
  counts from the start, so the same keys then named other messages.
  What a panel or a question still held by key acted on whichever
  message had the key by then: a deletion of the third reply took back
  the fourth. A room's timelines were told apart by their generation; a
  thread's all had the same one.
- **Since**: editing and deleting in threads (D250).
- **Would have caught it first**: random sequences of library calls
  ([R](#checks-the-entries-call-for)) with timelines closed and opened
  among them, judged by "a key names one event for as long as the
  account runs".
- **Regression test**: `kyubi-matrix`'s
  `message_edits::a_thread_opened_again_keeps_its_rows` and
  `a_thread_s_event_keeps_its_key`.
- **Fixed by**: this entry's commit: each opening of a thread has a
  generation of its own, and an event keeps its key over all of them.

### B615. 2026-12-23, a press on a message that has just gone acts on the one selected before

- **Found by**: the shell-reviewer, reading reactions in threads (D614).
- **Where**: `kyubi-ui`'s `select_row` and `select_thread_row`,
  unverified shell.
- **What goes wrong**: a button on a message selects the message and
  then acts on the selected one. Where the message had gone since the
  last frame, the first step was refused and left the selection as it
  was, and the second reacted to, edited or asked to delete the message
  selected before. A script that selects and then acts did the same.
- **Since**: the buttons on a message (M6).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), with a record that removes a row
  between the draw and the press.
- **Regression test**: `kyubi-ui`'s
  `view_tests::thread_reactions::a_press_on_a_message_that_went_reacts_to_none`.
- **Fixed by**: this entry's commit: a refused selection leaves no
  message selected.

### B616. 2026-12-25, a thread shows its 30 newest messages and never an older one

- **Found by**: an agent working on replies, in the running app, in a
  thread of 32 replies.
- **Where**: `kyubi-ui`'s thread panels and `kyubi-matrix`'s `Threads`,
  unverified shell.
- **What goes wrong**: opening a thread loads its 30 newest messages.
  Nothing asked for more, so scrolling up ended there: the rest of a
  longer thread, its first message included, could not be read in the
  thread's panel, and nothing said that there was more.
- **Since**: thread panels (2026-12-03).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), against an account that holds
  more rows than it first gives: after enough scrolling up, every list
  of messages shows its first one.
- **Regression test**: `kyubi-ui`'s
  `view_tests::thread_paging::a_thread_scrolled_to_its_start_loads_older_messages`
  and `kyubi-matrix`'s
  `threads::a_long_threads_older_replies_load_by_the_page`.
- **Fixed by**: this entry's commit: a thread panel asks for older
  messages as a room's timeline does.

### B620. 2026-12-23, a comment that begins `/*/` is taken for a whole one

- **Found by**: a new property test of settings text (random JSONC, TOML
  and YAML texts, edited and changed back); it never reached a user that
  we know of.
- **Where**: `kyubi-settings`' `edit::skip_trivia`, unverified shell.
- **What goes wrong**: in a settings file, `/*/` opens a comment and
  does not close it. The planner of an edit took it for a whole comment,
  so it read what follows as text of the file. It then left behind a
  line it should have removed. The check after each edit refuses a text
  that says something else, so no setting was changed by it.
- **Since**: the first edits of settings files that keep comments.
- **Would have caught it first**: a round trip over random texts with
  random comments ([F](#checks-the-entries-call-for)): a value that is
  set and removed again leaves the text as it was. It exists since this
  entry (`text::a_text_comes_back_as_it_was_typed`).
- **Regression test**: `kyubi-settings`'
  `jsonc::tests::a_comment_that_starts_with_a_slash_is_skipped_whole`.
- **Fixed by**: this entry's commit.

### B622. 2026-12-23, closing the window loses the last save of a text

- **Found by**: the `shell-reviewer`, in the review of the editing
  before it landed (D622).
- **Where**: `kyubi-ui`'s `stage.rs`, `Stage::closing`, unverified
  shell.
- **What goes wrong**: the window's close button closes the window at
  once. The last save of settings that are open as text is judged in a
  task after that, and the end of the process, which follows the last
  window, comes first: the save is lost and the text stays on the disk
  until the next start. Quitting from the menu waited for both.
- **Since**: the first form of the editing, which never landed.
- **Would have caught it first**: a test that takes each way out of the
  app in turn, the close button with it, and compares what is on the
  disk afterwards.
- **Regression test**: `kyubi-ui`'s
  `text_edits_tests::the_close_button_takes_the_last_save`.
- **Fixed by**: the commit that adds this entry.

### B623. 2026-12-23, a text saved while another is taken is lost or not told of

- **Found by**: the `shell-reviewer`, in the same review.
- **Where**: `kyubi-ui`'s `text_edit.rs` and the room settings' actor
  commands, unverified shell.
- **What goes wrong**: an account takes the text of a room in its own
  time. A save made meanwhile was dropped if the user was done just
  then, and a change by `kyubi config edit` that the app had not noticed
  was replaced without a word.
- **Since**: the first form of the editing, which never landed.
- **Would have caught it first**: a random walk over saves, wishes and
  changes elsewhere, with the account's answers held back between them,
  that asks after each end whether the last whole save is what is
  stored.
- **Regression test**: `kyubi-ui`'s
  `room_settings_tests::a_rooms_settings_are_edited_as_text` and
  `text_edits_tests::a_change_from_the_terminal_is_noticed`.
- **Fixed by**: the commit that adds this entry. A typed text names the
  one it started from, and the store refuses it where that has changed.

### B624. 2026-12-23, Ctrl-C leaves the text of `kyubi config edit` on the disk

- **Found by**: the `shell-reviewer`, in the same review.
- **Where**: the `kyubi` crate's `edit_text.rs`, unverified shell.
- **What goes wrong**: the command deletes its text when the value that
  holds the directory is dropped, which a signal and a closed terminal
  prevent. The text stayed until the next start of kyubi.
- **Since**: the first form of the command, which never landed.
- **Would have caught it first**: a test that ends the command by each
  signal at each of its waits and lists the cache.
- **Regression test**: `kyubi`'s `edit::a_signal_deletes_the_text`, on
  Unix.
- **Fixed by**: the commit that adds this entry (`stop.rs`).

### B625. 2026-12-26, a room's text goes to the account as it was

- **Found by**: an agent reading code, as the editing was put on top of
  accounts that pause by themselves (D595).
- **Where**: `kyubi-ui`'s `workspace/text_edits.rs`, unverified shell.
- **What goes wrong**: the session of a room's text kept the handle its
  account had when the text was opened. An account that paused and
  connected again, or took another route, has a new one, so no later
  save was taken, and the bar said that the account has stopped.
- **Since**: the first form of the editing, which never landed.
- **Would have caught it first**: the walk over the workspace with an
  account that restarts among its background events, and a text open,
  judged by whether the last whole save is what is stored.
- **Regression test**: `kyubi-ui`'s
  `room_settings_tests::a_text_goes_to_the_account_as_it_is_now`.
- **Fixed by**: the commit that adds this entry.

### B621. 2026-12-23, on Windows `<data>` is in the folder that roams

- **Found by**: the `shell-reviewer`, on the way through the change that
  seals accounts' settings (D620).
- **Where**: the `kyubi` crate, `directories` in `main.rs`, unverified
  shell.
- **What goes wrong**: `<data>` is `ProjectDirs::data_dir`, which on
  Windows is under the roaming AppData folder. The design says
  `data_local_dir`
  ([privacy-and-security.md](privacy-and-security.md#saved-files)). In a
  domain with roaming profiles, the sealed files and the encrypted
  stores are copied to a server, though their keys are not.
- **Since**: the first start with a data directory.
- **Would have caught it first**: a list of the directories each OS
  gives, checked on that OS against the design's, which must not hold a
  path under the roaming folder. It does not exist.
- **Regression test**: `data_move::tests` in `kyubi`, and
  `the_data_directory_does_not_roam` there, on Windows.
- **Fixed by**: this entry's commit (D792), which also moves the data of
  earlier versions.

### B626. 2026-12-27, no key does anything after a press on a panel that goes

- **Found by**: the random walk of the workspace, as the editing was put
  on top of the Vim preset: three more bindings gave the walk other
  steps, and that preset's rule, that `escape` leads out of everywhere,
  failed in them.
- **Where**: `kyubi-ui`'s `workspace.rs`, unverified shell.
- **What goes wrong**: an account is removed, and a press comes before
  the next frame, on one of its panels. The press gives GPUI's focus to
  the panel's element, after the workspace has given it to the next
  panel. The element goes with the frame, nothing has the focus, and no
  key works until the next press. The hints' labels (`f`) can go with
  the keys in the same way.
- **Since**: panels that close with their account.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)), which made the very steps and let
  a frame in which nothing has the keys pass. It is refused now.
- **Regression test**: `kyubi-ui`'s
  `walk_tests::a_press_on_a_panel_that_goes_leaves_the_keys_with_another`
  and `the_keys_come_back_after_hints_and_are_drawn_where_they_are`.
- **Fixed by**: the commit that adds this entry: the workspace gives the
  focus to its focused panel when GPUI says that it was lost with the
  element that had it.

### B630. 2026-12-23, an error of a database's move holds the page key

- **Found by**: the review of the change before its landing (D90).
- **Where**: `kyubi-sqlite`'s `sealing.rs`, unverified shell.
- **What goes wrong**: the encrypted copy is written to a name that
  holds its key. Where SQLite cannot make the file, its message repeats
  the name, and the error kept the message for as long as the account
  ran. Nothing logged it, but one more field in a log line would have.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: planted data
  ([L](#checks-the-entries-call-for)): a fixture key, and every fallible
  call failing in turn, with no error's text holding a byte of it.
- **Regression test**: `sealing::tests::no_error_repeats_the_key`.
- **Fixed by**: this entry's commit: an error keeps SQLite's code alone.

### B631. 2026-12-23, an account does not start where its databases cannot be locked

- **Found by**: the same review.
- **Where**: `kyubi-sqlite`'s `sealing.rs`, unverified shell.
- **What goes wrong**: a move takes a lock file first. Where it cannot
  be made or locked, on a full disk or on some network file systems, the
  account did not start at all, though D630 has a database that cannot
  be moved used as it is.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: any fallible operating-system call
  failing at any call ([W](#checks-the-entries-call-for)), over the
  start of an account.
- **Regression test**:
  `sealing::tests::a_directory_that_cannot_be_locked_is_used_as_it_is`.
- **Fixed by**: this entry's commit.

### B632. 2026-12-23, one account's databases hold up the starts of all others

- **Found by**: the same review.
- **Where**: `kyubi-sqlite`'s `open`, unverified shell.
- **What goes wrong**: one lock for the whole process was held while an
  account's databases were moved. Accounts whose delays had ended
  meanwhile then started right after one another, across profiles too
  (D134), and a second kyubi that was slow over one directory would have
  held up every start.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: account timing
  ([T](#checks-the-entries-call-for)), with a start that takes long.
- **Regression test**: none for the delays;
  `sealing::tests::every_holder_hears_what_became_of_the_databases` has
  two holders of one directory wait for the same move.
- **Fixed by**: this entry's commit: only holders of the same directory
  wait for each other, and the lock of another kyubi for two seconds.

### B633. 2026-12-23, a removed account's directory can come back

- **Found by**: the same review.
- **Where**: `kyubi-matrix`'s `account/databases.rs`, unverified shell.
- **What goes wrong**: a move goes on for a while after its account was
  stopped. Were the account removed meanwhile, the step from the first
  directory to the second would have made that one anew, empty, with the
  account's local ID as its name.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: every interleaving of an account's
  start with its removal ([C](#checks-the-entries-call-for)).
- **Regression test**: none.
- **Fixed by**: this entry's commit: both directories are made before
  anything is moved, and a move makes none.

### B634. 2026-12-23, the data folder is made for everybody to read

- **Found by**: a look at the running app's folders after a first start.
- **Where**: `kyubi`'s `main.rs`, unverified shell.
- **What goes wrong**: the first thing a new installation writes under
  `--data-root` is `keyring-id`, and writing it made `<data>` with the
  system's default mode, 0755 on Linux. The check of the folders that
  comes later closed it, so it stood open for a moment.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: a model of the disk under every start
  ([D](#checks-the-entries-call-for)) that looks at the mode of what is
  there after each step.
- **Regression test**: none; `kyubi_platform::make_private_dir` makes
  it, and its tests check the mode.
- **Fixed by**: this entry's commit.

### B635. 2026-12-23, `enter` does nothing in a window whose button is marked

- **Found by**: use of the running app: "Start over" after a lost
  passphrase.
- **Where**: `kyubi-ui`'s `unlock.rs` and `keymap.rs`, unverified shell.
- **What goes wrong**: `enter` was bound in the fields of the passphrase
  window alone. A form without a field draws its first button as the one
  `enter` presses, and the key did nothing. The test of that form sent
  the action and not the key.
- **Since**: this entry's commit for the form with a button; it never
  landed.
- **Would have caught it first**: a walk through every form by keys
  alone, in the view tests.
- **Regression test**: `a_lost_passphrase_puts_the_accounts_aside`,
  which presses the key now.
- **Fixed by**: this entry's commit.

### B636. 2026-12-23, a refused start leaves folders behind

- **Found by**: the test `a_refused_start_leaves_the_root_as_it_was`.
- **Where**: `kyubi`'s `main.rs`, unverified shell.
- **What goes wrong**: the folders were made and their rights changed
  before the harness gate (D25) was asked, so a development build that
  refuses a root it does not know changed that root first.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: random data roots
  ([D](#checks-the-entries-call-for)), as that test does by hand.
- **Regression test**: the same test.
- **Fixed by**: this entry's commit: the gate is asked first.

### B637. 2026-12-23, one start without a keyring shuts out newer accounts

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the
  change.
- **Where**: `kyubi-core`'s specification of ST-30, and `key_move.rs`.
- **What goes wrong**: within a week of a move to the keyring, a start
  in which the keyring did not open, or `kyubi logs` then, renamed the
  old key file back. From then on kyubi went by that file, and accounts
  added since the move, whose keys were in the keyring alone, were
  locked.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: random data roots
  ([D](#checks-the-entries-call-for)) with a keyring that opens on some
  days and not on others, over many starts, judged by every account that
  is not removed being open whenever the keyring is.
- **Regression test**:
  `a_keyring_that_does_not_open_once_costs_nothing`,
  `a_reader_changes_nothing_and_a_start_forgets_the_old_file`.
- **Fixed by**: this entry's commit: a keyring that gives no answer
  changes nothing, and commands that read do not ask.

### B638. 2026-12-23, copies of the keys stay in the keyring for good

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the
  change.
- **Where**: `kyubi-matrix`'s `key_move.rs`, unverified shell.
- **What goes wrong**: after a move to a passphrase, a keyring that
  failed to answer once counted as one that holds another's keys. So
  nothing was deleted, and the note that something still was to be
  deleted went.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: random data roots
  ([D](#checks-the-entries-call-for)) with a keyring that fails at each
  of its calls, judged by "copies there, or the note is".
- **Regression test**: `a_keyring_that_does_not_answer_is_asked_again`,
  `copies_stay_while_the_key_file_is_another`.
- **Fixed by**: this entry's commit.

### B639. 2026-12-23, storing a key and forgetting copies wait for each other

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the
  change.
- **Where**: `kyubi-matrix`'s `key_file.rs` and `key_move.rs`,
  unverified shell.
- **What goes wrong**: one thread took the lock on the disk and then the
  one in memory, the other the reverse, so an account added right after
  a move could hang kyubi. The lock on the disk was also held while the
  keyring asked the user for a password.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: every schedule of the two calls
  ([C](#checks-the-entries-call-for)).
- **Regression test**:
  `storing_and_forgetting_do_not_wait_for_each_other`,
  `an_account_is_added_while_the_keyring_asks`.
- **Fixed by**: this entry's commit: the lock on the disk comes first,
  and neither is held while the keyring is read.

### B640. 2026-12-23, small emoji have coloured edges

- **Found by**: the owner using the app.
- **Where**: how gpui's Windows text system draws a COLRv0 glyph, as
  kyubi used it since D133; unverified shell.
- **What goes wrong**: each flat shape of an emoji is smoothed by itself
  and laid over the one below, so the lower one's colour shows along
  every edge they share. At 28 pixels between 18 and 31 pixels of an
  emoji are visibly off, in all four bundled sets.
- **Since**: 6778612 (D133).
- **Would have caught it first**: a pixel comparison of every glyph of
  the bundled emoji fonts, at the sizes kyubi draws, with the same glyph
  drawn much larger and averaged: image sampling
  ([M](#checks-the-entries-call-for)) widened from images to glyphs.
- **Regression test**: `an_emoji_has_no_coloured_edges` in
  `crates/kyubi/tests/faces.rs`, on Windows.
- **Fixed by**: this entry's commit (D641).

### B641. 2026-12-23, input fields ignore the emoji setting

- **Found by**: the owner using the app. `TODO.md` had listed it since
  D133.
- **Where**: `kyubi-ui`, unverified shell: the composer and every other
  field.
- **What goes wrong**: an emoji being typed is drawn in the text face's
  symbol or the system's emoji face, whatever `appearance.emoji` says,
  so on Windows a flag is two letters until it is sent.
- **Since**: 6778612 (D133), which left the fields out.
- **Would have caught it first**: the Unicode corpus
  ([V](#checks-the-entries-call-for)), with input fields among the sites
  it goes through. It does not exist.
- **Regression test**: `kyubi-ui`'s
  `view_tests::typed_emoji::typed_emoji_are_laid_out_in_the_emoji_faces`,
  and `a_typed_emoji_is_drawn_from_the_setting_s_face` in
  `crates/kyubi/tests/faces.rs`, on Windows.
- **Fixed by**: this entry's commit (D640).

### B386. 2026-12-23, `u` among the members no longer opens a profile

- **Found by**: looking at the app while building D444.
- **Where**: `kyubi-ui`, unverified shell: the default key bindings.
- **What goes wrong**: in the member list `u` took marks off that nobody
  had set, and `shift-u` lifted a ban nobody had, instead of opening the
  selected member's profile as the documents say. The palette and the
  member's menu still opened it.
- **Since**: 72c035bf (D440), which bound both keys an hour after
  7e564e98 (D473) had bound them in the same list. The later row of the
  table wins, and the startup check compares contexts as texts, so two
  contexts that hold in one place pass it.
- **Would have caught it first**: a check that at one depth of each
  panel's contexts no key names two actions.
- **Regression test**:
  `keymap::tests::no_key_means_two_things_in_one_panel`, which is that
  check, and `the_profile_keys_work_among_the_members`.
- **Fixed by**: this entry's commit.

### B387. 2026-12-23, an answer about devices undoes a block set meanwhile

- **Found by**: the shell-reviewer (D90), reading D444 before it landed;
  then a test made it happen in 15 of 80 tries.
- **Where**: matrix-sdk-crypto 0.20.1 (upstream), as kyubi uses it.
- **What goes wrong**: whatever changes a device in the store (a
  `/keys/query` answer, a new Olm session, a finished verification)
  reads it whole and saves it whole later. A trust the user set in
  between is overwritten, so a device just blocked gets the next key,
  after kyubi said that the block is set.
- **Since**: upstream behaviour; it matters since D444, which had not
  landed.
- **Would have caught it first**: interleavings
  ([C](#checks-the-entries-call-for)) of the user's acts with the
  library's own writes to its store.
- **Regression test**:
  `device_block::a_block_set_while_an_answer_is_taken_in_stays` in
  `kyubi-matrix`.
- **Fixed by**: this entry's commit, with the fifth change to the
  vendored copy.

### B388. 2026-12-23, a block on the user's own device has no way back

- **Found by**: the shell-reviewer (D90), reading D444 before it landed.
- **Where**: `kyubi-core::person` (PV-30, the specification) and
  `kyubi-ui`, unverified shell.
- **What goes wrong**: a device of a person who is another account of
  the profile has no button. While that account is locked or paused, or
  has not joined the profile yet, the window cannot tell, and the device
  can be blocked. Once it can tell, the button is gone, and with it the
  only way to lift the block. An account that said who it is while the
  question stood was blocked all the same.
- **Since**: D444, which had not landed.
- **Would have caught it first**: independent tests
  ([I](#checks-the-entries-call-for)) of the panel over random orders of
  what the accounts say and what the user does, judged by "a block that
  is set can be lifted".
- **Regression test**:
  `view_tests::device_blocks::an_answer_is_held_to_what_is_known_by_then`
  in `kyubi-ui`.
- **Fixed by**: this entry's commit.

### B650. 2026-12-23, a switch that turns off half of a feature

- **Found by**: the owner, using the app.
- **Where**: the `spaces` module's flag, `features.spaces`; unverified
  shell.
- **What goes wrong**: set to off it took the space browser away and
  left the navigator's space tabs, a space's settings and a room's home
  space, so that it seemed to do nothing.
- **Since**: the module (M6).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with a random module switched off,
  judged by "nothing on screen names or serves a module that is off".
- **Regression test**: `kyubi`'s
  `features::tests::a_switch_says_what_off_means_and_basic_parts_have_none`.
- **Fixed by**: this entry's commit: spaces have no switch (D650).

### B651. 2026-12-23, pinned messages switched off for a room stay there

- **Found by**: reading what each module's switch does, after B650.
- **Where**: `kyubi-ui`'s `Workspace::pins_active`, unverified shell.
- **What goes wrong**: the button, the menu entry and the list asked
  only the account's answer, so `features.pins` off for one room left
  them in it, and the pinned mark stayed on messages under any value. An
  open list stayed open and went on being followed.
- **Since**: the module (M6).
- **Would have caught it first**: the walk of B650, or a lint for
  settings read in too broad a place
  ([J](#checks-the-entries-call-for)).
- **Regression test**: `kyubi-ui`'s
  `view_tests::switches::pins_off_for_one_room_leave_nothing_of_them_there`.
- **Fixed by**: this entry's commit, through the core's
  `offered_in_room`.

### B652. 2026-12-23, a thread's reply count is a button that does nothing

- **Found by**: reading what each module's switch does, after B650.
- **Where**: `kyubi-ui`'s `Workspace::render_row_thread`, unverified
  shell.
- **What goes wrong**: with threads off, the reply count under a
  thread's first message still took a press and asked for
  `threads::Open`, which nothing handled. With threads off for one room
  only, the "Threads" button and the row's thread button did nothing in
  the same way, while the replies stayed hidden.
- **Since**: the thread rows (M6).
- **Would have caught it first**: the walk of B650, which presses what
  it finds, judged by "a press does something or says why not"
  ([W](#checks-the-entries-call-for)).
- **Regression test**: `kyubi-ui`'s
  `view_tests::switches::a_reply_count_is_no_button_where_threads_are_off`.
- **Fixed by**: this entry's commit; the switch goes no narrower than an
  account now.

### B653. 2026-12-23, a poll vanishes where polls are off

- **Found by**: reading what each module's switch does, after B650.
- **Where**: `kyubi-feature-api`'s `Modules::choose`, unverified shell.
- **What goes wrong**: with polls off and `timeline.unsupported_events`
  at `hide`, a poll had no row at all, though the setting is for events
  Kyubi does not know. Under the other values it was tagged
  "unsupported" with its event type, as if Kyubi had no polls.
- **Since**: the generic fallback (M6).
- **Would have caught it first**: a second statement of the fallback's
  rule from the design ([V](#checks-the-entries-call-for)): "an event
  whose module is only inactive is never hidden".
- **Regression test**: `kyubi-ui`'s
  `features::tests::a_row_of_an_inactive_module_says_what_it_is`.
- **Fixed by**: this entry's commit, through the core's
  `fallback_setting`.

### B654. 2026-12-23, a report can be sent after reporting is switched off

- **Found by**: reading what each module's switch does, after B650.
- **Where**: `kyubi-ui`'s report dialog, unverified shell.
- **What goes wrong**: a report dialog that was open when
  `features.reporting` was set to off stayed open and sent its report.
- **Since**: the module (M6).
- **Would have caught it first**: the walk of B650, with a settings
  write between any two steps ([W](#checks-the-entries-call-for)).
- **Regression test**: `kyubi-ui`'s
  `view_tests::switches::reporting_off_closes_its_dialog`.
- **Fixed by**: this entry's commit: the dialog closes.

### B660. 2026-12-23, another account's setting is said to be "this account's"

- **Found by**: an agent reading the settings editor's notes while
  giving each account a tab (D660).
- **Where**: `kyubi-ui`'s `settings_editor::section_name`, unverified
  shell.
- **What goes wrong**: a row says where else its setting is set. Every
  account's file was named `account`, which reads "this account", so in
  one account's editor a value that only another account had was said to
  be its own, and accounts of other profiles counted in the same way.
- **Since**: the editor's first form (M3, 2026-12-01).
- **Would have caught it first**: a property test of the notes over
  stores with several accounts, judged by the store: "this account" is
  said exactly when the editor's own account sets it. Each test had one
  account.
- **Regression test**: `kyubi-ui`'s
  `settings_editor::tests::a_shared_tab_names_the_accounts_that_differ`.
- **Fixed by**: this entry's commit.

### B661. 2026-12-23, the standard keys do not reach the settings' scope tabs

- **Found by**: an agent reading the keymap for the settings' keys in
  each preset (D660).
- **Where**: `kyubi-ui`'s `keymap.rs`, unverified shell.
- **What goes wrong**: the next and the previous scope tab had only the
  bare keys `]` and `[`, which the `standard` preset leaves out. There
  the tabs needed a mouse or the palette.
- **Since**: the editor's first form (M3, 2026-12-01).
- **Would have caught it first**: a walk of every view in every preset
  that asks of each control drawn whether some key acts on it.
- **Regression test**: `kyubi-ui`'s
  `settings_tabs_tests::the_tabs_are_walked_by_key`, for the keys every
  preset has.
- **Fixed by**: this entry's commit: `right` and `left` do it in every
  preset.

### B670. 2026-12-23, a message too long for Matrix stops its room's queue

- **Found by**: reading the send path for
  [D670](architecture.md#decision-records), which the owner asked for.
- **Where**: `kyubi-matrix`, unverified shell: every way to send or edit
  a text.
- **What goes wrong**: a text whose event is larger than the 65,536
  bytes Matrix allows is put in the send queue. The homeserver refuses
  it for good, and matrix-sdk's queue then holds back every later
  message of that room until the refused one is sent again, which cannot
  work, or taken out.
- **Since**: the first composer.
- **Would have caught it first**: random faults while accounts send
  ([N](#checks-the-entries-call-for)), with messages of random lengths
  against the real homeserver, judged by "every message sent goes out
  once". It does not exist.
- **Regression test**: `kyubi-matrix`'s `tests/long_messages.rs`, and
  `kyubi-ui`'s
  `view_tests::broadcast::a_text_too_long_for_one_message_goes_nowhere`.
- **Fixed by**: this entry's commit (D670): the event is measured before
  it is queued.

### B671. 2026-12-23, a command's usage line covers the answers of a question

- **Found by**: a screenshot of the question about a long message, asked
  about a `/spoiler`.
- **Where**: `kyubi-ui`'s `workspace/command_line.rs`, unverified shell.
- **What goes wrong**: a command that makes a message (`/me`,
  `/spoiler`) stays in the composer while the panel asks about the send,
  and the line that says how the command is written lies over the lower
  half of the answers. A press there does nothing.
- **Since**: the slash commands (D461), for `composer.confirm_send`.
- **Would have caught it first**: the paint order
  ([Z](#checks-the-entries-call-for)) with a rule that no overlay covers
  the answers of a question, over the workspace walk's frames. The rule
  does not exist.
- **Regression test**: `kyubi-ui`'s
  `view_tests::long_messages::a_question_is_not_covered_by_the_commands_line`.
- **Fixed by**: this entry's commit: the line is not drawn while the
  panel asks something.

### B672. 2026-12-23, `/paste` run by its action writes over a draft

- **Found by**: the `shell-reviewer`, before the change landed.
- **Where**: `kyubi-ui`'s `workspace/long_message.rs`, unverified shell.
- **What goes wrong**: `composer::RunCommand` with `/paste` puts the
  command and the clipboard's text into the composer, in place of the
  draft or the edit that is there.
- **Since**: this change (D670); it never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with that action among its steps,
  judged by "a command leaves a draft that is not its own alone". The
  walk runs no commands yet (`TODO.md`).
- **Regression test**: `kyubi-ui`'s
  `view_tests::long_messages::a_paste_command_writes_over_nothing` and
  `view_tests::message_edit::a_paste_command_goes_into_no_edit`.
- **Fixed by**: this entry's commit: it is refused.

### B673. 2026-12-23, a caption that is too long loses the prepared file

- **Found by**: the `shell-reviewer`, before the change landed.
- **Where**: `kyubi-matrix`'s `account/attachments.rs`, unverified
  shell.
- **What goes wrong**: the size of a file's event was judged once the
  prepared file had been taken out for the upload. The refusal said that
  the text beside the file is too long, and the next try, with a shorter
  one, that there is no such file.
- **Since**: this change (D670); it never landed.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)), taking each refusal further: what
  was refused goes out once its reason is gone.
- **Regression test**: `kyubi-matrix`'s
  `long_messages::a_file_outlives_a_caption_that_is_too_long`.
- **Fixed by**: this entry's commit: the size is judged before the file
  is taken out.

### B674. 2026-12-23, several rooms are asked for less than each needs

- **Found by**: the `shell-reviewer`, before the change landed.
- **Where**: `kyubi-ui`'s `workspace/broadcast.rs`, unverified shell.
- **What goes wrong**: what is asked before the first of several rooms
  gets a message counted fewer bytes than each room's actor does, took a
  room whose encryption is not known for a clear one, and did not count
  a file's own fields. Near the limit, some rooms could get the message
  and others refuse it.
- **Since**: this change (D670); it never landed.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)), comparing the two answers at the
  limit, which must agree.
- **Regression test**: `kyubi-matrix`'s
  `long_messages::several_rooms_are_asked_what_each_room_is`.
- **Fixed by**: this entry's commit: both measure the same event.

### B700. 2026-12-23, a quote says "not loaded" for ever, and of messages that are loaded

- **Found by**: the owner using the app.
- **Where**: `kyubi-matrix`'s `account/rows.rs`, unverified shell, and
  its caller in `kyubi-ui`.
- **What goes wrong**: the quote over a reply was filled only from the
  messages that its panel had loaded, so it read "A message that is not
  loaded" until somebody scrolled to the message. The same words stood
  over a message that was deleted, over one that could not be decrypted
  and over a poll, which were loaded.
- **Since**: the first quotes; matrix-sdk-ui leaves the loading to a
  call that nothing made.
- **Would have caught it first**: a random timeline of every kind of
  message, each answered by a reply, judged by an invariant: once the
  account is idle, no quote says that it still waits, and two messages
  in different states are not described by the same words. It does not
  exist; the table of answers in `tests/quotes.rs` is a fixed form of
  it.
- **Regression test**: `each_answer_shows_as_what_it_is` and
  `the_homeserver_is_asked_once_when_the_turn_comes` in
  `crates/kyubi-matrix/tests/quotes.rs`, and `kyubi-ui`'s
  `view_tests::quotes`.
- **Fixed by**: this entry's commit (D690 to D692).

### B701. 2026-12-23, a profile in the background goes on asking for replied-to messages

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-ui`'s `workspace/quotes.rs`, unverified shell.
- **What goes wrong**: the quotes that the last frame painted were taken
  as on screen after another profile's workspace had taken the window,
  so what waited for its turn was asked for, one after another, with
  nothing spacing it from the other profile's requests.
- **Since**: D690's shell; it never landed.
- **Would have caught it first**: random switches of profile between
  random requests, judged by D134: a workspace that is not shown asks
  for nothing. It does not exist.
- **Regression test**: `a_workspace_that_steps_back_asks_for_nothing` in
  `view_tests/quotes.rs`.
- **Fixed by**: this entry's commit.

### B702. 2026-12-23, a reply from a stored draft asks for its message a second time

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-matrix`'s `account/actor.rs`, unverified shell.
- **What goes wrong**: `Timeline::send_reply` asks the homeserver for a
  message that the event cache lacks, which every fetched one is,
  outside the queue and with retries, while the account's other commands
  wait.
- **Since**: D690's shell; it never landed.
- **Would have caught it first**: a request budget over random runs of
  quotes, drafts and sends: the mock homeserver counts the requests for
  one event and fails above what the core allowed. The counts in
  `tests/quotes.rs` are a fixed form of it.
- **Regression test**:
  `a_reply_to_a_fetched_message_asks_for_it_no_more` in
  `tests/quotes.rs`.
- **Fixed by**: this entry's commit.

### B703. 2026-12-23, an edited encrypted message reads "A message without text" once its key comes

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-matrix`'s `account/quotes.rs`, unverified shell.
- **What goes wrong**: an edit that could not be decrypted was kept as
  an edit without words, and stood when the message became readable. An
  edit whose key came after the message's was never read, and one
  deleted before the key came was shown with it.
- **Since**: D690's shell; it never landed.
- **Would have caught it first**: random orders of a message, its edits,
  their keys and their deletions, judged by agreement: whatever the
  order, the quote ends with what a client that had every key from the
  start shows. It does not exist.
- **Regression test**: `a_key_that_comes_later_shows_the_edit` in
  `tests/quotes.rs`.
- **Fixed by**: this entry's commit.

### B704. 2026-12-23, a composer can stay at "Loading the message…"

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-matrix`'s `account/quotes.rs`, unverified shell.
- **What goes wrong**: what is known of a draft's message was read
  before the draft was marked as listening, so a change between the two
  was told to nobody.
- **Since**: D690's shell; it never landed.
- **Would have caught it first**: every interleaving of the reads and
  the changes ([C](#checks-the-entries-call-for)), judged by the
  composer showing what the account holds once both are done.
- **Regression test**: none: the window is a few microseconds, and the
  order of the two is now the other one.
- **Fixed by**: this entry's commit.

### B705. 2026-12-23, a deletion is forgotten when the list of ignored people changes

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-matrix`'s `account/quotes.rs`, unverified shell.
- **What goes wrong**: a change of the list looks for every message
  anew, and an answer from before the deletion, still on its way, was
  then shown.
- **Since**: D690's shell; it never landed.
- **Would have caught it first**: random runs of what a sync and a
  homeserver can bring, judged by an invariant: after a deletion no
  quote shows the text. The core's proof has it (RP-5) for one run of
  its state, and the shell began a new one.
- **Regression test**: `a_deletion_outlives_a_change_of_ignored_people`
  in `tests/quotes.rs`.
- **Fixed by**: this entry's commit.

### B706. 2026-12-23, a replied-to message waits for the read receipt

- **Found by**: use of the running app, with the homeserver frozen,
  before the code landed.
- **Where**: `kyubi-matrix`'s `account/actor.rs`, unverified shell.
- **What goes wrong**: the actor waits for the homeserver's answer to a
  read receipt before it takes the next command. Opening a room sends
  one, so the turns of the room's quotes waited as long as that answer
  took, up to the request's time limit.
- **Since**: D690's shell, which never landed. The wait itself is older
  and holds up every other command (`TODO.md`).
- **Would have caught it first**: a run of each command of the actor
  with every earlier request left unanswered, which asserts that only
  what depends on the answer waits.
- **Regression test**: `a_slow_receipt_holds_no_turn_up` in
  `tests/quotes.rs`.
- **Fixed by**: this entry's commit: the handle gives such a command
  straight to the task that asks for these messages.

### B708. 2026-12-25, a quote keeps a user ID after its sender's name is known

- **Found by**: looking at the running app with new replies in a room
  opened for the first time.
- **Where**: `kyubi-matrix`'s `account/rows.rs` and `account/quotes.rs`,
  unverified shell.
- **What goes wrong**: sliding sync leaves out most of a room's members,
  so their names come a moment after the first messages. The message's
  own row then took the name, and the quote of the same message over a
  reply kept the user ID until the room was loaded anew. After a change
  of name the two said different names.
- **Since**: the first quotes; matrix-sdk-ui 0.20.1 gives a message a
  copy of the one it answers, whose sender it never looks at again
  (`update_missing_sender_profiles`). The quotes of messages that are
  not loaded read the name once, too (D690).
- **Would have caught it first**: random syncs and member lists in a
  random order, judged by an invariant: once the account is idle, a
  person has one name in a room, wherever it is drawn. It does not
  exist.
- **Regression test**: `a_quote_names_its_sender_once_the_name_is_known`
  in `crates/kyubi-matrix/tests/quotes.rs`.
- **Fixed by**: this entry's commit: the account's runner of these
  messages reads their senders' names, and again when the room's members
  change.

### B707. 2026-12-23, after a restart in place no replied-to message loads

- **Found by**: reading the merge with D541, before either landed
  together.
- **Where**: `kyubi-matrix`'s `account/quotes.rs` and `account/rows.rs`,
  unverified shell.
- **What goes wrong**: an account whose connection is edited starts
  again with the keys of its last run (D541). The replied-to messages
  are kept with the keys, and their one runner had ended with that run,
  so a quote stayed at "Loading the message…" until Kyubi was closed.
- **Since**: the merge of D690 and D541. No commit on master has it.
- **Would have caught it first**: a test that restarts an account in
  place and then drives every kind of command once.
- **Regression test**:
  `a_restart_keeps_the_messages_and_looks_for_them_anew` in
  `account/quotes.rs`.

### B750. 2026-12-23, a ban that ends a request to join is told as a request that ended

- **Found by**: the first run of the test named below, before the
  feature landed.
- **Where**: `kyubi-matrix` `account/requests.rs`, unverified shell.
- **What goes wrong**: the client holds a room the account was banned
  from as left when the sync does not say "ban" itself. The account's
  own member event, which does, was then read as one of another change,
  and the page said neither that it was a ban nor why.
- **Since**: this branch, not landed.
- **Would have caught it first**: the decision over the two facts, the
  room's state and the member event, taken by the core (D15), whose
  specification has to answer for each pair.
- **Regression test**: `the_account_hears_what_became_of_its_request` in
  `account/requests_tests.rs`.
- **Fixed by**: this entry's commit.

### B751. 2026-12-23, "Asked to join the room" is never seen

- **Found by**: the first run of the test named below, before the
  feature landed.
- **Where**: `kyubi-ui` `workspace/knocking.rs`, unverified shell.
- **What goes wrong**: the word that the request went out was set before
  the room's page opened, which clears the line.
- **Since**: this branch, not landed.
- **Would have caught it first**: a rule that a notice is set after what
  opens a panel in the same step, checked over the source.
- **Regression test**: `a_command_asks_before_it_knocks` in
  `view_tests/knocking.rs`.
- **Fixed by**: this entry's commit.

### B752. 2026-12-23, a request to join, or an invitation, that ended unseen stays in the list

- **Found by**: comparing what two homeservers tell a new sync
  connection, while testing requests to join.
- **Where**: `kyubi-matrix` `account/membership.rs` and
  `account/requests.rs`, unverified shell.
- **What goes wrong**: a request answered while kyubi was not connected
  is shown as waiting for ever where the homeserver tells a new
  connection nothing of rooms the account is out of (tuwunel 2.1.0). A
  leave that kyubi sends itself, instead of through the SDK, waited for
  the same word of the sync.
- **Since**: the leave, with D281; the request, this branch, not landed.
- **Would have caught it first**: a model of a homeserver that may leave
  out any change made while no sync ran, driven against the account's
  room list until it agrees with the homeserver again.
- **Regression test**: `a_request_that_ended_unseen_is_noticed` in
  `account/requests_tests.rs`, `a_forbidden_leave_counts_as_left` in
  `tests/membership.rs`, and `kyubi-e2e`'s
  `an_answer_the_sync_does_not_tell_is_asked_for`.
- **Fixed by**: this entry's commit.

### B740. 2026-12-23, a preview's Join could enter another room than the one read

- **Found by**: the verus-auditor, reading the second frozen spec of
  component 143 against the caller being written, before it landed.
- **Where**: `kyubi-matrix`'s `account::room_preview`, unverified shell.
- **What goes wrong**: a preview opened from an address asked for the
  summary and joined by the address, and the messages by the room ID. If
  the address is moved to another room meanwhile, loading again shows
  that room's facts over the first one's messages, and *Join* enters a
  room nobody read.
- **Since**: never landed.
- **Would have caught it first**: independent tests
  ([I](#checks-the-entries-call-for)) against a homeserver that answers
  at random, judged by "one preview shows and joins one room". They are
  an open item of `TODO.md`, "The tests of previews of rooms not
  joined".
- **Regression test**: `kyubi-matrix`'s
  `a_moved_alias_changes_neither_what_is_read_nor_what_is_joined` in
  `room_preview_tests.rs`.
- **Fixed by**: the commit that brought the module in.

### B741. 2026-12-23, one permit could send three requests

- **Found by**: the same audit.
- **Where**: `kyubi-matrix`'s `account::room_preview`, unverified shell.
- **What goes wrong**: a preview's requests went out under matrix-sdk's
  `RequestConfig::short_retry`, which repeats a request that fails up to
  three times in all, though the core counts one request for a permit
  and five for one act of the user's.
- **Since**: never landed.
- **Would have caught it first**: the faulty network
  ([N](#checks-the-entries-call-for)), judged by a budget of requests
  for each act of the user's. It does not exist for previews.
- **Regression test**: `no_preview_opens_without_a_summary` in
  `room_preview_tests.rs`, which has a server fail and counts.
- **Fixed by**: the commit that brought the module in.

### B742. 2026-12-26, a late answer opens a preview over what the user is doing

- **Found by**: the `shell-reviewer` (D90), before the change landed.
- **Where**: `kyubi-ui`'s `workspace/room_preview.rs`, unverified shell.
- **What goes wrong**: the preview opened and took the focus when the
  homeserver answered, wherever the user was by then: in another room,
  in the composer, in the palette, or after they had closed the question
  that offered it. In the preview `a` joins, so the next letter typed
  could join a room (D11).
- **Since**: never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with accounts that answer late,
  judged by "the focus moves only on what the user does".
- **Regression test**: `a_late_answer_opens_no_preview` in
  `view_tests/room_preview.rs`.
- **Fixed by**: this entry's commit: a preview opens only where the user
  still waits for it.

### B743. 2026-12-26, the media of a room only read ignores the user's settings for that room and for public rooms

- **Found by**: the `shell-reviewer` (D90), before the change landed.
- **Where**: `kyubi-matrix`'s `account/media_rules.rs`, unverified
  shell.
- **What goes wrong**: a room the client does not know was given the
  account's own values, so `privacy.media.autoload` set to `never` under
  `[public]`, for a space or for the room itself was passed over where
  the account has `all`. Pictures in a preview then loaded by
  themselves, and so did the avatars of rooms in a space's browser.
- **Since**: never landed.
- **Would have caught it first**: the lint for settings read in too
  broad a place ([J](#checks-the-entries-call-for)).
- **Regression test**: `a_room_only_read_goes_by_its_own_settings` in
  `account/media_rules.rs`.
- **Fixed by**: this entry's commit: they are looked up as of any room,
  one whose join rule is not known.

### B744. 2026-12-26, loading a preview again and failing loses what was read

- **Found by**: the `shell-reviewer` (D90), before the change landed.
- **Where**: `kyubi-ui`'s `workspace/room_preview.rs`, unverified shell.
- **What goes wrong**: after the account had a new connection,
  *Load again* forgot the room's name, facts and way in before anything
  was known, so a failure left an empty head, and a preview that could
  not be asked for said "Loading" for ever.
- **Since**: never landed.
- **Would have caught it first**: the faulty network
  ([N](#checks-the-entries-call-for)), judged by D730's sentence that a
  failed reload keeps the messages.
- **Regression test**: `a_failed_second_load_keeps_what_was_read` in
  `view_tests/room_preview.rs`.
- **Fixed by**: this entry's commit.

### B745. 2026-12-26, an earlier ask's end is taken for the last one's

- **Found by**: the `shell-reviewer` (D90), before the change landed.
- **Where**: `kyubi-ui`'s `workspace/room_preview.rs`, unverified shell.
- **What goes wrong**: a preview that is asked for again ends the one
  before it, whose waiting task then wrote "no answer" into the panel by
  its number alone. Where it ran after the second answer, a loaded
  preview said that the homeserver gave none.
- **Since**: never landed.
- **Would have caught it first**: interleavings
  ([C](#checks-the-entries-call-for)) of the tasks that wait for one
  panel's answers.
- **Regression test**: `a_failed_second_load_keeps_what_was_read`, which
  ends the first ask after the second is answered.
- **Fixed by**: this entry's commit: each ask has a number.

### B746. 2026-12-26, a preview takes a question it does not draw

- **Found by**: the `shell-reviewer` (D90), before the change landed.
- **Where**: `kyubi-ui`'s `workspace/membership.rs`, unverified shell.
- **What goes wrong**: declining with a reason and leaving, from the
  palette while a preview had the focus, opened their question for a
  panel that shows none. The question kept the keys, unseen, until
  `escape`.
- **Since**: never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judged by "what has the keys is
  drawn".
- **Regression test**: `a_preview_opens_no_question_it_does_not_draw` in
  `view_tests/room_preview.rs`.
- **Fixed by**: this entry's commit: both are refused there.

### B747. 2026-12-26, a preview says that a poll can't be decrypted

- **Found by**: the `shell-reviewer` (D90), before the change landed.
- **Where**: `kyubi-matrix`'s `account/room_preview.rs`, unverified
  shell.
- **What goes wrong**: the quotation above a reply to a poll said "This
  message can't be decrypted", as did every kind that is neither a
  message nor a sticker.
- **Since**: never landed.
- **Would have caught it first**: the independent tests
  ([I](#checks-the-entries-call-for)) of previews, over pages with every
  kind of event. They are the open item of `TODO.md` that B740 names.
- **Regression test**: `a_quote_says_what_kind_of_message_it_answers` in
  `room_preview_tests.rs`.
- **Fixed by**: this entry's commit: it says the poll's question.

### B748. 2026-12-26, a preview of a room joined and left again cannot be loaded

- **Found by**: the `shell-reviewer` (D90), before the change landed.
- **Where**: `kyubi-ui`'s `workspace/room_preview.rs`, unverified shell.
- **What goes wrong**: the actor's part of a preview ends once the
  account is in the room. After the account left again, *Load again* was
  sent to nobody and did nothing.
- **Since**: never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with memberships that change
  between two steps, judged by "an action does something or says why
  not".
- **Regression test**: `a_room_left_again_can_be_loaded_again` in
  `view_tests/room_preview.rs`.
- **Fixed by**: this entry's commit: it is asked for as a whole again.

### B753. 2026-12-23, after a declined invitation the account can stop syncing

- **Found by**: `kyubi-e2e`'s `kyubi_asks_to_join_and_hears_the_answer`,
  which declines an invitation and then hears of the room again.
- **Where**: matrix-sdk 0.20.1's event cache, reached from
  `kyubi-matrix` `account/membership.rs`.
- **What goes wrong**: declining through the SDK forgets the room, which
  drops the room's caches but keeps their state. The next update of the
  room as joined or left fails with `CacheStateAlreadyExists`, the sync
  position does not advance, and the account gets no more updates until
  kyubi is started again. Upstream's 0.21.0 removes the state too (its
  source read on 2026-12-23). Until kyubi uses it, the actor sends the
  requests of a decline itself.
- **Since**: D280, which brought declining.
- **Would have caught it first**: a random walk over a room's
  memberships (invited, joined, left, asked, banned) against the fake
  homeserver, with the sync having to go on after each step.
- **Regression test**: `declining_twice_does_not_break_the_sync` in
  `tests/membership.rs`, which fails without the fix.
- **Fixed by**: this entry's commit.

### B754. 2026-12-25, a space's browser says "Join" for a room that has to be asked

- **Found by**: looking at the running app before landing.
- **Where**: `kyubi-ui` `workspace/space_rows.rs` and
  `space_browser.rs`.
- **What goes wrong**: the row of a room with the join rule `knock` had
  the button "Join", though a press on it opened the question that asks
  to join. While a request waited, "Join" was still there, and offered a
  join that the homeserver can only refuse.
- **Since**: D740's first commit; never on master.
- **Would have caught it first**: a table test over every join rule and
  membership that the word on a button is the one of the core's
  `way_in`.
- **Regression test**: `the_button_says_whether_it_joins_or_asks`, and
  the last step of the test of the browser's answers in `view_tests.rs`.
- **Fixed by**: this entry's commit.

### B755. 2026-12-25, a panel loses its room's name when an invitation or a request ends

- **Found by**: looking at the running app: the tab of a request that
  was turned down was a coloured square without a word.
- **Where**: `kyubi-ui` `accounts.rs`, `AccountModel::room_name`.
- **What goes wrong**: the name is read from the room list, which drops
  the room when the invitation is taken back or the request is turned
  down. The panel's page then says what happened, and its tab and header
  do not say to which room. To a screen reader the tab has no name.
- **Since**: D282, which gave the page of an invitation that is gone.
- **Would have caught it first**: a check in every view test that no tab
  has an empty label.
- **Regression test**: a step of
  `the_page_says_what_became_of_a_request`.
- **Fixed by**: this entry's commit.

### B756. 2026-12-25, `requests` in a snapshot counts accounts from 0

- **Found by**: reading `kyubi-ctl snapshot` of the running app, where
  the rail's only account was `acct:1` and that of the list `acct:0`.
- **Where**: `kyubi-ui` `workspace/requests.rs`, `requests_snap`.
- **What goes wrong**: a script that takes the account from the list
  names the wrong one.
- **Since**: D742's first commit; never on master.
- **Would have caught it first**: a type for an account's position in a
  snapshot, which the index does not convert to by itself.
- **Regression test**: none; the snapshot's field says from where it
  counts.
- **Fixed by**: this entry's commit.

### B757. 2026-12-25, the question before a request to join can take the keys of somebody who types

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-ui` `workspace/knocking.rs`, `looked_at_room`, with
  `rich_rows.rs` and `space_browser.rs`, unverified shell.
- **What goes wrong**: a link or a space's browser tries to join first,
  and asks about the room once that is refused. Where the user was then
  was read when the refusal came, not when they pressed the button, and
  only by the panel. Who had begun to write in the same panel got a
  question over it, and the next `y` of the text sent a request to join,
  which shows the room who they are.
- **Since**: D740's shell; it never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with late answers of accounts and
  typing, judged by one rule: what is typed in a composer stays there.
- **Regression test**: `a_link_asks_nobody_who_has_begun_to_type` and
  `a_forbidden_join_asks_on_only_where_the_user_stayed`.
- **Fixed by**: this entry's commit.

### B758. 2026-12-25, a request to join can go to another room than the one asked about

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-matrix` `account/knocking.rs`, `ask`, unverified
  shell.
- **What goes wrong**: an alias is looked up for the question and again
  when the user agrees. If it was moved between the two, the reason and
  who the user is go to a room they were not asked about.
- **Since**: D740's shell; it never landed.
- **Would have caught it first**: the core's permit bound to the room of
  the question, as `ActQuestion` is for acts on people. The spec said
  only that the user agreed.
- **Regression test**: `a_moved_alias_asks_no_other_room`.
- **Fixed by**: this entry's commit.

### B759. 2026-12-25, what the window knows of requests to join goes out of date

- **Found by**: the `shell-reviewer`, before the code landed, as eight
  findings of one kind. The code changed most is in
  `account/requests.rs` and `workspace/requests.rs`.
- **Where**: `kyubi-matrix` and `kyubi-ui`, unverified shell.
- **What goes wrong**: something is remembered and not looked at again
  when what it rests on changes. An answer that a sync brought before
  the reply to the request was lost, and the request waited for ever. A
  request the sync had told of first counted as not told of, so its end
  could be passed over and the homeserver was asked every 45 s. A look
  at a list with nobody left did not count, so nobody new was notified
  of. A list stayed when the account's connection was changed, or when
  the room was made read-only. The question to turn somebody down kept
  its words when they had joined meanwhile, and a later invitation was
  headed as the answer to an old request. The repair of the first of
  these had one more, which `kyubi-e2e`'s
  `an_answer_the_sync_does_not_tell_is_asked_for` found on 2026-12-26: a
  look at another request that came in between put the second question
  off by another 45 s.
- **Since**: D741's and D742's shell; it never landed.
- **Would have caught it first**: random runs of what a sync, the
  homeserver and the user can do, in any order
  ([P](#checks-the-entries-call-for)), judged by the window and the
  homeserver agreeing in the end on who asks and who waits.
- **Regression test**: in `account/requests_tests.rs`
  `an_answer_faster_than_the_reply_is_noticed`,
  `a_request_the_sync_told_first_ends_as_any_other`,
  `looks_in_between_put_nothing_off` and
  `a_changed_setting_takes_the_list_away_and_back`; in `kyubi-ui`
  `an_empty_list_can_be_looked_at`,
  `the_question_names_the_act_as_it_is_now`,
  `a_later_invitation_answers_no_request` and
  `another_actor_starts_with_no_requests`.
- **Fixed by**: this entry's commit.

### B760. 2026-12-26, a picture that its selected message keeps playing has no button that pauses it

- **Found by**: the verus-auditor (Claude Fable 5.2), reading the frozen
  spec of animated pictures against D750; it never landed.
- **Where**: `kyubi-core`'s `animation/rules.rs`, verified: AM-11 said
  the wrong thing.
- **What goes wrong**: under `hover` a selected message's picture plays
  on when the pointer leaves it. The pointer over it found no button to
  pause it, though the design has one on whatever goes on without the
  pointer.
- **Since**: the first freeze of the component, on its own branch.
- **Would have caught it first**: Random settings, presses, selections
  and pointer places; whatever still plays with the pointer taken away
  has a button while the pointer is there.
  ([I](#checks-the-entries-call-for)). The audit came first; the tests
  are not written.
- **Regression test**: `lemma_am11_buttons_in_values`, in values.
- **Fixed by**: ff62886c on that branch: the rule reads the selection.

### B761. 2026-12-26, animations go on in a profile that is not shown

- **Found by**: the `shell-reviewer` (D90), before the code landed.
- **Where**: `kyubi-ui`'s `workspace/motions.rs`, unverified shell.
- **What goes wrong**: what is no longer drawn was closed by the next
  frame of its own workspace, and one that the window stopped showing
  has no next frame. Its decoding processes stayed, each with a
  decrypted file, until the profile was shown again.
- **Since**: D751's and D752's shell; it never landed.
- **Would have caught it first**: The workspace walk, with switches of
  the profile among its steps: every state kept for something drawn
  names something drawn. ([W](#checks-the-entries-call-for)); the walk
  has one workspace only.
- **Regression test**: `a_workspace_not_shown_plays_nothing`.
- **Fixed by**: this entry's commit: stepping back closes them.

### B762. 2026-12-26, the animations of a disconnected profile stay until kyubi ends

- **Found by**: the `shell-reviewer` (D90), before the code landed.
- **Where**: `kyubi-ui`'s `workspace/motions.rs`, unverified shell.
- **What goes wrong**: the task that plays a picture held the table that
  held the task, so neither went with the workspace, nor did the
  decoding process and its file.
- **Since**: D751's and D752's shell; it never landed.
- **Would have caught it first**: The workspace walk, ending in a
  workspace that is dropped after any sequence of steps: nothing it made
  is left. ([W](#checks-the-entries-call-for)); it does not look at
  that.
- **Regression test**: `a_workspace_not_shown_plays_nothing`.
- **Fixed by**: this entry's commit: the task holds the table weakly.

### B763. 2026-12-26, a GIF sent as a JPEG is taken for a still picture once it proved to move

- **Found by**: the `shell-reviewer` (D90), before the code landed.
- **Where**: `kyubi-matrix`'s `account/previews.rs`, unverified shell.
- **What goes wrong**: the account answered that a picture "stands
  still" where it only did not try the file, since the event speaks
  against it, and it did not hear that the media viewer had read that
  the file moves. The badge went, and a press was refused. The same
  happened to a moving PNG after a change of connection.
- **Since**: D751's and D752's shell; it never landed.
- **Would have caught it first**: Random events, readings and presses
  against one file: what a file proved to be is never unlearnt.
  ([W](#checks-the-entries-call-for)).
- **Regression test**: `what_the_asker_learnt_counts`.
- **Fixed by**: this entry's commit: the asker's knowledge counts, and
  only a file that was read stands still.

### B764. 2026-12-26, a press on an animation that the pointer has just asked for is lost

- **Found by**: the `shell-reviewer` (D90), before the code landed.
- **Where**: `kyubi-ui`'s `workspace/motions.rs`, unverified shell.
- **What goes wrong**: the pointer had the file asked for without a
  press. What the settings held back stayed so though play was pressed
  meanwhile, and nothing said why.
- **Since**: D751's and D752's shell; it never landed.
- **Would have caught it first**: The workspace walk with an account
  that answers late: a press changes the picture or says something.
  ([W](#checks-the-entries-call-for)).
- **Regression test**: `a_press_counts_while_the_pointer_asks`.
- **Fixed by**: this entry's commit: the answer is held against what was
  pressed by then.

### B709. 2026-12-25, a room whose newest messages are all in a thread shows none

- **Found by**: use of the running app, with a thread of 32 replies in a
  room where nothing else was said.
- **Where**: `kyubi-matrix`'s `account/actor.rs`, unverified shell.
- **What goes wrong**: opening a room loads its newest 30 events. Where
  all of them are left out of the timeline, as the replies of a thread
  are, the room has no row. A panel with no row asks for no older ones
  (TL-11), so it stayed at "Loading messages…" until somebody wrote in
  the room itself.
- **Since**: rooms leave out the replies of threads; the commit was not
  looked up.
- **Would have caught it first**: random rooms, with long runs of every
  kind of event the timeline leaves out, opened over a mock homeserver,
  judged by one rule: once nothing is under way, a room shows a message
  or its start. It does not exist.
- **Regression test**:
  `a_room_of_thread_replies_loads_until_it_shows_a_message` in
  `tests/actor_timelines.rs`.
- **Fixed by**: this entry's commit: opening a room goes on loading
  until there is a message to show, or the room's start.

### B710. 2026-12-23, a message's buttons move away from the pointer

- **Found by**: the owner, using the app.
- **Where**: `kyubi-ui`'s `workspace/timeline_view.rs`
  (`render_row_buttons`), unverified shell.
- **What goes wrong**: the buttons of a message without a head (D264)
  stood over the row above it. On the way there the pointer entered that
  row, whose own buttons appeared another row further up, and so on:
  none of them could be pressed by whoever moved to them from the
  message.
- **Since**: messages under one name (D264, 2026-12-22). Its tests asked
  that the buttons be clear of the message's words, and pointed at the
  row and then at the buttons without the way between.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with pointer moves in small steps
  from a message to a button drawn for it, judged by "a button shown for
  what is pointed at is still there when the pointer arrives".
- **Regression test**: `kyubi-ui`'s
  `mouse_tests::the_pointer_reaches_a_message_s_buttons`.
- **Fixed by**: this entry's commit (D700).

### B711. 2026-12-25, a link's tooltip names the link beside it

- **Found by**: an agent looking at the app, with several links in one
  message.
- **Where**: `kyubi-ui`'s `workspace/rich_rows.rs` (`draw_block`),
  unverified shell, through GPUI's `InteractiveText::tooltip`.
- **What goes wrong**: a text has one tooltip in GPUI, built for the
  place the pointer first rests on and kept until the pointer leaves the
  text. Moved from one link to the next in a paragraph, it went on
  naming the first: whoever read it before a click was told of another
  address than the one that would open.
- **Since**: tooltips on links. The emoji tooltips (D514) met the same
  and were drawn apart from the text; the links were left.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with pointer moves between two
  places of one text, judged by "the frame drawn equals the frame a
  forced full redraw draws", with the tooltip of a pointer that came
  straight to the place as part of the frame. The walk moves no pointer
  over a text yet.
- **Regression test**: `kyubi-ui`'s
  `links::each_link_of_a_message_has_its_own_tooltip`.
- **Fixed by**: this entry's commit.

### B712. 2026-12-25, a room's times of arrival can outlive the room

- **Found by**: the `shell-reviewer` (D90), before the change landed.
- **Where**: `kyubi-matrix`'s `account/arrivals.rs`, unverified shell.
- **What goes wrong**: the record of when a room's messages came in went
  only where an answer of the server listed the room as left. It stayed
  where the room was left elsewhere and the account invited again while
  kyubi was off, where that answer was among those the task was too slow
  for, and where the store refused the removal, against D709 and what
  privacy-and-security.md says.
- **Since**: the same branch (D709), never on `master`.
- **Would have caught it first**: interleavings
  ([C](#checks-the-entries-call-for)) of answers, lost answers and
  starts, judged by "the store holds no record of a room the account is
  not in".
- **Regression test**:
  `account::arrivals::tests::a_room_left_unseen_leaves_no_record`.
- **Fixed by**: this entry's commit: an invite or a knock ends a record
  too, and the rooms the account is not in are gone over at each start
  and after lost answers.

### B713. 2026-12-25, a message from a clock that runs ahead counts as one that waited for this device

- **Found by**: the `shell-reviewer` (D90), reading matrix-sdk's source.
- **Where**: `kyubi-matrix`'s `account/arrivals.rs`, unverified shell.
- **What goes wrong**: the core was given
  `TimelineEvent::timestamp_raw`, which matrix-sdk 0.20.1 caps at its
  own clock, as the event's `origin_server_ts`. In the first answer
  after a start such a message seemed sent before the connection, so its
  arrival said nothing, and once the clock had passed the time it
  claims, it could make others look late.
- **Since**: the same branch (D709), never on `master`.
- **Would have caught it first**: independent tests of the shell
  ([I](#checks-the-entries-call-for)): random times of sending, also
  ahead of the clock, through matrix-sdk's own sync, judged by the
  design's sentence on events sent in the future.
- **Regression test**:
  `account::arrivals::tests::a_time_in_the_future_stays_there`.
- **Fixed by**: this entry's commit: the time is read from the event.

### B714. 2026-12-25, one failed read of the store erases a room's times of arrival

- **Found by**: the `shell-reviewer` (D90), before the change landed.
- **Where**: `kyubi-matrix`'s `account/arrivals.rs`, unverified shell.
- **What goes wrong**: a read that failed was taken for a room without a
  record, and the room's next answer wrote a new one over up to 1,000
  known times. An answer that came while the device had no usable clock
  was not counted as lost either, so a message in it could be given a
  later answer's time.
- **Since**: the same branch (D709), never on `master`.
- **Would have caught it first**: interleavings
  ([C](#checks-the-entries-call-for)) with a store that fails at random,
  judged by "a time once told is never taken back while the room is
  joined".
- **Regression test**: for the clock,
  `account::arrivals::tests::after_lost_answers_nothing_is_guessed`;
  none for the store, which matrix-sdk gives no way to make fail.
- **Fixed by**: this entry's commit: such a room stays unread, the
  answer counts as lost, and the next one reads again.

### B715. 2026-12-26, a changed setting jumps to the top of the settings

- **Found by**: the owner using the app.
- **Where**: `kyubi-ui`'s `settings_editor/render.rs`, unverified shell.
- **What goes wrong**: a press on a checkbox scrolls the list so that
  the setting stands at its top, and so does every other change of a
  value, by a press, by key or by a reset. A changed row says where its
  value is set, so the list is told that its height changed and has no
  place for it until it is laid out again. The editor took a row without
  a place for one far away, and went to it as to a jump. In a narrow
  panel the line that says what was changed also pushed the rows down.
- **Since**: 0bbc6c221, which built the list.
- **Would have caught it first**: The workspace walk, with a second rule
  about what is selected: a press on something drawn whole leaves it
  where it is drawn. ([W](#checks-the-entries-call-for)). The walk
  exists, the rule does not.
- **Regression test**: `a_changed_setting_stays_where_it_is`, the same
  `_in_a_narrow_window`, and
  `a_changed_setting_at_the_edge_comes_into_view`.
- **Fixed by**: this entry's commit: the list stays where it is while
  its rows are the same ones, a row in view is left alone, and one the
  edge cuts off is brought in once its new height is known. When the
  header above the list grows or shrinks, the rows keep their place on
  the screen.

### B730. 2026-12-23, classical key exchange still ends in a long message

- **Found by**: the `shell-reviewer` (D90), with a scratch client
  against an OpenSSL server.
- **Where**: `kyubi-net`'s `tls.rs`, unverified shell, on the branch of
  D720.
- **What goes wrong**: `network.key_exchange` at `classical` is there
  for a network device that drops a long first message, but it still
  listed the post-quantum hybrid, last. A server that prefers the hybrid
  asks for its key share, and the second message is the long one, so the
  connection fails as before.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)) judging what the value is for, the
  length of every message. The first ones judged the group alone.
- **Regression test**: `every_server_connects_with_either_value` in
  `kyubi-net`'s `tls.rs`.
- **Fixed by**: this entry's commit: `classical` does not list the
  hybrid.

### B800. 2026-12-23, a second kyubi writes over the account list of the first

- **Found by**: reading the code for what a first release needs.
  `TODO.md` had listed the missing lock since 2026-12-12.
- **Where**: `kyubi`'s startup, unverified shell.
- **What goes wrong**: kyubi started twice opens the same data twice.
  Both sync every account with the same device and keys, and each saves
  the account list from the copy it read at its start, so an account
  added in one is gone after the other's next change, with its session.
- **Since**: the first build with accounts.
- **Would have caught it first**: data-root states
  ([D](#checks-the-entries-call-for)) with a kyubi already running on
  the root among the states. They start one at a time.
- **Regression test**: `a_second_kyubi_is_refused_and_touches_nothing`
  in `crates/kyubi/tests/instance.rs`, and `instance` in
  `kyubi-platform`, with a second process that is killed.
- **Fixed by**: this entry's commit (D790).

### B801. 2026-12-23, a thread or a direct chat that opens late takes the focus

- **Found by**: looking for other cases of B301 while closing what it
  had left.
- **Where**: `kyubi-ui::workspace`, `threads.rs` (the thread of a
  message), `members.rs` (a direct chat from the member list), and the
  two B301 named, `pins.rs` and `rich_rows.rs`; unverified shell.
- **What goes wrong**: each asks the account and opens a room when the
  answer comes, wherever the user is by then. What they type next goes
  to the room that opened, in the worst case as another account.
- **Since**: each since it was built. Starting a direct chat takes
  longest, since the homeserver makes the room.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with an account whose answers come
  some steps late, as for B301.
- **Regression test**: `view_tests::late_answers`, and
  `view_tests::members::a_chat_that_comes_late_moves_no_focus`.
- **Fixed by**: this entry's commit.

### B481. 2026-12-23, leaving a reason's field takes the keys elsewhere

- **Found by**: the workspace walk ([W](#checks-the-entries-call-for)),
  by a seed other than the one CI runs (`SEED=110`).
- **Where**: `reason::Leave` in `kyubi-ui`'s
  `workspace/reason_field.rs`; unverified shell.
- **What goes wrong**: the action gave the keys to the focused panel's
  own handle even where no reason was being typed. In a new tab the
  filter lost them, and what was typed next went nowhere. A keymap that
  binds the action outside the field, or `kyubi-ctl do`, reached it; the
  default keys did not.
- **Since**: D463, 2026-12-23.
- **Would have caught it first**: the walk (W) with more seeds: its one
  seed does not come to `workspace::NewTab` and then this action.
- **Regression test**:
  `workspace::membership_tests::leaving_no_reason_field_moves_no_focus`.
- **Fixed by**: this entry's commit: the action does nothing unless the
  field has the keys.

### B802. 2026-12-23, an onion address with a dot after it is taken for one Tor knows

- **Found by**: reading the sources of arti and C tor on 2026-12-13 for
  a doubt in the network decisions' specification (Q310); written here
  with the fix.
- **Where**: `kyubi-core::network::policy_check` and
  `egress::redirect_hop`, verified, and right by the specification of
  that time.
- **What goes wrong**: `http://name.onion.` counts as an onion host, so
  plain `http` to it is allowed. C tor, under `tor-external`, reads an
  ordinary name and hands it to an exit relay, which learns the onion
  name and could answer in its place and see the login. Read from the
  source, never seen.
- **Since**: the first specification of the network decisions.
- **Would have caught it first**: a comparison of kyubi's reading of a
  host with Tor's own, over names with dots, upper case and ports. It
  does not exist.
- **Regression test**:
  `an_onion_homeserver_with_a_dot_after_it_never_starts` in
  `kyubi-matrix`, and
  `a_redirect_to_an_onion_host_with_a_dot_is_refused` in `kyubi-net`.
- **Fixed by**: this entry's commit (D822).

### B803. 2026-12-23, certificate checks leave over IPv6 under "IPv4 only"

- **Found by**: Fable's second look at the specifications on 2026-12-19
  (HS13-2, Q386); written here with the fix.
- **Where**: `kyubi-core::egress::route`, verified, and right by the
  specification of that time.
- **What goes wrong**: with `network.direct.ipv4_only` on, meant for a
  VPN that carries IPv4 alone, a `direct` client still had the operating
  system check whether a certificate is revoked. The system makes those
  requests by itself and can make them over IPv6, past the VPN, from the
  real address, naming the homeserver's certificate. Accounts behind a
  proxy or Tor were never concerned.
- **Since**: the setting (D43).
- **Would have caught it first**: the leak test with an IPv4-only tunnel
  and a certificate that names a revocation list
  ([privacy-and-security.md](privacy-and-security.md)). `just leak-test`
  has no such run.
- **Regression test**: `under_ipv4_only_the_os_checks_no_revocation` in
  `kyubi-net`.
- **Fixed by**: this entry's commit.

### B804. 2026-12-23, messages are marked read behind a dialog

- **Found by**: Fable's second look at the specifications on 2026-12-19
  (Q383 (b)); written here with the fix.
- **Where**: `kyubi-core::send`, the focus facts, verified, and right by
  the specification of that time.
- **What goes wrong**: with the palette, a dialog or the image viewer
  open over a room, every message that comes into the room is marked
  read, though it is covered. The others in the room see that it was
  read, and the user's other devices stop showing it as new.
- **Since**: the first automatic receipts (D61).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with the rule that a receipt names
  only what the window showed, whatever lies over it.
- **Regression test**: `kyubi-ui`'s
  `view_tests::unread::nothing_is_marked_read_behind_what_lies_over_the_panels`.
- **Fixed by**: this entry's commit.

### B805. 2026-12-23, accounts of a profile that is not active do not count as the user's own

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the change
  for D821.
- **Where**: `kyubi-matrix`'s `account/manager.rs`, unverified shell.
- **What goes wrong**: the list of the user's own accounts, by which a
  verification is refused and an invite asked about, held only the
  accounts whose keys a start had read: those of the activated profile
  that were not paused. An account moved to a profile that was not
  active left the list too. An invite to any of them went out unasked.
- **Since**: the list took the accounts of every profile (D821); that
  change had not landed. For paused accounts, since the list (KV-14).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) over several profiles, judged by
  no request naming an account of the registry without a question.
- **Regression test**: `accounts_that_do_not_run_are_the_users_own_too`
  in `kyubi-matrix`.
- **Fixed by**: this entry's commit (D793).

### B806. 2026-12-23, `enter` held down answers the navigator dialog's question

- **Found by**: the same.
- **Where**: `kyubi-ui`'s `workspace/held_keys.rs`, unverified shell.
- **What goes wrong**: the dialog's `enter` both opens the question
  about an own account and agrees to it, and was not among the actions
  that run once for each press. A key held a little too long started the
  chat before the question could be read.
- **Since**: the change for D821, which had not landed.
- **Would have caught it first**: a view test that holds `enter` in
  every dialog whose answer comes from an account, judged by one command
  for each press. It does not exist.
- **Regression test**: `the_address_dialog_asks_before_it_starts_a_chat`
  in `kyubi-ui`.
- **Fixed by**: this entry's commit.

### B807. 2026-12-25, an audio file is called clean with a recorder's data in it

- **Found by**: audit batch AT (its finding AT-3, 2026-12-16), by
  reading; tried and seen on this day.
- **Where**: `kyubi-media`'s `inventory.rs`, unverified shell.
- **What goes wrong**: `lofty` strips an audio file and `lofty` alone
  says that it is clean. A `bext` or `iXML` chunk of a WAV file, an M4A
  file's times and handler names, and any part `lofty` does not know are
  sent, and the review says that nothing was found. A stripped Ogg file
  was reported the other way round, as still holding something, since
  `lofty` gives every Ogg file a tag.
- **Since**: the first inventory of audio, 2026-12-07.
- **Would have caught it first**: random inputs to the attachment step
  ([I](#checks-the-entries-call-for)): files of each audio type with
  random parts of random names, where no byte of a part outside the
  design's lists is left.
- **Regression test**: `every_kind_of_sound_comes_out_clean`, and the
  tests of `audio_parts`.
- **Fixed by**: this entry's commit (D796).

### B808. 2026-12-25, a joined or damaged audio file passes as clean

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading D796's
  change before it landed.
- **Where**: `kyubi-media`'s `audio_parts` and `strip_audio`, unverified
  shell.
- **What goes wrong**: a second FLAC file behind the first, or a second
  Ogg stream with the first one's serial number, is sent with its tags
  and nothing is said. An Ogg file with something between two pages
  loses its sound from there on, as `lofty` stops there, and what is
  left is called clean. A WAV or FLAC file of very many small parts
  takes time that grows with their square.
- **Since**: this change; it was never on master.
- **Would have caught it first**: the random audio files that B807
  names, with two files joined and with bytes put anywhere.
- **Regression test**: `a_second_file_behind_the_first_is_said`,
  `a_gap_in_an_ogg_file_costs_no_sound`, `a_gap_in_a_flac_file_is_said`,
  `a_kept_part_holds_nothing_more` and `many_small_parts_take_no_time`.
- **Fixed by**: this entry's commit.

### B809. 2026-12-25, the network watch reads settings it has no use for

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading D795's
  change before it landed.
- **Where**: `kyubi`'s `wakes/system_bus.rs`, unverified shell.
- **What goes wrong**: `zbus` keeps a copy of every property of an
  interface unless told not to, so kyubi asked `NetworkManager` for all
  of them, the resolvers among them, where D20 and D795 allow two. A bus
  that goes away also ended the reports without a word in the log.
- **Since**: this change; it was never on master.
- **Would have caught it first**: a made-up service in the tests that
  fails on any value the design does not name.
- **Regression test**:
  `a_network_that_comes_back_or_is_another_one_wakes` now has such a
  service.
- **Fixed by**: this entry's commit.

### B810. 2026-12-23, the window that asks for the passphrase has no title

- **Found by**: the trial of the AppImage in a new container, which
  looks for a window named Kyubi.
- **Where**: `kyubi-ui`'s `unlock.rs`, unverified shell.
- **What goes wrong**: on a system without a keyring the first window is
  the one that asks for a passphrase. The taskbar, the window switcher
  and a screen reader have no name for it.
- **Since**: ef824e2, which added the window.
- **Would have caught it first**: clean machines
  ([Q](#checks-the-entries-call-for)), which looks for the window by its
  title on a system without a keyring.
- **Regression test**: `kyubi-ui`'s
  `a_new_passphrase_is_typed_twice_and_makes_the_key_file`.
- **Fixed by**: this entry's commit.

### B811. 2026-12-23, the Linux build starts on the newest distributions only

- **Found by**: reading what the built program asks of the system.
- **Where**: `app.yml`, which built on Ubuntu 26.04.
- **What goes wrong**: `kyubi` needs glibc 2.43 and `kyubi-tor` 2.39 and
  `liblzma`. On Debian 13, Ubuntu 24.04 or openSUSE Leap 16 the
  installed app ends at once with "version `GLIBC_2.43' not found".
- **Since**: the first `app.yml` (D93).
- **Would have caught it first**: clean machines
  ([Q](#checks-the-entries-call-for)), which did not exist.
- **Regression test**: `scripts/package.py` refuses such a program, and
  `packages.yml` starts it on seven distributions.
- **Fixed by**: this entry's commit (D801).

### B812. 2026-12-23, the Windows build does not start on a clean Windows

- **Found by**: reading which DLLs the built program names.
- **Where**: `app.yml` and the build settings.
- **What goes wrong**: `kyubi.exe` and `kyubi-tor.exe` need
  `vcruntime140.dll`, which comes with other programs and not with
  Windows. Without it Windows refuses to start them.
- **Since**: the first `app.yml` (D93).
- **Would have caught it first**: clean machines
  ([Q](#checks-the-entries-call-for)). The runner that tries the
  packages has the DLL, so there the list of allowed ones judges.
- **Regression test**: `scripts/package.py` refuses a program that needs
  a DLL outside its list.
- **Fixed by**: this entry's commit (D801).

### B813. 2026-12-23, the installed app has no icon in a Linux menu

- **Found by**: reading `scripts/app-install.py` for the packages.
- **Where**: the menu entry it writes on Linux.
- **What goes wrong**: the entry names no icon and none is installed, so
  the menu and the taskbar show a blank one.
- **Since**: the first `just app-install` (D93).
- **Would have caught it first**: clean machines
  ([Q](#checks-the-entries-call-for)), judging that the menu entry names
  an icon that is there.
- **Regression test**: none for `just app-install`; it now writes the
  packages' entry and icons.
- **Fixed by**: this entry's commit (D800).

### B814. 2026-12-23, on Linux kyubi sometimes ends while it starts

- **Found by**: the trial of the AppImage on Debian and openSUSE, with
  four containers at work at once.
- **Where**: `crates/kyubi/src/contrast.rs`, unverified shell, with
  `ashpd` 0.13.13 and `zbus` 5.19.0.
- **What goes wrong**: "there is no reactor running", from zbus on a
  thread of GPUI's. `ashpd` keeps one connection to the session bus for
  the whole program, and zbus ties a connection to the runtime of the
  thread that opens it. Kyubi asked for the desktop's contrast on tokio;
  where that came before GPUI's own first question, GPUI used a tokio
  connection outside tokio. On a machine with seven kyubis starting at
  once, 10 of 94 starts ended so. On an idle one, none of 24.
- **Since**: D401.
- **Would have caught it first**: clean machines
  ([Q](#checks-the-entries-call-for)), with several starts at once.
- **Regression test**: `packages.yml`, whose containers start it some 30
  times on a busy machine.
- **Fixed by**: this entry's commit: the question goes out on GPUI's
  background threads.

### B815. 2026-12-25, no package is made from master

- **Found by**: the first run of `packages.yml` for a landing
  (51817210443).
- **Where**: `packages.yml`, the step that fetches the commit.
- **What goes wrong**: `git fetch --depth 1` of `refs/tags/v*` ends with
  exit code 1 and no word while the repository has no such tag, so every
  run stops before it packs anything.
- **Since**: 7d844165, which added the workflow.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): a run of the workflow as it
  lands. The run that passed before the landing was of the file without
  that line, which was added later for the builds of a tag.
- **Regression test**: none but the workflow's own runs.
- **Fixed by**: this entry's commit: it asks for the tags only when
  there are some.

### B816. 2026-12-26, the Windows installer is not made any more

- **Found by**: the first run of `packages.yml` that got past B815
  (51945860002).
- **Where**: `scripts/package.py`, the list of DLLs that every Windows
  has.
- **What goes wrong**: `kyubi.exe` needs `wtsapi32.dll` (the notice of a
  locked screen, D636), `wer.dll` (no crash reports, D632) and, some
  landings later, `shlwapi.dll`. Every Windows since Vista has them, but
  the list does not, so the program is refused.
- **Since**: 9359b3ff, which landed after the last run that worked. B815
  hid it for a day.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): the packer's check of the DLLs,
  run before a landing and not only after it.
- **Regression test**: `ci-windows.yml` runs `scripts/windows_needs.py`
  on the programs it builds after each landing.
- **Fixed by**: this entry's commit: they are listed, and so are the
  other DLLs of Windows that a program is likely to need next.

### B820. 2026-12-23, hint mode has no label for the log's fields

- **Found by**: an agent reading code, while a view test of the mouse
  looked for the field.
- **Where**: `kyubi-ui`'s `workspace/log_view.rs`, unverified shell.
- **What goes wrong**: hint mode labels every field but the log's filter
  and its session filter, so in the log it cannot reach them. A click
  and their own keys do.
- **Since**: not looked up.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with one more rule: every text
  field drawn has a hint target. The walk exists, the rule does not.
- **Regression test**:
  `view_tests::log_view::the_filter_is_emptied_by_mouse`, for the
  filter, by the same target.
- **Fixed by**: this entry's commit.

### B482. 2026-12-25, a frozen spec makes inches of a percentage

- **Found by**: an audit (the verus-auditor on the first frozen spec of
  component 164, finding 1).
- **Where**: `kyubi-core::sums` (`spec_target`), verified component,
  frozen spec not yet proved.
- **What goes wrong**: behind a number, an `in` was the conversion only
  where a digit or a letter follows. `fend-core` converts to `%` and to
  a bracketed unit as well, so `3/8 in %`, which is 37.5%, became
  `3/8 inch %`, which is 0.00375 inches: a wrong number shown as the
  answer.
- **Since**: the spec's first version, the same day.
- **Would have caught it first**: the audit that found it
  ([A](#checks-the-entries-call-for)), which exists (D89), before any
  proof. It compared what the library says of a million generated sums
  before and after the edits; the independent property test
  ([I](#checks-the-entries-call-for)) is to run the library too.
- **Regression test**: the cases with `%` and `(` in
  `lemma_su2_inches_by_example`, and `sums::tests::a_sum_is_worked_out`.
- **Fixed by**: the amended spec, frozen and proved the same day.

### B483. 2026-12-26, an old refusal stays beside the messages it was about

- **Found by**: a view test of `/delete`, before it landed.
- **Where**: `kyubi-ui`'s `workspace/deleting.rs`, unverified shell.
- **What goes wrong**: a `y` pressed while the rooms are still read is
  refused in the status bar. The refusal stayed there once the list had
  come and the messages were deleted, in place of what was done.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: A walk over a question's stages, each
  key at each stage: the status bar never holds a refusal the stage no
  longer gives. ([P](#checks-the-entries-call-for)); not built.
- **Regression test**: `the_question_says_whose_messages_go`.
- **Fixed by**: the commit of `/delete`: a new stage of the question
  clears the status bar.

### B484. 2026-12-26, a search that the user ends deletes what it found

- **Found by**: the shell review of `/delete`, before it landed.
- **Where**: `kyubi-ui`'s `workspace/deleting.rs`, unverified shell.
- **What goes wrong**: `s`, "Ask about what was found", after a command
  with `--yes` ended the search, and `--yes` then had the part found by
  then deleted without a question.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: The same walk as for B483, with and
  without `--yes`: a key whose text says "ask" leads to a question.
  ([P](#checks-the-entries-call-for)); not built.
- **Regression test**: `an_ended_reading_asks_in_spite_of_yes`.
- **Fixed by**: the commit after the review: ending the search takes
  `--yes` back.

### B485. 2026-12-26, somebody else's event goes with a deleted message

- **Found by**: the shell review of `/delete`, before it landed; nothing
  called it yet.
- **Where**: `kyubi-matrix`'s `account::deleting`, unverified shell.
- **What goes wrong**: the edits of a message chosen in a timeline were
  deleted with it by their relation alone. Anybody can send an event
  that says it edits a message, so a stranger's went too, unasked, or
  its refusal kept the real edits behind it from being deleted. After a
  pause an edit was sent for without a new look at the room.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: A property test of the deletion
  against a homeserver whose events have random senders: every event
  deleted was judged by the core, with its own sender.
  ([P](#checks-the-entries-call-for)); not built.
- **Regression test**: `a_row_takes_its_edits_along`.
- **Fixed by**: the commit after the review: an edit is of the message's
  sender, and goes the same judged way as a message.

### B486. 2026-12-26, a message with an odd relation is passed over by `/delete`

- **Found by**: the shell review of `/delete`, before it landed.
- **Where**: `kyubi-matrix`'s `account::deleting`, unverified shell.
- **What goes wrong**: a message whose `m.relates_to` has a field of the
  wrong type was not read, and an encrypted one that refers to another
  event in the open was taken for a vote. Both stand in the timeline,
  and neither was deleted or counted, so spam could be sent past the
  command.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: A property test with random JSON in
  `content`: whatever the timeline shows as a message, the search
  counts. ([P](#checks-the-entries-call-for)); not built.
- **Regression tests**: `an_odd_relation_hides_no_message`,
  `an_event_is_sorted_by_its_type_and_relation`.
- **Fixed by**: the commit after the review: a field of the wrong shape
  counts as missing, and an encrypted event that refers to another is
  decrypted to see what it is.

### B487. 2026-12-26, nothing is said where the system has no file dialog

- **Found by**: a look at `/myroomavatar` in the running app, on a Linux
  system without a desktop portal.
- **Where**: `kyubi-ui`'s `workspace/own_member.rs` and
  `workspace/attachment_review.rs`, unverified shell.
- **What goes wrong**: the command, and the button that attaches a file,
  did nothing and said nothing when the dialog could not open.
- **Since**: the button since 2026-12-22; the command never landed so.
- **Would have caught it first**: A lint for `let Ok(Ok(..)) = .. else`
  that drops an error of the system without a word.
  ([L](#checks-the-entries-call-for)); not built.
- **Regression test**: none: the test platform's dialog cannot fail.
- **Fixed by**: the commit that adds this entry: both say so in the
  status bar.

### B488. 2026-12-26, an edit that waits goes out after `/delete` deleted its message

- **Found by**: the review of deleting the messages that are selected,
  which goes the same way.
- **Where**: `kyubi-matrix`'s `account::deleting`, unverified shell.
- **What goes wrong**: an edit of an own message that waits in the send
  queue, as without a connection, stayed there when `/delete` deleted
  the message. It was sent later and brought the text back to the
  homeserver. Deleting one message from its menu drops such edits first.
- **Since**: the first version of the path, on its branch. It was never
  on master.
- **Would have caught it first**: a random walk over sending, editing
  and deleting, with the connection cut now and then, that looks at the
  end for the text of deleted messages in what the server got
  ([N](#checks-the-entries-call-for)); not built.
- **Regression test**: `an_edit_that_waits_goes_with_its_message` in
  `crates/kyubi-matrix/tests/deleting.rs`.
- **Fixed by**: the commit that adds this entry: the waiting edits of an
  own message are dropped right before its deletion is sent.

### B690. 2026-12-25, `/join` on several addresses leaves an invitation's history behind

- **Found by**: an agent, merging the background tasks (D680) with
  reasons for joining (D463). It was never on master.
- **Where**: `kyubi-matrix`'s `account::links::join_listed`, unverified
  shell.
- **What goes wrong**: a room of a list is joined by one plain request
  unless the account is invited to it, since only the SDK's join takes
  the history the inviter shared. Whether it is invited was asked of the
  store alone, which cannot tell for an address: such a room was joined
  without that history.
- **Since**: the first version of the function, on its branch.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): the design's sentence on
  invitations, with a link of each form.
- **Regression test**: `membership::a_room_of_a_list_is_joined_in_turn`,
  which names the room both ways.
- **Fixed by**: this entry's commit: the homeserver is asked which room
  an address names, as the SDK's own join does.

### B691. 2026-12-25, a paused command on rooms goes on at its account's next actor

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-ui`'s `workspace/room_commands.rs`, unverified
  shell.
- **What goes wrong**: `/leave`, `/join`, `/topic` and `/roomname` on
  several rooms wait for the user in the window, and looked the account
  up anew for each room. Paused, then given another connection, the
  command still said that it was paused, and going on left the other
  rooms over the new connection, unasked. D682 ends a command with its
  account.
- **Since**: the first version of the background tasks, on its branch.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)), had D682 been tested for each
  kind of command and not for people alone.
- **Regression test**:
  `view_tests::tasks::a_paused_command_on_rooms_ends_with_its_actor`.
- **Fixed by**: this entry's commit: the command keeps the actor it
  began with, and a paused one is cut off when that ends.

### B692. 2026-12-25, two commands on one room's roles write over each other

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-matrix`'s `account/steer.rs` and
  `account/moderation.rs`, unverified shell.
- **What goes wrong**: the account's turn was one request. Of two
  commands that change roles in one room both read the levels, and then
  each wrote its own whole event: the second put back what the first had
  changed, and both said that all was done. Two such commands could
  overlap before; the turns made it certain. Waiting in line for the
  turn could also make what was read minutes old.
- **Since**: the first version of the background tasks, on its branch.
- **Would have caught it first**: interleavings
  ([C](#checks-the-entries-call-for)) of two commands at an account,
  against one after the other.
- **Regression test**:
  `moderation::two_changes_of_levels_keep_each_other`, and
  `account::steer`'s `a_step_keeps_its_turn_until_it_is_paused`.
- **Fixed by**: this entry's commit: a step keeps its turn from its
  first read to its last request, and gives it up only when the user
  pauses.

### B693. 2026-12-25, trying again shares the history that was to be kept back

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-ui`'s `workspace/tasks.rs`, unverified shell.
- **What goes wrong**: who chose to invite without the room's earlier
  messages, and then tried again from the background tasks those that
  had failed, was asked about an invitation with them. The question left
  out a line and said nothing else.
- **Since**: the first version of the background tasks, on its branch.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): each choice of a question is the
  same when it is asked again.
- **Regression test**:
  `view_tests::tasks::trying_again_keeps_the_history_back`.
- **Fixed by**: this entry's commit: the task keeps the choice.

### B694. 2026-12-25, a room that was joined, or a person who was invited, is said to have failed

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-matrix`'s `account/links.rs` and
  `account/moderation.rs`, unverified shell.
- **What goes wrong**: where matrix-sdk's join or its invitation with
  history failed, the step failed. Both are several requests: the
  account may have joined, or the person been invited, before a later
  one failed or an answer was lost.
- **Since**: the first version of the background tasks, on its branch.
- **Would have caught it first**: random faults on the connection
  ([N](#checks-the-entries-call-for)), with the rule that a step that is
  said to have failed changed nothing.
- **Regression test**:
  `moderation::an_invitation_whose_answer_was_lost_is_done` and
  `membership::a_join_is_unclear_only_once_it_was_sent`.
- **Fixed by**: this entry's commit: the room says what became of it,
  and without an answer from there it is not known.

### B695. 2026-12-25, a join that was never sent may have been done

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-matrix`'s `account/links.rs` and
  `account/room_admin.rs`, unverified shell.
- **What goes wrong**: where the homeserver did not answer which room an
  address names, or whether a room is in its public list, the step said
  that it may be done. Nothing but a question had been sent.
- **Since**: the first version of the background tasks, on its branch.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): each request of a step without an
  answer.
- **Regression test**:
  `membership::a_join_is_unclear_only_once_it_was_sent`.
- **Fixed by**: this entry's commit: a read without an answer is a step
  that was not done.

### B696. 2026-12-25, answering for one person drops the others that failed

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-ui`'s `workspace/acting.rs`, unverified shell.
- **What goes wrong**: where some of a list failed and one person raised
  a new question, agreeing to it took the whole earlier task off the
  list and put one with that person in its place. The others were in no
  list and could not be tried again.
- **Since**: the first version of the background tasks, on its branch.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): D680 says that what has ended
  stays until the user clears it.
- **Regression test**:
  `view_tests::tasks::a_question_of_one_keeps_what_failed_beside_it`.
- **Fixed by**: this entry's commit: the new task takes the others over
  as they were. Commands on rooms do the same.

### B697. 2026-12-25, what a read-only room held back counts as failed

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-ui`'s `workspace/tasks.rs`, unverified shell.
- **What goes wrong**: an act in a room the user keeps read-only was
  listed as failed and offered again, where the design calls it refused.
- **Since**: the first version of the background tasks, on its branch.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): each failure's place in the
  design's list.
- **Regression test**:
  `view_tests::tasks::a_room_kept_read_only_is_no_failure`.
- **Fixed by**: this entry's commit: it is refused.

### B698. 2026-12-25, what was said of a removed account's task stays

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-ui`'s `workspace/tasks.rs`, unverified shell.
- **What goes wrong**: the last text for screen readers, which can name
  a person, a room or a file, stayed in the accessibility tree after its
  account was removed.
- **Since**: the first version of the background tasks, on its branch.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), with the rule that nothing drawn
  or spoken names a removed account.
- **Regression test**:
  `view_tests::tasks::an_account_takes_its_tasks_with_it`, which looks
  at that text now.
- **Fixed by**: this entry's commit: the text goes with the account.

### B699. 2026-12-25, images load for ever at an account that stopped

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-ui`'s `workspace.rs`, unverified shell.
- **What goes wrong**: images on their way when their account stopped
  stayed among the background tasks as loading, with no way to take them
  off, until the account was back.
- **Since**: the first version of the background tasks, on its branch.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)): what is said to run runs.
- **Regression test**:
  `view_tests::previews::an_image_does_not_load_at_a_stopped_account`.
- **Fixed by**: this entry's commit: the end of the account's actor
  takes them off the list.

### B821. 2026-12-25, a pointer at the window's edge misses what stands there

- **Found by**: the owner, using a maximized window.
- **Where**: `kyubi-ui`'s `workspace/chrome.rs`, `scroll.rs`,
  `workspace/media_viewer.rs` and the panels' frames, unverified shell.
- **What goes wrong**: the outermost pixels belong to frames and
  spacing. A press on the last pixel at the right moves a list but
  cannot drag its scroll bar, whose thumb begins 5 pixels further in;
  one on the first pixel at the top misses every button of the window
  bar; the media viewer's Close button and scroll bar are missed alike.
- **Since**: the first window bar and the first scroll bars.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with one more rule: a press on the
  window's outermost pixel does what one on the control nearest to it
  does. The walk exists, the rule does not.
- **Regression test**: `workspace::edge_tests`,
  `mouse_tests::a_scroll_bar_is_dragged_from_the_edge` and
  `view_tests::media::the_viewer_is_worked_from_the_windows_edges`.
- **Fixed by**: this entry's commit (D812).

### B822. 2026-12-25, the log's button in the status bar is blank

- **Found by**: the owner, who missed a button for the log.
- **Where**: `kyubi-ui`'s `workspace/status_bar.rs` and
  `workspace/emoji_picker.rs`, unverified shell.
- **What goes wrong**: the button is there, takes a press and has a
  tooltip, but draws nothing, and so do the icons beside "Emoji" and
  "Stickers" in the composer's picker. GPUI draws an icon only in a
  colour set on the icon itself; it takes none from its parent.
- **Since**: 75f6e676b (2026-12-23) for the log's.
- **Would have caught it first**: a rule read from the sources: every
  icon that is made has a colour. No family fits, since nothing is run.
  It exists since this entry: `a11y::tests::every_icon_has_a_colour`.
- **Regression test**: the same.
- **Fixed by**: this entry's commit.

### B840. 2026-12-23, the taskbar badge outlives the window

- **Found by**: the `shell-reviewer`, before the badge landed.
- **Where**: `kyubi-ui`'s `taskbar.rs` and `stage.rs`, unverified shell.
- **What goes wrong**: only the window's stage counts, and GPUI calls no
  observer of a window that is gone. On macOS, where the process goes on
  without a window, the Dock would have shown the last number until the
  process ended. While several profiles stop one after the other, a
  message could still have flashed an icon without a window.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with closing the window among its
  steps, and the rule that no state names a window that is gone.
- **Regression test**: `the_icon_is_bare_once_the_window_is_gone` in
  `kyubi-ui`'s `workspace/taskbar_tests.rs`.
- **Fixed by**: this entry's commit.

### B841. 2026-12-23, a signed-out account's messages stay on the badge

- **Found by**: the `shell-reviewer`, before the badge landed.
- **Where**: `kyubi-ui`'s `workspace/quiet.rs`, unverified shell.
- **What goes wrong**: an account whose session the server has ended
  keeps its rooms and their counts, so its unread messages stayed in the
  total for good, whatever was read elsewhere. The window's title had
  the same fault before.
- **Since**: this entry's commit for the icon, which never landed.
- **Would have caught it first**: random runs of sync answers, sign-outs
  and reads on another device ([N](#checks-the-entries-call-for)), and
  the rule that a total falls to 0 once everything has been read on the
  server.
- **Regression test**: `a_signed_out_account_counts_nothing` in
  `kyubi-ui`'s `workspace/taskbar_tests.rs`.
- **Fixed by**: this entry's commit.

### B842. 2026-12-23, the taskbar button stays lit after a flash is ended

- **Found by**: an agent looking at pictures of a real Windows taskbar
  on a CI machine, before the flash landed.
- **Where**: `kyubi-platform`'s `taskbar.rs`, unverified shell.
- **What goes wrong**: `FlashWindowEx` with `FLASHW_STOP` leaves the
  button as it is at that moment, though its documentation says it
  restores the window. So once the messages had been read on another
  device, the button stayed red until Kyubi was opened.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: the same tests on every OS
  ([O](#checks-the-entries-call-for)), with a picture of the real
  taskbar compared with what the snapshot says the icon does.
- **Regression test**: none: the test machines' picture is not judged by
  a test yet. The calls now made were tried in five phases of a flash
  and after it had ended.
- **Fixed by**: this entry's commit.

### B843. 2026-12-26, a click on the taskbar unmaximizes any program's window

- **Found by**: the owner using the app, and then another program.
- **Where**: `kyubi-platform`'s `taskbar.rs`, unverified shell.
- **What goes wrong**: to take the light off its taskbar button when a
  flash ended (B842), kyubi told the taskbar through
  `ITaskbarList::ActivateTab` that its own button was the active one,
  and then that the front window's was. Explorer does not forget such a
  word. From the first flash that ended, a click on the button of the
  maximized window in front gave it its smaller size instead of
  minimizing it, whichever program it belonged to, until Explorer was
  restarted.
- **Since**: 9d2b7dd8e.
- **Would have caught it first**: the same tests on every OS
  ([O](#checks-the-entries-call-for)), with a second program's window on
  the real desktop that must answer clicks on its button in the same way
  before and after each of kyubi's actions. It does not exist.
- **Regression test**: none runs. `clippy.toml` forbids the call. On a
  CI machine with Windows Server 2025, a script made the calls and
  clicked the button of another program's maximized window: it was
  minimized each time until the two `ActivateTab` calls and restored
  each time after them, and `FlashWindowEx` with `FLASHW_STOP` alone
  changed nothing.
- **Fixed by**: this entry's commit, which makes the call no more. The
  button may stay lit after a flash, as in B842, until kyubi is opened.

### B860. 2026-12-23, the decoding process crashes on Linux when files come at once

- **Found by**: `everyone_who_asks_gets_their_own` in
  `crates/kyubi-decoder/tests/it/pictures.rs`, on its first run. Nothing
  had landed.
- **Where**: `kyubi-decoder`'s start and `kyubi-platform`'s
  `confine_self`, unverified shell.
- **What goes wrong**: a thread that was started but had not run yet
  when the process confined itself then makes a system call the filter
  refuses (`rseq`, in glibc 2.39), and glibc ends the process. 33 of 80
  processes that were sent twelve files at once died this way.
- **Since**: the commit before this entry's, on the same branch.
- **Would have caught it first**: this test, or any that starts the
  process often under load. No check in place looks for a race with the
  C library.
- **Regression test**: the same test. By hand, 160 processes under the
  same load all answered after the fix.
- **Fixed by**: this entry's commit: the threads say that they run
  before the process is confined.

### B861. 2026-12-25, on Linux a decoding process that crashes never ends

- **Found by**: the `shell-reviewer`, before anything landed.
- **Where**: `kyubi-platform`'s `confined/unix.rs`, unverified shell.
- **What goes wrong**: Rust's handler for a fault asks the system for
  its own handling back and runs the fault again. `seccomp` refuses the
  asking, so the process faults for ever and takes a whole processor
  core, until kyubi ends it after 15 seconds, or for good where kyubi is
  gone. `abort` ends in the same loop.
- **Since**: the process's first version, on the same branch.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)), one for each way a process can
  end, run in the confined process. The tests had a stand-in that ended
  by itself, unconfined.
- **Regression test**:
  `confinement::a_confined_process_that_faults_ends` and
  `a_confined_process_has_only_so_much_of_the_processor`.
- **Fixed by**: this entry's commit.

### B862. 2026-12-25, photos of 17 to 50 megapixels do not open in the viewer

- **Found by**: the `shell-reviewer`, before anything landed.
- **Where**: `kyubi-media`'s `sized.rs`, unverified shell.
- **What goes wrong**: a picture was resized over a copy of 16 bytes a
  pixel. In the main process that only took memory. The decoding process
  has 768 MiB, ended, and the photo was refused.
- **Since**: pictures go through the decoding process, on the same
  branch.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): the largest picture each limit
  lets through, at every side kyubi asks for, in the real process. They
  had small files alone.
- **Regression test**: `pictures::large_photos_are_shown_in_the_viewer`
  and `sized::tests::it_resizes_as_the_image_crate_does`.
- **Fixed by**: this entry's commit: the resize goes row by row. A photo
  of 20 megapixels is resized in 0.37 s where it took 1.28 s (one run
  each, in a container).

### B863. 2026-12-25, another program can keep a decoding process's pipe open

- **Found by**: the `shell-reviewer`, before anything landed, by
  reading.
- **Where**: `kyubi-platform`'s `confined/windows.rs`, unverified shell.
- **What goes wrong**: Windows gives a new process every handle that is
  marked for inheriting at that moment. `kyubi-tor`, started while a
  decoding process is, could get the ends of its pipes. Kyubi would then
  wait for an answer after it had ended the process. macOS has the same
  gap between making a pipe and marking it. Not seen to happen.
- **Since**: the process's first version, on the same branch.
- **Would have caught it first**: interleavings
  ([C](#checks-the-entries-call-for)) of the places that start a
  process. None is checked so.
- **Regression test**: none: what would show it is a race of a few
  microseconds inside the system's calls.
- **Fixed by**: this entry's commit: `kyubi_platform::starting`.

### B864. 2026-12-25, the decoding process does not try to start a program

- **Found by**: the `shell-reviewer`, before anything landed.
- **Where**: `kyubi-platform`'s `reach`, unverified shell.
- **What goes wrong**: the attempt first opens the null device for the
  program's input. In a confined process that fails, so the start itself
  is never tried, and a process that could start programs but open no
  file would be taken for a confined one. The filter did refuse it.
- **Since**: the process's first version, on the same branch.
- **Would have caught it first**: the confinement's tests with one
  measure left out at a time, each of which must be reported. No family
  covers that, and it does not exist.
- **Regression test**: none beside the two tests of what is reached;
  that the call is now made was seen with `strace`.
- **Fixed by**: this entry's commit: the program gets what the process
  has.

### B865. 2026-12-25, one account's pictures delay another account's requests

- **Found by**: the `shell-reviewer`, before anything landed.
- **Where**: `kyubi-matrix`'s `avatars.rs` and `previews.rs`, unverified
  shell.
- **What goes wrong**: a request kept its place among an account's four
  until its file was decoded, and the three processes are shared by all
  accounts. Pictures made to take long, sent to one account, held up
  what another account asked its server for, in another profile too. Two
  servers that work together could see that.
- **Since**: pictures go through the decoding process, on the same
  branch.
- **Would have caught it first**: account timing
  ([T](#checks-the-entries-call-for)) with slow pictures in one profile.
  It does not exist.
- **Regression test**:
  `pictures::tests::each_account_has_places_of_its_own` holds the
  account's own places. None holds that a request's place is free before
  its file is decoded.
- **Fixed by**: this entry's commit.

### B866. 2026-12-25, a thumbnail is refused for good where no decoding process starts

- **Found by**: the `shell-reviewer`, before anything landed.
- **Where**: `kyubi-ui`'s `picture.rs`, unverified shell.
- **What goes wrong**: the thumbnails of modules took "no process starts
  now" for "this is no picture" and never asked again. Each also kept
  one of GPUI's few background threads while it waited.
- **Since**: thumbnails go through the decoding process, on the same
  branch.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): each answer of the decoder at
  each place that asks it.
- **Regression test**:
  `picture::tests::a_thumbnail_waits_for_a_decoder`.
- **Fixed by**: this entry's commit: they are decoded one after another,
  and asked for again.

### B867. 2026-12-26, a jump back while the file loads ends the video

- **Found by**: the change's own test of a jump that is called off,
  before anything landed.
- **Where**: `kyubi-player`'s C file, on the branch that adds it.
- **What goes wrong**: the function that FFmpeg reads through emptied
  FFmpeg's buffer before it knew whether bytes would come. When the jump
  was called off for want of bytes, the buffer still counted as holding
  what it held before, so the next question decoded zeros and the file
  was refused.
- **Since**: the first version of that function, the same day.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): each question called off at each
  place, and the file played on after it.
- **Regression test**:
  `files::what_has_not_arrived_is_waited_for_and_can_be_called_off`.
- **Fixed by**: this entry's commit: only bytes that came are copied
  into the buffer.

### B868. 2026-12-26, a video that waits to be played shows an empty page

- **Found by**: looking at the running app with three videos from the
  test homeserver.
- **Where**: `kyubi-ui`'s media viewer, on the branch that adds videos.
- **What goes wrong**: going on to a video with the arrows showed the
  play button on nothing, though the message brought a picture, which
  the room shows. The same while a video loaded. The viewer drew that
  picture for an image that loads and not for a video.
- **Since**: the first version of the player's page, the same day.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with a rule for the viewer: while
  the file itself isn't shown, and nothing failed, the message's own
  picture is painted. B246's test asks this for images alone.
- **Regression test**: `player::the_picture_of_a_video_plays_it`.
- **Fixed by**: this entry's commit.

### B869. 2026-12-26, a hostile file fills kyubi's memory with tiny pictures

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the player
  before it lands.
- **Where**: `kyubi-core::playing::clock`, `asks` (VP-17), verified,
  with a rule too weak.
- **What goes wrong**: how many pictures may wait was limited by their
  bytes alone. A player that its file took over could send pictures of
  one pixel without end and claim a sound that never comes: each costs
  kyubi some 100 bytes beside its four, so 128 MiB of them are several
  gigabytes, and each look at them copied all their moments.
- **Since**: the first version of the player, the same day; it never
  landed.
- **Would have caught it first**: the player's side fuzzed
  ([F](#checks-the-entries-call-for)) as a whole `Playback`, judged by
  kyubi's memory, not only the reading of one answer.
- **Regression test**:
  `hostile_play::tiny_pictures_without_end_are_not_all_taken` and
  `only_so_many_pictures_wait`.
- **Fixed by**: this entry's commit.

### B880. 2026-12-23, a key file with a passphrase given up stays for good

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the
  change.
- **Where**: `kyubi-matrix`'s `key_move.rs`, unverified shell.
- **What goes wrong**: keys moved to the keyring and to a new passphrase
  within a week left the first key file, which opens with the first
  passphrase. It was looked at once, on the day of the second move, when
  the week was not over, and never again.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: random data roots
  ([D](#checks-the-entries-call-for)) with two moves and many days,
  judged by no file being left that opens with an earlier passphrase.
- **Regression test**: `an_old_file_outlives_a_new_one_nobody_opened`.
- **Fixed by**: this entry's commit: every start asks, and the week
  counts only while the keyring has the keys.

### B881. 2026-12-23, a power cut can take a key file and its copy

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the
  change.
- **Where**: `kyubi-matrix`'s `sealed.rs`, unverified shell.
- **What goes wrong**: a file was written and renamed, and the disk was
  not told to keep the new name. The keyring's copies of what is in it
  were deleted soon after. A power cut in between could have left
  neither.
- **Since**: the code that writes sealed files; what is deleted for them
  since this entry's commit, which never landed.
- **Would have caught it first**: a model of a disk that forgets every
  name it was not told to keep ([D](#checks-the-entries-call-for)).
- **Regression test**: none: a test cannot cut the power. The order is
  in `forget` and `to_keyring`.
- **Fixed by**: this entry's commit: the name is flushed before anything
  goes that the file stands for.

### B882. 2026-12-23, a list of accounts that cannot be read costs its key

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the
  change.
- **Where**: `kyubi-matrix`'s `secrets.rs`, unverified shell.
- **What goes wrong**: an installation under `--data-root` takes the
  shared state key over when it opens its list of accounts. A list that
  could not be read just then counted as one that the key does not open,
  so the installation took a new entry, without a key, for good.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: random data roots
  ([D](#checks-the-entries-call-for)) with files that fail to open once.
- **Regression test**: `an_unreadable_registry_gives_up_no_key`.
- **Fixed by**: this entry's commit: such a start stops and changes
  nothing.

### B883. 2026-12-23, a run deletes its own log

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the
  change.
- **Where**: `kyubi`'s `log_files.rs`, unverified shell.
- **What goes wrong**: where the clock had been set back and ten files
  of a later date were there, the file just begun was the oldest by name
  and was deleted.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: random clocks over the files' names.
- **Regression test**: `the_file_of_this_run_stays`.
- **Fixed by**: this entry's commit.

### B884. 2026-12-23, a first passphrase makes the data folder for everybody to read

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the
  change.
- **Where**: `kyubi-matrix`'s `key_file.rs`, unverified shell.
- **What goes wrong**: as B634, by the other thing a new installation
  can write first: `keys.enc` made `<data>` with mode 0755 on Linux
  until the next start closed it.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: as B634.
- **Regression test**: `a_new_key_file_closes_its_folder`.
- **Fixed by**: this entry's commit: `kyubi_platform::make_private_dir`
  makes every one of them.

### B1240. 2026-12-26, a message read with a key from an invitation does not say who shared it

- **Found by**: an agent (Claude Opus 5.6) reading MSC4268 and the
  timeline's code for the sharing of history with somebody already in a
  room.
- **Where**: `kyubi-matrix`'s `account/rows.rs`, unverified shell.
- **What goes wrong**: MSC4268 asks a client to say which user gave the
  key, since that user could make a message seem to be another's. A
  message read with a key that came with an invitation showed the
  general grey shield, without a word of whoever invited the account.
- **Since**: the first invitations that share history.
- **Would have caught it first**: no check here; a list of what each
  supported MSC demands of a client, each line with its test, would be
  one, and does not exist.
- **Regression test**: `a_shared_key_shows_in_the_shield` and
  `a_shield_says_who_shared_the_key`.
- **Fixed by**: this entry's commit (D1102, HX-18).

### B1241. 2026-12-26, a refused second yes hides that the messages were shared

- **Found by**: the change's own view tests, before it landed.
- **Where**: `kyubi-ui`'s `workspace/share_history.rs`, unverified
  shell.
- **What goes wrong**: `y` pressed again while the keys were on their
  way was refused in the status bar, and the refusal stayed there over
  the word that the sharing had worked. The same with a second press for
  offered messages.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: the change's own tests did
  ([E](#checks-the-entries-call-for)).
- **Regression test**: `the_command_asks_before_it_shares` and
  `an_offer_is_got_or_not`.
- **Fixed by**: this entry's commit.

### B1242. 2026-12-26, an account of a closed profile counts as somebody else

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the change
  before it landed.
- **Where**: `kyubi-matrix`'s `account/history_share.rs`, unverified
  shell.
- **What goes wrong**: whether a person is another account Kyubi holds
  was looked up in the list of accounts read in this run. An account of
  a profile that was not opened, or whose keys could not be read, was
  not on it, so a room's keys could be shared with it or taken from it,
  which D46 and D821 rule out. The core's answer to an unread list,
  `AccountsNotRead`, was never asked for.
- **Since**: this entry's commit; it never landed. The verification
  steps use the same list and are the open question Q258.
- **Would have caught it first**: runs of several accounts in random
  profiles, a random part of them closed or locked, judged by "no
  message goes from one account Kyubi holds to another". It does not
  exist; [T](#checks-the-entries-call-for) makes such runs and judges
  time alone.
- **Regression test**: `accounts_of_a_closed_profile_are_the_users_own`,
  `all_reads_who_is_not_recorded` and
  `no_key_moves_between_own_accounts`.
- **Fixed by**: this entry's commit.

### B1243. 2026-12-26, a stranger's bundles hold up the user's own words

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the change
  before it landed.
- **Where**: `kyubi-matrix`'s `account/history_share/offers.rs`,
  unverified shell.
- **What goes wrong**: after each change of a room or a person, the
  account looked for the sender of every offer it had no reason to hear
  from, in every room, before it heard anything else. Anybody can send
  bundles that name invented rooms, up to 512 remembered, so
  *Get the messages* could wait for long.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: [H](#checks-the-entries-call-for),
  with an account's tasks judged like the window's thread.
- **Regression test**: none, since only the time differs; the senders
  are now looked for one at a time, after everything else.
- **Fixed by**: this entry's commit.

### B1244. 2026-12-26, a change during the upload of shared keys is not noticed

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the change
  before it landed.
- **Where**: `kyubi-matrix`'s `account/history_share.rs`, unverified
  shell.
- **What goes wrong**: after the file of keys was uploaded, which can
  take minutes, only the person's devices and identity were read again.
  Had they left the room, or its history been closed meanwhile, its key
  still went to them.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: [C](#checks-the-entries-call-for).
- **Regression test**: `a_change_during_the_upload_keeps_the_key_here`.
- **Fixed by**: this entry's commit.

### B1245. 2026-12-26, a second press on "Get the messages" loses the notice

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the change
  before it landed.
- **Where**: `kyubi-ui`'s `workspace/share_history.rs` and
  `kyubi-matrix`'s `account/history_share/offers.rs`, unverified shell.
- **What goes wrong**: while the account asked for the person's devices,
  the notice did not show that anything was under way. A second press
  was answered "that offer is gone", and the window took the notice
  away, so a failure of the first could not be tried again.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: [C](#checks-the-entries-call-for).
- **Regression test**: `an_offer_is_got_or_not` and
  `a_file_that_nobody_wants_any_more_opens_nothing`.
- **Fixed by**: this entry's commit.

### B1246. 2026-12-26, a notice of offered messages outlives its account's restart

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the change
  before it landed.
- **Where**: `kyubi-ui`'s `workspace/reroute.rs` and `kyubi-matrix`'s
  `account/history_share/offers.rs`, unverified shell.
- **What goes wrong**: an account that started anew told the window of a
  room's offers only where there were any. A notice from before stayed
  though its offer was gone or had another key, and its buttons did
  nothing. The same after a timeline was closed and opened again.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: [W](#checks-the-entries-call-for),
  with accounts that restart between two steps.
- **Regression test**:
  `an_open_room_is_told_even_that_nothing_is_offered`.
- **Fixed by**: this entry's commit.

### B1247. 2026-12-26, Kyubi shares a file of keys that Kyubi refuses

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the change
  before it landed.
- **Where**: `kyubi-matrix`'s `account/history_share.rs`, unverified
  shell.
- **What goes wrong**: the limits of 32 MiB and 50,000 keys held only
  for what is received. A room with more was uploaded, sent and reported
  as shared, and the person's Kyubi refused it for good. The list of
  what is withheld, which nobody needs, counted towards the size.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: a round trip over bundles of random
  sizes, the limits among them: what one Kyubi sends, another takes. It
  does not exist.
- **Regression test**:
  `a_bundle_that_is_too_long_goes_without_what_is_withheld`.
- **Fixed by**: this entry's commit.

### B1248. 2026-12-26, an offer from somebody new shows only after a while

- **Found by**: an agent (Claude Opus 5.6) in the live app, with a
  client on matrix-js-sdk as the member who shares.
- **Where**: `kyubi-matrix`'s `account/history_share/offers.rs`,
  unverified shell.
- **What goes wrong**: an account that joined a room of a space didn't
  know the devices of the member who had shared its messages, and the
  notice waits until it does. The SDK asks for them after a later sync,
  which in a quiet room took more than ten seconds.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: no check here. The tests told the
  account of the member at once, as no homeserver does that loads
  members lazily; [P](#checks-the-entries-call-for) runs against real
  ones and would show it if it judged how soon a thing is shown.
- **Regression test**:
  `an_offer_from_somebody_new_shows_without_another_sync`; it fails
  without the fix.
- **Fixed by**: this entry's commit.

### B1249. 2026-12-27, keys go out after the user stopped or the invitation ended

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the change
  before it landed.
- **Where**: `kyubi-matrix`'s `account/history_share.rs` and
  `account/history_share/ahead.rs`, unverified shell.
- **What goes wrong**: the notes were asked for each device right before
  the call that sends. That call first asks the homeserver for a key of
  each device it has no session with, and sent whatever happened in that
  time: a stop, a declined invitation, a device that the user blocked.
  The share by hand had the same gap.
- **Since**: 3f2771df7; the share by hand since the change that brought
  it.
- **Would have caught it first**: [C](#checks-the-entries-call-for),
  with each request of the SDK's as a point where another task runs.
- **Regression test**:
  `nothing_goes_once_the_permission_ended_in_the_last_moment`,
  `a_device_blocked_in_the_last_moment_gets_nothing`; each fails without
  the fix.
- **Fixed by**: this entry's commit.

### B1290. 2026-12-27, reading the backup stands in the way of reading the members

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the change
  before it landed.
- **Where**: `kyubi-matrix`'s `account/history_share/ahead.rs`,
  unverified shell.
- **What goes wrong**: one list noted for which rooms the members and
  for which the backup had been asked for, so each kept the other from
  being read, and a failure of either was never tried again. The room's
  notice then never came.
- **Since**: 3f2771df7, which never landed.
- **Would have caught it first**: [N](#checks-the-entries-call-for),
  with accounts that have a backup; no test of the change had one.
- **Regression test**: `a_backup_that_did_not_answer_is_read_again`;
  each fails without the fix.
- **Fixed by**: this entry's commit.

### B1291. 2026-12-27, whoever joined while Kyubi was closed is not seen in the room

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the change
  before it landed.
- **Where**: `kyubi-matrix`'s `account/history_share/ahead.rs`,
  unverified shell.
- **What goes wrong**: after a start, or a sync that left something out,
  only the spaces were asked about. The rooms were read from the store,
  which doesn't know of such a joining until the room is opened, so what
  the user had chosen for it did not happen, and messages that reached
  the person as a member looked like a gap later. The other way round, a
  message of the user's asked the homeserver about people who were not
  in the room.
- **Since**: 3f2771df7, which never landed.
- **Would have caught it first**: [P](#checks-the-entries-call-for),
  with joinings while an account is stopped.
- **Regression test**: `a_joining_that_no_sync_told_of_is_asked_for`,
  `a_message_asks_nothing_about_people_elsewhere`; each fails without
  the fix.
- **Fixed by**: this entry's commit.

### B1292. 2026-12-27, somebody else's invitation counts as the account's own

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the change
  before it landed.
- **Where**: `kyubi-matrix`'s `account/history_share/ahead.rs`,
  unverified shell.
- **What goes wrong**: whose invitation a person had accepted was read
  only from what the homeserver answers to a question. Some leave it out
  there, though the sync had said it, and then the account's own
  invitation was taken for the one that stood.
- **Since**: 3f2771df7, which never landed.
- **Would have caught it first**: [P](#checks-the-entries-call-for), on
  more than one homeserver, with invitations of several members.
- **Regression test**: `somebody_elses_invitation_ends_the_note`; each
  fails without the fix.
- **Fixed by**: this entry's commit.

### B1293. 2026-12-27, a room of two spaces goes twice to one person

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the change
  before it landed.
- **Where**: `kyubi-matrix`'s `account/history_share/ahead.rs`,
  unverified shell.
- **What goes wrong**: somebody invited to two spaces with the same room
  got its file twice, uploaded twice, since each invitation noted only
  its own sending and knew nothing of the other's.
- **Since**: 3f2771df7, which never landed.
- **Would have caught it first**: a rule over random invitations and
  rooms: a person gets a session once. The specification says it of one
  invitation only.
- **Regression test**: `a_room_of_two_spaces_goes_once`; each fails
  without the fix.
- **Fixed by**: this entry's commit.

### B1294. 2026-12-27, a question without an answer is taken for one

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the change
  before it landed.
- **Where**: `kyubi-matrix`'s `account/history_share.rs` and
  `account/history_share/ahead.rs`, unverified shell.
- **What goes wrong**: a member event that could not be read was
  dropped: a joining was not noticed until the next start, and of more
  than 64 people not even then. In the judgement of a share, a failed
  question about the person's membership read as "not banned", and one
  about the space as "not in it", which was not tried again.
- **Since**: 3f2771df7, which never landed.
- **Would have caught it first**: [N](#checks-the-entries-call-for).
- **Regression test**: `what_had_no_answer_is_asked_again`; each fails
  without the fix.
- **Fixed by**: this entry's commit.

### B1295. 2026-12-27, a message that does not arrive uploads the file again each time

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the change
  before it landed.
- **Where**: `kyubi-matrix`'s `account/history_share/ahead.rs`,
  unverified shell.
- **What goes wrong**: where the homeserver took the file but not the
  message with its key, each try for seven days uploaded the whole file
  again, up to 32 MiB. The pause between tries grew for all rooms
  together, and any room that went made it short again.
- **Since**: 3f2771df7, which never landed.
- **Would have caught it first**: [N](#checks-the-entries-call-for),
  with a count of the uploads.
- **Regression test**:
  `a_message_that_did_not_arrive_goes_again_without_the_file`; each
  fails without the fix.
- **Fixed by**: this entry's commit.

### B1296. 2026-12-27, an invitation that shared nothing is noted as a share

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the change
  before it landed.
- **Where**: `kyubi-matrix`'s `account/actor.rs`,
  `account/moderation.rs` and `account/history_share/ahead.rs`,
  unverified shell.
- **What goes wrong**: the SDK shares no history with an invitation to a
  room whose history is closed, or with somebody without a device that
  may have it, and says nothing of it. The room was noted as sent all
  the same, so nobody was told that the person lacks its messages.
- **Since**: 3f2771df7, which never landed.
- **Would have caught it first**: [R](#checks-the-entries-call-for):
  what the SDK sent and what is noted agree.
- **Regression test**: `an_invitation_to_a_closed_room_shared_nothing`;
  each fails without the fix.
- **Fixed by**: this entry's commit.

### B1297. 2026-12-27, a change of the account's own signing starts no new judgement

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the change
  before it landed.
- **Where**: `kyubi-matrix`'s `account/history_share/ahead.rs`,
  unverified shell.
- **What goes wrong**: rooms refused because the account could not sign
  waited up to a day after it could, since only changes of the invited
  people were listened to.
- **Since**: 3f2771df7, which never landed.
- **Would have caught it first**: a table of the facts that a judgement
  reads, each with what says that it changed. It does not exist.
- **Regression test**: `a_change_of_the_own_signing_is_a_new_judgement`;
  each fails without the fix.
- **Fixed by**: this entry's commit.

### B1298. 2026-12-27, the inventory says that nothing is fetched without a yes

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the change
  before it landed.
- **Where**: `kyubi-matrix`'s `account/history_share/offers.rs`, and row
  88 of privacy-and-security.md, unverified shell.
- **What goes wrong**: a bundle that came with an accepted invitation to
  a space is taken without a question (D1107), with the requests for the
  person's devices and the file, and accepting the invitation asks for
  the inviter's devices. The inventory of what leaves the machine still
  said that an offer by itself fetches nothing. The code does what was
  decided; the text was wrong.
- **Since**: 3f2771df7, which never landed.
- **Would have caught it first**: none here: the inventory's test
  compares the functions it names, not when they run.
- **Regression test**: none.
- **Fixed by**: this entry's commit.

### B1299. 2026-12-27, what is tried again can not be stopped before it goes

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the change
  before it landed.
- **Where**: `kyubi-matrix`'s `account/steer.rs` and
  `account/history_share/ahead.rs`, unverified shell.
- **What goes wrong**: the window heard of a repeated sending only once
  its first keys were out. And closing the window while the sending was
  paused was noted as a stop, for good.
- **Since**: 3f2771df7, which never landed.
- **Would have caught it first**: [W](#checks-the-entries-call-for),
  with a sending under way that is paused when the window closes.
- **Regression test**:
  `what_is_tried_again_can_be_stopped_or_goes_on_after_a_pause`; each
  fails without the fix.
- **Fixed by**: this entry's commit.

### B1345. 2026-12-27, the palette offers to invite where no room is chosen

- **Found by**: the test over every entry the palette offers
  (`every_entry_does_something_without_an_account`), before the change
  landed.
- **Where**: `kyubi-ui`'s `workspace/commands.rs`, unverified shell.
- **What goes wrong**: "Invite someone to this room or space" is offered
  in a navigator with nothing in it, and only says that a room has to be
  chosen first.
- **Since**: 3f2771df7, which never landed.
- **Would have caught it first**: [W](#checks-the-entries-call-for),
  which did.
- **Regression test**: the test that found it.
- **Fixed by**: this entry's commit.

### B1346. 2026-12-27, an invitation that shares no history doesn't say so

- **Found by**: trying it in the running app.
- **Where**: `kyubi-ui`'s `workspace/share_ahead.rs`, unverified shell.
- **What goes wrong**: somebody without an encryption identity can't get
  older messages ahead, and the invitation to a space went out at once
  with no word of it.
- **Since**: 3f2771df7, which never landed.
- **Would have caught it first**: [E](#checks-the-entries-call-for): the
  design named the question's sentence for several people, and nobody
  asked what is said of one.
- **Regression test**: `without_a_room_there_is_no_question`.
- **Fixed by**: a00a4963d.

### B885. 2026-12-23, on macOS a log file is never closed

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the change
  and GPUI's source.
- **Where**: `kyubi`'s `main.rs`, unverified shell.
- **What goes wrong**: quitting ends the process there before `run`
  returns, so what follows it in `main` never happened: the last second
  of the log was lost and the file read as cut short. The orderly end of
  the accounts is skipped in the same way, since long before this;
  [TODO.md](../TODO.md) has it ("On macOS, quitting ends the accounts in
  order").
- **Since**: this entry's commit for the log.
- **Would have caught it first**: the end-to-end quit test on macOS
  ([O](#checks-the-entries-call-for)).
- **Regression test**: none; not looked at on macOS.
- **Fixed by**: this entry's commit: the log is closed as the app quits.

### B886. 2026-12-23, a first start on Windows is refused

- **Found by**: the test
  `a_folder_that_is_not_there_is_no_reason_to_stop`, on CI.
- **Where**: `kyubi-platform`'s `windows.rs`, unverified shell.
- **What goes wrong**: errors of Windows calls kept the wrapped number
  that the `windows` crate gives, for which the standard library knows
  no kind. The new check of the folders took a missing folder for one it
  could not check, and stopped the start.
- **Since**: the function that turns the errors is older; nothing asked
  for a kind before this entry's commit, which never landed.
- **Would have caught it first**: the same tests on each system
  ([O](#checks-the-entries-call-for)), as it did.
- **Regression test**: `an_error_keeps_its_kind`, and the test that
  found it.
- **Fixed by**: this entry's commit.

### B887. 2026-12-23, a second move writes over the only copy of a key

- **Found by**: the verus-auditor (Claude Fable 5.2), reading the
  callers of ST-30.
- **Where**: `kyubi-matrix`'s `key_move.rs`, unverified shell.
- **What goes wrong**: a keyring that lost one account's key keeps the
  old key file, which has it. Moving to a passphrase and to the keyring
  again renamed the new file, without that key, over the old one.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: random data roots
  ([D](#checks-the-entries-call-for)) with a keyring that loses single
  keys and several moves, judged by every key that was ever stored being
  in some file or keyring until its account is removed.
- **Regression test**: `a_kept_old_file_is_not_written_over`.
- **Fixed by**: this entry's commit: such a file is set aside.

### B888. 2026-12-23, a keyring that fails once is believed the next time

- **Found by**: the same.
- **Where**: `kyubi-matrix`'s `key_move.rs`, unverified shell.
- **What goes wrong**: where the keyring failed on the first look and
  answered "none" on the second, the start had passed over the old key
  file and then set the list of accounts aside.
- **Since**: this entry's commit; it never landed.
- **Would have caught it first**: as B638, over a whole start.
- **Regression test**:
  `a_keyring_that_does_not_open_once_costs_nothing`.
- **Fixed by**: this entry's commit: a start stops where a keyring that
  opens gives no answer.

### B889. 2026-12-25, an event can put another file in the place of an encrypted one

- **Found by**: the verus-auditor, which asked whether a file read from
  the store may be called checked (RF-13).
- **Where**: `kyubi-matrix`'s `previews.rs` (`kept_as`) and `avatars.rs`
  (the fetcher), unverified shell.
- **What goes wrong**: a decrypted file is kept in the account's store
  under `mxc://preview.invalid/` and a hash of its keys, which everybody
  in the room can work out. An event could name that address as its own
  unencrypted file. A homeserver that works together with its sender
  then gives bytes of its choice for it, which are kept there, shown and
  saved as the encrypted file of somebody else, if that was not kept
  before. An honest homeserver finds no such server. The same event
  showed what was kept there already as its sender's own, which the
  `shell-reviewer` found in the first fix, and a file that once lay
  wrongly in a place went on being shown from it.
- **Since**: 2026-12-23, with the place itself.
- **Would have caught it first**: a test that every address kyubi makes
  up for the store is refused when an event gives it.
- **Regression test**: `no_event_names_the_place_of_another_file`,
  `a_kept_image_is_compared_before_it_is_shown` and
  `a_kept_file_is_compared_before_it_is_saved`. The first fails without
  the refusal.
- **Fixed by**: this entry's commit: such an address is refused by the
  fetcher and by the store's one reader, which compares every encrypted
  file with its hash.

### B890. 2026-12-25, a verified person's new identity stops a room's sends with no way out

- **Found by**: an agent reading code, while designing the warning about
  changed identities (D870).
- **Where**: `kyubi-matrix::account::actor` with matrix-sdk 0.20.1's
  send queue, unverified shell.
- **What goes wrong**: under `encryption.send_to`'s default matrix-sdk
  refuses to encrypt for a room with a person whose verified identity
  changed, or whose verification went with the account's own reset. It
  does so after the message was queued, so that message stood as failed
  and held back every later one. Sending again failed the same way, and
  nothing in kyubi took the verification back or could send a new
  verification request, which the SDK refuses for the same reason.
- **Since**: the first encrypted sends with that default (M2).
- **Would have caught it first**: randomised peer scenarios
  ([P](#checks-the-entries-call-for)) whose peers also reset their
  identity, judged by one more rule: after every failed send, some
  action kyubi offers lets the room send again. It does not exist.
- **Regression test**:
  `identities::tests::a_verified_persons_change_holds_the_room_back` and
  `going_on_without_opens_the_room`.
- **Fixed by**: this entry's commit (D871, D873).

### B891. 2026-12-25, a damaged record of an owed verification opens the room

- **Found by**: the `shell-reviewer`, on D870 to D873 before they
  landed.
- **Where**: `kyubi-matrix::account::identities`, unverified shell.
- **What goes wrong**: a stored value that does not open was read as
  "nothing is owed", so a room that was held back for a person who had
  yet to be verified again would have sent to them after a restart.
- **Since**: the first version of the code, on the same day; never on
  master.
- **Would have caught it first**: data-root states
  ([D](#checks-the-entries-call-for)) with a damaged value in an
  account's store, judged by the design's rule for what cannot be read.
  It does not exist for that store.
- **Regression test**:
  `identities::tests::an_unreadable_record_of_what_is_owed_holds_back`.
- **Fixed by**: this entry's commit.

### B892. 2026-12-25, a changed identity that a press reads first is never said

- **Found by**: the `shell-reviewer`, on D870 to D873 before they
  landed.
- **Where**: `kyubi-matrix::account::identities`, unverified shell.
- **What goes wrong**: where the user's answer or verification read the
  identity before the account's own task did, the task found nothing
  changed. The room refused every message without a notice, or kept an
  old one whose buttons did nothing.
- **Since**: the first version of the code, on the same day; never on
  master.
- **Would have caught it first**: every schedule of the two
  ([C](#checks-the-entries-call-for)), judged by the same end state
  whichever is first. It does not exist for this task.
- **Regression test**:
  `identities::tests::what_a_press_reads_first_is_said_too`.
- **Fixed by**: this entry's commit.

### B893. 2026-12-25, a changed identity stored before the SDK follows the person is missed

- **Found by**: the `shell-reviewer`, on D870 to D873 before they
  landed.
- **Where**: `kyubi-matrix::account::identities`, unverified shell.
- **What goes wrong**: matrix-sdk tells of an identity when it is new or
  changed. One that a profile had fetched for somebody in no encrypted
  room yet was neither read at the next start nor told when such a room
  was joined.
- **Since**: the first version of the code, on the same day; never on
  master.
- **Would have caught it first**: randomised peer scenarios
  ([P](#checks-the-entries-call-for)) with resets, rooms opened late and
  slow answers, judged by "whatever is held back, the room says why" and
  "nothing encrypted goes to a replaced identity". It does not exist.
- **Regression test**:
  `identities::tests::a_member_the_sdk_never_told_of_is_read`.
- **Fixed by**: this entry's commit.

### B894. 2026-12-25, a room refuses a message without saying why

- **Found by**: the `shell-reviewer`, on D870 to D873 before they
  landed.
- **Where**: `kyubi-matrix::account::identities`, unverified shell.
- **What goes wrong**: the check before a send loads the members, and
  the notice was not looked at again when that brought in the person.
- **Since**: the first version of the code, on the same day; never on
  master.
- **Would have caught it first**: randomised peer scenarios
  ([P](#checks-the-entries-call-for)) with resets, rooms opened late and
  slow answers, judged by "whatever is held back, the room says why" and
  "nothing encrypted goes to a replaced identity". It does not exist.
- **Regression test**:
  `identities::tests::slow_members_are_waited_for_once`.
- **Fixed by**: this entry's commit.

### B895. 2026-12-25, a slow member list refuses every message for good

- **Found by**: the `shell-reviewer`, on D870 to D873 before they
  landed.
- **Where**: `kyubi-matrix::account::identities`, unverified shell.
- **What goes wrong**: each send gave its request for the members up
  after five seconds, so on a homeserver that takes longer no later one
  could succeed.
- **Since**: the first version of the code, on the same day; never on
  master.
- **Would have caught it first**: a faulty network
  ([N](#checks-the-entries-call-for)) with slow answers, judged by "a
  room that nobody holds back sends in the end". The relay has no random
  delays yet.
- **Regression test**:
  `identities::tests::slow_members_are_waited_for_once`.
- **Fixed by**: this entry's commit.

### B896. 2026-12-25, answering the identity notice takes the keys from the message field

- **Found by**: looking at the notice in the running app before it
  landed.
- **Where**: `kyubi-ui::workspace::identity_notice`, unverified shell.
- **What goes wrong**: the button brings its panel forward, which takes
  the focus from the message field. Whoever wrote a message, was held
  back and went on then pressed Enter for nothing.
- **Since**: the first version of the code, on the same day; never on
  master.
- **Would have caught it first**: a view test over every button beside a
  composer, judged by "a press that opens nothing leaves the field its
  focus". There is none.
- **Regression test**:
  `view_tests::changed_identity::taking_note_leaves_the_message_field_the_keys`.
- **Fixed by**: this entry's commit.

### B900. 2026-12-23, a picture deleted in one of two rooms is still downloaded

- **Found by**: the `shell-reviewer`; it never reached `master`.
- **Where**: `kyubi-matrix`'s `account/file_facts.rs`, unverified shell.
- **What goes wrong**: whether a picture's message was deleted was asked
  of one room alone. A message of the same file in another room was not
  found there, and what is not found counted as not deleted, so a
  picture deleted where it was drawn was downloaded all the same. A
  check of older pictures also kept only the first room of each.
- **Since**: the same change (D580, D584).
- **Would have caught it first**: tests of the change
  ([E](#checks-the-entries-call-for)) with one file in two rooms.
- **Regression test**: `kyubi-matrix`'s
  `a_picture_deleted_in_one_room_counts_for_the_other` and
  `a_picture_deleted_where_it_is_drawn_is_not_downloaded`.
- **Fixed by**: this entry's commit: a room answers for its own
  messages, and each room of a file is tried at its turn.

### B901. 2026-12-23, a stop right after the start of a check is lost

- **Found by**: the `shell-reviewer`; it never reached `master`.
- **Where**: `kyubi-ui`'s `workspace/file_facts.rs` and `kyubi-matrix`'s
  `account/file_facts/older.rs`, unverified shell.
- **What goes wrong**: the window knew that a check ran only once the
  account had said so. A stop pressed before that was answered "no older
  photos are being checked", and the check went on. A stop that came
  while the check waited behind the download of a drawn message took
  effect only when that had ended.
- **Since**: the same change (D584).
- **Would have caught it first**: interleavings
  ([C](#checks-the-entries-call-for)) of the two commands with the
  account's reports and downloads.
- **Regression test**: `kyubi-ui`'s
  `older_photos_are_checked_on_request` and `kyubi-matrix`'s
  `a_stop_does_not_wait_for_a_drawn_messages_download`.
- **Fixed by**: this entry's commit.

### B902. 2026-12-23, a check of older pictures ends with the count from before it

- **Found by**: the `shell-reviewer`; it never reached `master`.
- **Where**: `kyubi-matrix`'s `account/file_facts/older.rs`, unverified
  shell.
- **What goes wrong**: the report that a check had ended carried the
  number of missing pictures counted before it began, and the right one
  followed later. A room whose messages could not be read counted as one
  without pictures, so the number could be too low without a word.
- **Since**: the same change (D584).
- **Would have caught it first**: tests of the change
  ([E](#checks-the-entries-call-for)) that compare every report with
  what is on the computer at that moment.
- **Regression test**: `kyubi-matrix`'s
  `a_check_downloads_the_older_pictures_that_are_missing`. A room that
  cannot be read has no test.
- **Fixed by**: this entry's commit: there is no number while a check
  runs or where a room could not be read, and the end is told with the
  new one.

### B903. 2026-12-23, a stopped check leaves messages waiting for a picture

- **Found by**: the `shell-reviewer`; it never reached `master`.
- **Where**: `kyubi-matrix`'s `account/file_facts/older.rs`, unverified
  shell.
- **What goes wrong**: a message drawn while a check waited for its
  picture was told that the picture would come. After a stop it was told
  otherwise only for one of its rooms, and where the room's own setting
  is to download, nothing was put into that list.
- **Since**: the same change (D584).
- **Would have caught it first**: interleavings
  ([C](#checks-the-entries-call-for)) of drawn messages with the start
  and the end of a check.
- **Regression test**: `kyubi-matrix`'s
  `after_a_stop_the_rooms_setting_decides_for_a_drawn_message`.
- **Fixed by**: this entry's commit.

### B904. 2026-12-23, files are counted that the window cannot go to

- **Found by**: the `shell-reviewer`; it never reached `master`.
- **Where**: `kyubi-ui`'s `workspace/file_facts.rs`, unverified shell.
- **What goes wrong**: a check of older pictures counts files whose
  messages no timeline has loaded. The action that goes to the newest of
  them said that there were none.
- **Since**: the same change (D584).
- **Would have caught it first**: tests of the change
  ([E](#checks-the-entries-call-for)) that go to what was counted.
- **Regression test**: `kyubi-ui`'s
  `a_file_found_further_back_is_gone_to`.
- **Fixed by**: this entry's commit: the account says where the message
  is, and it opens with its context.

### B905. 2026-12-25, the palette offers a check of older photos that is then refused

- **Found by**: `kyubi-ui`'s `every_entry_does_something_from_a_dock`,
  before the landing; it never reached `master`.
- **Where**: `kyubi-ui`'s `workspace/commands.rs`, unverified shell.
- **What goes wrong**: with several accounts, and the keys in a view of
  no account, the command palette offered to check the older photos and
  then refused, because it could not tell whose.
- **Since**: the same change (D584).
- **Would have caught it first**: tests of the change
  ([E](#checks-the-entries-call-for)); the test that found it runs with
  every change and was not run while the change was written.
- **Regression test**: the same test.
- **Fixed by**: this entry's commit: the entry is offered where the
  account is known. An account can be named in the action anywhere.

### B970. 2026-12-26, a space jumps back after two quick moves with a shared order

- **Found by**: the `shell-reviewer`, before the feature landed.
- **Where**: `kyubi-matrix`'s `account/actor/rail.rs`, unverified shell.
- **What went wrong**: every order that a sync brought counted as newer
  than what the homeserver had accepted. After two quick moves of one
  space, the sync that brought back the first undid the second on the
  rail until the next sync.
- **Since**: never on master (D940).
- **Would have caught it first**: a mock homeserver whose sync sends
  back every account data event it was given, as a real one does. The
  tests' mock answered the request and never sent it back.
- **Regression test**:
  `rail::an_echo_of_an_earlier_order_moves_nothing`.
- **Fixed by**: this entry's commit: RA-16 tells an echo from another
  client's order.

### B971. 2026-12-26, a space's menu could move a space of another account

- **Found by**: the `shell-reviewer`, before the feature landed.
- **Where**: `kyubi-ui`'s `workspace/context_menu.rs` and
  `workspace/rails.rs`, unverified shell.
- **What went wrong**: the keys of spaces are numbered in each account.
  A menu that `kyubi-ctl` opened for a space of an account that is not
  browsed, or a drag during which the account was changed by key, acted
  on the browsed account's space with the same key.
- **Since**: never on master (D940).
- **Would have caught it first**: view tests in which two accounts use
  the same keys for different spaces, for every entry of every menu.
- **Regression test**:
  `view_tests::rails::a_space_is_not_moved_in_another_account`.
- **Fixed by**: this entry's commit.

### B990. 2026-12-25, `/msg` to a chat where a message is edited writes into the edit

- **Found by**: the `shell-reviewer`, reading the change of D960, which
  makes it easier to meet.
- **Where**: `kyubi-ui`'s `workspace/room_commands.rs`
  (`place_carried`), unverified shell.
- **What goes wrong**: the message `/msg` or a link carries to a chat
  goes behind what the composer holds. Where that is an open edit of an
  earlier message, the new message becomes part of the edit, and the
  next `enter` puts it into the old message.
- **Since**: not looked up; `/msg` came with D460.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with `/msg` among its steps and
  one more rule: an open edit's text changes only by what is typed into
  it. The walk exists, the step and the rule do not.
- **Regression test**:
  `view_tests::commands::a_message_is_carried_behind_an_edit`.
- **Fixed by**: this entry's commit: the message goes to the draft that
  waits behind the edit, and the status bar says so.

### B991. 2026-12-26, a thread's panel cannot be kept

- **Found by**: reading `kyubi-ui`'s code beside
  [the threads' rules](ui-and-keyboard.md#threads-beside-their-timeline)
  for D961.
- **Where**: `kyubi-ui`'s `workspace/history.rs` (`preview_to_keep`,
  `keep_preview`) and the "Keep open" of the tab's menu, unverified
  shell.
- **What goes wrong**: `shift-p` in a thread's panel should keep it, so
  that the next thread opens beside it. The action looked for a preview,
  which a thread's panel is not, and refused; the core's `pin_preview`
  would have ended the thread's mark. The menu did not offer it either.
  So the next thread took the place of one the user had asked to keep.
- **Since**: 2026-12-17, when `panel::KeepOpen` came with D99.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with one more rule: after
  `panel::KeepOpen` no open of something else closes the panel it was
  asked for. The walk exists, the rule does not.
- **Regression test**: `beside_tests::a_threads_panel_can_be_kept`,
  `beside_tests::a_kept_view_is_a_tab`.
- **Fixed by**: this entry's commit: the action and the menu go by
  whether the panel makes way for the next, a preview or not.

### B992. 2026-12-26, going to another tab takes the keys out of the composer

- **Found by**: the owner using the app.
- **Where**: `kyubi-ui`'s `workspace/history.rs` and `workspace.rs`,
  unverified shell.
- **What goes wrong**: whoever writes in one tab and goes to another, by
  a click, a key, the list of places or a close, has the keys on its
  messages. What they type there runs the commands of bare keys, or
  nothing.
- **Since**: the first tabs. The rule that a panel's own handle gets the
  focus was the only one; a click on a room got its own (D205).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with the rule that a step which
  only shows another conversation leaves the kind of element with the
  keys the same. The walk switches tabs; it has no such rule, because
  the design did not state one before D964.
- **Regression test**: `workspace::tab_focus_tests`, one for each way.
- **Fixed by**: this entry's commit
  ([D964](architecture.md#decision-records)).

### B993. 2026-12-26, a dock's tab has less room on its right than on its left

- **Found by**: the owner using the app.
- **Where**: `kyubi-ui`'s `workspace/chrome.rs`, unverified shell.
- **What goes wrong**: a tab has 10 px before its name and 6 px after
  its last part. The 6 px are meant for the X, which has room around its
  own sign. The tabs of a dock have no X, so their name stood off the
  middle, as did the one of a narrow tab whose X is only there under the
  pointer (D962).
- **Since**: the X was taken from a dock's tabs (D160).
- **Would have caught it first**: text geometry over the frames of the
  workspace walk ([G](#checks-the-entries-call-for)) with one more rule:
  in a box that is as wide as what it holds, the room at both ends is
  the same.
- **Regression test**: `a_docks_tabs_have_icons_and_even_room` and
  `a_narrow_tab_has_even_room_without_its_x`.
- **Fixed by**: this entry's commit
  ([D965](architecture.md#decision-records)).

### B1000. 2026-12-25, whoever reacts to a message vanishes from its readers

- **Found by**: the owner using the app: read receipts disappeared after
  a second message was sent.
- **Where**: `kyubi-matrix`'s `account/filter.rs`, unverified shell,
  with matrix-sdk-ui 0.20.1.
- **What goes wrong**: the timeline's filter answered yes for reactions,
  edits, deletions, poll votes, the ends of polls and shared locations,
  and declined calls, through the fallback that admits any type nobody
  claims. The SDK joins these onto another message and gives them no
  row, but takes the yes to mean that they have one. A person whose
  receipt stood on one, or who had sent one, was drawn at no message
  until they read the next.
- **Since**: the filter's third term (2026-12-03), with the readers'
  avatars (D185).
- **Would have caught it first**: randomised peers
  ([P](#checks-the-entries-call-for)) that read, react, edit and vote,
  with the rule that every peer stands at the last message they read.
- **Regression test**: `kyubi-matrix`'s
  `readers::who_has_read_everything_stands_at_the_last_message`, with 17
  kinds of events, and
  `a_second_message_leaves_the_readers_of_the_first`.
- **Fixed by**: this entry's commit. Tried against tuwunel with two
  people reading, reacting, editing, deleting and replying at random, 69
  steps, a restart among them.

### B950. 2026-12-25, a bot's command can look like another

- **Found by**: the shell-reviewer's review of the commands of bots
  (D90), by reading the code.
- **Where**: `kyubi-matrix::account::bots`, unverified shell.
- **What goes wrong**: a name, a localpart, a description or a fixed
  value kept characters that nobody sees, such as U+3164 or a direction
  control, so two entries of the menu could look the same and mean two
  commands. A fixed value was shown on one line and cut short, and sent
  whole.
- **Since**: the first version of D920, before it landed.
- **Would have caught it first**: hostile text
  ([U](#checks-the-entries-call-for)), with the menu's entries among the
  drawn texts and one more rule: what is shown of a choice is what is
  sent for it. It exists in part, and not for these texts.
- **Regression test**: `bots_tests`'
  `a_name_that_cannot_be_typed_has_no_typed_form` and
  `a_fixed_value_is_shown_as_it_is_sent`.
- **Fixed by**: this entry's commit, before landing.

### B951. 2026-12-25, a bot with an odd user ID is written as another bot

- **Found by**: the shell-reviewer's review of the commands of bots.
- **Where**: `kyubi-matrix::account::bots`, unverified shell.
- **What goes wrong**: the shell dropped every `@` in front of a user ID
  in one place and one in another, and a localpart may hold a space on
  an old homeserver. What the menu wrote for `@@gate:…` or `@gate x:…`
  named the bot `gate`, which would have got the command.
- **Since**: the first version of D920, before it landed.
- **Would have caught it first**: an independent test
  ([I](#checks-the-entries-call-for)) over random user IDs as ruma takes
  them, judged by a round trip: what the menu writes is read back as the
  command it was written for. It is planned (`TODO.md`, "The property
  test of bot commands") and does not exist.
- **Regression test**: `bots_tests`' `what_is_written_reads_back`, on
  IDs chosen by hand.
- **Fixed by**: this entry's commit, before landing.

### B952. 2026-12-25, a command goes to a bot that has left or changed it

- **Found by**: the shell-reviewer's review of the commands of bots.
- **Where**: `kyubi-matrix::account::actor`, `bot_command`, unverified
  shell.
- **What goes wrong**: the actor sent what the window had read, however
  long ago. A bot that had left the room was mentioned all the same, and
  a command whose bot now wants it without a message went out as one.
- **Since**: the first version of D920, before it landed.
- **Would have caught it first**: interleavings
  ([C](#checks-the-entries-call-for)) of a send with the syncs and loads
  around it, judged by "what is sent is offered at that moment". They do
  not exist.
- **Regression test**: `kyubi-matrix`'s
  `bots::a_command_is_not_sent_once_it_is_another` and `kyubi-ui`'s
  `view_tests::bot_commands::a_command_that_changed_meanwhile_is_not_sent`.
- **Fixed by**: this entry's commit, before landing.

### B953. 2026-12-25, a bot's command behind a space is told to the room

- **Found by**: the shell-reviewer's review of the commands of bots.
- **Where**: `kyubi-ui`'s `workspace/slash.rs`, `slipped`, unverified
  shell.
- **What goes wrong**: a draft such as `/login secret` was sent as a
  message, or to several rooms, where two bots have the name, and
  wherever the room's list had not been read. It never was after a paste
  or behind a space, since only the menu asked for it.
- **Since**: the first version of D920, before it landed.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): CL-15 says that a command behind
  white space is told to no room, and each answer that a name can have
  is a case of it. Only the first was tested.
- **Regression test**: `view_tests::bot_commands`'
  `a_command_behind_a_space_is_no_message`, the broadcast included.
- **Fixed by**: this entry's commit, before landing.

### B954. 2026-12-25, a list of commands that failed to load counts as read

- **Found by**: the shell-reviewer's review of the commands of bots.
- **Where**: `kyubi-matrix::account::bots`, unverified shell.
- **What goes wrong**: where the first of the two requests was answered
  and the second failed, the list counted as whole without the bots that
  the store does not know, and their commands as unknown. Where the
  first failed, nothing was asked for ten minutes, and the window said
  that the commands were still being read.
- **Since**: the first version of D920, before it landed.
- **Would have caught it first**: the faulty network
  ([N](#checks-the-entries-call-for)), with a bot in the room, judged by
  "once the faults stop, what the homeserver has is offered within a
  bound". Its faults are on a fixed schedule yet, and no bot is there.
- **Regression test**: `kyubi-matrix`'s
  `bots::a_list_that_was_not_read_is_said_to_be_missing`, and
  `bots_tests`' `a_failure_waits_half_a_minute`.
- **Fixed by**: this entry's commit, before landing.

### B955. 2026-12-25, a bot's text puts a user ID into a label

- **Found by**: the shell-reviewer's review of the commands of bots.
- **Where**: `kyubi-ui`'s `workspace/bot_commands.rs` and
  `completion.rs`, unverified shell.
- **What goes wrong**: fixed values and descriptions went into labels,
  snapshots and the status line as the bot wrote them, so a choice among
  user IDs put them all there, against D92. The line had no limit.
- **Since**: the first version of D920, before it landed.
- **Would have caught it first**: planted data
  ([L](#checks-the-entries-call-for)): identifiers in every text a bot
  or a person writes, judged by "no label holds one", as the
  accessibility contract judges it. It exists, without the texts of
  bots.
- **Regression test**: `view_tests::bot_commands`'
  `what_a_bot_wrote_names_nobody_in_a_label`.
- **Fixed by**: this entry's commit, before landing.

### B956. 2026-12-25, one account can fill the menu with its commands

- **Found by**: the shell-reviewer's review of the commands of bots.
- **Where**: `kyubi-matrix::account::bots` and `kyubi-ui`'s
  `workspace/bot_commands.rs`, unverified shell.
- **What goes wrong**: the first 500 descriptions were taken before it
  was asked who is in the room, so one bot, or one that had left, could
  push all others out. The window numbered the whole list again for each
  entry it drew, with each letter typed. An ignored user's commands were
  offered too.
- **Since**: the first version of D920, before it landed.
- **Would have caught it first**: no general check would have come
  before the review.
- **Regression test**: `kyubi-matrix`'s
  `bots::one_bot_does_not_fill_the_menu`, and
  `bots::a_command_is_not_sent_once_it_is_another` for the ignored user.
- **Fixed by**: this entry's commit, before landing.

### B957. 2026-12-26, a lone carriage return in a text to copy is not named

- **Found by**: an agent reading the code while it wrote its tests.
- **Where**: `kyubi-matrix::account::buttons`, `shown_whole`, unverified
  shell.
- **What goes wrong**: the question before copying names every character
  that is not seen, but a carriage return without a line feed was taken
  for a line's end. A terminal runs what stands before it.
- **Since**: the first version of D921, before it landed.
- **Would have caught it first**: hostile text
  ([U](#checks-the-entries-call-for)), with this question among the
  drawn texts, judged by: what is shown has as many lines as a terminal
  would read. It exists in part, and not for this text.
- **Regression test**: `buttons`' unit test of `shown_whole`.
- **Fixed by**: this entry's commit, before landing.

### B958. 2026-12-26, a menu presses the button that took another's place

- **Found by**: the shell-reviewer's review of the buttons of bots
  (D90), by reading the code.
- **Where**: `kyubi-ui`'s `workspace/buttons.rs`, unverified shell.
- **What goes wrong**: the message's menu and the palette named a button
  by its place alone. If the bot edited its message while one was open,
  the entry "Yes" pressed what stood in that place by then.
- **Since**: the first version of D921, before it landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with edits of the room's messages
  between opening a menu and picking from it, judged by: the action does
  what the entry said. The walk exists; it makes no such edits.
- **Regression test**:
  `view_tests::bot_buttons::what_was_offered_before_an_edit_presses_nothing`.
- **Fixed by**: this entry's commit, before landing.

### B959. 2026-12-26, a press asks one place whether it may write and writes in another

- **Found by**: the shell-reviewer's review of the buttons of bots
  (D90), by reading the code.
- **Where**: `kyubi-matrix::account::actor`, `press_button`, and
  `kyubi-ui`'s `workspace/to_bot.rs`, unverified shell.
- **What goes wrong**: a message that is in a thread was answered in the
  thread, while `composer.read_only` was read for the room where it was
  shown. A press on a thread's first message in the thread's panel went
  to the room, and a press did not count as taking part in the thread.
- **Since**: the first version of D921, before it landed.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): D350 says that the place an event
  goes to decides, and each pair of where a message is and where it is
  shown is a case. Only equal ones were tested.
- **Regression test**: `kyubi-matrix`'s
  `bot_buttons::a_press_on_a_root_goes_where_it_was_made` and
  `view_tests::bot_buttons::a_reply_shown_in_the_room_is_answered_in_its_thread`.
- **Fixed by**: this entry's commit, before landing.

### B1001. 2026-12-25, "Mark as read" does nothing by mouse in a panel without the focus

- **Found by**: the `shell-reviewer`, before the button landed (D521).
- **Where**: `kyubi-ui`'s `workspace/reading.rs`, unverified shell.
- **What goes wrong**: the button was drawn where the newest message was
  below the view or the panel had no focus. The press gives the panel
  the focus, so at the newest message the button was gone before the
  mouse button came up, and GPUI's click needs it there.
- **Since**: the change that brought the button, not landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with one more rule: a press on any
  button drawn, also in a panel without the focus, dispatches its
  action.
- **Regression test**:
  `view_tests::reading::a_room_is_marked_read_from_its_messages` presses
  it in a panel without the focus; the button is not drawn any more
  where it would go.
- **Fixed by**: this entry's commit.

### B1002. 2026-12-25, a room marked read opens as unread until the homeserver answers

- **Found by**: the `shell-reviewer`, on the same change.
- **Where**: `kyubi-matrix`'s `account/mark_read.rs`, unverified shell.
- **What goes wrong**: the account remembers a receipt it sent on its
  own (B526) until the homeserver returns it, but not those of a room
  the user marked read. Opened within that time, the room went to its
  old unread line.
- **Since**: D520, for rooms marked read in the inbox; not landed.
- **Would have caught it first**: library sequences
  ([R](#checks-the-entries-call-for)): receipts sent by every path and
  returned late, with the rule that where the account has read never
  goes back.
- **Regression test**: `kyubi-matrix`'s
  `unread::tests::a_receipt_for_an_earlier_event_is_not_the_one_to_go_by`
  and
  `mark_read::a_room_and_its_threads_are_marked_read_room_after_room`.
- **Fixed by**: this entry's commit: both paths share one record.

### B1003. 2026-12-25, a room is not marked read while the inbox marks it, without a word

- **Found by**: the `shell-reviewer`, on the same change.
- **Where**: `kyubi-ui`'s `workspace/reading.rs`, unverified shell.
- **What goes wrong**: what a receipt covers is chosen when it is asked
  for. "Mark as read" while the room waited for its turn in the inbox
  was dropped, with its buttons gone and nothing said, and what had
  arrived since stayed unread.
- **Since**: the change that brought the button, not landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with the rule that an action
  either sends a command, changes the view or says why not.
- **Regression test**:
  `view_tests::reading::a_room_is_marked_read_from_its_messages`.
- **Fixed by**: this entry's commit: it is refused in words.

### B1060. 2026-12-25, a file attached while a reply is chosen goes out as no reply

- **Found by**: the owner, using the app.
- **Where**: `kyubi-ui`'s `workspace/attachment_review.rs` and
  `kyubi-matrix`'s `account/actor.rs`, unverified shell.
- **What goes wrong**: the composer says "Replying to …" while a file is
  attached, by the button, a paste or a drop, and the file then goes out
  as a message of its own. The reply stays on the composer.
- **Since**: the first review dialog (M6 R5-A, 2026-12-07).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with one more rule: whatever a
  panel sends carries the reply and the thread its composer shows. The
  walk attaches no file yet.
- **Regression test**: `view_tests::attaching` in `kyubi-ui`
  (`a_file_answers_what_the_draft_answers`) and
  `a_file_answers_a_message` in `kyubi-matrix`'s
  `tests/file_replies.rs`.
- **Fixed by**: this entry's commit (D694).

### B1061. 2026-12-25, a file attached in a thread does nothing

- **Found by**: an agent reading code, for B1060.
- **Where**: `kyubi-ui`'s `workspace/attachment_review.rs` and
  `workspace/pasted.rs`, unverified shell.
- **What goes wrong**: the action to attach a file, a pasted picture and
  a file dropped on a thread are ignored without a word.
- **Since**: threads have a panel of their own.
- **Would have caught it first**: the walk's rule that an action asks an
  account, changes the snapshot or says something
  ([W](#checks-the-entries-call-for)), over pastes and drops too.
- **Regression test**: `a_file_goes_to_the_thread_it_was_attached_in`
  and `a_file_dropped_on_a_thread_is_for_the_thread` in
  `view_tests::attaching`; `a_file_goes_to_a_thread` in
  `tests/file_replies.rs`.
- **Fixed by**: this entry's commit (D694).

### B1062. 2026-12-25, a file's *Send* looks as if it had the keys, and no key reaches it

- **Found by**: the owner, using the app.
- **Where**: `kyubi-ui`'s `workspace/attachment_review.rs`, unverified
  shell.
- **What goes wrong**: the button has an outline in the accent colour,
  as a field that has the keys does, while the caption has them. `enter`
  makes a new line there, and `tab` stays in the caption, so that
  `enter` after it does not send either.
- **Since**: the first review dialog (M6 R5-A, 2026-12-07); the outline
  since its rebuilding of 2026-12-22.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)) with two more rules: at most one
  outline in the accent colour is drawn, on what has the keys, and in a
  dialog `tab` reaches every button.
- **Regression test**: `the_dialog_works_by_keys` in
  `view_tests::attaching`.
- **Fixed by**: this entry's commit (D694).

### B1063. 2026-12-25, a file that was refused cannot be sent again

- **Found by**: an agent reading code, for B1060.
- **Where**: `kyubi-matrix`'s `account/attachments.rs`, unverified
  shell.
- **What goes wrong**: the account forgets a prepared file when it is
  told to send it, and only then does what can fail. The dialog that
  comes back offers *Send*, which then says that the file is gone.
- **Since**: the first review dialog (M6 R5-A, 2026-12-07).
- **Would have caught it first**: the walk with a send failing at any
  call ([W](#checks-the-entries-call-for)), and the send tried again.
- **Regression test**: `a_refused_file_can_be_sent_again` in
  `tests/file_replies.rs` and `a_file_that_did_not_go_still_answers` in
  `view_tests::attaching`.
- **Fixed by**: this entry's commit (D694).

### B1064. 2026-12-26, a question can be asked about a file that is gone

- **Found by**: the review of B1060's fix, by an agent reading code.
- **Where**: `kyubi-ui`'s `workspace/attachment_review.rs` and
  `workspace/layouts.rs`, unverified shell.
- **What goes wrong**: "Send as …?" is asked for a file whose dialog was
  closed before the account answered, or stays with a workspace that was
  left while it was open. Yes sends nothing and says that the file is
  gone; until it is answered, no other send in that panel can ask.
- **Since**: the first review dialog (M6 R5-A, 2026-12-07).
- **Would have caught it first**: the walk's rule that state tied to
  something refers to what is there ([W](#checks-the-entries-call-for)),
  with a file under review, a slow account and a change of layout.
- **Regression test**: `the_dialog_names_the_message_the_file_answers`
  in `view_tests::attaching`.
- **Fixed by**: this entry's commit.

### B1065. 2026-12-26, the dialog names another message than its file answers

- **Found by**: the review of B1060's fix, before it landed.
- **Where**: `kyubi-ui`'s `workspace/attachment_review.rs`, unverified
  shell.
- **What goes wrong**: while a file is on its way, or waits for "Send as
  …?", the user picks Reply on another message. The dialog then names
  that one, though the file goes out as the answer to the first.
- **Since**: the first version of B1060's fix. No commit on master has
  it.
- **Would have caught it first**: the walk's rule that what the
  interface claims is what is running
  ([W](#checks-the-entries-call-for)).
- **Regression test**: `the_dialog_names_the_message_the_file_answers`
  in `view_tests::attaching`.
- **Fixed by**: this entry's commit (D694).

### B1066. 2026-12-26, a file that answers an old message can hold its account up

- **Found by**: the review of B1060's fix, before it landed.
- **Where**: `kyubi-matrix`'s `account/actor/quoted.rs` and
  `account/attachments.rs`, unverified shell, with matrix-sdk 0.20.1.
- **What goes wrong**: for a message the timeline has not loaded, the
  SDK asked the homeserver once more while the file was sent, and again
  for up to 15 minutes while that failed. The account did nothing else
  meanwhile, a file dropped from its dialog could still go out later,
  and the file's bytes stayed in the SDK's store after a failure.
- **Since**: the first version of B1060's fix. No commit on master has
  it.
- **Would have caught it first**: a run of each command of the actor
  with a homeserver that fails ([N](#checks-the-entries-call-for)).
- **Regression test**: `a_file_answers_a_message_that_is_not_loaded` in
  `kyubi-matrix`'s `tests/quotes.rs`, which counts the requests.
- **Fixed by**: this entry's commit (D694).

### B1251. 2026-12-26, a picture is asked for that the line has no room for

- **Found by**: the review of formatted quotes (D696), before they
  landed.
- **Where**: `kyubi-ui`'s `workspace/rich_rows.rs` (`draw_line`),
  unverified shell.
- **What goes wrong**: the line over a reply asked the homeserver for
  the picture of every custom emoji on it, though the window cuts the
  line after a few words. D510 has nothing fetched that is not drawn.
- **Since**: never landed.
- **Would have caught it first**: the pictures a frame asks for against
  those it paints, after every step of the workspace walk
  ([W](#checks-the-entries-call-for)).
- **Regression test**: `a_quote_draws_its_custom_emoji`.
- **Fixed by**: this entry's commit (D696): they are asked for where
  they are painted.

### B1250. 2026-12-26, one hostile message can hold up its account

- **Found by**: the review of formatted quotes (D696).
- **Where**: `kyubi-matrix`'s `account/rows.rs` (`emoji_in`),
  `account/one_line.rs` and `account/quotes.rs`, unverified shell.
- **What goes wrong**: a message whose formatted body names a custom
  emoji was parsed with no limit on the task that serves the account. An
  element left open is made anew, attributes and all, in every paragraph
  after it, so 64 KiB can ask for hundreds of megabytes. Formatted
  quotes would have parsed it again for every reply to it whenever the
  room's rows were made, and while every other quote waited.
- **Since**: custom emoji (D510). The part in quotes never landed.
- **Would have caught it first**: the largest and most costly messages
  there are, over the workspace of synthetic accounts
  ([H](#checks-the-entries-call-for)).
- **Regression test**: `copies_of_one_attribute_are_not_written_out` and
  `a_line_is_made_once`.
- **Fixed by**: this entry's commit (D696): both are parsed within
  limits, a line once, and with nothing locked.

### B1069. 2026-12-26, an emoji inside a spoiler shows through its cover

- **Found by**: the review of formatted quotes (D696).
- **Where**: `kyubi-ui`'s `workspace/rich_rows.rs` (`draw_block`),
  unverified shell.
- **What goes wrong**: a covered spoiler is text in the colour of its
  background, and an emoji is drawn in colours of its own, so every
  emoji of a spoiler could be seen before it was opened. High contrast,
  which writes words in its place, was not affected.
- **Since**: emoji in an emoji face (D133).
- **Would have caught it first**: every emoji sequence through every
  kind of site that draws text, under a mask too
  ([V](#checks-the-entries-call-for)).
- **Regression test**: `nothing_covered_keeps_its_colours`; and every
  text a view test draws fails now where an emoji lies under a mask.
- **Fixed by**: this entry's commit (D696): a character without colour
  stands there, of the same length.

### B1068. 2026-12-26, a `details` inside a summary folds the rest of that summary away

- **Found by**: the audit of component 184 (a message on one line),
  which compared its rule with how a message itself is drawn.
- **Where**: `kyubi-ui`'s `workspace/rich_rows.rs` (`Fold::at` and
  `prepare_tokens`), unverified shell.
- **What goes wrong**: of a `details` that stands inside another one's
  `summary`, the summary shows only while the outer one is open, and so
  does the text that follows it, though all of it is the line that opens
  the outer one. A browser keeps it in sight.
- **Since**: folding (D139). Only one open summary was remembered.
- **Would have caught it first**: random nested messages against a walk
  over the tree of their elements ([I](#checks-the-entries-call-for)).
- **Regression test**: `a_details_in_a_summary_folds_its_own` in
  `rich_rows.rs`.
- **Fixed by**: this entry's commit (D696).

### B1067. 2026-12-26, a reply that was cancelled goes out as a reply all the same

- **Found by**: the review of the reply's bell and cross (D695), before
  they landed.
- **Where**: `kyubi-ui`'s `workspace.rs` (`escape_from`) and
  `workspace/reply_bell.rs`, unverified shell.
- **What goes wrong**: while Kyubi asks before a message is sent, or the
  message is on its way, `escape` in the composer takes the reply off
  the screen. What was handed over keeps it, so the message goes out as
  the reply and mentions the person.
- **Since**: the question before a send (2026-12-05), by `escape` alone.
  The cross and its menu entry, which made it easy, never landed so.
- **Would have caught it first**: the walk's rule that what the
  interface claims is what is running
  ([W](#checks-the-entries-call-for)), with a send held back.
- **Regression test**: `a_reply_on_its_way_keeps_its_bell` in
  `view_tests::reply_bell`.
- **Fixed by**: this entry's commit: the cross is refused, and `escape`
  leaves the composer instead.

### B1010. 2026-12-25, the profile switcher's question hears no key

- **Found by**: the first view test of the question, before it landed.
- **Where**: `kyubi-ui`'s `keymap.rs`, unverified shell.
- **What goes wrong**: the question before one profile is disconnected
  for another shows `enter` and `escape` on its buttons, and neither
  does anything. The keys were bound inside the switcher's field alone,
  and a question has no field.
- **Since**: the profiles that never run together (D596), not landed
  before.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)), once it opens the stage's
  dialogs: the focused element takes keys. It walks one workspace and
  not the stage.
- **Regression test**: `one_comes_only_after_the_other_and_a_wait`.
- **Fixed by**: this entry's commit: a question has keys of its own.

### B1011. 2026-12-25, a slip in a setting's value turns its protection off

- **Found by**: the first test of unreadable groups, before it landed.
- **Where**: `kyubi-settings`' `store.rs` and `kyubi-ui`'s
  `stage/apart.rs`, unverified shell.
- **What goes wrong**: a value of `privacy.timing.apart` that can't be
  read counts as no groups, so profiles that the user keeps apart run
  together. The store puts the safest value in the place of one it lost
  (D147), but a setting without a safety order has none, and the store
  didn't say that a value was lost there.
- **Since**: the profiles that never run together (D596), not landed
  before.
- **Would have caught it first**: a test
  ([I](#checks-the-entries-call-for)) that loses the value and then the
  file of every setting with the tag `privacy` and judges by D147: what
  is in force is no less safe than before, or the reader is told. It
  does not exist.
- **Regression test**: `a_value_that_nothing_stands_in_for_is_lost` and
  `groups_that_cannot_be_read_keep_all_apart`.
- **Fixed by**: this entry's commit: `ContextStack::is_lost` tells, and
  every profile is then kept apart from every other.

### B1012. 2026-12-25, asking what waits to be sent starts sending it

- **Found by**: the `shell-reviewer`, before the feature landed (D90).
- **Where**: `kyubi-matrix`'s `account/held.rs`, unverified shell.
- **What goes wrong**: before a pause the account is asked how many
  messages wait. The SDK's `SendQueue::local_echoes` makes the queue of
  each room it looks at, and that starts to send what an earlier run
  left there, before the room list is complete (D320). So the act that
  is to silence the account made it send, by an old list of members.
- **Since**: the pause of an account (D594, D595), not landed before.
- **Would have caught it first**: a run of random commands to an account
  whose store holds unsent messages, judged by D320: no send request
  before the room list is complete ([R](#checks-the-entries-call-for)).
  It does not exist.
- **Regression test**: `asking_what_waits_sends_nothing`.
- **Fixed by**: this entry's commit: the count reads the store.

### B1013. 2026-12-25, after a recovery an unused account never pauses again

- **Found by**: the `shell-reviewer`, before the feature landed (D90).
- **Where**: `kyubi-ui`'s `workspace/pausing.rs`, unverified shell.
- **What goes wrong**: what the window keeps of how the last recovery
  went counted as a recovery under way, so `accounts.idle_pause_minutes`
  did nothing from then on, without a word.
- **Since**: the pause of an account (D594, D595), not landed before.
- **Would have caught it first**: an idle soak
  ([S](#checks-the-entries-call-for)) of an `on-demand` account after
  each thing a user can do with it, judged by the setting: it pauses.
- **Regression test**: `a_recovery_that_ended_holds_no_pause_back`.
- **Fixed by**: this entry's commit.

### B1014. 2026-12-25, a refused message keeps an unused account connected

- **Found by**: the `shell-reviewer`, before the feature landed (D90).
- **Where**: `kyubi-matrix`'s `account/held.rs`, unverified shell.
- **What goes wrong**: a message that the homeserver refused for good
  stays in its room's queue until the user decides. It counted as one
  that waits to be sent, so the account never paused by itself, and the
  question before a pause by hand promised that it would be sent.
- **Since**: the pause of an account (D594, D595), not landed before.
- **Would have caught it first**: as for B1013
  ([S](#checks-the-entries-call-for)).
- **Regression test**: `asking_what_waits_sends_nothing`.
- **Fixed by**: this entry's commit: a room that a refusal holds back
  sends nothing, and nothing in it counts.

### B1015. 2026-12-25, after a sleep, accounts and profiles act in one moment all the same

- **Found by**: the `shell-reviewer`, before the feature landed (D90).
- **Where**: `kyubi-ui`'s `workspace/pausing.rs` and `stage/apart.rs`,
  unverified shell.
- **What goes wrong**: when the computer wakes, a look that is overdue
  first waits a random time. Any event that asks for the look meanwhile,
  such as the end of the connection that the waking brings, threw that
  wait away, so two accounts could pause, or a profile connect, in one
  moment.
- **Since**: the pause of an account (D594, D595), not landed before.
- **Would have caught it first**: account timing
  ([T](#checks-the-entries-call-for)) with a clock that jumps, judged by
  D11's budget.
- **Regression test**:
  `after_a_sleep_an_account_waits_a_time_of_its_own` and
  `a_wait_that_slept_ends_a_random_time_after_waking`.
- **Fixed by**: this entry's commit: `waking.rs` holds the wait,
  whatever asks.

### B1016. 2026-12-25, a pause that was not saved is described as its opposite

- **Found by**: the `shell-reviewer`, before the feature landed (D90).
- **Where**: `kyubi-ui`'s `workspace/reroute.rs`, unverified shell.
- **What goes wrong**: where the registry could not be written when the
  user paused an account, a later change of its connection said that the
  account connects and is paused again at the next start. The other way
  round is true. Nor did the account's page say that the pause was not
  saved, and it could not be made again.
- **Since**: the pause of an account (D594, D595), not landed before.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)) with an account manager whose
  writes fail: what the UI claims is what is running.
- **Regression test**: `a_pause_that_was_not_saved_can_be_made_again`.
- **Fixed by**: this entry's commit.

### B1017. 2026-12-25, a broken profile file keeps all profiles apart

- **Found by**: the `shell-reviewer`, before the feature landed (D90).
- **Where**: `kyubi-settings`' `store.rs`, unverified shell.
- **What goes wrong**: a file that can't set `privacy.timing.apart`,
  such as the default profile's, counted as one that had lost it, so
  every profile waited for every other. It fails on the safe side.
- **Since**: B1011's fix, not landed before.
- **Would have caught it first**: the test B1011 calls for
  ([I](#checks-the-entries-call-for)), which loses each file in turn.
- **Regression test**: `a_value_that_nothing_stands_in_for_is_lost`.
- **Fixed by**: this entry's commit: a layer that may not set a setting
  loses nothing of it.

### B1018. 2026-12-25, what is typed while an account is paused is lost at quit

- **Found by**: the `shell-reviewer`, before the feature landed (D90).
- **Where**: `kyubi-ui`'s `workspace/drafts.rs`, unverified shell.
- **What goes wrong**: a paused account's panels stay open with their
  message fields. A draft is kept in the account's own store, which
  nobody has open then, so text typed meanwhile is in the window alone.
  Connecting the account keeps it; quitting, or disconnecting the
  profile, loses it without a word.
- **Since**: the panels of a stopped account stay open since D540; a
  pause reaches it far more often.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)): save then restore gives the same
  workspace, the text in its message fields among it.
- **Regression test**: none yet.
- **Fixed by**: open: [TODO.md](../TODO.md), "What is typed while an
  account is paused".

### B1019. 2026-12-25, a paused account has no name and "No rooms here" after a restart

- **Found by**: an agent that tried the pause in the running app, before
  the feature landed.
- **Where**: `kyubi-matrix`'s `account/manager.rs` and `kyubi-ui`'s
  `workspace/navigator_view.rs`, unverified shell.
- **What goes wrong**: the session of an account that rests was not read
  at a start, so the window showed "Account 1" with its number for a
  picture, and the navigator said "No rooms here" and offered to create
  or join one.
- **Since**: accounts that are not enabled have been listed so since the
  restore was built; nothing in the interface could pause one until D594
  and D595.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)): save then restore gives the same
  workspace, the names of its accounts among it.
- **Regression test**:
  `as9_entries_start_paused_locked_or_starting_and_only_starting_ones_wait`
  and `the_navigator_of_an_account_that_rests_offers_to_connect_it`.
- **Fixed by**: this entry's commit (D597).

### B1020. 2026-12-25, `enter` does not answer a question in the profile switcher

- **Found by**: an agent that tried the wait between two profiles in the
  running app with keys alone, before that feature landed.
- **Where**: `kyubi-ui`'s `stage.rs` and `workspace/held_keys.rs`,
  unverified shell.
- **What goes wrong**: each workspace of the window hears a key go down
  and drops its repeats until it hears it let go. The release was heard
  by the workspace that has the focus alone: neither with the switcher
  open over it nor by those of other profiles. The `enter` that chose a
  profile in the list therefore counted as held, and the next one, for
  the question about it, did nothing. A test that sends keystrokes
  without releases can't see it.
- **Since**: the profile switcher (D240, on master since 2026-12-23),
  where the name typed between two `enter` hid it; the question of D596
  shows it.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)), with a release after every key: a
  key acts on the entry last drawn selected.
- **Regression test**: `the_key_that_opened_the_question_answers_it`.
- **Fixed by**: this entry's commit: the window's root hears releases
  and tells every workspace.

### B1021. 2026-12-25, the window bar counts the window's shadow as room

- **Found by**: the test of the bar in narrow windows, when the bar got
  one more button (D599).
- **Where**: `kyubi-ui`'s `workspace/chrome.rs`, `render_window_bar`,
  unverified shell.
- **What goes wrong**: on Linux, where Kyubi decorates the window
  itself, a shadow of 20 pixels stands around the frame, and the bar is
  that much narrower than the window on both sides. Whether the field
  for rooms and commands has room in the middle was decided by the
  window's width, so at some widths it could touch what stands beside
  it.
- **Since**: the bar's field was centred by measure (2026-12-22). With
  the buttons it had, no width that a test tries showed it.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)), which resizes the window with any
  docks shown: nothing in the bar touches its neighbour.
- **Regression test**:
  `the_bars_field_covers_nothing_in_a_narrow_window` at 640 pixels, with
  the new button.
- **Fixed by**: this entry's commit: the shadow is taken off first.

### B228. 2026-12-26, a resumed account is not looked through for a person again

- **Found by**: the `shell-reviewer`, on D283's change, before it
  landed.
- **Where**: `kyubi-ui`'s `workspace/person.rs`, `people_again`,
  unverified shell.
- **What goes wrong**: when an account got a new actor, after a pause or
  a change of its connection, that actor was told to follow the people
  the account's own panels show, but not those that panels of other
  accounts look through it for. Its rooms in common and its names for
  devices then stood still until those panels were closed.
- **Since**: D442's change, which had panels look through the profile's
  other accounts.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)), with accounts that are paused and
  resumed between its steps: what a panel shows is what a panel opened
  anew shows.
- **Regression test**: `an_account_with_a_new_actor_is_read_again`.
- **Fixed by**: this entry's commit.

### B229. 2026-12-26, "no room in common" while an account has not been read

- **Found by**: the `shell-reviewer`, on D283's change, before it
  landed.
- **Where**: `kyubi-ui`'s `workspace/shared_rooms.rs`, `shared_note`,
  unverified shell.
- **What goes wrong**: an account that does not run, for example a
  paused one, says nothing of what its store has. The person panel said
  "No room that your accounts know of" all the same, and an invitation's
  page would have said it of the sender.
- **Since**: D442's change.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)), with accounts that never answer:
  what the window claims of an account is what the account said.
- **Regression test**:
  `an_invitation_shows_what_the_device_knows_of_its_sender`, which
  pinned the wrong sentence before.
- **Fixed by**: this entry's commit: both say how many accounts have not
  been read.

### B1130. 2026-12-26, a link that started Kyubi can be read by other users for as long as it runs

- **Found by**: the `shell-reviewer`, in the review of links from
  outside Kyubi (D711, D712) before they landed.
- **Where**: `kyubi`'s `main.rs` and `links.rs`, unverified shell.
- **What goes wrong**: the Kyubi that a link started kept the link among
  its arguments, and on many systems every user can read those of every
  process.
- **Since**: the first version of these links, which no landing had.
- **Would have caught it first**: planted data
  ([L](#checks-the-entries-call-for)), if it looked at the arguments of
  the processes that a session starts. It looks at logs, snapshots and
  files.
- **Regression test**: `a_started_kyubi_gets_the_link_from_its_input`.
- **Fixed by**: this entry's commit: the process with the link starts
  another, writes the link to its standard input and ends.

### B1131. 2026-12-26, on Windows a Kyubi that starts right after another takes no links

- **Found by**: the `shell-reviewer`, in the review of links from
  outside Kyubi (D711, D712) before they landed.
- **Where**: `kyubi-platform`'s `windows.rs`, `take_handed`, unverified
  shell.
- **What goes wrong**: the end of the way in only set a flag, while its
  thread kept the pipe until the process was gone. The next Kyubi could
  find the name taken, and had no way in until it ended.
- **Since**: the first version of these links, which no landing had.
- **Would have caught it first**: interleavings
  ([C](#checks-the-entries-call-for)) of one end's drop with the next
  one's beginning.
- **Regression test**: `a_place_is_free_again_at_once`.
- **Fixed by**: this entry's commit: the end wakes the thread and waits
  for it, and a name that is taken is tried for half a second.

### B1132. 2026-12-26, a link can take the place of a Kyubi that starts itself again

- **Found by**: the `shell-reviewer`, in the review of links from
  outside Kyubi (D711, D712) before they landed.
- **Where**: `kyubi`'s `links.rs`, `hold_or_give`, unverified shell.
- **What goes wrong**: a start with a link that waited for a Kyubi to
  end looked at the data directory every 50 ms, and could take it before
  the Kyubi that the old one had started. That one then refused to
  start, and the passphrase it was to set was not asked for.
- **Since**: the first version of these links, which no landing had.
- **Would have caught it first**: data-root states
  ([D](#checks-the-entries-call-for)), with a Kyubi that starts itself
  again among the states.
- **Regression test**:
  `a_link_reaches_the_kyubi_that_runs_or_starts_one`, which asks for the
  second.
- **Fixed by**: this entry's commit: a directory that another Kyubi had
  must be free for a second first.

### B1133. 2026-12-26, the user's list of what opens what can lose another program's change

- **Found by**: the `shell-reviewer`, in the review of links from
  outside Kyubi (D711, D712) before they landed.
- **Where**: `kyubi`'s `links/linux.rs`, `replace`, unverified shell.
- **What goes wrong**: the list was compared with what had been read
  before the new one was written and synced to disk, so what another
  program wrote meanwhile was lost. The new file could also be read by
  others until it got the old one's mode.
- **Since**: the first version of these links, which no landing had.
- **Would have caught it first**: interleavings
  ([C](#checks-the-entries-call-for)).
- **Regression test**: `a_list_that_changed_is_not_written_over`, for
  the comparison; its moment is not tested.
- **Fixed by**: this entry's commit: the comparison comes last before
  the file takes its place, and the mode first.

### B1134. 2026-12-26, in a low window the question about a link shows no link

- **Found by**: the `shell-reviewer`, in the review of links from
  outside Kyubi (D711, D712) before they landed.
- **Where**: `kyubi-ui`'s `stage/outside.rs`, unverified shell.
- **What goes wrong**: with many accounts, or in a low window, the box
  with the link was pressed to nothing and the last buttons stood
  outside the card, the one that opens nothing among them.
- **Since**: the first version of these links, which no landing had.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)), which resizes the window, over a
  profile with a dozen accounts.
- **Regression test**: `a_low_window_shows_the_link_and_the_way_out`.
- **Fixed by**: this entry's commit: the link keeps three lines, the
  accounts' buttons scroll, and the way out stands below them.

### B1135. 2026-12-26, on Windows an answer that failed counts as nobody's links

- **Found by**: the `shell-reviewer`, in the review of links from
  outside Kyubi (D711, D712) before they landed.
- **Where**: `kyubi-platform`'s `link_opener` and `kyubi`'s
  `links/windows.rs`, unverified shell.
- **What goes wrong**: any error of the question which program opens a
  scheme was read as none, so Kyubi would have written its own class
  where a program from the system's store has the links. And a class
  that a pass had left without its mark as a scheme counted as right for
  good.
- **Since**: the first version of these links, which no landing had.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)), whose steps make any call to the
  system fail; it does not run over these entries.
- **Regression test**: `what_the_user_chose_goes_before_a_class`,
  `a_class_without_its_mark_is_written_anew`,
  `a_scheme_of_nobody_is_known_as_such`.
- **Fixed by**: this entry's commit: only the error that says so means
  nobody, the user's own choice is read too, and a class without its
  mark is written anew.

### B780. 2026-12-23, failures are logged as ordinary news

- **Found by**: an agent reading code, after the owner found the log
  filled with saved layouts.
- **Where**: `kyubi-matrix` and `kyubi-ui`, unverified shell: some 45
  events that say how something ended.
- **What goes wrong**: an event with an `ok` or an `outcome` had `info`
  or `debug` whatever it said, so a layout, a draft or a refreshed
  session that could not be stored looked like one that was, and a log
  filtered to warnings left it out.
- **Since**: the first of these events.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), whose steps make any dependency
  fail, judged by "a failure leaves a record of `warn` or above". It
  does not judge that.
- **Regression test**: `every_event_call_site_is_as_declared` holds each
  call to its event's two levels.
- **Fixed by**: this entry's commit (D770).

### B781. 2026-12-23, the log says that an account's state changed when it did not

- **Found by**: an agent reading code.
- **Where**: `kyubi-matrix`'s `account/actor/state.rs`, unverified
  shell.
- **What goes wrong**: every report of the sync service was logged as
  `account.state_changed`, also where the core answered the state the
  account was in.
- **Since**: the first version of the state cell.
- **Would have caught it first**: the idle soak
  ([S](#checks-the-entries-call-for)), whose budget counts log records
  for each minute. It does not exist.
- **Regression test**: `a_state_is_logged_where_it_changes` in
  `crates/kyubi/src/logs.rs`.
- **Fixed by**: this entry's commit (D770).

### B784. 2026-12-26, an ordinary start fills the log with warnings about nothing

- **Found by**: the user, in the log of an ordinary start: a missing
  font, and another person's device that was refused; the other two by
  running the application against the test homeserver.
- **Where**: `kyubi`'s `logs.rs`, unverified shell, which took each
  library's own level.
- **What goes wrong**: a font that can't exist, a device somebody else
  published without a signing key, an answer "not found" and a room
  whose creation event is still to come were warnings or errors, the
  second again and again. Real ones were lost among them.
- **Since**: the first version of the layer.
- **Would have caught it first**: the idle soak
  ([S](#checks-the-entries-call-for)), if it allowed no warning in a
  session in which nothing fails. It does not exist.
- **Regression test**: `a_harmless_warning_of_a_library_is_left_out` in
  `crates/kyubi/src/logs.rs`.
- **Fixed by**: this entry's commit (D772).

### B785. 2026-12-26, the user's request for a key waits behind a whole page of messages

- **Found by**: the `shell-reviewer` (D90), before it landed.
- **Where**: `kyubi-matrix::key_pool`, `Fetches::asked_by_hand` and the
  fetcher, unverified shell.
- **What goes wrong**: the core's record of a session is in flight as
  soon as its fetch is decided, though only four are out at once. A
  request by hand for a session whose fetch still waited in the queue
  (the usual case under `once-and-per-message`, since a message on
  screen has just queued its own) therefore waited for the whole queue:
  up to a minute for each four when the homeserver does not answer, and
  the account counted as busy meanwhile.
- **Since**: the change that added the request by hand (D773); never on
  master.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)), had they asked for every session
  of the page and not only for one outside it: the design says that the
  user's request goes before those of the rows.
- **Regression test**: `the_user_s_request_is_the_next_to_go_out`.
- **Fixed by**: the commit that adds this entry: the fetcher keeps the
  order of what waits, and the user's request moves its session to the
  front.

### B786. 2026-12-26, "the backup had a key" is said though the backup was not asked

- **Found by**: the `shell-reviewer` (D90), before it landed.
- **Where**: `kyubi-matrix::key_pool`, the answer to
  `Command::LookForKey`, unverified shell.
- **What goes wrong**: where the key had reached the account a moment
  before the user asked, nothing was sent, but the status line said that
  the backup had a key, or that there is no such message.
- **Since**: the change that added the request by hand (D773); never on
  master.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): each way the request can end,
  with the words the design gives it.
- **Regression test**: `the_status_line_says_how_the_request_ended` for
  the words; the case itself, a race with an arriving key, has none.
- **Fixed by**: the commit that adds this entry:
  `KeyLookup::ReadableAlready`.

### B787. 2026-12-26, the log and its files name other people's devices

- **Found by**: the coordinator of the agents' threads, reading records
  the user had pasted.
- **Where**: `kyubi`'s `logs.rs`, unverified shell.
- **What goes wrong**: D78 drops the fields named `device_id` and two
  keys. matrix-sdk also logs devices under other names, by default a map
  from people to devices without one-time keys, and in a few texts. The
  redactor replaced the people and left the devices as they were, in the
  ring, in the log files and in a redacted copy.
- **Since**: the first version of the layer.
- **Would have caught it first**: planted data
  ([L](#checks-the-entries-call-for)), if the devices of the fixture
  accounts' peers were among what is planted. They are not.
- **Regression test**: `a_library_names_no_device` in
  `crates/kyubi/src/logs.rs`.
- **Fixed by**: this entry's commit (D775).

### B788. 2026-12-26, one lost room key fills the log

- **Found by**: the user, whose log held some sixty records of failed
  decryption, and the same devices without one-time keys again and
  again.
- **Where**: `kyubi`'s `logs.rs`, unverified shell.
- **What goes wrong**: each record of a library was written, however
  often it said the same. Those of failed decryption named no room, and
  those of tasks the SDK starts itself no account.
- **Since**: the first version of the layer.
- **Would have caught it first**: the idle soak
  ([S](#checks-the-entries-call-for)), with a room whose key is missing.
  It does not exist.
- **Regression test**: `a_burst_is_one_record_for_each_room` and
  `a_task_without_a_span_names_its_account` in
  `crates/kyubi/src/logs.rs`, and those of `logs/repeats.rs`.
- **Fixed by**: this entry's commit (D774, D775).

### B910. 2026-12-26, "Use Kyubi's own theme" leaves another theme's fonts

- **Found by**: reading the command while the theme editor was built
  (D889). It had not landed.
- **Where**: `kyubi-ui`'s `workspace/commands.rs`, `UseKyubiTheme`,
  unverified shell.
- **What goes wrong**: the command clears the settings that take a part
  from another theme, by a list written by hand. `appearance.from.fonts`
  came later and was not on it, so the fonts of the other theme stayed.
- **Since**: the setting (D888), one commit earlier on the same branch.
- **Would have caught it first**: no list by hand of a settings group's
  keys: they are taken from the group's own description. A test that
  sets every setting of a group and runs the command that clears it
  finds the same.
- **Regression test**: none of its own; the command goes through
  `AppearanceFrom::GROUP.metas` now, so a new key is cleared with the
  others.
- **Fixed by**: this entry's commit.

### B911. 2026-12-26, a hovered arrow stands on the colour of a line

- **Found by**: the audit of component 172, which went through what the
  views draw on what (its verification-ledger entry).
- **Where**: `kyubi-ui`'s `workspace/broadcast_view.rs`, the arrow that
  folds a row, unverified shell.
- **What goes wrong**: under the pointer the arrow's ground is
  `divider`, the colour of thin lines, which no rule keeps readable
  under text. A theme with strong lines hides the arrow.
- **Since**: the tree of rooms to send to (D132); harmless with the four
  schemes there were.
- **Would have caught it first**: a test that draws every view in a
  theme whose tokens all differ and holds each text to the contrast of
  the ground it is really drawn on. It does not exist: GPUI's test
  platform gives quads but no glyphs.
- **Regression test**: none.
- **Fixed by**: this entry's commit: the ground is `selection`.

### B912. 2026-12-26, the editor's Window tab has no list of themes

- **Found by**: looking at screenshots of the Window tab taken on
  Windows. It had not landed.
- **Where**: `kyubi-ui`'s `theme/library.rs`, `choices`, unverified
  shell.
- **What goes wrong**: "Take the window from" shows no list, and the
  settings editor offers a text field, because the function named the
  settings one by one and `appearance.from.window` came later. The same
  mistake as B910, in another list by hand.
- **Since**: the setting (D1000), on the same branch.
- **Would have caught it first**: a test over the group's own
  description that every setting which names a theme offers the themes.
- **Regression test**:
  `every_part_can_be_taken_from_any_theme_in_a_list`, which is that
  test.
- **Fixed by**: this entry's commit: every `appearance.from.*` setting
  gets the list.

### B913. 2026-12-26, nothing shows through a see-through window

- **Found by**: comparing the colours in screenshots taken on Windows,
  where the bars were a mix of two of the theme's own colours. It had
  not landed.
- **Where**: `kyubi-ui`'s `theme.rs`, `apply_to_components`, unverified
  shell.
- **What goes wrong**: gpui-component's `Root` paints the theme's
  surface over the whole window, below everything Kyubi draws. The bars
  let that colour through and never what is behind the window.
- **Since**: see-through windows (D1000), on the same branch. The tests
  asked the tokens and which window GPUI was asked for, not what was
  painted.
- **Would have caught it first**: a test that goes over the quads really
  painted and adds up how much covers each point, before the first look
  at a real window.
- **Regression test**:
  `what_is_behind_shows_where_it_should_and_nowhere_else`, which is that
  test on a grid over the window, and which fails without the repair.
- **Fixed by**: this entry's commit: the library's ground is clear while
  the window is see-through, and the window without a profile paints its
  own.

### B914. 2026-12-26, a line around the navigator that nothing covers

- **Found by**: a black line one pixel wide in a screenshot taken on
  Windows. It had not landed.
- **Where**: `kyubi-ui`'s `workspace/chrome.rs`, `group_frame`,
  unverified shell.
- **What goes wrong**: the frame of a tab group without the focus is
  clear, and no panel paints under a frame. In a see-through window what
  is behind it shows there bare, at every group's edge.
- **Since**: the repair of B913, which took away the colour below.
- **Would have caught it first**: B913's test with every pixel of two
  lines across the window in it, not one point in seven.
- **Regression test**: that test,
  `what_is_behind_shows_where_it_should_and_nowhere_else`, which now
  does so and counts painted borders. It fails without the repair.
- **Fixed by**: this entry's commit: such a frame has the panel's own
  ground.

### B915. 2026-12-26, Mica and Acrylic are black

- **Found by**: the same screenshots, and a small window of its own on
  the same machine, which drew Mica only with the call that was missing.
  It had not landed.
- **Where**: GPUI 0.3.0's `set_background_appearance` on Windows, and
  `kyubi-ui`'s use of it.
- **What goes wrong**: GPUI asks for the backdrop with
  `DWMWA_SYSTEMBACKDROP_TYPE`, and Windows draws one only where the
  window's frame reaches, which is nowhere until
  `DwmExtendFrameIntoClientArea` is called. The bars darken instead.
- **Since**: see-through windows (D1000), on the same branch.
- **Would have caught it first**: a run in the real window on Windows
  that compares a pixel of a bar with the solid window's, before the
  feature counted as built.
- **Regression test**: none that runs by itself: view tests have no
  Windows window. The screenshots are taken with `on-ci.yml`.
- **Fixed by**: this entry's commit: `kyubi_platform::draw_behind` makes
  both calls, and asks for Acrylic the documented way too.

### B916. 2026-12-26, a second set of window buttons behind Kyubi's own

- **Found by**: a screenshot taken on Windows of the repair of B915. It
  had not landed.
- **Where**: `kyubi-platform`'s `windows.rs`, `draw_behind`.
- **What goes wrong**: with the frame extended from every side, as
  Microsoft's example does, Windows draws its own minimise, maximise and
  close buttons on it. They show faintly through the window bar, beside
  Kyubi's.
- **Since**: the repair of B915.
- **Would have caught it first**: the same as for B915: a comparison of
  the window bar's pixels in a real window with those of a solid one.
- **Regression test**: none that runs by itself, as for B915.
- **Fixed by**: this entry's commit: the frame is extended from the
  bottom alone. Of four ways tried in a small window, that one drew the
  backdrop and no buttons, and leaves the window its system menu.

### B917. 2026-12-26, the pointer on the window bar can't be seen in light

- **Found by**: a measurement of a screenshot in another task: the
  colours of the bar and of a button under the pointer were 230 and 231
  of 255.
- **Where**: `kyubi-ui`'s window bar, tab strips and status bar, which
  drew `hover`.
- **What goes wrong**: a button on a bar looks the same with the pointer
  on it. In Kyubi's light theme `hover` is picked for a list's row, on a
  lighter surface.
- **Since**: the first light theme.
- **Would have caught it first**: a test that every ground drawn under
  the pointer differs from the one around it, in every theme.
- **Regression test**: `theme::tests::the_pointer_is_seen_on_the_bars`,
  over every look of every bundled theme.
- **Fixed by**: this entry's commit: `Tokens::bar_hover` mixes a little
  of the text's colour into the bar's.

### B918. 2026-12-26, a picture on a share is fetched past Tor

- **Found by**: a question of the user, whether a background picture is
  treated as hostile, and reading the code to answer it.
- **Where**: `kyubi_settings::theme::read_picture`, and the readers of a
  theme's files where one is a link.
- **What goes wrong**: on Windows `appearance.window.picture` could name
  `\\host\share\a.png`, and Kyubi asked that computer for it at every
  start, outside the account's proxy or Tor. A link in a theme's folder
  did the same, also when the editor saved into that folder and when the
  watch heard of the new link (both found by the `shell-reviewer`).
- **Since**: a theme's own icons (D887) and the picture behind the
  window (D1004). The watch has done it since saved files are read again
  (D533).
- **Would have caught it first**: a list of every setting whose value is
  a path, each tried with a share's name, and the question "can this
  path leave the computer?" in the egress review of any new file that is
  read.
- **Regression test**: `here::tests`, and on Windows
  `a_picture_on_a_share_is_not_asked_for`,
  `a_theme_with_a_link_to_a_share_is_left_alone` and
  `a_new_link_to_a_share_is_heard_of_and_not_followed`.
- **Fixed by**: this entry's commit (D1007).

### B919. 2026-12-26, gaps between panels make the navigator solid

- **Found by**: a user, with a gap set in a theme that lets the
  navigator be seen through.
- **Where**: `kyubi-core::see_through::parts` (TW-12) and `kyubi-ui`'s
  `theme/window.rs`.
- **What goes wrong**: `appearance.shape.gaps` above 0 makes the
  navigator solid, whatever its opacity. It was decided so (D1000),
  since GPUI clips to rectangles and round corners were covered with the
  gap's colour, which had to be one solid colour. Over a picture the
  corners became square instead.
- **Since**: see-through windows (D1000).
- **Would have caught it first**: a property that a setting changes
  nothing beyond what its description says: no setting of the group
  `appearance.shape` moves an opacity.
- **Regression test**: `window_tests::the_shape_changes_no_opacity`, for
  three looks and four shapes, which also looks half a pixel at a time
  at all four corners of every panel for a place with two grounds or
  none.
- **Fixed by**: this entry's commit: the core no longer asks about gaps,
  and each ground at a panel's corner is drawn round itself (D1008).

### B1325. 2026-12-26, a coloured bar sticks out of a round corner

- **Found by**: a user, from a picture of the composer's left edge in a
  theme with round controls.
- **Where**: `kyubi-ui`, `account_edge` and four bars like it: the
  composer, a message's header and its row, an open thread, a mention in
  the inbox and the chosen room.
- **What goes wrong**: the bar has square corners, or small ones of its
  own, and lies past the round outline of what it is the edge of, the
  more so the rounder the theme's corners are. GPUI doesn't clip a child
  to its parent's round corners, and makes no corner of an element
  rounder than half of its shorter side.
- **Since**: the bars; it shows since a theme can set corners (D886).
- **Would have caught it first**: a check of a drawn frame that nothing
  within a round box is painted outside its corners, run by every view
  test at the largest corners there are.
- **Regression test**:
  `view_tests::identity::coloured_bars_stay_inside_round_corners`, over
  corners of 0 to 32 pixels, outlines of 1 to 4, with and without gaps.
  It also found the header's bar less round than a panel with corners
  larger than half the header.
- **Fixed by**: this entry's commit: one `account_edge` draws every such
  bar as the edge of a sheet with the corners of what it lies in. A
  picture at the largest corners also showed the outline of a text field
  rounder than the field is high, which `a11y::field_border` now holds
  to it.

### B1326. 2026-12-27, a security mark on a see-through menu is not made readable

- **Found by**: the verus-auditor, reading the caller of `overlays`
  (component 171), before the change landed.
- **Where**: `kyubi-ui`, `Made::is_plain` in `theme/window.rs`.
- **What goes wrong**: menus and a dock over the centre are covered as
  much as their own colour needs. Where the dock comes out solid and the
  menu does not, the window counts as plain, and a mark is made readable
  on the menu's colour alone, not on what shows through it.
- **Since**: see-through menus (D1133); never on master.
- **Would have caught it first**: a property test that every mark has
  its contrast on every ground it is asked for, over random themes and
  opacities, with black and white behind.
- **Regression test**: `window_tests::marks_stay_readable_on_menus`.
- **Fixed by**: this entry's commit: a menu's ground is never taken for
  plain.

### B688. 2026-12-26, a small WebP can ask for 4 GB of memory

- **Found by**: the fuzzer `attachment`
  ([check ledger](check-ledger.md), 2026-12-26).
- **Where**: `image-webp` 0.2.4, `WebPDecoder::read_chunk`, reached from
  `kyubi-media::decode`, unverified shell.
- **What goes wrong**: for a picture's colour profile and its EXIF block
  the decoder makes a buffer of the size the file claims, up to 4 GiB,
  before it reads anything, and does not compare that size with the
  file. `image` 0.25.10 passes it no limit. Where the system refuses the
  memory, the process ends with every account in it; where it grants it,
  the read fails at once and the picture is refused. A received
  picture's preview, a picture sent as an avatar and a file the user
  attaches all go through this decoder. A preview's file may be read
  from the cache again at the next start. A lossy frame gets the size
  its own header claims in the same way, at most 400 MB, whatever the
  picture's size and the limit on it.
- **Since**: the first decode of WebP in `kyubi-media` (M4). B140
  repaired the same for PNG and did not look at WebP.
- **Would have caught it first**: the fuzzer that did
  ([F](#checks-the-entries-call-for)): libFuzzer's own limit on a single
  allocation judges the memory. It exists.
- **Regression test**: `kyubi-media`'s
  `sized::tests::a_webp_file_cannot_claim_the_memory`, which ends the
  process without the repair where memory is limited to 3 GB, and the
  fuzzer's seed `exif-past-the-end.webp`.
- **Fixed by**: this entry's commit: `parts::webp_claims_fit` refuses
  such a file before the decoder is asked for any of the three. The
  other decoders were tried on 2026-12-26 with every field of 25 small
  files set to large values, one place at a time (488,817 files). The
  largest single request was 258 MB, for a progressive JPEG that claims
  7,900 by 7,900 pixels, which the limits allow.

### B689. 2026-12-26, one question GitHub doesn't answer ends a landing

- **Found by**: another agent, whose `just land` stopped with "no CI run
  appeared for the push" while GitHub's limit on calls was used up,
  though the run was there.
- **Where**: `verdict` and `watch` in `scripts/land.py`, `watch` and
  `failures` in `scripts/land_together.py`.
- **What goes wrong**: a failed call of `gh` was read as "this commit
  has no run". From ten minutes after the push on, one such answer was
  enough: the script gave up, and where no other feature was in the run
  it also withdrew its request and ended a run that might have passed.
  And a failed run that the script asked about while GitHub was silent
  counted as sound from then on, so its culprit could be taken along
  again.
- **Since**: `just land` itself (D93) and shared landings (D220).
- **Would have caught it first**: each `gh` call of the landing scripts
  failing in turn, at any minute of a run
  ([K](#checks-the-entries-call-for)); the family's check does this for
  chosen calls only.
- **Regression test**: `test_unanswered` and `test_forgotten_failure` in
  `scripts/land-test.py`.
- **Fixed by**: this entry's commit: no answer is no longer an answer.
  Only GitHub's own word that there is no run counts towards the ten
  minutes, and a landing gives up on a silent GitHub after 75 minutes,
  since the calls are there again within the hour, and says so.

### B782. 2026-12-26, a room that does not open leaves nothing in the log

- **Found by**: an agent reading code, when the owner asked for details
  that help with debugging.
- **Where**: `kyubi-matrix`, unverified shell: the opening and first
  filling of a room's timeline, the short sync for a notification, and
  some 30 commands that turned an error into a smaller one.
- **What goes wrong**: the error was dropped where it was turned into
  what the UI shows. The log did not say that anything had failed, or
  said so without the cause.
- **Since**: the first of these commands.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), whose steps make any dependency
  fail, judged by "a failure leaves a record that names its kind". It
  does not judge that.
- **Regression test**: `kyubi-matrix`'s
  `fault::tests::a_page_that_does_not_load_says_why_through_the_timeline`
  and its neighbours, and `kyubi-net`'s
  `the_log_tells_a_refused_a_cut_and_an_untrusted_connection_apart`.
- **Fixed by**: this entry's commit (D771).

### B783. 2026-12-26, the log does not say which account failed to start

- **Found by**: an agent reading code.
- **Where**: `kyubi-matrix`'s `account/manager.rs`, unverified shell.
- **What goes wrong**: `account.restore_failed` was emitted outside the
  account's span, so with several accounts nobody could tell which one
  had not started.
- **Since**: the first version of the restore.
- **Would have caught it first**: random sequences of library calls
  ([R](#checks-the-entries-call-for)), whose rule is that a record of an
  account carries it. They do not exist.
- **Regression test**: none; the walk over the sources cannot see spans.
- **Fixed by**: this entry's commit (D771).

### B920. 2026-12-26, a search result that is gone opens another message

- **Found by**: the review of the search over all accounts (D892) by the
  `shell-reviewer`.
- **Where**: `kyubi-ui`'s `workspace/search.rs`, `open_found`,
  unverified shell.
- **What goes wrong**: `search::Open` with the number of a result that
  the search no longer lists, as a click has whose row went in the same
  moment, or a script with an older snapshot, refused to select it and
  then opened the message selected before. The status line said that no
  such message is shown while another one opened.
- **Since**: message search (D360, on master since 2026-12-22).
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)), with results that change between
  a draw and the press: a press acts on nothing that is not drawn.
- **Regression test**: `what_is_gone_is_asked_nothing`.
- **Fixed by**: this entry's commit: a result that is not listed is
  refused and nothing opens.

### B921. 2026-12-26, a room joined later waits minutes for its old messages

- **Found by**: the first run of the tests of fetching old messages
  (D893), before it landed.
- **Where**: `kyubi-matrix`'s `account/history.rs`, unverified shell.
- **What goes wrong**: the settings of a room that came after they were
  read were asked for at the next look, and nothing brought that look
  forward: up to five minutes in which nothing was fetched. A new
  account has all its rooms that way.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: The change's own tests
  ([E](#checks-the-entries-call-for)): what is wanted is fetched within
  the pauses that the rules give.
- **Regression test**: every test in `tests/fetching.rs`.
- **Fixed by**: this entry's commit: the settings are read at once, and
  only once for each such room before the next look.

### B922. 2026-12-26, "only what arrives" fetches a page of every room

- **Found by**: the shell-reviewer's reading of the fetching of old
  messages (D90, D893), before it landed.
- **Where**: `kyubi-matrix`'s `account/history.rs`, unverified shell.
- **What goes wrong**: the first sync of a room leaves out all that is
  older and says so. That was taken for messages missed since the room
  was followed, so one page of each room was asked for, and after
  another choice all that was missing since the room was followed,
  though the question says that nothing older is fetched.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: The change's own tests
  ([E](#checks-the-entries-call-for)): what each answer of the question
  says that it asks for is all that is asked for.
- **Regression test**: `only_what_arrives_asks_for_nothing_older` and
  `only_what_arrives_counts_from_when_it_is_chosen` in
  `tests/fetching.rs`.
- **Fixed by**: this entry's commit: HF-18, and the moment of the choice
  is kept for each room.

### B923. 2026-12-26, messages missed while the index could not be written are not on record

- **Found by**: the shell-reviewer's reading of the fetching of old
  messages (D90, D893), before it landed.
- **Where**: `kyubi-matrix`'s `account/message_index.rs` and its
  `syncs.rs` and `table.rs`, unverified shell.
- **What goes wrong**: a sync's part that could not be written was only
  counted, and the next sync went on with the same line, so the search
  could say that nothing is missing where it was. The same holds for a
  whole run in which the index could not be opened, whose note of an
  orderly end stayed from the run before.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: random runs of the real index and SDK
  ([R](#checks-the-entries-call-for)), with any write failing, judged by
  HF-1 over the rows: what is missing lies in a gap on record.
- **Regression test**: `a_sync_that_could_not_be_written_leaves_a_gap`
  and `a_run_that_could_not_be_noted_leaves_a_note` in `syncs_tests.rs`,
  and `a_run_that_did_not_end_in_order_is_known` in `lines_tests.rs`.
- **Fixed by**: this entry's commit: what could not be put on record is
  tried again before the next sync, which goes into no line until then.

### B924. 2026-12-26, "nothing is missing" is said without a connection

- **Found by**: the shell-reviewer's reading of the fetching of old
  messages (D90, D893), before it landed.
- **Where**: `kyubi-ui`'s `workspace/search_history.rs`, unverified
  shell.
- **What goes wrong**: the index knows that nothing is missing up to the
  latest sync. The view left that out, so an account that was offline
  for a week still had nothing missing.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: The workspace walk
  ([W](#checks-the-entries-call-for)), with accounts that lose their
  connection between any two steps: what the interface claims is so.
- **Regression test**: `a_search_says_what_is_not_here` in
  `view_tests/search_history.rs`.
- **Fixed by**: this entry's commit: the view says that it holds up to
  the last connection while one of the accounts has none.

### B925. 2026-12-26, a room asked about beside the room list may lack messages unnoticed

- **Found by**: the shell-reviewer's reading of the fetching of old
  messages (D90, D893), before it landed.
- **Where**: `kyubi-matrix`'s `account/message_index/syncs.rs`,
  unverified shell.
- **What goes wrong**: while a question beside the room list's syncs is
  out, its room is in no line. A question that took more than 35 seconds
  was given up and never counted as over, so for the rest of the run
  nothing that a sync left out of that room was put on record.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: random runs of the real index and SDK
  ([R](#checks-the-entries-call-for)), with questions cut short at any
  moment, judged by HF-1 over the rows.
- **Regression test**: `a_question_given_up_ends_a_while_later` in
  `syncs_tests.rs`.
- **Fixed by**: this entry's commit: such a question is over 30 seconds
  after it was given up, and the room has a gap on record then.

### B926. 2026-12-26, a room keeps its messages though the settings say off

- **Found by**: the shell-reviewer's reading of the fetching of old
  messages (D90, D893), before it landed.
- **Where**: `kyubi-matrix`'s `account/history.rs`, unverified shell.
- **What goes wrong**: the settings were read for the rooms the account
  is in, and again only when a settings file changed. So a room that it
  had left kept its messages where the account is set to keep none, and
  so did a room whose setting changed because the room did: one that
  became encrypted or came into a space. A room that came new to the
  account was looked at within five minutes, not at once.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: The change's own tests
  ([E](#checks-the-entries-call-for)): for each input that a setting is
  resolved from, a change of it is followed.
- **Regression test**: `nothing_stays_of_a_room_that_was_left` in
  `history_tests.rs` and
  `a_room_whose_setting_changes_with_it_is_let_go_of` in
  `tests/fetching.rs`.
- **Fixed by**: this entry's commit: the task follows what the syncs
  change of the rooms, as the notification levels do, and applies the
  account's own setting to the rooms it left.

### B927. 2026-12-26, fetching goes on while the user loads messages

- **Found by**: the shell-reviewer's reading of the fetching of old
  messages (D90, D893), before it landed.
- **Where**: `kyubi-matrix`'s `account/history.rs`, `search.rs`,
  `threads.rs` and `actor.rs`, unverified shell.
- **What goes wrong**: the task gives way while the user loads messages,
  but was not told of those of a thread, of a search of one room and of
  a link to an old message. And a request that had stood in line behind
  other work of the account was sent without looking again, though the
  user may have begun to load, or the connection or the space be gone.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: Interleavings
  ([C](#checks-the-entries-call-for)) of the task with the account's
  other work, judged by the rules of section 187 at the moment that a
  request leaves.
- **Regression test**:
  `it_gives_way_to_the_user_and_waits_for_a_connection` and
  `it_looks_again_after_it_stood_in_line` in `history_tests.rs`.
- **Fixed by**: this entry's commit: every place that loads for the user
  notes it, and what comes next is asked again once the turn has come.

### B928. 2026-12-26, an old encrypted message is lost where its key cannot be looked up

- **Found by**: the shell-reviewer's reading of the fetching of old
  messages (D90, D893), before it landed.
- **Where**: `kyubi-matrix`'s `account/history.rs`, unverified shell.
- **What goes wrong**: where the store of the keys failed, a fetched
  message was taken in as if it were not encrypted. It has no text then,
  and nothing kept it until its key comes, so no search would ever have
  found it, while its room counted as fetched.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: random runs of the real index and SDK
  ([R](#checks-the-entries-call-for)), with any call of the SDK failing:
  every fetched message is found, or counted as one that cannot be read.
- **Regression test**: none: nothing in the tests can make the SDK's
  store fail.
- **Fixed by**: this entry's commit: such a message waits as one without
  a key does.

### B929. 2026-12-26, a cancel, a refusal and a missed key last too short or too long

- **Found by**: the shell-reviewer's reading of the fetching of old
  messages (D90, D893), before it landed.
- **Where**: `kyubi-matrix`'s `account/history.rs` and
  `account/message_index.rs`, unverified shell.
- **What goes wrong**: three states of the fetching ended at the wrong
  moment. A cancel whose setting could not be saved was forgotten at the
  next start, which fetched on. A room that the homeserver refused
  stayed refused after the account had left it and joined it again. And
  where keys may have come unheard, only the 500 newest sessions that
  messages wait for were tried again.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: The change's own tests
  ([E](#checks-the-entries-call-for)): each state that the task keeps
  has a test of what ends it.
- **Regression test**: `a_cancel_holds_without_its_setting` and
  `a_room_joined_again_is_no_longer_refused` in `tests/fetching.rs`, and
  `an_event_waits_for_its_key` in `lines_tests.rs`.
- **Fixed by**: this entry's commit: the setting as it was is kept with
  the cancel, a room that was left is forgotten, and the sessions are
  tried 500 at a time until none is left.

### B930. 2026-12-26, consent to leave Tor goes on in a paused account after it was taken back

- **Found by**: the `shell-reviewer`, before the feature landed (D90).
- **Where**: `kyubi-ui`'s `features.rs` and `workspace/link_panel.rs`,
  unverified shell.
- **What goes wrong**: a link is opened by the values the account last
  gave for the room. A paused account gives none after a setting
  changed, so a link went on opening outside Tor without a question
  after "Ask again", for as long as the account rested.
- **Since**: the choice of a browser (D900), not landed before.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)) with paused accounts among its
  events: what the settings say is what a click does.
- **Regression test**: `consent_taken_back_counts_at_once`.
- **Fixed by**: this entry's commit: values from before a setting
  changed count for nothing when a link is opened, so it asks.

### B931. 2026-12-26, "Don't ask again" for an account or a profile has no effect at first

- **Found by**: an agent, writing the test of B930.
- **Where**: `kyubi-ui`'s `workspace/link_panel.rs`, unverified shell.
- **What goes wrong**: the panel and `link::AskAgain` wrote the settings
  file and told no account, so rooms kept their old values until some
  other setting changed. For "Ask again" that is the unsafe direction.
- **Since**: the choice of a browser (D900), not landed before.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)) over accounts that answer as a
  real one does: what the status line claims is what happens at the next
  click.
- **Regression test**: `a_choice_is_remembered_more_widely` and
  `consent_taken_back_counts_at_once`.
- **Fixed by**: this entry's commit: both do what every other write of a
  setting does. Found while B930's test was written.

### B932. 2026-12-26, a Tor Browser with an entry of its own counts as any browser

- **Found by**: the `shell-reviewer`, before the feature landed (D90).
- **Where**: `kyubi-platform`'s `browsers/desktop.rs`, unverified shell.
- **What goes wrong**: on Linux, a package's entry that starts Tor
  Browser was not looked at for its files, and one called `tor-browser`
  displaced the browser found by its files. Links of accounts over Tor
  were then offered no Tor Browser, and the warning was about the very
  browser that needs none. It fails on the safe side.
- **Since**: the choice of a browser (D900), not landed before.
- **Would have caught it first**: a clean machine
  ([Q](#checks-the-entries-call-for)) with the packages of Tor Browser
  that distributions and Flathub have: each is offered once, as Tor
  Browser.
- **Regression test**: `a_registered_tor_browser_is_known_by_its_files`,
  `one_tor_browser_is_offered`.
- **Fixed by**: this entry's commit: every registered program is tested
  by its files, and what only has the name gives way to the one that is
  known.

### B933. 2026-12-26, a batch file registered as a browser would get the address from a shell

- **Found by**: the `shell-reviewer`, before the feature landed (D90).
- **Where**: `kyubi-platform`'s `browsers/windows.rs`, unverified shell.
- **What goes wrong**: a program registered as `.bat` or `.cmd` counted
  as a browser. Windows runs it with `cmd.exe`, which reads its
  arguments anew, the address of a message's link among them, so a link
  could have run a command. Kyubi starts programs by `CreateProcessW`
  itself, without the escaping the standard library has for this. No
  browser is known to register so.
- **Since**: the choice of a browser (D900), not landed before.
- **Would have caught it first**: no general check: a rule of the design
  (never through a shell, D901) that only a reader of the code holds
  against the kinds of file Windows starts.
- **Regression test**: `only_a_program_is_started`.
- **Fixed by**: this entry's commit: only an `.exe` is a program there,
  as it was for one added by its path.

### B934. 2026-12-26, after a link that was not taken, the panel offers one browser

- **Found by**: the `shell-reviewer`, before the feature landed (D90).
- **Where**: `kyubi-ui`'s `workspace/link_panel.rs`, unverified shell.
- **What goes wrong**: where a link opened without a question and the
  running Tor Browser took none, "Choose another browser" led to a panel
  with Tor Browser alone.
- **Since**: the choice of a browser (D900), not landed before.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)): the panel at a link offers what
  the core's `offered` gives, however it was reached.
- **Regression test**: `a_link_that_was_not_taken_can_go_elsewhere`.
- **Fixed by**: this entry's commit: the panel keeps every offer.

### B935. 2026-12-26, the system's browser opens no private window

- **Found by**: the `shell-reviewer`, before the feature landed (D90).
- **Where**: `kyubi-ui`'s `workspace/link_opener.rs`, unverified shell.
- **What goes wrong**: with `links.open_with` at `system`, a link opened
  in an ordinary window although the user had set that browser to open
  private ones: the system was asked to open it, and knows of no such
  wish.
- **Since**: the choice of a browser (D900), not landed before.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)): what the setting claims is what
  is started.
- **Regression test**: `the_systems_browser_opens_a_private_window`.
- **Fixed by**: this entry's commit: Kyubi starts the system's browser
  itself then.

### B936. 2026-12-26, a link is refused as another account's once its message is not loaded

- **Found by**: the `shell-reviewer`, before the feature landed (D90).
- **Where**: `kyubi-ui`'s `workspace/link_panel.rs`, unverified shell.
- **What goes wrong**: a message whose row had left the loaded ones
  counted as one that only another account could read, so a link in the
  media viewer or in an open panel was refused with a wrong reason. It
  fails on the safe side.
- **Since**: the choice of a browser (D900), not landed before.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)), which unloads rows between two
  steps: nothing is said of a message that its row did not say.
- **Regression test**:
  `a_link_opens_after_its_message_left_the_loaded_rows`.
- **Fixed by**: this entry's commit: what the row said last is kept with
  the link.

### B937. 2026-12-26, a character before an address hides that a text names another site

- **Found by**: the `shell-reviewer`, before the feature landed (D90).
- **Where**: `kyubi-ui`'s `workspace/link_address.rs`, unverified shell.
- **What goes wrong**: the text of a link raised no doubt about where it
  leads if anything stood before the address in it, such as a lock or a
  character that isn't drawn, or if the site it leads to was named
  before the other one.
- **Since**: the choice of a browser (D900), not landed before.
- **Would have caught it first**: hostile text
  ([U](#checks-the-entries-call-for)) around and inside the addresses
  that links show: a text that reads as an address of another site
  raises doubt whatever surrounds it.
- **Regression test**: the new cases of
  `a_text_that_names_another_site_raises_doubt`.
- **Fixed by**: this entry's commit: what is not drawn is left out, and
  every address in the text is read wherever it begins.

### B938. 2026-12-26, a browser's path reaches labels and snapshots

- **Found by**: the `shell-reviewer`, before the feature landed (D90).
- **Where**: `kyubi-ui`'s `settings_editor/browser_list.rs`, unverified
  shell.
- **What goes wrong**: a browser added by its path that is gone had the
  whole path as its name in the settings, which can hold the user's
  name. The setting's own value has it too, as any setting has its
  value.
- **Since**: the choice of a browser (D900), not landed before.
- **Would have caught it first**: planted data
  ([L](#checks-the-entries-call-for)) in every setting that takes a
  path.
- **Regression test**: `a_browser_that_is_gone_is_called_by_its_file`.
- **Fixed by**: this entry's commit: the name is that of the file.

### B939. 2026-12-26, a link's tooltip covers the panel that asks for a browser

- **Found by**: an agent, looking at the running app before it landed.
- **Where**: `kyubi-ui`'s `workspace/navigator_view.rs`, unverified
  shell.
- **What goes wrong**: the tooltip that waited when the link was clicked
  was drawn half a second later over the panel at the link, across
  "Don't ask again".
- **Since**: the choice of a browser (D900), not landed before.
- **Would have caught it first**: the paint order
  ([Z](#checks-the-entries-call-for)), judged while a tooltip's wait
  runs out after a click: nothing but its own parts is painted over an
  open panel or menu.
- **Regression test**: `no_tooltip_lies_over_the_panel`.
- **Fixed by**: this entry's commit: a tooltip draws nothing while the
  panel is open, as with a context menu.

### B1022. 2026-12-26, an address from before a move to Tor is called a Tor exit

- **Found by**: the shell-reviewer, before the change landed.
- **Where**: `kyubi-ui`'s `workspace/privacy.rs`, `sighting`, and
  `privacy_view.rs`, unverified shell.
- **What goes wrong**: the dashboard kept where a homeserver last saw an
  account, and judged it by how the account connects now. After a move
  from a direct connection to Tor, the user's own network was called a
  "Tor exit", and with `privacy.expect_vpn` its High finding went away
  although the homeserver still had the address. After a move away from
  Tor, an exit's network could become a finding.
- **Since**: this entry's change; it was never on `master`. A test
  asserted the wrong outcome.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)): what the window says of an answer
  stays the same when the account's connection changes and nothing is
  asked again.
- **Regression test**: `an_expected_vpn_is_missed`, which moves the
  account to Tor and then checks it again.
- **Fixed by**: this entry's commit: the connection at the time of the
  check is kept with the address, and the line says when it has changed
  since.

### B1023. 2026-12-26, a check's answer takes back a newer reading of the store

- **Found by**: the shell-reviewer, before the change landed.
- **Where**: `kyubi-ui`'s `workspace/privacy.rs`, `ask_homeserver`,
  unverified shell.
- **What goes wrong**: the answer of a check was held back while the
  address in it was looked up, some tens of milliseconds. A reading of
  the account's own devices that ended in between, after one was
  verified, was then replaced by the older one that came with the
  answer, and the device stayed "not signed" until the next reading.
- **Since**: this entry's change; it was never on `master`.
- **Would have caught it first**: every order of the two answers
  ([C](#checks-the-entries-call-for)), with the later reading of the
  store standing at the end.
- **Regression test**: none: a view test cannot stop between the two
  steps.
- **Fixed by**: this entry's commit: the store's part is taken when the
  answer comes, and only the address waits.

### B1024. 2026-12-26, a check of older photos seems to go on after its account stopped

- **Found by**: the shell-reviewer, before the change landed.
- **Where**: `kyubi-ui`'s `workspace/file_facts.rs`, unverified shell.
- **What goes wrong**: an account that is paused, locked or connected
  another way ends its check without a word. The dashboard went on
  saying how many photos were left, *Stop* changed nothing, and a new
  check was refused as one that ran already.
- **Since**: this entry's change; it was never on `master`.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)): a check that the window says runs
  has an actor that runs it.
- **Regression test**: `a_check_of_photos_ends_with_its_account`, and
  `open_tabs_go_on_with_the_new_actor`.
- **Fixed by**: this entry's commit: what is known of the check goes
  when the account's actor ends.

### B1025. 2026-12-26, a deleted picture stays a finding

- **Found by**: the shell-reviewer, before the change landed.
- **Where**: `kyubi-ui`'s `workspace.rs` and `workspace/file_facts.rs`,
  unverified shell.
- **What goes wrong**: the findings were not made again when the message
  of a picture was deleted. The user did what the dashboard asked for,
  and it still said "1 picture of yours says where you were".
- **Since**: this entry's change made it a button's doing; the count
  itself was as old since D590.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)): the findings listed are those of
  a list made again from the same state.
- **Regression test**: `a_deleted_picture_is_no_finding`.
- **Fixed by**: this entry's commit: a file whose message a batch of the
  timeline deletes is forgotten, and the list made again.

### B1026. 2026-12-26, a count that comes late ends a check that has not begun

- **Found by**: the shell-reviewer, before the change landed.
- **Where**: `kyubi-ui`'s `workspace/file_facts.rs`,
  `older_photos_counted`, unverified shell.
- **What goes wrong**: the account counts beside its queue of commands.
  A count that ended between the press on *Download and check* and the
  start of the check read as the check's end. *Stop* then sent nothing,
  and the photos were downloaded.
- **Since**: this entry's change; it was never on `master`.
- **Would have caught it first**: every order of the count's answer, the
  press and the check's first word ([C](#checks-the-entries-call-for)):
  after *Stop* nothing is downloaded.
- **Regression test**: `a_late_count_does_not_end_a_check`.
- **Fixed by**: this entry's commit: only the account's own word that
  the check runs is followed by one that it ended.

### B1027. 2026-12-26, the dashboard promises fewer downloads than a press makes

- **Found by**: the shell-reviewer, before the change landed.
- **Where**: `kyubi-ui`'s `workspace/privacy.rs`, unverified shell.
- **What goes wrong**: the older photos were counted when an action
  opened the dashboard, and not when it was opened from a new tab, come
  back to after more of a room was loaded, or after
  `privacy.media.check_own` changed. The line could say 3 where the
  press downloaded 200.
- **Since**: this entry's change; it was never on `master`.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)): the number on the line is the one
  that a count made now gives.
- **Regression test**: `older_photos_are_counted_when_it_is_looked_at`.
- **Fixed by**: this entry's commit: they are counted whenever the
  dashboard gets the focus, and when a setting changes.

### B1028. 2026-12-26, "Show the newest" opens another picture than the one warned of

- **Found by**: the shell-reviewer, before the change landed.
- **Where**: `kyubi-ui`'s `workspace/file_facts.rs`, `newest_exposed`,
  unverified shell.
- **What goes wrong**: under "1 picture of yours says where you were"
  the button opened the newest picture with any metadata, such as the
  camera's name, which the user might then have deleted instead.
- **Since**: this entry's change; it was never on `master`. A test built
  the case and looked only whether the button was there.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)): what a finding's button opens is
  one of those that it counts.
- **Regression test**: `pictures_that_say_a_place_are_a_finding`.
- **Fixed by**: this entry's commit: where some say a place, the newest
  of those is opened.

### B1029. 2026-12-26, "Show the device" selects a device that was not meant

- **Found by**: the shell-reviewer, before the change landed.
- **Where**: `kyubi-ui`'s `workspace/devices_sheet.rs`, unverified
  shell.
- **What goes wrong**: where the homeserver no longer listed the device,
  the first one was selected, beside "Sign out", and nothing was said.
  Where an open question kept the page of another account, the wish went
  to that account's list and moved its selection.
- **Since**: this entry's change; it was never on `master`.
- **Would have caught it first**: the walk
  ([W](#checks-the-entries-call-for)): a button about a device selects
  that device or none.
- **Regression test**: `a_device_leads_to_its_account`, of the first
  half.
- **Fixed by**: this entry's commit: none is selected and the window
  says so, and a page that did not open is given no wish.

### B1030. 2026-12-25, the member list of a very large room freezes the window

- **Found by**: the owner using the app: it froze once for no reason
  they could name, and again when they opened the member list of a room
  of some 150,000 members. Reading the code had named the cause on
  2026-12-09 ([plan](plans/performance-and-responsiveness.md)).
- **Where**: `kyubi-core`'s `members::member_order`, verified, and
  `kyubi-ui`'s `workspace/members.rs`, unverified shell, which called it
  on the window's thread.
- **What goes wrong**: the sort copied the list so far for each member,
  some 11 billion copies for that room, while the window waited. The
  actor sent the whole list again after every change of membership, so a
  busy room froze the window again and again, in a tab that is not shown
  too, and in another profile's window. Whether the first freeze was
  this one is not known.
- **Since**: the members view, 2026-12-07.
- **Would have caught it first**: a load run
  ([H](#checks-the-entries-call-for)).
- **Regression test**:
  `member_order_tests::a_very_large_room_is_put_in_order_soon` and
  `view_tests::members::a_large_list_is_put_in_order_beside_the_window`.
- **Fixed by**: this entry's commit: a merge sort, proved against the
  same contract, beside the window's thread for more than 2,000 members;
  and changes are gathered before the list is read again.

### B1031. 2026-12-26, an open member list stays old after a slow answer

- **Found by**: reading the code while writing D972, the day it landed.
- **Where**: `kyubi-matrix`'s `account/members.rs`, unverified shell.
- **What goes wrong**: after a change, an open list waits four times as
  long as its last read took before it is read again (B1030). The first
  read counted the time the homeserver took to answer, so after a minute
  of loading, a member who left was still listed four minutes later.
- **Since**: the fix of B1030, 2026-12-25.
- **Would have caught it first**: a faulty-network run
  ([N](#checks-the-entries-call-for)) with a slow homeserver, judged by
  "a change the sync has brought is on screen within seconds"; the
  family's check is not built.
- **Regression test**: none: the wait has no test of its own.
- **Fixed by**: this entry's commit: only what a read of the store costs
  counts.

### B1032. 2026-12-26, whoever joins during a large answer is missed by a pattern

- **Found by**: the shell review (D90) of asking for a very large room's
  members (D972), before it landed.
- **Where**: `kyubi-matrix`'s `account/members.rs`, unverified shell.
- **What goes wrong**: `everybody` took the homeserver's answer alone.
  Whoever joined a very large room in the minutes it took to arrive was
  in the store and not among those a slash command's pattern was held
  against, and nothing said so.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: randomised peers
  ([P](#checks-the-entries-call-for)) that join while a slow homeserver
  answers, judged by "a pattern finds everybody the store knows to be
  there"; the family's check does not cover it.
- **Regression test**:
  `everybody_of_a_very_large_room_has_who_joined_meanwhile`.
- **Fixed by**: this entry's commit: the changes the sync brings
  meanwhile are made to the answer.

### B1033. 2026-12-26, a refresh makes a partial member list look whole

- **Found by**: the shell review (D90) of asking for a very large room's
  members (D972), before it landed.
- **Where**: `kyubi-ui`'s `workspace/members.rs`, unverified shell.
- **What goes wrong**: a refresh of a list that lacked members took away
  the words that said so, for up to ten minutes.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: a random walk of the workspace that
  judges "a list that lacks members says so in every state"; no such
  check exists.
- **Regression test**:
  `the_members_known_are_listed_while_the_rest_loads`.
- **Fixed by**: this entry's commit: what a list lacks is kept apart
  from whether it is being read.

### B1034. 2026-12-26, a member list ignores the sync while it is being read

- **Found by**: the shell review (D90) of asking for a very large room's
  members (D972), before it landed.
- **Where**: `kyubi-matrix`'s `account/members.rs`, unverified shell.
- **What goes wrong**: one loop waited for the homeserver's answer and
  only then for the sync's changes, so somebody removed stayed listed
  until the answer came. A change that came just before a refresh that
  failed was not shown at all.
- **Since**: the members view, 2026-12-07.
- **Would have caught it first**: a faulty-network run
  ([N](#checks-the-entries-call-for)) with a slow homeserver, judged by
  "a change the sync has brought is on screen within seconds"; the
  family's check is not built.
- **Regression test**:
  `a_change_is_shown_while_a_very_large_room_is_asked_for`.
- **Fixed by**: this entry's commit: the answer is waited for beside the
  changes.

### B1035. 2026-12-26, no second try after a passing failure

- **Found by**: the shell review (D90) of asking for a very large room's
  members (D972), before it landed.
- **Where**: `kyubi-matrix`'s `account/members.rs`, unverified shell.
- **What goes wrong**: matrix-sdk's `retry_limit` counts the first try
  too, so `retry_limit(1)` gave up at the first dropped connection,
  where one more try was meant.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: a faulty-network run
  ([N](#checks-the-entries-call-for)) that drops one connection of each
  request; the family's check is not built.
- **Regression test**:
  `a_change_is_shown_while_a_very_large_room_is_asked_for` counts the
  tries.
- **Fixed by**: this entry's commit: `retry_limit(2)`.

### B1040. 2026-12-25, a quick reaction's key sends by another room's list

- **Found by**: the shell-reviewer, reading the change before it landed.
- **Where**: `nth_quick` in `kyubi-ui`'s `workspace/quick_reactions.rs`,
  unverified shell.
- **What goes wrong**: until the account has read a room's settings, the
  key went by the account's list. In a room with a list of its own, a
  key pressed at once sent another reaction than it does a moment later.
- **Since**: the quick reactions (D515), not landed before.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with settings that arrive late and
  one more rule: a key sends the same for as long as the room's files
  stay as they are.
- **Regression test**:
  `view_tests::custom_emoji::the_quick_reactions_are_the_user_s`.
- **Fixed by**: this entry's commit: the key is refused until then.

### B1041. 2026-12-25, counts of reactions stay on disk after they are switched off

- **Found by**: the shell-reviewer, reading the change before it landed.
- **Where**: `refresh_features` in `kyubi-ui`'s `workspace.rs` and
  `look_at_reaction_uses` in `kyubi-matrix`'s `account/actor.rs`,
  unverified shell.
- **What goes wrong**: with `timeline.most_used_reactions` at 0, the
  counts are to be deleted. An account was told of the change only once
  the window knew of counts, which it may learn later, and a stored
  value that did not open counted as nothing to delete.
- **Since**: the most used reactions (D516), not landed before.
- **Would have caught it first**: random data roots
  ([D](#checks-the-entries-call-for)) judged by "what a setting switches
  off is not on disk".
- **Regression test**:
  `actor_timelines::a_start_deletes_the_counts_that_are_off` in
  `kyubi-matrix`, and
  `view_tests::custom_emoji::the_quick_reactions_are_the_user_s`.
- **Fixed by**: this entry's commit: every account looks at its store
  when settings change, and deletes whatever is there.

### B1050. 2026-12-25, going back to a passphrase nobody has tried

- **Found by**: the `shell-reviewer`, before the change landed.
- **Where**: `kyubi-ui`'s `unlock.rs` and `kyubi-matrix`'s
  `storage/key_move.rs`, unverified shell.
- **What goes wrong**: where the system's keyring did not open, the
  window's way back to the earlier key file gave that file its place
  first and asked for its passphrase after that. Whoever had forgotten
  it, or had lost a key file, was then asked for it at every start, even
  with the keyring back and all keys in it. No key was lost, but only
  moving a file by hand helped, and nothing said so.
- **Since**: the button itself (2026-12-25), never on `master`.
- **Would have caught it first**: random sequences of what a start and
  its window offer, with right and wrong passphrases and a keyring that
  opens or not, over random data roots
  ([D](#checks-the-entries-call-for)): whatever opened the accounts
  before a step still opens them after a step that failed.
- **Regression test**:
  `the_earlier_passphrase_goes_back_to_the_old_file` and
  `a_kept_key_file_is_the_way_back_from_a_lost_keyring`.
- **Fixed by**: this entry's commit: the file is opened under its old
  name, and renamed once it opened.

### B1051. 2026-12-25, quitting on macOS ends the accounts before the last drafts

- **Found by**: the `shell-reviewer`, before the change landed.
- **Where**: `kyubi`'s `main.rs`, the hook at quit, unverified shell.
- **What goes wrong**: the hook that ends the accounts on macOS was
  registered before any window's and so was polled first. A draft that
  was only handed to its account by then was dropped: what was typed in
  the last half second before quitting could be lost.
- **Since**: the hook itself (2026-12-25), never on `master`.
- **Would have caught it first**: an end-to-end test on every system
  ([O](#checks-the-entries-call-for)) that types, quits at once and
  starts again: the draft is there. None runs on macOS.
- **Regression test**: none; the hook exists on macOS alone, where no
  test starts the app.
- **Fixed by**: this entry's commit: the accounts are ended after 150 of
  the 200 ms that GPUI waits for its hooks.

### B1052. 2026-12-26, the passphrase window cuts off its buttons

- **Found by**: the user, with a picture of it, on Windows.
- **Where**: `kyubi-ui`'s `unlock.rs`, unverified shell.
- **What goes wrong**: the window opened at 540 by 580 pixels at every
  zoom and did not scroll. Above about 110 % its longest form was taller
  than that, so the row of key files was cut in two and the button that
  sets the passphrase was out of sight. Only making the window larger
  showed it. Several key files or a long error did the same at 100 %.
- **Since**: the zoom applies to the window (D392, 2026-12-23).
- **Would have caught it first**: every window and form drawn at each
  zoom in the size it opens with, and in a small one
  ([X](#checks-the-entries-call-for)): each button lies inside the
  window or in a part that scrolls.
- **Regression test**: `unlock::tests` in `kyubi-ui`:
  `every_form_opens_with_all_of_it_in_sight`, with the system's own text
  at 100 and 150 %, `a_small_window_keeps_the_buttons_in_sight` and
  `a_small_window_shows_what_is_used`.

### B1070. 2026-12-26, a command goes on after its profile is disconnected

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-ui`'s `workspace/staged.rs`, unverified shell.
- **What goes wrong**: the accounts of a profile that is disconnected
  can stop up to 30 seconds later, by the setting that spreads them. A
  command on many people went on sending until then, and nothing it did
  was written any more: it came back with people as not sent who had
  been banned.
- **Since**: the first version of the background tasks, on its branch.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): D682's "cut off at once" for each
  way an account can stop.
- **Regression test**:
  `kept_tasks_tests::a_silent_account_holds_up_no_other`, whose end
  disconnects the profile.
- **Fixed by**: this entry's commit: the tasks are ended before the
  accounts are told to stop.

### B1071. 2026-12-26, an account that does not answer keeps the others' commands out of the file

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-ui`'s `workspace/tasks/kept.rs`, unverified shell.
- **What goes wrong**: the write asked every account of the window for
  the names it lacked and waited for all of them. One whose Tor bridge
  was not up answered nothing, and no command of any account reached the
  file; after a quit they were gone. The save of the layout waits in the
  same way until the quit, which `TODO.md` has ("A save of the layout
  waits for every account").
- **Since**: the first version of the commands that are kept, on its
  branch.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), with an account that leaves any
  call unanswered: what one account does changes nothing of another.
- **Regression test**:
  `kept_tasks_tests::a_silent_account_holds_up_no_other`.
- **Fixed by**: this entry's commit: each account is asked and heard by
  itself, and the write takes the names at hand.

### B1072. 2026-12-26, a request sent right before a quit comes back as never sent

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-ui`'s `workspace/session.rs` and `kyubi-matrix`'s
  `account/steer.rs`, unverified shell.
- **What goes wrong**: at a quit the commands were written as the window
  knew them, while their accounts went on sending until the process
  ended. A request that went out after the write, or whose report nobody
  had read, was listed as not sent at the next start.
- **Since**: the first version of the commands that are kept, on its
  branch.
- **Would have caught it first**: interleavings
  ([C](#checks-the-entries-call-for)) of the worker and the quit: a step
  read back as never sent had no request.
- **Regression test**: `steer::tests::an_end_knows_what_went_out` and
  `kept_tasks_tests::a_command_that_a_quit_cut_off_is_asked_about_again`.
- **Fixed by**: this entry's commit: a request is noted as out in the
  same moment the work asks whether it was cancelled, and a quit cancels
  first, then reads what is out, then writes.

### B1073. 2026-12-26, a room that was left as asked says that the account is not in it

- **Found by**: the `shell-reviewer`, before the code landed.
- **Where**: `kyubi-ui`'s `workspace/tasks/kept.rs`, unverified shell.
- **What goes wrong**: of a command to leave several rooms that was cut
  off, the rooms already left said "The account is not in this room any
  more" after a restart where they had said "Done". The text was also
  written to the file, and stayed there after the account had joined the
  room again.
- **Since**: the first version of the commands that are kept, on its
  branch.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)): save then restore gives the same
  workspace.
- **Regression test**:
  `kept_tasks_tests::a_room_that_is_gone_is_not_asked_about`.
- **Fixed by**: this entry's commit: a step that was done says so, and
  why another cannot be asked about is found out at each start.

### B1080. 2026-12-26, a shared room keeps its old name and picture

- **Found by**: the `shell-reviewer`, on D283's change, before it
  landed.
- **Where**: `kyubi-matrix`'s `account/person.rs`, unverified shell.
- **What goes wrong**: the rooms shared with a person were read again
  when a member, the power levels or who can join changed, but not when
  a room got another name or picture. An open person panel kept what it
  had, and so would an invitation's page, which had read them at every
  change of the account's rooms before.
- **Since**: the person panel (D440), and D283's change for the page.
- **Would have caught it first**: random room events through the real
  library ([R](#checks-the-entries-call-for)): what was sent last equals
  a fresh reading of the store.
- **Regression test**: `a_shared_room_that_changes_is_read_again`.
- **Fixed by**: this entry's commit.

### B1081. 2026-12-26, a profile opened again beside its invitation asks nobody

- **Found by**: the `shell-reviewer`, on D283's change, before it
  landed.
- **Where**: `kyubi-ui`'s `workspace/person.rs`, `open_person`,
  unverified shell.
- **What goes wrong**: an open invitation keeps its sender followed.
  Opening their profile a second time therefore found them read already
  and took the answers of the first time for current ones, where any
  other profile that is opened asks (D441).
- **Since**: never landed.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)), with the design's sentence that
  opening a profile asks, taken from every place one can be opened from.
- **Regression test**: `a_profile_opened_over_the_page_asks_each_time`.
- **Fixed by**: this entry's commit.

### B1090. 2026-12-26, a long message to several rooms is measured without its mentions

- **Found by**: reading the merge of mentions in such a message (D236)
  with the check of its length (D670), which came to land one after the
  other.
- **Where**: `kyubi-matrix`, `account::long_messages::fits_every`,
  unverified shell.
- **What goes wrong**: the check asked before the first room gets the
  message counted its text alone, since such a message mentioned nobody
  when the check was written. A text just below the limit that mentions
  many people passed, and then each room's own check, which counts them,
  refused it: as "not sent" for each room, without the reason and the
  way that works. Where one room is encrypted and another is not, the
  second could get it alone.
- **Since**: both changes are on `master`.
- **Would have caught it first**: the test of the check
  ([E](#checks-the-entries-call-for)), had it asked both checks about
  messages of every kind a draft can be, and not about plain text alone.
- **Regression test**:
  `long_messages::several_rooms_are_asked_what_each_room_is` in
  `kyubi-matrix`, now with 100 people too.
- **Fixed by**: this entry's commit: the same event is measured as in
  each room, with its links and mentions.

### B1091. 2026-12-26, a space's setting misses most of the rooms in it

- **Found by**: a look at the running app, before it landed.
- **Where**: `kyubi-matrix`'s `account/read_only.rs`, unverified shell.
- **What goes wrong**: `broadcast.keep_out` of a space was read as any
  setting, which reaches only a room that names the space as its parent.
  A room the space merely lists still took messages to several rooms.
- **Since**: the setting itself (D237); it never landed so.
- **Would have caught it first**: Random spaces that list rooms and each
  other, with rooms that name them and rooms that don't, judged by
  D237's own sentence. ([I](#checks-the-entries-call-for)); planned for
  BR-21 (`TODO.md`).
- **Regression test**: `a_space_keeps_out_the_rooms_it_holds`.
- **Fixed by**: this entry's commit: the core walks up what the spaces
  list (BR-21).

### B1092. 2026-12-26, a space whose setting is damaged lets messages in

- **Found by**: the shell review (D90) of B1091's repair, before it
  landed.
- **Where**: `kyubi-matrix`'s `account/keep_out.rs` over
  `kyubi-settings`'s `in_spaces`, unverified shell.
- **What goes wrong**: the store told of a space's plain and whole value
  alone. One that was no boolean, a table that could not be read and a
  value under a condition counted as nothing said. A room listed with no
  server to join through was left out too, though the room tree shows
  it.
- **Since**: B1091's repair; it never landed so.
- **Would have caught it first**: The same random spaces, given through
  the real settings store from damaged files.
  ([I](#checks-the-entries-call-for)).
- **Regression test**: `a_space_tells_what_else_its_table_holds` and
  `a_space_keeps_out_the_rooms_it_holds`.
- **Fixed by**: this entry's commit: the store tells what else a space's
  table holds, and what is not known counts as on.

### B1100. 2026-12-26, "Don't ask again" for an account leaves the room asking after "Ask again"

- **Found by**: the `verus-auditor`, reading the caller of component 158
  before the feature landed.
- **Where**: `kyubi-ui`'s `workspace/link_panel.rs`, unverified shell.
- **What goes wrong**: "Ask again" writes `ask` as the room's own value.
  Where the account asks too, the two look the same, so a later "Don't
  ask again" for the account did not touch the room, which went on
  asking. The same held for an account under a profile.
- **Since**: the choice of a browser (D900), not landed before.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)): what the status line claims of
  the links in a room is what the next click does.
- **Regression test**: `a_choice_for_the_profile_outlasts_ask_again` and
  the changes that `a_choice_is_remembered_more_widely` expects.
- **Fixed by**: this entry's commit: a narrower value that equals the
  wider one is taken away.

### B1110. 2026-12-26, the homeserver is asked once a minute which rooms the account is in

- **Found by**: the shell review (D90) of being removed from a room
  (D438), before it landed.
- **Where**: `kyubi-matrix`'s `account/put_out.rs`, unverified shell.
- **What goes wrong**: the room list says that it is running after every
  answer of the sync, not once a connection. The question for
  `GET /joined_rooms` followed each, held back only by the minute
  between two.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: The idle soak: requests a minute while
  nothing happens. ([S](#checks-the-entries-call-for)); the family's
  check is not built.
- **Regression test**: `a_connection_is_asked_about_once`.
- **Fixed by**: this entry's commit: the state before is kept, and a
  connection is asked about once.

### B1111. 2026-12-26, a removal from a muted room can raise a notification

- **Found by**: the shell review (D90) of being removed from a room
  (D438), before it landed.
- **Where**: `kyubi-matrix`'s `account/put_out.rs`, `notify`, unverified
  shell.
- **What goes wrong**: the levels are kept for joined rooms alone, and a
  room without one counted as not muted. A ban after a removal always
  notified; a removal did where the levels were read again first.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: The change's own tests, had one had a
  muted room: the design says that it gets no notification.
  ([E](#checks-the-entries-call-for)).
- **Regression test**: `a_muted_room_raises_no_notification`.
- **Fixed by**: this entry's commit: the settings are asked for the
  room, and one that cannot be read raises none.

### B1112. 2026-12-26, quitting at the wrong moment loses that one was removed

- **Found by**: the shell review (D90) of being removed from a room
  (D438), before it landed.
- **Where**: `kyubi-matrix`'s `account/put_out.rs`, unverified shell.
- **What goes wrong**: the client's store had the room as left before
  the list was written, and what a sync brought waited while up to 50
  rooms were asked for. A session that ended in between left nothing to
  find at the next start.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: End-to-end runs in which the app is
  also stopped at random moments: a room that the account is out of is
  in the list. ([N](#checks-the-entries-call-for)); the family's check
  is not built.
- **Regression test**: none; the order is checked by reading.
- **Fixed by**: this entry's commit: the list is written first, and the
  questions go out beside the sync.

### B1113. 2026-12-26, a late answer puts a room one is in out of the navigator

- **Found by**: the shell review (D90) of being removed from a room
  (D438), before it landed.
- **Where**: `kyubi-matrix`'s `account/put_out.rs`, unverified shell.
- **What goes wrong**: the homeserver says that the account left a room,
  and before its answer comes the account joins again from another
  device. The answer then marked the joined room as left.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: Randomised peers with a second device
  of the account: the rooms shown are those the homeserver has it in.
  ([P](#checks-the-entries-call-for)); the family's check is not built.
- **Regression test**: `a_late_answer_does_not_undo_a_join`.
- **Fixed by**: this entry's commit: an answer about a room that a sync
  brought since is left alone and asked for again.

### B1114. 2026-12-26, a read receipt goes out in a room the account was removed from

- **Found by**: the shell review (D90) of being removed from a room
  (D438), before it landed.
- **Where**: `kyubi-ui`'s `workspace/receipts.rs`, unverified shell.
- **What goes wrong**: looking at the last messages of such a room asked
  for a receipt like any other, though D438 says that reading there is
  local.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: The change's own tests, had their
  account counted receipts and not marks alone.
  ([E](#checks-the-entries-call-for)).
- **Regression test**: `a_room_one_is_out_of_takes_no_receipt`.
- **Fixed by**: this entry's commit: no receipt and no typing notice is
  asked for there.

### B1115. 2026-12-26, a remover's name of any length is stored and drawn

- **Found by**: the shell review (D90) of being removed from a room
  (D438), before it landed.
- **Where**: `kyubi-matrix`'s `account/put_out.rs`, unverified shell.
- **What goes wrong**: the reason was cut and the name was not, so a
  name of tens of kilobytes went into the inbox, its label and the
  notification.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: Hostile text: names of every length
  wherever a name is drawn, with a bound on what a frame lays out.
  ([U](#checks-the-entries-call-for)).
- **Regression test**: `long_words_are_cut`.
- **Fixed by**: this entry's commit: the name is cut as an invitation's
  is (JL-8).

### B1116. 2026-12-26, an entry seen while the account is paused stays unread

- **Found by**: the shell review (D90) of being removed from a room
  (D438), before it landed.
- **Where**: `kyubi-ui`'s `workspace/put_out.rs`, unverified shell.
- **What goes wrong**: the window noted that it had told the account,
  though nobody heard, and never told it again.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: The workspace walk, with accounts that
  are paused and connected: what was marked read is not unread later.
  ([W](#checks-the-entries-call-for)); the family's check is not built.
- **Regression test**: `a_paused_account_is_told_later`.
- **Fixed by**: this entry's commit: the window counts it as seen
  itself, and tells the account with its next list.

### B1117. 2026-12-26, a removal from before the start notifies after a failed question

- **Found by**: the shell review (D90) of being removed from a room
  (D438), before it landed.
- **Where**: `kyubi-matrix`'s `account/put_out.rs`, unverified shell.
- **What goes wrong**: where the first question after the start had no
  answer, what the second found counted as news, and with a homeserver
  that does not say when it also had the time of now.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: A faulty network at the start: nothing
  from before it raises a notification (NT-16).
  ([N](#checks-the-entries-call-for)); the family's check is not built.
- **Regression test**: none; it takes a minute.
- **Fixed by**: this entry's commit: what a question finds is news only
  once an earlier one was answered in full.

### B1118. 2026-12-26, a join and the removal after it in one sync are not told

- **Found by**: the shell review (D90) of being removed from a room
  (D438), before it landed.
- **Where**: `kyubi-matrix`'s `account/put_out.rs`, unverified shell.
- **What goes wrong**: only the membership in the client's store was
  compared, and it is the same before and after.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: Randomised peers that remove an
  account as it joins. ([P](#checks-the-entries-call-for)); the family's
  check is not built.
- **Regression test**: `a_short_stay_is_told_too`.
- **Fixed by**: this entry's commit: the event's own word on what it
  replaced is read too.

### B1119. 2026-12-26, a reason that is no text hides a removal

- **Found by**: the shell review (D90) of being removed from a room
  (D438), before it landed.
- **Where**: `kyubi-matrix`'s `account/put_out.rs`, unverified shell.
- **What goes wrong**: a membership event with a number for a reason was
  not read at all, so whoever sent it could keep the removal from being
  told.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: A fuzzer over the events the shell
  reads by itself: one with a membership is read whatever its other
  fields hold. ([F](#checks-the-entries-call-for)).
- **Regression test**: `a_field_that_does_not_fit_hides_nothing`.
- **Fixed by**: this entry's commit: a field of the wrong kind counts as
  missing.

### B960. 2026-12-26, a fuzz target that cannot fail for what it looks for

- **Found by**: the shell review (D90) of received SVG pictures (D931),
  before it landed.
- **Where**: `scripts/fuzz.sh` and `fuzz/fuzz_targets/drawing.rs`, no
  part of the app.
- **What goes wrong**: libFuzzer's fork mode passes on only those lines
  of a child that hold `ERROR:`, so a drawing of the wrong size went
  unseen; and it ends with the last child's exit status, so a hang it
  was told to ignore could fail the target.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: a planted fault in each new check,
  which must make it fail. The rules' tests are run on the frozen spec's
  stubs for that reason; a fuzz target had no such rule.
- **Regression test**: none. Two planted faults, a wrong size for every
  file and for some, make the target fail since.
- **Fixed by**: the target's line says `ERROR:`, the seeds run alone
  first, and the script goes by libFuzzer's last line.

### B961. 2026-12-26, a gap under a wide image in a narrow window

- **Found by**: the author of drawings in messages (D932), looking at
  one in the running app in a window of 520 pixels.
- **Where**: `kyubi-ui`'s `workspace/previews.rs`, unverified shell, and
  the same lines in the new `workspace/drawings.rs`.
- **What goes wrong**: an image wider than its message is shrunk, but
  its row stays as high as the unshrunk image needs, so an empty gap
  stands under it. A `div` with a width, `max_w_full()` and an aspect
  ratio takes its height from the width in gpui 0.3.0's layout, before
  the limit.
- **Since**: image previews were built (D190).
- **Would have caught it first**: a view test that resizes the window at
  random and judges that no two neighbours in a row are further apart
  than their gap, which the walk of the workspace could take in
  ([family W](#checks-the-entries-call-for)); its rules look at no
  distances today.
- **Regression test**: `a_drawing_shrinks_with_its_message`, at three
  widths, for a code block and an image message.
- **Fixed by**: the commit that adds this entry.

### B962. 2026-12-26, a drawing stays in the colours of the last theme

- **Found by**: the shell review (D90) of drawings in code blocks
  (D932), before they landed.
- **Where**: `kyubi-ui`'s `workspace/previews.rs` and `kyubi-matrix`'s
  `account/previews.rs`, unverified shell.
- **What goes wrong**: the theme changes while a drawing is on its way.
  The account drops the second question, since the first is being
  answered, and the shell takes that answer for the second's: black
  lines on a dark ground until the next change. The SVG of an image
  message that was loaded by hand was never drawn again, because the
  question was held back like a new one. A redraw that failed left the
  old colours too.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: the workspace walk
  ([family W](#checks-the-entries-call-for)) with theme changes between
  any two steps, over an account that drops questions as the real one
  does, judged by: every drawing at rest that follows the theme is in
  its colours. The walk has no drawings.
- **Regression test**:
  `a_drawing_in_the_old_colours_is_asked_for_again`,
  `a_drawing_follows_the_theme`, and in `kyubi-matrix`
  `new_colours_come_from_the_file_that_was_kept`.
- **Fixed by**: the commit that adds this entry. The answer names its
  colours.

### B963. 2026-12-26, a drawing outlives the message another account's key opened

- **Found by**: the same review.
- **Where**: `kyubi-ui`'s `workspace/previews.rs` and
  `workspace/media_viewer.rs`, unverified shell.
- **What goes wrong**: pooling ends while a drawing is on its way. What
  was asked is forgotten with the message, and the answer is then kept
  with nothing left to drop it (D46). The open viewer kept one too.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: the workspace walk
  ([family W](#checks-the-entries-call-for)) with the pool turned off
  between a question and its answer, judged by: nothing is kept of a
  pooled message that is gone.
- **Regression test**: `a_pooled_drawing_goes_with_its_message`, which
  has both orders now, and `the_viewer_goes_with_a_pooled_message`.
- **Fixed by**: the commit that adds this entry.

### B964. 2026-12-26, "Show code" moves to another message

- **Found by**: the same review.
- **Where**: `kyubi-ui`'s `workspace/timeline_list.rs` and
  `workspace/focused_row.rs`, unverified shell.
- **What goes wrong**: what a panel keeps by row key has to move or go
  when a timeline is built anew. The new set of drawings shown as code
  did neither, so a drawing went back, or another message's stood as
  code.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: the workspace walk
  ([family W](#checks-the-entries-call-for)), whose rule that every
  state tied to a row names that row should take in each set of
  `TimelineUi`.
- **Regression test**: `kyubi-ui`'s `view_tests/rebuild.rs` has the set.
- **Fixed by**: the commit that adds this entry.

### B965. 2026-12-26, a file that failed is run again by `o`

- **Found by**: the same review.
- **Where**: `kyubi-ui`'s `workspace/media_viewer.rs`, unverified shell.
- **What goes wrong**: in a message with a drawing that failed and one
  that did not, `o` opened the first, and so ran a file again that had
  held up its process (D930 has it run once).
- **Since**: the change itself; it never landed.
- **Would have caught it first**: the workspace walk
  ([family W](#checks-the-entries-call-for)), judged by: no refused file
  is asked for but by a press on its own button.
- **Regression test**: `a_failed_drawing_is_not_opened_by_itself`.
- **Fixed by**: the commit that adds this entry.

### B966. 2026-12-26, a tile for ever where no decoding process starts

- **Found by**: the same review.
- **Where**: `kyubi-matrix`'s `account/previews.rs`, unverified shell,
  as [section 161](verification.md#161-received-drawings) asked.
- **What goes wrong**: where the decoding process is missing or cannot
  be confined, a code block tagged `svg` was an empty tile for good,
  though its code could have been read.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: clean machines
  ([family Q](#checks-the-entries-call-for)) without the helper program,
  judged by: nothing says "loading" for ever.
- **Regression test**: `code_waits_for_a_process`.
- **Fixed by**: the commit that adds this entry.

### B1120. 2026-12-26, "This video was altered" is replaced by "no speakers"

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the player
  before it lands.
- **Where**: `kyubi-player`'s `playback.rs`, `Feed::gone`, unverified
  shell.
- **What goes wrong**: the sound server lets go of the card some time
  after the file ended, which said "the card is gone". For a sound that
  had been stopped because it was altered, the reason was then
  overwritten, and the user was told that the computer has no speakers.
- **Since**: the first version of the player, the same day; it never
  landed.
- **Would have caught it first**: interleavings
  ([C](#checks-the-entries-call-for)) of the card's thread and the
  player's, judged by: the first failure stays.
- **Regression test**:
  `hostile_play::a_card_that_goes_late_does_not_hide_that_the_file_was_altered`.
- **Fixed by**: this entry's commit.

### B1121. 2026-12-26, a sound that still loads can't be paused and plays over a video

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the player
  before it lands.
- **Where**: `kyubi-ui`'s `workspace/sounds.rs`, unverified shell.
- **What goes wrong**: until the account had begun to fetch it, a sound
  had nothing to pause: the second press did nothing, and opening a
  video in between let both be heard.
- **Since**: the first version of the player, the same day; it never
  landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with files that arrive late,
  judged by: at most one file of a window plays.
- **Regression test**:
  `player::a_sound_that_comes_after_a_video_was_opened_is_paused`.
- **Fixed by**: this entry's commit.

### B1122. 2026-12-26, a jump while a video loads can call it damaged

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the player
  before it lands.
- **Where**: `kyubi-player`'s `playback.rs`, unverified shell; the rule
  is in the core now (VP-28).
- **What goes wrong**: a jump calls off the question that waits for
  bytes, after which the process doesn't know where it is in the file.
  If it then could not go to the new place either, nothing sent it
  anywhere, the next question was refused, and the file was given up as
  damaged.
- **Since**: the first version of the player, the same day; it never
  landed.
- **Would have caught it first**: random answers of a stand-in for the
  process ([F](#checks-the-entries-call-for)), judged by: a file whose
  process still answers plays on.
- **Regression test**:
  `hostile_play::a_jump_that_fails_after_one_was_called_off_costs_nothing`.
- **Fixed by**: this entry's commit.

### B1123. 2026-12-26, a paused sound outlives its room

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the player
  before it lands.
- **Where**: `kyubi-ui`'s `workspace/sounds.rs`, unverified shell.
- **What goes wrong**: whether its panel still shows its room was looked
  at only when the sound moved. One that was paused or over kept its
  process, its bytes and its keys until another was played.
- **Since**: the first version of the player, the same day; it never
  landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), judged by: nothing of a room that
  no panel shows is held.
- **Regression test**: `player::a_sound_goes_with_its_room`.
- **Fixed by**: this entry's commit.

### B1124. 2026-12-26, a video plays on in a profile that is not shown

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the player
  before it lands.
- **Where**: `kyubi-ui`'s `workspace/staged.rs`, unverified shell.
- **What goes wrong**: switching to another profile, or disconnecting
  one, left its video and its sound playing: heard in the other profile,
  and seen by nobody.
- **Since**: the first version of the player, the same day; it never
  landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) over two profiles, judged by: a
  workspace that isn't shown draws nothing and is heard by nobody.
- **Regression test**:
  `player::nothing_plays_in_a_profile_that_is_not_shown`.
- **Fixed by**: this entry's commit.

### B1125. 2026-12-26, closing a video leaves its process at work

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the player
  before it lands.
- **Where**: `kyubi-player`'s `playback.rs` and `client.rs`, unverified
  shell.
- **What goes wrong**: closing one only told the thread, which hears it
  once the process has answered: up to ten seconds later. Until then the
  process went on, and what it asked for was still handed to it. A sound
  server that didn't answer held the thread for good, and kept a video's
  pictures back.
- **Since**: the first version of the player, the same day; it never
  landed.
- **Would have caught it first**: interleavings
  ([C](#checks-the-entries-call-for)): a drop at every point of an
  exchange, judged by: the process is gone at once.
- **Regression test**:
  `hostile_play::a_file_that_is_closed_ends_a_process_that_works` and
  `hostile_play::speakers_that_hang_do_not_keep_the_pictures_back`.
- **Fixed by**: this entry's commit.

### B1126. 2026-12-26, a video whose rest never arrives counts as played

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the player
  before it lands.
- **Where**: `kyubi-matrix`'s `streams.rs` and `kyubi-ui`'s
  `workspace/player_page.rs`, unverified shell.
- **What goes wrong**: a file whose connection broke for good played to
  the end of what was here and then stood there as one that is over.
  Nothing said that most of it was missing or offered to fetch it. The
  page also went on drawing itself for bytes that never came.
- **Since**: the first version of the player, the same day; it never
  landed.
- **Would have caught it first**: a faulty network
  ([N](#checks-the-entries-call-for)) under a video that plays, judged
  by: a file that is not whole is never said to be over.
- **Regression test**:
  `player::a_file_that_ends_early_is_fetched_again`.
- **Fixed by**: this entry's commit.

### B1127. 2026-12-26, an altered video is seen and heard for a while longer

- **Found by**: the shell-reviewer (Claude Opus 5.6), reading the player
  before it lands.
- **Where**: `kyubi-player`'s `playback.rs`, unverified shell.
- **What goes wrong**: that the hash was wrong was looked at between two
  questions. While the process worked on one, up to ten seconds, what
  was waiting went on being shown and heard, and the last picture stayed
  under the warning.
- **Since**: the first version of the player, the same day; it never
  landed.
- **Would have caught it first**: interleavings
  ([C](#checks-the-entries-call-for)) of the fetch's end and the player,
  judged by: nothing is given out after the refusal.
- **Regression test**:
  `hostile_play::an_altered_file_stops_while_its_process_works`.
- **Fixed by**: this entry's commit.

### B1128. 2026-12-26, a video is said to load while it plays

- **Found by**: the verus-auditor (Claude Fable 5.2), reading the frozen
  spec.
- **Where**: `kyubi-core::playing::clock`, `is_short` (VP-25), verified,
  with a wrong rule.
- **What goes wrong**: where the sound of a file ends before its
  pictures, or its pictures before its sound, one of the two is missing
  for good, and the file plays on with the other. The rule asked only
  whether something was missing, and laid "Loading" over it.
- **Since**: the first version of the player, the same day; it never
  landed.
- **Would have caught it first**: independent tests
  ([I](#checks-the-entries-call-for)) with tracks of different lengths,
  judged by: a file whose time goes on isn't loading.
- **Regression test**: `lemma_vp25_loading_in_cases`.
- **Fixed by**: this entry's commit.

### B1305. 2026-12-26, an HDR video of an iPhone would be sent too bright

- **Found by**: the verus-auditor (Claude Fable 5.2), reading the frozen
  spec.
- **Where**: `kyubi-core::attachment::video`, `picture_entry_verdict`
  (AT-62), verified, with a wrong rule.
- **What goes wrong**: the list of what the description of pictures
  keeps had no `amve`, the light of the room, which Apple requires for
  this kind of HDR. Without it their devices show the pictures wrongly.
  `damr`, which a sound in AMR needs, was missing from AT-50 in the same
  way.
- **Since**: the first version of the list, the same day; it never
  landed.
- **Would have caught it first**: independent tests
  ([I](#checks-the-entries-call-for)) over files that cameras and phones
  wrote, judged by: a player reports the same facts about the pictures
  before and after.
- **Regression test**: `lemma_at62_descriptions_in_values` and
  `a_description_of_pictures_loses_names`.
- **Fixed by**: this entry's commit.

### B1306. 2026-12-26, the end of each piece of an old sound would be zeroed

- **Found by**: the verus-auditor (Claude Fable 5.2), reading the frozen
  spec.
- **Where**: `kyubi-core::attachment::video`, `sound_len` (AT-64),
  verified, with a wrong rule.
- **What goes wrong**: for a format it didn't know, whose table says one
  byte for each sample, the length was what the table says. Some old
  QuickTime files say so of a packed sound that is longer, and the rest
  of it was then taken for something left behind.
- **Since**: the first version, the same day; it never landed.
- **Would have caught it first**: independent tests
  ([I](#checks-the-entries-call-for)) over sounds in every format a
  QuickTime file can name, judged by: decoded, they are the same before
  and after.
- **Regression test**: `lemma_at64_in_values` and
  `a_sound_of_unknown_length_is_left_alone`.
- **Fixed by**: this entry's commit.

### B1307. 2026-12-26, a video's places could stay in it unsaid

- **Found by**: a test written with the change, which cleans each file
  twice.
- **Where**: `kyubi-media::audio_parts::mp4`, shell.
- **What goes wrong**: where the places of the samples couldn't be told,
  a camera's track was removed and its samples were left, with a finding
  that the user must confirm. What is sent is judged by a second look at
  the cleaned file alone, and that no longer saw the track, so it had
  nothing to say.
- **Since**: the first version, the same day; it never landed.
- **Would have caught it first**: a fuzzer
  ([F](#checks-the-entries-call-for)) over files of boxes, judged by: a
  second cleaning changes nothing, and says something is unread exactly
  when the first did.
- **Regression test**: `samples_that_do_not_fit_are_left_alone`, and the
  same question in every test that cleans a sound or a video.
- **Fixed by**: this entry's commit.

### B1308. 2026-12-26, half of an old sound could be zeroed

- **Found by**: the shell-reviewer (Claude Opus 5.6), with a file made
  for it.
- **Where**: `kyubi-media::audio_parts::mp4`, `packing`, shell, and
  `kyubi-core::attachment::video`, `sound_len` (AT-64).
- **What goes wrong**: a description of version 1 says itself how many
  bytes a sample takes, and that was believed even where the format
  takes more, such as 3 for two channels of 24 bits. The other half was
  taken for something left behind.
- **Since**: the first version, the same day; it never landed.
- **Would have caught it first**: the independent tests of B1306
  ([I](#checks-the-entries-call-for)).
- **Regression test**:
  `a_sound_is_as_long_as_the_longest_of_what_is_said`.
- **Fixed by**: this entry's commit.

### B1309. 2026-12-26, pictures cut away would be sent without a word

- **Found by**: the shell-reviewer (Claude Opus 5.6).
- **Where**: `kyubi-media::audio_parts::mp4`, `holds_more`, shell.
- **What goes wrong**: a video cut without encoding it again keeps
  pictures from before the cut, and an edit list hides them. That was
  asked with the rule for sounds, which lets a second pass: 25 pictures
  or more. The rule also added up the edits' lengths, which says nothing
  where one is played slower, shown twice or has no length.
- **Since**: the first version, the same day; it never landed. For
  sounds, the sum of the edits since D796.
- **Would have caught it first**: independent tests
  ([I](#checks-the-entries-call-for)) over videos that editors cut,
  judged by: every picture in the file is one a player shows, or the
  user is asked.
- **Regression test**: `pictures_cut_away_are_asked_about` and
  `lemma_at66_in_values`.
- **Fixed by**: this entry's commit.

### B1310. 2026-12-26, a video could still name its camera's maker

- **Found by**: the shell-reviewer (Claude Opus 5.6).
- **Where**: `kyubi-core::attachment::video`, `video_box_verdict`
  (AT-61), verified, with a rule that missed it.
- **What goes wrong**: a file's first box lists the versions of the
  format it follows, and cameras add a mark of their maker there. The
  box stayed as it was.
- **Since**: the first version, the same day; it never landed.
- **Would have caught it first**: independent tests
  ([I](#checks-the-entries-call-for)) over videos of many cameras,
  judged by: with the samples left out, two files of one format and
  shape hold the same bytes whichever camera wrote them.
- **Regression test**: `a_makers_brand_goes` and `lemma_at65_in_values`.
- **Fixed by**: this entry's commit.

### B1311. 2026-12-26, a sound nobody hears would be sent without a word

- **Found by**: the shell-reviewer (Claude Opus 5.6).
- **Where**: `kyubi-media::audio_parts::mp4`, shell, which asked the
  core only whether a track was the first of its kind.
- **What goes wrong**: a sound that its track says is switched off, or
  has no volume, was cleaned and sent like one that is heard. In a file
  of fragments, samples of a track the file does not list were sent
  unsaid too.
- **Since**: the first version, the same day; it never landed.
- **Would have caught it first**: the independent tests of B1309
  ([I](#checks-the-entries-call-for)), judged for sounds as well.
- **Regression test**: `a_track_that_is_switched_off_is_asked_about` and
  `a_track_of_places_in_fragments_is_asked_about`.
- **Fixed by**: this entry's commit.

### B1312. 2026-12-26, a video or picture with an unused colour number ended its process

- **Found by**: 25,500 damaged HEIC and AVIF files given to `c/still.c`
  under the address and undefined-behaviour sanitizers.
- **Where**: FFmpeg 9.1, `libswscale/cms.c`, `gamut_from_colorspace`,
  reached from `c/player.c` and `c/still.c`.
- **What goes wrong**: a file names its colours by a number. For the
  numbers 13 to 21, which stand for nothing, libswscale's own check
  finds no fault, and it then reads through a null pointer. An AV1 file
  hands them through. The confined process ends, so the file is not
  shown, and nothing else is reached.
- **Since**: the player's first version, the same day.
- **Would have caught it first**: arbitrary changes to small files of
  each format, given to both C files under the sanitizers, in CI
  ([F](#checks-the-entries-call-for)), judged by: every file is decoded
  or refused.
- **Regression test**: `a_colour_number_nobody_uses_is_ignored`, one
  over a picture and one over a video, which both fail without the
  repair.
- **Fixed by**: this entry's commit: such a number counts as none.

### B1313. 2026-12-26, a picture could be sent with what its file covers or cuts away

- **Found by**: the shell-reviewer's look at D856 before it landed, with
  small AVIF files it put together itself.
- **Where**: `crates/kyubi-player/c/still.c`, over FFmpeg 9.1's
  `libavformat/mov.c`.
- **What goes wrong**: FFmpeg says nothing of what it passes over. A
  main picture made by laying one over another left no main picture, and
  the first one there was got drawn, without what lay over it. A cut of
  a picture made of tiles was not made, nor one after a turn. A map of
  what can be seen through was dropped where it belonged to a tile or to
  two pictures. The clean copy that goes out would then show what the
  sender's own viewer doesn't.
- **Since**: the first version of the decoder, the same day; never on
  `master`.
- **Would have caught it first**: files put together at random from the
  same few pictures, tiles, cuts, turns, maps and overlays, decoded by
  kyubi and by a second implementation (`libheif`), judged by: the two
  pictures are the same, or kyubi refuses the file
  ([R](#checks-the-entries-call-for)).
- **Regression test**: `crates/kyubi-player/tests/it/items.rs` over what
  a file can say, and `a_picture_ffmpeg_would_show_otherwise_is_refused`
  through the real program, which fails without the repair.
- **Fixed by**: this entry's commit: the process reads what a file says,
  the core refuses what isn't all done (DC-14 to DC-18), and FFmpeg gets
  a new file with what was read. The first repair gave it the file
  itself. The audit then found four that it would still have read in
  another way, such as one with a second `pitm` outside `meta`.

### B1314. 2026-12-26, one account's pictures could hold up every account's files

- **Found by**: the shell-reviewer's look at D856 before it landed.
- **Where**: `prepare` and `own_picture` in
  `crates/kyubi-matrix/src/account/attachments.rs`.
- **What goes wrong**: both took the one turn that all accounts share
  for making a file ready and then waited for a decoding process, whose
  places the pictures an account receives can fill for a minute. A file
  that another account sends waited as long, so what one account gets
  could be seen in when another sends (D134).
- **Since**: the first version of D856, the same day; never on `master`.
- **Would have caught it first**: two accounts in two profiles, one of
  whose pictures keep their processes, under random actions of the other
  ([T](#checks-the-entries-call-for)), judged by: nothing the other one
  does takes longer than alone.
- **Regression test**: `each_account_makes_its_own_files_ready` in
  `crates/kyubi-matrix/src/account/pictures.rs`.
- **Fixed by**: this entry's commit: each account has a turn of its own,
  and the shared one is taken after the picture is decoded.

### B1129. 2026-12-26, a build of the app can fail over two copies of zlib

- **Found by**: a build of `kyubi` alone with its tests, in a cloud
  container, on the player laid over newer work; it never reached
  `master`.
- **Where**: `scripts/ffmpeg.py`, which builds the libraries that
  `kyubi-player` links.
- **What goes wrong**: FFmpeg's zlib is linked into the library of
  `kyubi-player`, which the app also takes. The check of received fonts
  (`fontsan`) brings a second zlib, in Rust, that exports the same
  names. Where the linker takes a part of each, it refuses 20 names as
  defined twice. Whether it does depends on the order of the libraries:
  CI's builds of the app passed.
- **Since**: the player met the themes' fonts, the same day.
- **Would have caught it first**: a look at the names that the static
  libraries of one program export, judged by: no name is there twice.
- **Regression test**: none of its own; `scripts/ffmpeg.py` stops where
  zlib has no line to rename its functions by.
- **Fixed by**: this entry's commit: every name of FFmpeg's zlib begins
  with `z_`.

### B1315. 2026-12-26, an answer in the search takes effect at the next start alone

- **Found by**: trying the finished feature in the running app, before
  it landed (D893).
- **Where**: `kyubi-ui`'s `workspace/search_history.rs`, unverified
  shell.
- **What goes wrong**: the answer to how far back to fetch was written
  to the profile's settings and the question left, but the accounts were
  not told to read their settings again. Nothing was fetched until Kyubi
  was started again or another setting was changed.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: The change's own tests
  ([E](#checks-the-entries-call-for)): one that gives the answer in the
  window and waits for a real account's first request. The tests of the
  window had an account that only noted what it was asked, those of the
  account changed the setting by themselves, and none joined the two.
- **Regression test**:
  `how_far_back_is_answered_once_by_the_keyboard_alone`: each account is
  told.
- **Fixed by**: this entry's commit: the write is followed by what
  follows every other write of a setting.

### B1316. 2026-12-26, a search offers to load older messages when it has them all

- **Found by**: trying the finished feature in the running app, before
  it landed (D893).
- **Where**: `kyubi-matrix`'s `account/search.rs`, unverified shell.
- **What goes wrong**: with all of a room in the index, its search said
  "Nothing is missing" and still had the button "Load older messages"
  below it. A press asked the homeserver for pages that were there.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: The change's own tests
  ([E](#checks-the-entries-call-for)): one that reads the whole answer
  of a search after all is fetched, not only its count and its line
  about what is missing.
- **Regression test**: `what_a_cut_sync_left_out_is_fetched` and
  `nothing_is_fetched_before_somebody_chose`: no more to load when all
  is there, and more to load when it is not.
- **Fixed by**: this entry's commit: a room that is there from its start
  has nothing older to load.

### B1322. 2026-12-27, a message is found by neither index while a page of old ones comes in

- **Found by**: the `shell-reviewer`, before the landing of D895; it
  never reached `master`.
- **Where**: `kyubi-matrix`'s account tasks, unverified shell.
- **What goes wrong**: a search looked through its own index, and only
  later asked it which of the keeper's messages it had itself. A message
  that came in between the two was not in the first answer and was left
  out of the second as known. Counts were off by it too.
- **Since**: the change itself, the same day.
- **Would have caught it first**: a search over and over while another
  task takes the same messages in, which must find all of them each
  time.
- **Regression test**:
  `what_came_after_the_look_and_what_nobody_else_is_shown`.
- **Fixed by**: this entry's commit: the own index is read in one state,
  and the core's `takes` is told what came in since.

### B1323. 2026-12-27, the text of a deleted edit is shown from the other account's index

- **Found by**: the `shell-reviewer`, before the landing of D895; it
  never reached `master`.
- **Where**: `kyubi-matrix`'s account tasks, unverified shell.
- **What goes wrong**: the searching account knew an edit to be deleted.
  The keeper's index, which had not heard of that, still had the message
  with the text of the edit, and the search showed it. Only edits that
  were still there were compared.
- **Since**: the change itself, the same day.
- **Would have caught it first**: a random mix of edits and deletions
  that two indexes hear of in different order, after which no search
  shows a text that its own account knows to be deleted.
- **Regression test**:
  `an_edit_deleted_since_is_not_found_in_the_other_index`.
- **Fixed by**: this entry's commit: the edits that the keeper has are
  looked up in the own index too.

### B1324. 2026-12-27, an encrypted edit of an open message is shown to an account without its key

- **Found by**: the `shell-reviewer`, before the landing of D895; it
  never reached `master`.
- **Where**: `kyubi-matrix`'s account tasks, unverified shell.
- **What goes wrong**: only the message itself was asked whether it was
  encrypted. Where a member had sent an encrypted edit in a room that is
  not encrypted, the keeper's index had its text, and another account of
  the profile was shown it, though it may have no key for it.
- **Since**: the change itself, the same day.
- **Would have caught it first**: for every way in which a text gets
  into the index, a check whether it could be read without a key,
  compared with what another account is shown.
- **Regression test**:
  `what_came_after_the_look_and_what_nobody_else_is_shown`.
- **Fixed by**: this entry's commit: a message with an encrypted edit by
  its sender, or one that came in no line, is withheld.

### B1335. 2026-12-27, an account whose fetching was cancelled goes on keeping rooms for others

- **Found by**: the `shell-reviewer`, before the landing of D895; it
  never reached `master`.
- **Where**: `kyubi-matrix`'s account tasks, unverified shell.
- **What goes wrong**: the board was told the setting, not that a cancel
  holds. Where the setting could not be written after a cancel, or was
  not yet, the other accounts left the room to one that fetched nothing
  any more.
- **Since**: the change itself, the same day.
- **Would have caught it first**: a table of everything that ends or
  holds up the fetching of one account, tried with a second account in
  the same room.
- **Regression test**: `a_cancelled_account_keeps_nothing_for_others`.
- **Fixed by**: this entry's commit: while a cancel holds, the account
  says that it wants nothing old.

### B1336. 2026-12-27, rooms whose keeper was unknown are all asked for at once

- **Found by**: the `shell-reviewer`, before the landing of D895; it
  never reached `master`.
- **Where**: `kyubi-matrix`'s account tasks, unverified shell.
- **What goes wrong**: an account that takes a room over waits for a
  random moment, so that no homeserver sees that another one stopped
  (D134). A room whose keeper had not said anything within ten minutes
  was taken over without that.
- **Since**: the change itself, the same day.
- **Would have caught it first**: a run in which one account starts
  eleven minutes late, with a check of when the others begin.
- **Regression test**:
  `a_room_that_was_waited_for_is_taken_over_like_any_other`.
- **Fixed by**: this entry's commit: every room that is not the
  account's own counts as left to another.

### B1337. 2026-12-27, a search says that nothing is missing though the keeper's sync was cut off

- **Found by**: the `shell-reviewer`, before the landing of D895; it
  never reached `master`.
- **Where**: `kyubi-matrix`'s account tasks, unverified shell.
- **What goes wrong**: the task that fetches also followed the room
  list, and noted up to when it had heard of every room. While it waited
  for a page, two minutes at most, it saw neither an interruption nor
  when an answer came. An answer that came long before counted as heard
  now, and two answers after an interruption as going on. The moment of
  a sync was also that of its writing, not of its receipt, and no time
  was taken off for the way. And what the own index lacked was not
  looked at in the same state as its messages.
- **Since**: the change itself, the same day.
- **Would have caught it first**: a pretended homeserver that sends a
  message at a random moment around an interruption, and a check that no
  search claims to be whole without it.
- **Regression test**: `an_interruption_of_the_room_list_is_not_missed`;
  the core's `heard_until` is proved.
- **Fixed by**: this entry's commit: the list has a task of its own,
  moments are those of the receipt, and `heard_until` takes a minute
  off.

### B1338. 2026-12-27, an index of the layout before is kept, though it may be of a closed room

- **Found by**: the `shell-reviewer`, before the landing of D895; it
  never reached `master`.
- **Where**: `kyubi-matrix`'s account tasks, unverified shell.
- **What goes wrong**: an index that was made before it noted whether a
  room was ever closed was changed over and taken as if none had been.
  Its messages from a time when the history was closed would have been
  shown to the other accounts. No such index is on any computer, as that
  layout never landed.
- **Since**: the change itself, the same day.
- **Would have caught it first**: for each change of layout, a check
  that what the old one could not know is taken for unknown.
- **Regression test**: none: the change over is gone.
- **Fixed by**: this entry's commit: an index of another layout gives
  way to an empty one.

### B1339. 2026-12-27, another account's index is asked for a room that was just closed or left

- **Found by**: the `shell-reviewer`, before the landing of D895; it
  never reached `master`.
- **Where**: `kyubi-matrix`'s account tasks, unverified shell.
- **What goes wrong**: the search went by the board alone, which an
  account changes only once a request under way is answered. For up to
  two minutes a search still showed the keeper's messages of a room that
  the account had left, or that was encrypted or closed since.
- **Since**: the change itself, the same day.
- **Would have caught it first**: a search right after each event that
  ends the sharing, while the homeserver holds back an answer.
- **Regression test**: `a_room_that_is_closed_later_is_no_longer_shared`
  covers the closing.
- **Fixed by**: this entry's commit: the search looks at the room as its
  own client knows it at that moment.

### B1340. 2026-12-27, an account that can't read whom it ignores, or its index, is relied on

- **Found by**: the `shell-reviewer`, before the landing of D895; it
  never reached `master`.
- **Where**: `kyubi-matrix`'s account tasks, unverified shell.
- **What goes wrong**: where the list of ignored people could not be
  read, the board was told that nobody is ignored, so accounts could
  leave a room to one whose homeserver leaves somebody out. And one
  whose index could not be read any more went on being named as keeper.
- **Since**: the change itself, the same day.
- **Would have caught it first**: a failure in place of each answer that
  an account gives the others something from.
- **Regression test**: `an_account_that_is_gone_leaves_nothing` for the
  index; none for the list.
- **Fixed by**: this entry's commit: the account says nothing until it
  could read the list, and takes back what it said when the index fails.

### B1342. 2026-12-27, what was missing before "only what arrives" was chosen is fetched

- **Found by**: a test of the change itself, twelve at a time on a busy
  machine; it never reached `master`.
- **Where**: `kyubi-matrix`'s `message_index/lines.rs`, unverified
  shell.
- **What goes wrong**: the settings of a room that is new are read
  before its first sync is written to the index. That more than what
  arrives was wanted, or that nothing was chosen yet, was then noted of
  no room. When the user chose *only what arrives* later, the room
  counted as one whose setting was never read, and what syncs had left
  out since it was followed was fetched from the homeserver.
- **Since**: the change itself, 2026-12-26.
- **Would have caught it first**: the settings read and the first sync
  taken in in either order.
- **Regression test**:
  `a_choice_read_before_the_room_is_followed_counts`.
- **Fixed by**: this entry's commit: the choice is noted of a room that
  the index does not have yet too.

### B1317. 2026-12-27, a clock that is years ahead has the whole index deleted

- **Found by**: the `shell-reviewer`, before the landing of D894; it
  never reached `master`.
- **Where**: `kyubi-matrix`'s `account/history.rs`, unverified shell.
- **What goes wrong**: messages are deleted by their age once the
  account is connected, since with a clock that is far off no
  certificate is valid. But matrix-sdk calls its sync running as soon as
  it starts, before the first request. So a wrong clock had everything
  deleted while the connection was still failing, and so had one that
  jumped ahead during a connection.
- **Since**: the change itself, the same day.
- **Would have caught it first**: a run of the whole account against a
  homeserver that never answers, with a check that nothing the index
  holds changes.
- **Regression test**:
  `nothing_is_deleted_before_the_homeserver_answered`; for the jump,
  HL-10 is proved.
- **Fixed by**: this entry's commit: the core's `clock_holds` goes by
  the first answer on the connection and by a clock that nobody sets.

### B1321. 2026-12-27, a clock that was set right goes on being years ahead for the deletion

- **Found by**: the `verus-auditor`, reading what the caller of HL-10
  supplies, before the landing of D894; it never reached `master`.
- **Where**: `kyubi-matrix`'s `account/history.rs`, unverified shell.
- **What goes wrong**: the task's clock never said less than at the
  task's start. A computer that starts two years ahead and gets its
  clock from the network then has a valid certificate by the right time,
  and everything deleted by the wrong one. An answer after a mere error
  also vouched for the clock, though it can come over the connection of
  before, whose certificate was checked by another clock.
- **Since**: the clock, the fetching (D893), where it only made waits
  longer; the harm came with the deletion, the same day.
- **Would have caught it first**: a run of the whole account with a
  clock that a test sets, back and ahead, at random moments.
- **Regression test**: `a_clock_that_is_set_right_is_right` and
  `after_a_wake_nothing_is_deleted_before_a_new_answer`.
- **Fixed by**: this entry's commit: the clock follows the computer's
  back, and the core's `vouching` says which answer counts.

### B1318. 2026-12-27, a settings file with a slip in it has messages deleted by a broader setting

- **Found by**: the `shell-reviewer`, before the landing of D894; it
  never reached `master`.
- **Where**: `kyubi-settings`' store, unverified shell, and
  `kyubi-matrix`'s `account/history.rs`.
- **What goes wrong**: where a file cannot be read at the start, the
  broader layers or the default answer for settings without a safety
  order (D147). So an account that keeps its messages for ever, under a
  profile that deletes after 30 days, lost them to one typing slip, and
  a limit of 50 GB became the default of 1 GB. They would not come back
  with the file.
- **Since**: the change itself for the deletion by age and for space;
  since the fetching of old messages (D893), which had not landed
  either, for a room that is `off` in a broader layer.
- **Would have caught it first**: the table of what stands in for a lost
  value, tried for every setting by which something is deleted.
- **Regression test**:
  `nothing_answers_for_a_lost_setting_that_deletes`.
- **Fixed by**: this entry's commit: for these three settings the store
  gives no answer then, and without one nothing is deleted.

### B1319. 2026-12-27, a deletion for space that is cut short deletes far more at the next look

- **Found by**: the `shell-reviewer`, before the landing of D894; it
  never reached `master`.
- **Where**: `kyubi-matrix`'s `account/history.rs`, unverified shell.
- **What goes wrong**: how many messages may stay is their number times
  the wanted size over the file's size. After a deletion whose space was
  not given back yet, the number is the new one and the size the old. A
  quit in between, or any setting changed, had the same share deleted
  again each time: 73 % of 73 %, and so on.
- **Since**: the change itself, the same day.
- **Would have caught it first**: a run that stops the account at a
  random moment of a deletion, again and again, and compares what is
  left with what an undisturbed one leaves.
- **Regression test**: `no_more_goes_than_the_space_takes`.
- **Fixed by**: this entry's commit: what is due is deleted and given
  back before a size is read.

### B1320. 2026-12-27, a message deleted by its sender during a merge stays in the word index

- **Found by**: the `shell-reviewer`, before the landing of D894; it
  never reached `master`.
- **Where**: `kyubi-matrix`'s `account/message_index/limits.rs`,
  unverified shell.
- **What goes wrong**: while many messages were deleted, the word index
  only noted deletions and did not overwrite them, until its merge ended
  some seconds later. What a sender deleted in those seconds was only
  noted too, in a part that this merge does not touch, so its three
  letter runs stayed in the encrypted file until a later merge.
- **Since**: the change itself, the same day.
- **Would have caught it first**: a random mix of deletions of every
  kind between the parts of the merge, after which no page has a letter
  that only deleted messages had.
- **Regression test**:
  `what_others_delete_during_the_merge_is_overwritten`.
- **Fixed by**: this entry's commit: the index only notes within the
  transaction that deletes many, and overwrites again after it.

### B1140. 2026-12-26, a name typed after a removal was asked for can be wiped by it

- **Found by**: the `shell-reviewer`, before the landing of D545; it
  never reached `master`.
- **Where**: `kyubi-matrix`'s `account::actor`, unverified shell.
- **What goes wrong**: renames and removals each ran as a task that took
  a lock when it began. Of two tasks begun one after the other tokio
  often runs the second first, so a rename could overtake the removal
  asked for before it, whose empty name then replaced the new one.
- **Since**: the first version of the removal, the same day.
- **Would have caught it first**: a random run of commands on an actor
  with several threads, sent without waiting, whose requests must come
  in the order of the commands.
- **Regression test**: `a_name_typed_after_a_removal_stays`, which fails
  in its first round without the fix.
- **Fixed by**: this entry's commit: each command gets its turn where
  the actor takes it (`device::Turns`).

### B1150. 2026-12-26, a button's sign puts a user ID into a label

- **Found by**: the shell-reviewer's review of the buttons of bots
  (D90), by reading the code.
- **Where**: `kyubi-ui`'s `workspace/buttons.rs`, unverified shell.
- **What goes wrong**: the "emoji" of a button may be any short text. It
  went into the accessibility tree as written, a user ID included.
- **Since**: the first version of D921, before it landed.
- **Would have caught it first**: planted data
  ([L](#checks-the-entries-call-for)): identifiers in every text a bot
  or a person writes, judged by "no label holds one". It exists, without
  the texts of buttons.
- **Regression test**: `view_tests::bot_buttons`, the test of what is
  said of the buttons.
- **Fixed by**: this entry's commit, before landing.

### B1151. 2026-12-26, a button stays off after its command was refused

- **Found by**: the shell-reviewer's review of the buttons of bots
  (D90), by reading the code.
- **Where**: `kyubi-matrix::account::buttons`, `waits`, unverified
  shell.
- **What goes wrong**: the end of a send is read from the SDK's channel,
  which drops the oldest of many updates. If the refusal was among
  those, the button waited for ever and the refused command held back
  the room's sends.
- **Since**: the first version of D921, before it landed.
- **Would have caught it first**: a faulty network
  ([N](#checks-the-entries-call-for)) under many sends, judged by "every
  message sent meanwhile goes out once or is named". It does not exist.
- **Regression test**: `buttons`' unit test
  `a_refusal_that_was_missed_is_found`.
- **Fixed by**: this entry's commit, before landing.

### B1152. 2026-12-26, a question taller than a thread's panel hides its answers

- **Found by**: the shell-reviewer's review of the buttons of bots
  (D90), by reading the code.
- **Where**: `kyubi-ui`'s `workspace/threads_view.rs`, unverified shell.
- **What goes wrong**: the question about a link or a long text to copy,
  and the form, stood in the thread's panel at their whole height. The
  buttons under them were out of the panel, and so was the composer. The
  timeline's panel scrolls them.
- **Since**: the first version of D921, before it landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) in windows of random sizes, judged
  by: what can be pressed can be scrolled to. That rule does not exist.
- **Regression test**:
  `view_tests::bot_buttons::a_long_text_leaves_its_answers_in_reach`.
- **Fixed by**: this entry's commit, before landing.

### B1153. 2026-12-26, what was typed in a button's form is lost

- **Found by**: the shell-reviewer's review of the buttons of bots
  (D90), by reading the code.
- **Where**: `kyubi-ui`'s `workspace/button_form.rs`, unverified shell.
- **What goes wrong**: the form closed when its command was handed over,
  so a refusal, or a question that was answered with no, lost the
  values. A timeline that was built anew gave its rows other keys, and
  an open form or a press under way no longer found its message.
- **Since**: the first version of D921, before it landed.
- **Would have caught it first**: interleavings
  ([C](#checks-the-entries-call-for)) of an open form with refusals and
  rebuilt timelines, judged by: what is typed is sent, or still there.
  They do not exist.
- **Regression test**:
  `view_tests::bot_buttons::a_form_that_is_not_sent_keeps_its_values`
  and `a_form_and_a_press_follow_their_message`.
- **Fixed by**: this entry's commit, before landing.

### B1154. 2026-12-26, the debug form of a press holds an event ID

- **Found by**: the shell-reviewer's review of the buttons of bots
  (D90), by reading the code.
- **Where**: `kyubi-matrix::account::buttons`, unverified shell.
- **What goes wrong**: `Pressed` and what waits for its end derived
  `Debug`, which prints the message's event ID and the bot's words.
  Nothing logged them; a later log line or a failed `expect` would have.
- **Since**: the first version of D921, before it landed.
- **Would have caught it first**: planted data
  ([L](#checks-the-entries-call-for)), with the debug form of every type
  that a command carries among the outputs. It does not exist.
- **Regression test**: `buttons`' unit test
  `what_a_bot_wrote_is_shown_and_not_logged`.
- **Fixed by**: this entry's commit, before landing.

### B1155. 2026-12-26, a large encrypted picture on a button loads unasked

- **Found by**: the shell-reviewer's review of the pictures on buttons
  (D90), by reading the code.
- **Where**: `kyubi-matrix::account::buttons`, `pictures`, unverified
  shell.
- **What goes wrong**: an encrypted picture is fetched whole. The size
  that the event states was not read, so the limits for encrypted images
  (a click from 8 MiB, never over 64 MiB) held only once the file was
  there.
- **Since**: the first version of D923, before it landed.
- **Would have caught it first**: planted data
  ([L](#checks-the-entries-call-for)): every kind of media a row can
  name, with a stated size over each limit, judged by "nothing is asked
  of the server". It exists for images alone.
- **Regression test**: `buttons`' unit test
  `a_picture_is_what_the_button_says` and
  `previews::a_small_encrypted_picture_is_its_file`.
- **Fixed by**: this entry's commit, before landing.

### B1156. 2026-12-26, a plain picture stands in for an encrypted one

- **Found by**: the shell-reviewer's review of the pictures on buttons
  (D90), by reading the code.
- **Where**: `kyubi-matrix::account::buttons`, `pictures`, and
  `account::rows`, unverified shell.
- **What goes wrong**: a row keeps one source for each address. Where a
  custom emoji or another button named an encrypted picture's address as
  a plain one and came first, the plain one was kept: the encrypted
  picture did not show, and the homeserver could have shown another.
- **Since**: the first version of D923, before it landed.
- **Would have caught it first**: a property test of a row's pictures
  over random lists that share addresses, judged by: what an event calls
  encrypted is never drawn from a plain source. It does not exist.
- **Regression test**: `buttons`' unit test
  `a_picture_is_what_the_button_says`.
- **Fixed by**: this entry's commit, before landing.

### B1157. 2026-12-26, a new picture on a button stops its open form

- **Found by**: the shell-reviewer's review of the pictures on buttons
  (D90), by reading the code.
- **Where**: `kyubi-matrix::account::buttons` and `kyubi-ui`'s
  `workspace/button_form.rs`, unverified shell.
- **What goes wrong**: a press is refused when the bot changed the
  button since it was drawn. The comparison included the address of the
  picture, so an edit that nobody can see refused what was filled in.
- **Since**: the first version of D923, before it landed.
- **Would have caught it first**: interleavings
  ([C](#checks-the-entries-call-for)) of an open form with edits of its
  message, judged by: a form is refused only if what it shows changed.
  They do not exist.
- **Regression test**: `buttons`' unit test
  `a_picture_is_what_the_button_says`.
- **Fixed by**: this entry's commit, before landing.

### B1160. 2026-12-26, a member's box took no click

- **Found by**: the owner, using the app.
- **Where**: `kyubi-ui`'s `workspace/members.rs`, unverified shell.
- **What goes wrong**: once a member was marked, every row showed a box,
  drawn as the boxes elsewhere that are clicked. A click on one selected
  the row and ticked nothing; only `secondary` or `shift` and a click
  did, and nothing on the screen said so.
- **Since**: the marks of the member list (D473).
- **Would have caught it first**: the accessibility contract
  ([Y](#checks-the-entries-call-for)), had the box been drawn with a
  role: what can be pressed has a click. It was a picture without one,
  which no check can tell from a mark.
- **Regression test**: `boxes_are_clicked`.
- **Fixed by**: this entry's commit: the box is a button that ticks its
  row (D1010).

### B1161. 2026-12-26, unpinning several messages unpinned another one

- **Found by**: the shell review (D90) of the acts on several messages
  (D1011), before they landed.
- **Where**: `kyubi-ui`'s `workspace/message_ticks.rs`, unverified
  shell.
- **What goes wrong**: an entry of the pinned list was selected, then
  messages were ticked with their boxes. Unpin took the entry and left
  the ticked messages pinned.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)): an act takes what the panel says
  is selected or ticked, whatever was selected before.
- **Regression test**: `ticks_take_over_from_the_pinned_list`.
- **Fixed by**: this entry's commit: a tick leaves the pinned list's
  entry, as a click on a message does.

### B1162. 2026-12-26, reports went out after reporting was switched off

- **Found by**: the shell review (D90) of the acts on several messages
  (D1011), before they landed.
- **Where**: `kyubi-ui`'s `workspace/message_tasks.rs`, unverified
  shell.
- **What goes wrong**: the reports of several messages that were paused
  went on, and those that were left were sent by "Try again", though the
  user had switched reporting off meanwhile (D650).
- **Since**: the change itself; it never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with a feature switched off
  between any two steps, judged by D650: no command of a feature that is
  off reaches an account.
- **Regression test**: `no_report_goes_out_once_reporting_is_off`.
- **Fixed by**: this entry's commit: switching it off cancels them, and
  trying again is refused.

### B1163. 2026-12-26, a screen reader was told a sender's ID

- **Found by**: the shell review (D90) of the acts on several messages
  (D1011), before they landed.
- **Where**: `kyubi-ui`'s `workspace/message_tasks.rs`, unverified
  shell.
- **What goes wrong**: a step of a background task about a message of
  somebody without a name was labelled with their user ID.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: the accessibility contract
  ([Y](#checks-the-entries-call-for)), over a task about somebody
  without a name: no label holds an identifier. No view test drew one.
- **Regression test**: `a_step_tells_a_screen_reader_no_id`.
- **Fixed by**: this entry's commit: the label says "Someone without a
  name", and the ID is drawn beside it.

### B1164. 2026-12-26, the question about pooled messages named one of several accounts

- **Found by**: the shell review (D90) of the acts on several messages
  (D1011), before they landed.
- **Where**: `kyubi-ui`'s `workspace/row_actions.rs`, unverified shell.
- **What goes wrong**: with ticked messages that two other accounts'
  keys had decrypted, the question that warns of linking the accounts
  (D46) named the first alone, and the answer counted for both.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) over rows of several decrypting
  accounts: every account a confirmation counts for is in the question
  that was drawn.
- **Regression test**: `the_question_names_every_account`.
- **Fixed by**: this entry's commit: it names them all, and offers to
  open the room as another account only where there is one.

### B1165. 2026-12-26, trying again could lose a background task

- **Found by**: the shell review (D90) of the acts on several messages
  (D1011), before they landed.
- **Where**: `kyubi-ui`'s `workspace/message_tasks.rs`, unverified
  shell.
- **What goes wrong**: the task left the list before the account had
  taken the rest. Where the room asks which account sends, the rest was
  refused, no question was shown, and the task was gone. Messages that
  were not loaded any more were left out without a word.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with an account that refuses any
  command: a task that is offered to be tried again is listed until its
  rest is.
- **Regression test**: `trying_again_asks_and_loses_nothing`.
- **Fixed by**: this entry's commit: it comes back unless its rest
  begins, the room's panel asks, and messages that are not there stay in
  it as not done.

### B1166. 2026-12-26, files could be listed for an account that had left

- **Found by**: the shell review (D90) of the acts on several messages
  (D1011), before they landed.
- **Where**: `kyubi-ui`'s `workspace/message_tasks.rs`, unverified
  shell.
- **What goes wrong**: an account was removed, or moved to another
  profile, while the dialog that asks for a folder was open. The files'
  names were then listed as a task in the window it had left.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with an account removed between
  any two steps, a dialog of the OS among them: no state names an
  account that is not there.
- **Regression test**: none: the walk's own rule, and the test
  platform's dialog is answered in one step.
- **Fixed by**: this entry's commit: whether the account is still there
  is asked again after each wait.

### B1167. 2026-12-26, a timeline built again kept messages from being deleted

- **Found by**: reading how the question about the selected messages
  (D1011) names them, before it landed.
- **Where**: `kyubi-matrix`'s `account/deleting.rs` and `kyubi-ui`'s
  `workspace/deleting.rs` and `tasks.rs`, unverified shell.
- **What goes wrong**: a message was named by its row's key until its
  request went out. After a gap in the sync the timeline is built again
  and its rows get new keys, so the messages that were still to go were
  "not here any more", in the question, while the others were being
  deleted, and when the rest was tried again.
- **Since**: the change itself; it never landed. `/delete` names events,
  so it was never affected.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with a timeline built again
  between any two steps: what a question asks about and what is then
  asked of the account are the same messages.
- **Regression test**: `a_timeline_built_again_changes_no_message` in
  `kyubi-ui`, and `a_row_takes_its_edits_along` in `kyubi-matrix`,
  during whose run the timeline is built again.
- **Fixed by**: this entry's commit: the account looks its events up
  once, as the run begins, also by the key a row had before, and the
  question and the task follow the rows.

### B1169. 2026-12-26, a message that another account's keys decrypted late was deleted without saying so

- **Found by**: the shell review (D90) of deleting the selected messages
  (D1011), before it landed.
- **Where**: `kyubi-ui`'s `workspace/deleting.rs`, unverified shell.
- **What goes wrong**: whether another account's keys decrypted a
  message was looked at once, as the question opened. One that they
  decrypted while it was open was not named in it, and yet deleted: the
  room can then tell that this account read what it had no key for
  (KS-24).
- **Since**: the change itself; it never landed. `/delete` picks by
  sender and time, not by what the account has read.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with rows that change between any
  two steps: what a question says of a message is what its row says as
  it is answered.
- **Regression test**: `keys_that_come_later_are_named_too`. The
  account's own look at its rows as the run begins has none, since a
  message from the pool needs two accounts with encryption.
- **Fixed by**: this entry's commit: the question reads the rows as they
  are, and the account looks once more as the run begins and asks again
  about what the user was not told.

### B1180. 2026-12-26, two settings of the timeline do nothing

- **Found by**: the owner using the app.
- **Where**: `kyubi-ui`'s timeline, unverified shell.
- **What goes wrong**: `timeline.show_membership_events` and
  `timeline.event_visibility` stand in the settings with titles and
  descriptions, and nothing reads them: the timeline draws no change of
  the room whatever they say.
- **Since**: the first settings groups (M3); the timeline skipped those
  rows from its first form.
- **Would have caught it first**: A list of every registered setting,
  checked against the places that read one
  ([J](#checks-the-entries-call-for)); not built.
- **Regression test**: `kyubi-ui`'s `the_settings_do_what_they_say`.
- **Fixed by**: this entry's commit
  ([D1030](architecture.md#decision-records)).

### B1181. 2026-12-26, a press in a tall setting moves it from under the pointer

- **Found by**: a view test of the list of choices (D1032), written with
  it.
- **Where**: `kyubi-ui`'s `settings_editor/render.rs`, unverified shell.
- **What goes wrong**: a press on something in a setting selects it, and
  the list then scrolls the setting whole into view. One taller than the
  view was scrolled to its start or its end instead, so the entry just
  pressed was gone.
- **Since**: the rebuilt editor (D150); no setting was that tall before
  D1032's list, which never landed with it.
- **Would have caught it first**: The workspace walk
  ([W](#checks-the-entries-call-for)) with the rule that what was
  pressed is drawn where it was after the press, unless the press opened
  something else; the walk has no such rule.
- **Regression test**: `a_maps_entries_are_pressed_or_typed`.
- **Fixed by**: this entry's commit: a setting that cannot be shown
  whole and fills most of the view stays where it is.

### B1182. 2026-12-26, two deeds of a run of changes are told without a break

- **Found by**: a unit test written with the run's line (D1030).
- **Where**: `kyubi-ui`'s `workspace/change_words.rs`, unverified shell.
- **What goes wrong**: after a deed of more people than the line names,
  the next followed at once: "2 others joinedCem left".
- **Since**: the change itself; it never landed.
- **Would have caught it first**: The change's own tests
  ([E](#checks-the-entries-call-for)), which did.
- **Regression test**: `a_run_is_told_in_one_line`.
- **Fixed by**: this entry's commit.

### B1183. 2026-12-26, the choice that applies is not marked in the setting at hand

- **Found by**: looking at the list of choices (D1032) in the running
  app.
- **Where**: `kyubi-ui`'s `settings_editor/render.rs`, unverified shell.
- **What goes wrong**: a value nobody set was marked with the
  selection's background, which the selected setting has too, so its
  mark could not be seen exactly where it is changed.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: The accessibility contract
  ([Y](#checks-the-entries-call-for)) with the rule that an element said
  to be chosen is drawn differently from its unchosen neighbours by more
  than its text's shade; the contract reads no colours.
- **Regression test**: none; the outline is a colour and nothing reads
  it.
- **Fixed by**: this entry's commit: the mark is an outline.

### B1184. 2026-12-26, a message after a change of the room has no sender

- **Found by**: looking at a room with changes in the running app.
- **Where**: `kyubi-ui`'s `workspace/runs.rs`, unverified shell.
- **What goes wrong**: a message of the person who had just changed the
  room was drawn as the next of their messages, without name and
  picture, though the row above it was the change's line.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: The change's own tests
  ([E](#checks-the-entries-call-for)), with a message after a change.
- **Regression test**: `a_change_of_the_room_parts_a_person_s_messages`.
- **Fixed by**: this entry's commit.

### B1185. 2026-12-26, a message whose deletion failed vanishes

- **Found by**: reading how matrix-sdk-ui 0.20.1 shows a deletion that
  is under way, for the lines of deleted messages (D1033).
- **Where**: `kyubi-matrix`'s `account/rows.rs`, unverified shell.
- **What goes wrong**: the SDK empties the message as soon as its
  deletion is asked for and leaves it so when the homeserver refuses it.
  Kyubi drew nothing for it, though everybody else still saw the
  message; only the bar over the composer said that it was not deleted
  (D251).
- **Since**: deleting messages (D251).
- **Would have caught it first**: a faulty network
  ([N](#checks-the-entries-call-for)) that refuses requests for good,
  judged by "a request refused is named where what it was about stands".
- **Regression test**: `a_deletion_that_failed_keeps_its_line`.
- **Fixed by**: this entry's commit.

### B1186. 2026-12-26, a room's choice for deleted messages has no effect

- **Found by**: merging with work on the same list of settings.
- **Where**: `kyubi-ui`'s `features.rs`, unverified shell.
- **What goes wrong**: a room's own values are read by the account's
  actor, for the settings a list names. `timeline.show_deleted_messages`
  was not in it, so a value set for one room or space changed nothing
  there and the account's held. The view tests hand the workspace the
  room's values themselves and passed.
- **Since**: the setting itself (D1033); it never landed.
- **Would have caught it first**: read scopes
  ([J](#checks-the-entries-call-for)). In a development build and in
  tests the workspace now stops when a room's answer holds a setting
  that no watch asks for.
- **Regression test**: `a_rooms_own_flag_value_takes_effect`, over the
  list.
- **Fixed by**: this entry's commit.

### B1190. 2026-12-26, a wheel set to scroll by the screen goes to the end

- **Found by**: reading GPUI's source for smooth scrolling (D1040); not
  tried on Windows.
- **Where**: `gpui_platform_windows` 0.3.0, `system_settings.rs` and
  `events.rs`.
- **What goes wrong**: Windows says "one screen at a time" with the
  largest number there is in place of a number of lines, and GPUI takes
  it for one, so a notch scrolls to the end of the list.
- **Since**: always.
- **Would have caught it first**: The automated walk on Windows, with
  each value of the system's wheel setting: a notch moves a list by a
  screen at most. ([P](#checks-the-entries-call-for)).
- **Regression test**: none yet.
- **Fixed by**: open: an item of TODO.md ("Smooth scrolling, what is
  left").

### B1200. 2026-12-26, dragging an answer of a poll takes the keys from its field

- **Found by**: a new view test of the poll dialog (D1050), before it
  landed.
- **Where**: `kyubi-ui`'s `workspace/poll_dialog.rs`, unverified shell.
- **What goes wrong**: a press on the handle gave the keys to the panel,
  so what was typed after the drag went nowhere, and the key that sends
  the poll did nothing.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: a view test that presses everything a
  dialog draws and holds that the keys stay in its field
  ([E](#checks-the-entries-call-for)).
- **Regression test**: `an_answer_is_dragged_to_another_place`.
- **Fixed by**: this entry's commit: the handle keeps the keys where
  they are, as the dialog's buttons do.

### B1201. 2026-12-26, the answers of a new poll have fields as wide as nothing

- **Found by**: using the new poll dialog (D1050) in the running app,
  before it landed.
- **Where**: `kyubi-ui`'s `workspace/poll_dialog.rs`, unverified shell.
- **What goes wrong**: an answer's field was as wide as its mark, so
  nothing written in it could be read; the tests, which read the text
  and not the picture, passed.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: a view test that holds a least width
  for every field a dialog draws ([E](#checks-the-entries-call-for)).
- **Regression test**: `a_poll_is_written_with_the_mouse_alone`.
- **Fixed by**: this entry's commit: a field takes the width there is.

### B1202. 2026-12-26, a press beside a poll dialog's buttons gives the keys to the messages

- **Found by**: using the new poll dialog (D1050) in the running app,
  before it landed.
- **Where**: `kyubi-ui`'s `workspace/poll_dialog.rs`, unverified shell.
- **What goes wrong**: a press on the dialog's own ground, or on a
  button that is faint because it would do nothing, reached the message
  list behind it, and what was typed next ran as its keys.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: a view test that presses every point
  of a dialog and holds that the keys stay in it
  ([E](#checks-the-entries-call-for)).
- **Regression test**: `a_poll_is_written_with_the_mouse_alone`.
- **Fixed by**: this entry's commit: the dialog keeps the keys in its
  field, or gives them back to it.

### B1203. 2026-12-26, a long poll hides its Send button in a low window

- **Found by**: using the new poll dialog (D1050) in the running app,
  before it landed.
- **Where**: `kyubi-ui`'s `workspace/poll_dialog.rs`, unverified shell.
- **What goes wrong**: a poll of seven answers or more was taller than a
  panel about 500 px high, and the button that sends it was out of sight
  until one scrolled.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: a view test that draws every dialog,
  filled, in the smallest window ([E](#checks-the-entries-call-for)).
- **Regression test**: `a_poll_takes_twenty_answers`.
- **Fixed by**: this entry's commit: the list of answers gives way
  first.

### B1204. 2026-12-26, a poll that takes several answers looks as if it took one

- **Found by**: voting in the running app on a poll written with the new
  dialog (D1050).
- **Where**: `kyubi-ui`'s `widgets.rs` and `kyubi-feature-polls`,
  unverified shell.
- **What goes wrong**: every answer in the room had the round mark of a
  single choice, so nobody could see that they may choose more than one.
- **Since**: polls came.
- **Would have caught it first**: a test that draws a poll of each kind
  and holds that a person can tell them apart
  ([E](#checks-the-entries-call-for)).
- **Regression test**:
  `the_view_says_whether_a_vote_may_name_several_answers`.
- **Fixed by**: this entry's commit: the marks are boxes where a vote
  may name several answers.

### B1205. 2026-12-29, `network_map::OpenSelectedAs` and double-click bypass `open_room_decision` and active account filter

- **Found by**: the `shell-reviewer` (D90, D195; Gemini 4 Hydrogen,
  xhigh) before the network map (D1070) landed.
- **Where**: `kyubi-ui`'s `workspace/network_map.rs`, `view.rs` and
  `paint.rs`, unverified shell.
- **What goes wrong**: `open_selected_network_room_as` opened a room
  directly from `room_meta.keys` without validating the target account
  against `kyubi_core::network_map::open_room_decision` or the active
  `account_filter`, and double-clicking another room while
  `choosing_account` was open left `choosing_account` stale so the
  previous room opened instead.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: a workspace walk over Network Map
  actions and pointer events judging that every room-open honours
  `open_room_decision` and state tied to a selection resets on selection
  change ([W](#checks-the-entries-call-for)).
- **Regression test**:
  `open_selected_as_respects_account_filter_and_d11`.
- **Fixed by**: this entry's commit: `open_selected_network_room_as`
  checks `open_room_decision` and `!removed`, muted non-filtered
  `Seen by` badges cannot open under a filter, and double-click clears
  `choosing_account`.

### B1206. 2026-12-29, hidden or capped third-party message pulses animate from own Account chip

- **Found by**: the `shell-reviewer` (D90, D195; Gemini 4 Hydrogen,
  xhigh) before the network map (D1070) landed.
- **Where**: `kyubi-ui`'s `workspace/network_map.rs`, unverified shell.
- **What goes wrong**: when a sender had no emitted `Person` node (for
  example with `show_people = false` or capped), `receive_network_pulse`
  fell back to `.unwrap_or(account_index)` and emitted a comet from the
  user's own `Account` chip.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: the change's own view test delivering
  a `NetworkPulse` with `show_people = false`
  ([E](#checks-the-entries-call-for)).
- **Regression test**:
  `pulses_do_not_misattribute_hidden_third_party_senders`.
- **Fixed by**: this entry's commit: removed `.unwrap_or(account_index)`
  so `Account` pulses match only when `snap.own_user_id == sender`.

### B1207. 2026-12-29, live network pulses fire on initial/reconnect sync over an unbounded channel

- **Found by**: the `shell-reviewer` (D90, D195; Gemini 4 Hydrogen,
  xhigh) before the network map (D1070) landed.
- **Where**: `kyubi-matrix`'s `account/actor.rs`, unverified shell.
- **What goes wrong**: the sync event handler sent `NetworkPulse`
  directly into the unbounded `AccountEvent` channel without waiting for
  the room list service to reach `Running` after initial sync or
  reconnect catch-up.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: a load check replaying a large sync
  batch while Network Map is open and measuring UI event queue growth
  ([H](#checks-the-entries-call-for)).
- **Regression test**: none (bounded `try_send` capacity 64 and
  `ListState::Running` gate are structural in `actor.rs`).
- **Fixed by**: this entry's commit: gated pulses on
  `ListState::Running`, routed through a capacity-64 bounded channel
  with lossy `try_send`, and drained buffered pulses on disable.

### B1208. 2026-12-29, single `watching_pulses` flag misses new/rerouted actors and keeps background profiles animating

- **Found by**: the `shell-reviewer` (D90, D195; Gemini 4 Hydrogen,
  xhigh) before the network map (D1070) landed.
- **Where**: `kyubi-ui`'s `workspace/network_map.rs`, `staged.rs`,
  `reroute.rs`, `tasks.rs` and `workspace.rs`, unverified shell.
- **What goes wrong**: a single boolean short-circuited
  `sync_network_pulse_watch` when a new or rerouted actor started, and
  `step_back` / `retire` left hidden profile workspaces watching pulses
  and running their 30 fps animation task.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: a workspace walk switching profiles,
  adding/rerouting accounts and checking that background workspaces hold
  no active watches or timers ([W](#checks-the-entries-call-for)).
- **Regression test**:
  `profile_step_back_and_account_removal_keep_map_clean`.
- **Fixed by**: this entry's commit: tracked watched actors in a
  `HashSet<usize>`, wired `account_started`, `ask_again`, `step_back`,
  `come_forward` and `cut_tasks`, and stopped background tasks when not
  foregrounded.

### B1209. 2026-12-29, `SetWindow`, stopped/removed accounts, settings writes and layout restore leave map state stale

- **Found by**: the `shell-reviewer` (D90, D195; Gemini 4 Hydrogen,
  xhigh) before the network map (D1070) landed.
- **Where**: `kyubi-ui`'s `workspace/network_map.rs`, `removal.rs`,
  `reroute.rs`, `tasks.rs`, `staged.rs` and `workspace.rs`, unverified
  shell.
- **What goes wrong**: switching `ActivityWindow` reused an older
  window's `msgs_in_window` for paused/stopped/pending actors; removed
  or stopped accounts lingered in `snapshots` and `account_filter`; cap
  changes in settings were ignored after first open; restoring a layout
  containing `NetworkMap` did not collect snapshots.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: a workspace walk combining window
  switches, account removals, settings writes and layout save/restore
  ([W](#checks-the-entries-call-for)).
- **Regression test**:
  `window_change_isolates_stale_counts_and_fallback_skips_invited` and
  `profile_step_back_and_account_removal_keep_map_clean`.
- **Fixed by**: this entry's commit: tagged each cached snapshot with
  its `ActivityWindow`, cleared accounts on `empty_slot` / `actor_gone`
  / `stayed_stopped` / `not_listed`, reloaded caps on
  `settings_written_elsewhere`, and initialized on layout restore in
  `edited`.

### B1210. 2026-12-29, pre-snapshot network map fallback includes non-joined (`Invited`) rooms

- **Found by**: the `shell-reviewer` (D90, D195; Gemini 4 Hydrogen,
  xhigh) before the network map (D1070) landed.
- **Where**: `kyubi-ui`'s `workspace/network_map.rs`, unverified shell.
- **What goes wrong**: before `CollectNetworkMap` replied, the fallback
  loop over `acct.rooms` did not filter to `Membership::Joined`, so
  pending invitations appeared as joined rooms.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: a workspace walk opening views over
  accounts holding invited rooms and checking snapshot membership
  invariants ([W](#checks-the-entries-call-for)).
- **Regression test**:
  `window_change_isolates_stale_counts_and_fallback_skips_invited`.
- **Fixed by**: this entry's commit: skipped non-`Joined` entries in the
  fallback loop.

### B1211. 2026-12-29, inspector "Connected rooms" hardcodes `NodeKind::Room` for spaces

- **Found by**: the `shell-reviewer` (D90, D195; Gemini 4 Hydrogen,
  xhigh) before the network map (D1070) landed.
- **Where**: `kyubi-ui`'s `workspace/network_map/view.rs`, unverified
  shell.
- **What goes wrong**: clicking a space listed under a person or
  account's connected rooms emitted `SelectNode { kind: Room, .. }`,
  which failed to match the `Space` node and reset the inspector.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: a workspace walk pressing every drawn
  link in the inspector and checking that selection lands on an existing
  node ([W](#checks-the-entries-call-for)).
- **Regression test**: none (one-line lookup through
  `room_or_space_kind`, matching `paint.rs` and `Contains`).
- **Fixed by**: this entry's commit: resolved each target with
  `room_or_space_kind` and labelled spaces `"space"`.

### B1212. 2026-12-29, pinning and size-mode changes leave physics active under reduced motion

- **Found by**: the `shell-reviewer` (D90, D195; Gemini 4 Hydrogen,
  xhigh) before the network map (D1070) landed.
- **Where**: `kyubi-ui`'s `workspace/network_map.rs` and `paint.rs`,
  unverified shell.
- **What goes wrong**: `TogglePin`, `SetSizeMode`, `NextSizeMode`, and
  double-click unpin reheated the simulation and returned early from
  `ensure_network_anim` under `reduced_motion`, leaving nodes unsettled
  and `sim_is_active()` true.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: a workspace walk with reduced motion
  enabled asserting that no continuous animation remains active after
  any action ([W](#checks-the-entries-call-for)).
- **Regression test**: `keyboard_stepping_pinning_and_reduced_motion`.
- **Fixed by**: this entry's commit: settled synchronously via
  `settle_or_animate_network` in all four paths.

### B1213. 2026-12-29, a D-Bus message with an unknown header field or flag cuts zbus off from the bus

- **Found by**: upstream (RUSTSEC-2026-0724, published 2026-12-26), seen
  in kyubi by `cargo deny` (check ledger, 2026-12-29, "cargo deny on
  zbus 5.19.0 and 6.5.0", `upstream`).
- **Where**: `zbus` 5.19.0 and 6.5.0 (dependencies), reached on Linux
  and FreeBSD from `kyubi` (logind sleep/lock notices, NetworkManager
  state, taskbar badge, shared D-Bus connection), `kyubi-matrix`
  (`zbus-secret-service-keyring-store`), `ashpd`, `notify-rust`, and
  `oo7`, unverified shell.
- **What goes wrong**: affected versions of `zbus` stop reading from a
  D-Bus connection when a message carries an unknown header field code
  (and before 5.19.1, an unknown header flag), violating the D-Bus
  specification's requirement to ignore them. Any peer permitted to send
  messages on the bus can disconnect the client.
- **Since**: `zbus` 5.19.0 and 6.5.0 as locked in `Cargo.lock`.
- **Would have caught it first**: no check kyubi runs would have come
  before upstream's. The nearest general check is a wire-protocol fuzzer
  of D-Bus message framing against `zbus` judging that unknown header
  fields and flags are ignored without closing the connection
  ([F](#checks-the-entries-call-for); upstream's responsibility, does
  not exist in kyubi). `cargo deny` caught it on advisory publication,
  as designed.
- **Regression test**: none in kyubi; upstream fixes in `zbus` 5.19.1
  and 6.9.0 (`z-galaxy/zbus#2251`, `#2267`).
- **Fixed by**: this entry's commit: raised the workspace `zbus`
  requirement to `5.19.1` and updated `Cargo.lock` to `zbus` `5.19.1`
  and `6.9.0`.

### B1214. 2026-12-29, network map strips cross-room edges for kept people and hides lazy-loaded member coverage

- **Found by**: the owner using the app on real accounts right after
  D1070 landed, observing that most people were linked to only a single
  room.
- **Where**: `kyubi-core::network_map` (`NM-8`, verified spec and
  implementation), `kyubi-matrix::account::network_map`, and
  `kyubi-ui::workspace::network_map`.
- **What goes wrong**: two compounding issues left most people as
  degree-1 leaves. First, `NM-8` required every emitted `Person`
  `MemberEdge` to survive each room's Stage-1 `max_people_per_room` cap
  (default 12) and broke 0-message ties by arbitrary interned `id`, so a
  person already emitted as a node lost edges to every other room where
  they had not spoken in the window. Second, Matrix Simplified Sliding
  Sync lazy-loads `(m.room.member, "$LAZY")`, so rooms whose member list
  had never been fetched held only recent senders, with no indicator of
  partial member coverage and no opt-in action to sync missing member
  lists.
- **Since**: `da745b054` / `f6991689b` (D1070).
- **Would have caught it first**: a spec audit against the design intent
  checking that capping the number of shown people never drops known
  memberships between already-emitted people and already-emitted rooms,
  paired with checking `RoomListService`'s `$LAZY` member state before
  assuming local stores hold complete room rosters
  ([A](#checks-the-entries-call-for); exists at every spec freeze, but
  missed this consequence of Stage-1 edge filtering).
- **Regression test**: `lemma_nm8_cross_room_edges_preserved_in_values`,
  `lemma_nm8_shared_rooms_tiebreak_in_values`, D77 proptest in
  `crates/kyubi-matrix/tests/network_map_properties.rs`, and
  `MatrixMockServer` + GPUI view tests for `SyncMembers`.
- **Fixed by**: D1071's frozen spec and implementation commits.

### B1215. 2026-12-29, closing the network map outside `Toggle` leaves `sync_network_members` running

- **Found by**: `shell-reviewer` (`gemini-4-hydrogen`, `xhigh`,
  D90/D195) before D1071 landed.
- **Where**: `kyubi-ui::workspace` (`edited`,
  `layouts::replace_layout`), unverified shell.
- **What goes wrong**: closing the Network Map via `Close`, tab close,
  preview replacement, or `OpenLayout` / `replace_layout` skipped
  `cancel_network_member_sync()`, leaving `sync_members_task` issuing
  `/members` requests after the map was closed.
- **Since**: `1458285d4` (unlanded D1071 branch).
- **Would have caught it first**: a workspace walk generating panel
  open/close and layout-switch actions while background panel work is in
  flight and asserting no closed panel keeps background network work
  running ([W](#checks-the-entries-call-for); exists for panel-state
  cleanup, not yet wired for network-map sync).
- **Regression test**:
  `sync_members_cancels_on_panel_close_step_back_and_account_removal` in
  `crates/kyubi-ui/src/workspace/view_tests/network_map.rs`.
- **Fixed by**: this entry's commit (cancelling member sync on panel
  close in `edited` and `replace_layout`, and refusing `SyncMembers`
  when the map is closed or backgrounded).

### B1216. 2026-12-29, `SyncMembers` did not skip `SoftLoggedOut`/`SignedOut`/`Unsupported` accounts or cancel removed/stopped accounts mid-sync

- **Found by**: `shell-reviewer` (`gemini-4-hydrogen`, `xhigh`,
  D90/D195) before D1071 landed.
- **Where**: `kyubi-ui::workspace::network_map`, `workspace`, and
  `require_tor`, unverified shell.
- **What goes wrong**: `sync_network_members` only blacklisted
  `Paused | Stopped | Locked` instead of checking verified
  `kyubi_core::account_state::sync_phase`, and mid-sync account removal,
  move, reroute, or stop did not cancel that account's pending turn or
  deduct its estimated room count.
- **Since**: `1458285d4` (unlanded D1071 branch).
- **Would have caught it first**: a workspace walk injecting every
  `AccountState` and mid-operation account removal/stop/move events
  while checking that non-runnable accounts receive no network command
  and removed accounts cancel promptly
  ([W](#checks-the-entries-call-for)).
- **Regression test**:
  `sync_members_tracks_coverage_uses_turns_for_multi_account_and_cancels`
  and
  `sync_members_cancels_on_panel_close_step_back_and_account_removal` in
  `crates/kyubi-ui/src/workspace/view_tests/network_map.rs`.
- **Fixed by**: this entry's commit (gating on verified `sync_phase`,
  tracking per-account cancel watches, and cancelling on
  `forget_network_map_account`, `network_map_actor_replaced`,
  non-runnable `AccountEvent::State`, and `require_tor`).

### B1217. 2026-12-29, `sync_missing_members` could request `/members` for a room left mid-sync

- **Found by**: `shell-reviewer` (`gemini-4-hydrogen`, `xhigh`,
  D90/D195) before D1071 landed.
- **Where**: `kyubi-matrix::account::network_map::sync_missing_members`,
  unverified shell.
- **What goes wrong**: `sync_missing_members` filtered joined rooms once
  before looping; if the account left or was kicked/banned from a later
  room during an earlier room's sync, `Room::sync_members()` in
  `matrix-sdk 0.20.0` only skips `Invited` rooms and would still send
  `/members` for a `Left`/`Banned` room.
- **Since**: `1458285d4` (unlanded D1071 branch).
- **Would have caught it first**: library-sequence tests interleaving
  room leave/ban state transitions with multi-room SDK loops and
  checking no request leaves for a non-joined room
  ([R](#checks-the-entries-call-for); does not exist yet).
- **Regression test**:
  `sync_missing_members_handles_errors_midflight_cancel_and_left_rooms`
  in `crates/kyubi-matrix/tests/network_map.rs`.
- **Fixed by**: this entry's commit (re-checking
  `room.state() == RoomState::Joined` before every `room.sync_members()`
  call).

### B1218. 2026-12-29, partial `random_seed()` failure warning in `sync_network_members` was cleared before rendering

- **Found by**: `shell-reviewer` (`gemini-4-hydrogen`, `xhigh`,
  D90/D195) before D1071 landed.
- **Where**: `kyubi-ui::workspace::network_map::sync_network_members`,
  unverified shell.
- **What goes wrong**: `self.status = None` ran after the
  `random_seed()` loop, wiping the warning that some accounts were
  skipped when OS randomness failed for one account while another
  succeeded.
- **Since**: `1458285d4` (unlanded D1071 branch).
- **Would have caught it first**: a workspace walk injecting fallible OS
  call failures (`random_seed`) and checking that the status line
  reports skipped work ([W](#checks-the-entries-call-for)).
- **Regression test**: code order matched to `confirm_mark_all`
  (`inbox.rs:1570`); OS `getrandom` failure is not fault-injected in
  view tests.
- **Fixed by**: this entry's commit (clearing `self.status` before the
  `random_seed()` loop).

### B1219. 2026-12-29, pointer events on `NetworkMapCanvas` panic with a re-entrant entity update

- **Found by**: user running the installed build (`324b154b0`) on a live
  multi-room profile.
- **Where**: `kyubi-ui::workspace::network_map::paint`
  (`NetworkMapCanvas::render`, `TriangleBatch`) and `network_map`
  (`network_canvas_entity`, `notify_network_canvas`), unverified shell.
- **What goes wrong**: `NetworkMapCanvas::render` attached its five
  pointer and wheel handlers with `cx.listener(...)`, which holds an
  exclusive mutable lease on `Entity<NetworkMapCanvas>` while forwarding
  the event to `Workspace::network_mouse_*` / `network_scroll_wheel`.
  Those methods call `notify_network_canvas(cx)`
  (`canvas.update(cx, ...)`), immediately panicking in GPUI
  (`Cannot update entity while it is already being updated`) and
  aborting the release binary the first time the pointer hovers a node,
  drags, or scrolls after the graph loads. In addition,
  `paint_workspace_canvas` placed every member edge into one unbounded
  `PathBuilder::fill()` path rather than chunking contours
  (`MAX_CONTOURS = 512`).
- **Since**: `324b154b0` (Network Map isolated canvas entity & batched
  renderer).
- **Would have caught it first**: a workspace pointer-walk over every
  open view's interactive canvas (hover, drag, wheel) asserting no
  re-entrant entity update panics ([W](#checks-the-entries-call-for);
  existing view tests exercised actions only and never dispatched
  pointer events onto `NetworkMapCanvas`).
- **Regression test**:
  `canvas_pointer_move_drag_and_scroll_do_not_reenter_canvas_entity` in
  `crates/kyubi-ui/src/workspace/view_tests/network_map.rs`.
- **Fixed by**: this entry's commit (replacing `cx.listener(...)` with
  plain closures on `NetworkMapCanvas`, dropping `RefCell` borrows
  before `Entity::update`, and chunking `TriangleBatch` at 512 contours
  per path).

### B1220. 2026-12-30, a D-Bus message can use up gigabytes of memory or panic in `zbus` and `zvariant`

- **Found by**: upstream (RUSTSEC-2026-0740 and RUSTSEC-2026-0741,
  published 2026-12-29), seen in kyubi by `cargo deny` (check ledger,
  2026-12-30, "cargo deny on zbus 5.19.1, 6.9.0 and zvariant 5.15.1",
  `upstream`).
- **Where**: `zbus` 5.19.1 and 6.9.0 with `zvariant` 5.15.1
  (dependencies), reached on Linux and FreeBSD on the same three paths
  as
  [B1213](#b1213-2026-12-29-a-d-bus-message-with-an-unknown-header-field-or-flag-cuts-zbus-off-from-the-bus).
- **What goes wrong**: one message from any peer permitted to send on
  the bus can make affected `zbus` use up to 3 GiB of memory from a 1
  MiB method call, end the program's connection when the bus passes on a
  message it finds invalid, or panic when a `Structure` is converted to
  a type with more fields. In `zvariant` 5.0.0 to 5.15.1 each container
  of a deserialized `Value` keeps its own copy of the signature, so 1
  MiB of data made of many small containers takes 1 GiB and such a
  conversion panics.
- **Since**: `zbus` 5.19.1 and 6.9.0 with `zvariant` 5.15.1 in
  `Cargo.lock`.
- **Would have caught it first**: no check kyubi runs would have come
  before upstream's. The nearest general check is the D-Bus framing
  fuzzer of
  [B1213](#b1213-2026-12-29-a-d-bus-message-with-an-unknown-header-field-or-flag-cuts-zbus-off-from-the-bus)
  ([F](#checks-the-entries-call-for)), judging that a message with many
  small containers bounds what it allocates and returns an error rather
  than panicking; it is upstream's work and does not exist in kyubi.
  `cargo deny` caught it on advisory publication, as designed.
- **Regression test**: none in kyubi; upstream fixes in `zbus` 5.19.2
  and 6.10.0 and in `zvariant` 5.15.2 (`z-galaxy/zbus#2272`, `#2273`).
- **Fixed by**: this entry's commit: raised the workspace `zbus`
  requirement to `5.19.2` and updated `Cargo.lock` to `zbus` `5.19.2`
  and `6.10.0` with `zvariant` `5.15.2`.

### B1230. 2026-12-26, deleting an encrypted room name stops the account's sync

- **Found by**: the shell review (D90) of reading encrypted room state
  (D1090), before it landed.
- **Where**: `kyubi-matrix`'s `account/encrypted_state.rs`, unverified
  shell.
- **What goes wrong**: a value read from an encrypted state event was
  stored under that event's own ID, beside the event. matrix-sdk-sqlite
  0.20.1 looks a deleted event up by its ID and fails where two rows
  have it, so the sync that brought the deletion failed each time it was
  asked for, also after a restart.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: Random sequences of state events and
  deletions through the real stores: every sync that a homeserver may
  send is taken. ([R](#checks-the-entries-call-for)); not built.
- **Regression test**:
  `a_deletion_gives_way_to_the_plain_value_and_stops_no_sync`, which
  fails with the event's own ID.
- **Fixed by**: this entry's commit: what was inside has an event ID of
  its own.

### B1231. 2026-12-26, a deleted encrypted room name goes on being shown

- **Found by**: the shell review (D90) of reading encrypted room state
  (D1090), before it landed.
- **Where**: `kyubi-matrix`'s `account/encrypted_state.rs`, unverified
  shell.
- **What goes wrong**: a deletion comes as an event of its own, which
  has no state, and nothing was read again.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: Randomised peers that set, encrypt and
  delete names. ([P](#checks-the-entries-call-for)); not built.
- **Regression test**: the same test.
- **Fixed by**: this entry's commit: a deletion has the room read again.

### B1232. 2026-12-26, an older encrypted name is shown as one the homeserver can read

- **Found by**: the shell review (D90) of reading encrypted room state
  (D1090), before it landed.
- **Where**: `kyubi-matrix`'s `account/encrypted_state.rs`, unverified
  shell.
- **What goes wrong**: when a newer encrypted name came whose key was
  missing, the earlier encrypted one stayed, with the note that belongs
  to a plain one.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: Randomised peers that withhold keys.
  ([P](#checks-the-entries-call-for)); not built.
- **Regression test**:
  `a_newer_name_without_its_key_ends_the_older_encrypted_one`.
- **Fixed by**: this entry's commit: the place goes back to the plain
  value, or to none.

### B1233. 2026-12-26, a room's encrypted picture is lost with the next message

- **Found by**: the shell review (D90) of reading encrypted room state
  (D1090), before it landed.
- **Where**: `kyubi-matrix`'s `account/encrypted_state.rs`, unverified
  shell.
- **What goes wrong**: a sliding sync answer has a field for the room's
  picture, which the homeserver fills from the plain state, and
  matrix-sdk puts it over the one from the event.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: Library sequences, by the rule that
  what counts as a room's state changes only with that state.
  ([R](#checks-the-entries-call-for)); not built.
- **Regression test**:
  `an_encrypted_picture_stays_when_a_sync_names_another`.
- **Fixed by**: this entry's commit: the encrypted name, topic and
  picture are held beside the SDK's.

### B1234. 2026-12-26, a failing database counts as a deleted name

- **Found by**: the shell review (D90) of reading encrypted room state
  (D1090), before it landed.
- **Where**: `kyubi-matrix`'s `account/encrypted_state.rs`, unverified
  shell.
- **What goes wrong**: an error of the crypto store while a name was
  decrypted counted as a value that was taken back, and the plain name
  returned until the next start.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: Library sequences with a store that
  fails at any call. ([R](#checks-the-entries-call-for)); not built.
- **Regression test**: none: nothing in the harness makes the crypto
  store fail for one call.
- **Fixed by**: this entry's commit: it counts as a value whose key is
  missing, and is tried again.

### B1235. 2026-12-26, a room whose encrypted name is empty shows a later plain one

- **Found by**: the shell review (D90) of reading encrypted room state
  (D1090), before it landed.
- **Where**: `kyubi-matrix`'s `account/encrypted_state.rs`, unverified
  shell.
- **What goes wrong**: an empty encrypted name fell back to the name
  matrix-sdk had worked out before, which could be the plain one, beside
  a note that the plain one isn't shown.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: Randomised peers that also clear
  names. ([P](#checks-the-entries-call-for)); not built.
- **Regression test**:
  `an_empty_encrypted_name_counts_over_a_plain_one`.
- **Fixed by**: this entry's commit: the SDK works the name out again
  whenever one is put in place.

### B1236. 2026-12-26, the plain values behind encrypted ones are lost with a restart

- **Found by**: the shell review (D90) of reading encrypted room state
  (D1090), before it landed.
- **Where**: `kyubi-matrix`'s `account/encrypted_state.rs`, unverified
  shell.
- **What goes wrong**: they were only in memory, so after a restart the
  marks were wrong until the homeserver answered, and a deleted
  encrypted list of pins left none.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: Randomised peers, with a restart
  between any two steps. ([P](#checks-the-entries-call-for)); not built.
- **Regression test**:
  `a_restart_knows_the_encrypted_name_and_the_plain_one_before_it`,
  which fails when nothing is kept.
- **Fixed by**: this entry's commit: they are in the sealed record.

### B1237. 2026-12-26, a room's encrypted state is sent again at the wrong time, for ever, or over a newer value

- **Found by**: the shell review (D90) of sending encrypted room state
  again (D1094), before it landed.
- **Where**: `kyubi-matrix`'s `account/resend_state.rs` and
  `account/pins.rs`, unverified shell.
- **What goes wrong**: five things. A message left in the send queue
  went out when Kyubi came online, and took the room's state with it,
  though the user did nothing. A homeserver that asked for a pause each
  time was asked for ever. One value it would not take kept back all
  after it, and every later message of the user tried again. A failed
  sending for somebody just invited was not tried again. And a pin
  changed meanwhile was undone, since pins took no turn among the
  account's changes.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: randomised edits, messages, restarts
  and joins against a homeserver that refuses, limits and answers late,
  holding every state event that leaves against what the user did last.
  ([P](#checks-the-entries-call-for)); not built.
- **Regression test**: `a_message_left_over_brings_no_name_with_it`,
  which fails where every message counts,
  `a_value_that_is_refused_keeps_no_other_back` and
  `a_homeserver_that_keeps_putting_it_off_ends_it`. The turn of the pins
  and the second try have none.
- **Fixed by**: this entry's commit.

### B1260. 2026-12-26, a read receipt the server does not take holds back every message

- **Found by**: the owner using the app, whose homeserver was down;
  cause read in the source and reproduced.
- **Where**: `kyubi-matrix`'s `account/actor.rs` and
  `account/receipts.rs`, unverified shell.
- **What goes wrong**: the loop that takes an account's commands waited
  for the answer to each read receipt and typing notice. matrix-sdk
  repeats such a request for up to 15 minutes while a gateway answers
  5xx, and nothing the user sent meanwhile was taken: the draft stayed
  in the composer and nothing was said.
- **Since**: the first automatic receipts; the commit was not looked up.
- **Would have caught it first**: a faulty-network run
  ([N](#checks-the-entries-call-for)) whose faults hit single requests,
  judged also by "a message is taken at once, or the window says why
  not". It does not exist.
- **Regression test**: `a_message_is_taken_while_a_read_receipt_waits`,
  `read_receipts_take_turns_and_the_newest_is_enough`.
- **Fixed by**: this entry's commit
  ([D1110](architecture.md#decision-records)): they are sent from tasks.

### B1261. 2026-12-26, opening a room or a thread holds back every message until its older ones are there

- **Found by**: the owner using the app, whose homeserver was down;
  cause read in the source and reproduced.
- **Where**: `kyubi-matrix`'s `account/actor.rs` and
  `account/threads.rs`, unverified shell.
- **What goes wrong**: as B1260, with the request for the first messages
  of the room or the thread.
- **Since**: not looked up.
- **Would have caught it first**: a faulty-network run
  ([N](#checks-the-entries-call-for)) whose faults hit single requests,
  judged also by "a message is taken at once, or the window says why
  not". It does not exist.
- **Regression test**:
  `a_message_is_taken_while_a_room_waits_for_its_older_ones`,
  `a_message_is_taken_while_a_thread_waits`.
- **Fixed by**: this entry's commit
  ([D1110](architecture.md#decision-records)): the loop waits a second
  at most.

### B1262. 2026-12-26, reading what the server can do holds back every message

- **Found by**: reading the loop for more of B1260.
- **Where**: `kyubi-matrix`'s `account/actor/gate.rs`, unverified shell.
- **What goes wrong**: as B1260, with `/versions` and `/capabilities`,
  which are read at each start, once a day and after each outage.
- **Since**: the feature gate; the commit was not looked up.
- **Would have caught it first**: a faulty-network run
  ([N](#checks-the-entries-call-for)) whose faults hit single requests,
  judged also by "a message is taken at once, or the window says why
  not". It does not exist.
- **Regression test**:
  `a_message_is_taken_while_the_servers_abilities_are_read`.
- **Fixed by**: this entry's commit
  ([D1110](architecture.md#decision-records)): they are read on a task,
  and only the last reading counts.

### B1263. 2026-12-26, nothing says that a message was not taken, or that the server is away

- **Found by**: the owner using the app, whose homeserver was down;
  cause read in the source and reproduced.
- **Where**: `kyubi-ui`'s `workspace.rs` and `workspace/threads.rs`,
  unverified shell.
- **What goes wrong**: while the account had not answered for a message,
  Enter returned without a word, and the panel said nothing of an
  account that is offline; only the status bar did, in one word.
- **Since**: the composer's drafts that wait for their answer.
- **Would have caught it first**: a faulty-network run
  ([N](#checks-the-entries-call-for)) whose faults hit single requests,
  judged also by "a message is taken at once, or the window says why
  not". It does not exist.
- **Regression test**: `an_outage_is_said_over_the_composer`,
  `a_message_that_is_not_taken_is_said_to_wait`.
- **Fixed by**: this entry's commit
  ([D1110](architecture.md#decision-records)): a line over the composer
  says both.

### B1264. 2026-12-26, "Mark read" on a thread holds back every message

- **Found by**: reading the loop for more of B1260.
- **Where**: `kyubi-matrix`'s `account/threads.rs`, unverified shell.
- **What goes wrong**: as B1260, with the receipt the user asked for.
- **Since**: the threads module; the commit was not looked up.
- **Would have caught it first**: a faulty-network run
  ([N](#checks-the-entries-call-for)) whose faults hit single requests,
  judged also by "a message is taken at once, or the window says why
  not". It does not exist.
- **Regression test**: `a_message_is_taken_while_a_thread_waits`.
- **Fixed by**: this entry's commit
  ([D1110](architecture.md#decision-records)): it is sent from a task.

### B1265. 2026-12-26, the end of a typing notice ends the one after it

- **Found by**: the shell review (D90) of D1110, before it landed.
- **Where**: `kyubi-matrix`'s `account/receipts.rs`, unverified shell.
- **What goes wrong**: each command about typing had a task of its own,
  and the last one started ran first. So going from one room to another
  and typing there turned the new notice on and off again.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: every order of the tasks a loop
  starts, judged by the result of the same commands one after another
  ([C](#checks-the-entries-call-for)). It does not exist.
- **Regression test**: `typing_notices_keep_their_order`.
- **Fixed by**: this entry's commit: a command gets its place before its
  task starts.

### B1266. 2026-12-26, a room opens at a message that was read just before

- **Found by**: the shell review (D90) of D1110, before it landed.
- **Where**: `kyubi-matrix`'s `account/receipts.rs`, unverified shell.
- **What goes wrong**: a receipt was noted by its task, and a question
  about where reading stopped could be answered before that.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: every order of the tasks a loop
  starts, judged by the result of the same commands one after another
  ([C](#checks-the-entries-call-for)). It does not exist.
- **Regression test**: `kyubi-matrix`'s `tests/unread.rs` asks right
  behind the receipt.
- **Fixed by**: this entry's commit: it is noted before its task starts.

### B1267. 2026-12-26, "require Tor" leaves receipts and first pages running for a moment

- **Found by**: the shell review (D90) of D1110, before it landed.
- **Where**: `kyubi-matrix`'s `account/actor.rs`, unverified shell.
- **What goes wrong**: what had moved to tasks ended only after sync had
  stopped, about a second later, and could send another request over the
  direct connection until then.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: a faulty network
  ([N](#checks-the-entries-call-for)) while the setting is turned on,
  judged by "no request leaves after it". It does not exist.
- **Regression test**: none for the moment itself, too short for a test
  over the network to hit. The four `a_message_is_taken_while_…` tests
  hold that no request follows the stop, and all of it goes through
  `Actor::beside`.
- **Fixed by**: this entry's commit: such a task ends itself on the
  signal that ends the command being carried out.

### B1268. 2026-12-26, a server that fails keeps an account from pausing or moving to Tor

- **Found by**: the shell review (D90) of D1110, before it landed.
- **Where**: `kyubi-matrix`'s `account/actor/gate.rs` and
  `account/threads.rs`, unverified shell.
- **What goes wrong**: the reading of what the server can do counted as
  something under way, for up to 15 minutes, while "Mark read" and a
  thread's first messages no longer did.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: a faulty network
  ([N](#checks-the-entries-call-for)) with random actions of the user,
  judged by "an account can be paused unless something of the user's is
  under way". It does not exist.
- **Regression test**:
  `a_message_is_taken_while_the_servers_abilities_are_read` and
  `a_message_is_taken_while_a_thread_waits` read how busy the account
  says it is.
- **Fixed by**: this entry's commit: the first counts no more, and the
  others do again.

### B1269. 2026-12-26, a sticker is said to wait as soon as it is sent

- **Found by**: the shell review (D90) of D1110, before it landed.
- **Where**: `kyubi-ui`'s `workspace/outages.rs` and
  `workspace/stickers.rs`, unverified shell.
- **What goes wrong**: the note of the text sent before it in the same
  room was still there, and a sticker never had one of its own.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with an account that answers late,
  judged by "what is said to wait has waited". It does not judge that.
- **Regression test**: `a_sticker_that_is_not_taken_is_said_to_wait`.
- **Fixed by**: this entry's commit: a sticker is watched as a text is.

### B1270. 2026-12-27, a redacted source implies another account of the user's

- **Found by**: the `shell-reviewer` (D90), before the landing of D1120;
  it never reached `master`.
- **Where**: `kyubi-ui`'s `workspace/source_redacted.rs`, unverified
  shell.
- **What goes wrong**: a word that is the name or the server of another
  account of the profile got a stand-in of a name or a server, where any
  other word got that of a word.
- **Since**: the change itself, the day before.
- **Would have caught it first**: the same event redacted for two users,
  whose other accounts differ: the copies are equal unless the choice
  says otherwise ([I](#checks-the-entries-call-for)); not built.
- **Regression test**: `another_account_is_not_implied`.
- **Fixed by**: this entry's commit: those names are looked for only
  where the text stays.

### B1271. 2026-12-27, a redacted source tells the time of the event

- **Found by**: the `shell-reviewer` (D90), before the landing of D1120;
  it never reached `master`.
- **Where**: `kyubi-ui`'s `workspace/source_redacted.rs`, unverified
  shell.
- **What goes wrong**: a time field with 0, or with seconds for
  milliseconds, was told by its distance from the event's own time,
  which gives that time back.
- **Since**: the change itself, the day before.
- **Would have caught it first**: an event moved in time as a whole, and
  one whose fields hold small numbers: the copy holds nothing from which
  the event's time follows ([I](#checks-the-entries-call-for)); not
  built.
- **Regression test**: `far_times_have_no_number`.
- **Fixed by**: this entry's commit: the core gives no number beyond a
  year (`source_copy::distance`, RC-11).

### B1272. 2026-12-27, a redacted source goes on saying that it asks the homeserver

- **Found by**: the `shell-reviewer` (D90), before the landing of D1120;
  it never reached `master`.
- **Where**: `kyubi-ui`'s `workspace/source.rs`, unverified shell.
- **What goes wrong**: the view kept for drawing was made again when an
  event came, and not when the answer brought none.
- **Since**: the change itself, the day before.
- **Would have caught it first**: the workspace walk, extended to the
  redacted source: after each step a panel shows what it would show if
  it were made anew ([W](#checks-the-entries-call-for)); it does not
  open that panel yet.
- **Regression test**: `a_redacted_source_follows_a_failed_answer`.
- **Fixed by**: this entry's commit: the view is kept together with the
  sentence it says.

### B1273. 2026-12-27, identifiers stay in the real text of a redacted source

- **Found by**: the `shell-reviewer` (D90), before the landing of D1120;
  it never reached `master`.
- **Where**: `kyubi-ui`'s `workspace/source_redacted.rs`, unverified
  shell.
- **What goes wrong**: IDs in `matrix:` links, before a mark that is not
  ASCII, behind a colon, in media addresses over HTTP, with an escaped
  `/`, and short room IDs were not found.
- **Since**: the change itself, the day before.
- **Would have caught it first**: random events with invented names in
  every spelling and place, redacted: no byte of a planted name comes
  out ([I](#checks-the-entries-call-for)). The test there had only the
  form without the real text; `no_name_stays_in_random_real_texts` is
  the other half now.
- **Regression test**: `no_identifier_stays_in_the_real_text`.
- **Fixed by**: this entry's commit: identifiers are found by where they
  start and by what can be in one, whatever stands around them.

### B1274. 2026-12-27, past a number of names a redacted source hides none of the rest, and doesn't say so

- **Found by**: the `shell-reviewer` (D90), before the landing of D1120;
  it never reached `master`.
- **Where**: `kyubi-ui`'s `workspace/source_redacted.rs`, unverified
  shell.
- **What goes wrong**: the list of names to hide stopped at 2,000
  spellings, so a long list of people in a message left the names behind
  it in the real text.
- **Since**: the change itself, the day before.
- **Would have caught it first**: random events as above, some with
  thousands of names ([I](#checks-the-entries-call-for)); not built
  beyond the regression test.
- **Regression test**: `too_many_names_take_the_text_away`.
- **Fixed by**: this entry's commit: the text does not stay then, and
  the copy says it (`source_copy::text_stays`, RC-12); only names the
  source holds count.

### B1275. 2026-12-27, a redacted source keeps the place of a location in its text

- **Found by**: the `shell-reviewer` (D90), before the landing of D1120;
  it never reached `master`.
- **Where**: `kyubi-ui`'s `workspace/source_redacted.rs`, unverified
  shell.
- **What goes wrong**: the place was removed from its own field, and
  stood in the text a client writes beside it.
- **Since**: the change itself, the day before.
- **Would have caught it first**: random events of every type a client
  sends, as real clients write them, with the removed fields' values
  looked for in the whole copy ([I](#checks-the-entries-call-for)); not
  built.
- **Regression test**: `a_location_s_texts_are_removed`, and
  `a_topic_in_html_keeps_no_attribute` for a text that says it is HTML.
- **Fixed by**: this entry's commit: the texts of an object that holds a
  place are removed.

### B1276. 2026-12-27, names with quotation marks stay in the HTML of a redacted source

- **Found by**: the `shell-reviewer` (D90), before the landing of D1120;
  it never reached `master`.
- **Where**: `kyubi-ui`'s `workspace/source_redacted.rs`, unverified
  shell.
- **What goes wrong**: HTML writes an apostrophe and a quotation mark in
  several ways, and only `&`, `<` and `>` were thought of.
- **Since**: the change itself, the day before.
- **Would have caught it first**: random events with invented names in
  every spelling and place, redacted: no byte of a planted name comes
  out ([I](#checks-the-entries-call-for)). The test there had only the
  form without the real text; `no_name_stays_in_random_real_texts` is
  the other half now.
- **Regression test**: `names_with_quotes_are_found_in_html`.
- **Fixed by**: this entry's commit: a name is looked for in each of
  these spellings.

### B1277. 2026-12-27, keys that differ in case alone make a redacted source grow with their square

- **Found by**: the `shell-reviewer` (D90), before the landing of D1120;
  it never reached `master`.
- **Where**: `kyubi-ui`'s `workspace/source_redacted.rs`, unverified
  shell.
- **What goes wrong**: each such key got one more apostrophe than the
  one before, so 54 KB became 3.4 MB.
- **Since**: the change itself, the day before.
- **Would have caught it first**: fuzzed events with a limit on the size
  of the copy against that of the source
  ([F](#checks-the-entries-call-for)); not built.
- **Regression test**: `keys_that_look_alike_are_counted`.
- **Fixed by**: this entry's commit: they are numbered.

### B1278. 2026-12-27, a user called `room` keeps the name in a redacted source

- **Found by**: the `verus-auditor`, on RC-11 and RC-12 of component
  188; it never reached `master`.
- **Where**: `kyubi-ui`'s `workspace/source_redacted.rs`, unverified
  shell.
- **What goes wrong**: `@room` is a public text, and it stood in that
  user's ID.
- **Since**: the change itself, the day before.
- **Would have caught it first**: random events with invented names in
  every spelling and place, redacted: no byte of a planted name comes
  out ([I](#checks-the-entries-call-for)). The test there had only the
  form without the real text; `no_name_stays_in_random_real_texts` is
  the other half now.
- **Regression test**: `somebody_is_called_room`.
- **Fixed by**: this entry's commit: the mention is no public text where
  somebody is called that.

### B1279. 2026-12-27, a redacted source hides which part of an ID two people share

- **Found by**: an agent looking at the panel in the running app, before
  the landing of D1120; it never reached `master`.
- **Where**: `kyubi-ui`'s `workspace/source_redacted.rs`, unverified
  shell.
- **What goes wrong**: replies show a person without a display name by
  their ID, and that whole ID then counted as one name, so
  `@user1:server1.example` became `@name1` everywhere. The case the
  feature was built for could not be seen in it.
- **Since**: the change itself, the day before.
- **Would have caught it first**: messages as real clients write them,
  redacted: every user ID of the source is one of two parts in the copy
  ([I](#checks-the-entries-call-for)); not built.
- **Regression test**: `an_id_as_a_name_stays_two_names`.
- **Fixed by**: this entry's commit: a name that is an ID is listed by
  its parts.

### B1280. 2026-12-26, Manage says that a name isn't encrypted right after it was

- **Found by**: turning it on in Manage in the running app, against
  Synapse, before it landed.
- **Where**: `kyubi-matrix`'s `account/room_admin.rs`, unverified shell.
- **What goes wrong**: Manage reads a room when a setting of it changes.
  The encrypted name came as such a change, and Manage read the room a
  millisecond after Kyubi had begun to open it, and not again after.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: Randomised peers that change and
  encrypt what a room has, holding each open view against the same view
  opened anew. ([P](#checks-the-entries-call-for)); not built.
- **Regression test**:
  `manage_says_so_once_an_encrypted_name_has_been_read`, which fails
  without the repair.
- **Fixed by**: this entry's commit: what a room shows of itself tells
  whoever follows the room when it changes.

### B1281. 2026-12-26, a room's new encrypted name counts as an unread message and notifies

- **Found by**: renaming a room in the running app, against Synapse,
  with a second account and Whisker's code in it.
- **Where**: `kyubi-matrix`'s `account/levels.rs` and
  `account/own_reads.rs`, unverified shell, and matrix-sdk 0.20.1's
  `marks_as_unread`.
- **What goes wrong**: the push rules and matrix-sdk's unread counts
  know an encrypted message by its type, which an encrypted name has
  too. So a name, a pin, or a value sent again marked the room unread
  and, where every message notifies, notified.
- **Since**: encrypted state is read, which never landed; before, such
  an event did the same.
- **Would have caught it first**: Library sequences: a change of the
  room, once plain and once encrypted, does the same to counts and
  notifications. ([R](#checks-the-entries-call-for)); not built.
- **Regression test**:
  `encrypted_state_is_no_unread_message_and_does_not_notify`.
- **Fixed by**: this entry's commit (D1096).

### B1238. 2026-12-26, an encrypted name that was reported as failed goes out later, over a newer one

- **Found by**: the shell review (D90) of sending encrypted room state
  (D1092), before it landed.
- **Where**: `kyubi-matrix`'s `account/state_writes.rs`, unverified
  shell.
- **What goes wrong**: the sending went on in a task of its own when its
  caller gave up after two minutes. Once the homeserver answered again,
  the old name went out, unjudged, after whatever was set since.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: randomised edits against a homeserver
  that answers late, holding every request against the edit that was
  last answered. ([P](#checks-the-entries-call-for)); not built.
- **Regression test**:
  `an_encrypted_name_given_up_on_does_not_go_out_later`, which fails
  with such a task.
- **Fixed by**: this entry's commit: dropping the change ends it.

### B1239. 2026-12-26, whether a room encrypts its state is taken from matrix-sdk's record alone

- **Found by**: the shell review (D90) of sending encrypted room state
  (D1092), before it landed.
- **Where**: `kyubi-matrix`'s `account/state_writes.rs` and
  `account/pins.rs`, unverified shell.
- **What goes wrong**: that record has no flag for a room that an older
  Kyubi synced, or whose flag has the proposal's own name, so every new
  name there was refused. Until the reader had seen such a room, or
  while a sync was behind, a name could leave in the clear. And where
  nobody could say, a plain list of pins was read, and could then
  replace the encrypted one.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: Library sequences: the same room under
  each name of the flag, from each version's saved record, with a sync
  before, between and after. ([R](#checks-the-entries-call-for)); not
  built.
- **Regression test**:
  `a_name_leaves_encrypted_under_the_proposals_own_flag` and
  `a_name_is_not_sent_in_the_clear_before_a_sync_says_so`.
- **Fixed by**: this entry's commit: the homeserver is asked, and
  matrix-sdk's record corrected.

### B1300. 2026-12-26, after an update no picture loads, and kyubi says "Try again"

- **Found by**: the owner, for an encrypted picture that another client
  showed. A restart cured it. The cause was read in the code and in the
  times of the two builds, not in the log of that run.
- **Where**: `kyubi-decoder`'s client and `kyubi-ui`'s
  `workspace/previews.rs`, unverified shell.
- **What goes wrong**: `just app-install` replaced the program files
  under a running kyubi. The new `kyubi-decoder` spoke version 2 of the
  messages and the old kyubi version 1, so the core rightly gave it no
  file. Every image that was not decoded yet said "Image could not be
  loaded. Try again", which could never help.
- **Since**: D850, 2026-12-26; it was known, as an item of `TODO.md`.
- **Would have caught it first**: the installed app updated to the next
  version while it runs, with a picture received after that
  ([Q](#checks-the-entries-call-for)): what does not work any more says
  that a restart helps.
- **Regression test**: `an_update_meanwhile_is_said`.
- **Fixed by**: this entry's commit: the tile and the status bar say
  that Kyubi was updated and has to be started again
  ([D1130](architecture.md#decision-records)).

### B1400. 2026-12-30, an app build fails where Windows Defender does not run

- **Found by**: `just attention` after a landing, which named the failed
  `app.yml` run 52654532376 (check ledger, 2026-12-30, "app.yml on a
  runner without Defender").
- **Where**: `.github/scripts/windows-defender.ps1`, used by `app.yml`
  and `ci-windows.yml`; no part of the app.
- **What goes wrong**: the step that keeps build directories out of
  Defender's scans ends the job when `Add-MpPreference` fails, as it
  does (0x800106ba) on a runner whose Defender service does not run. The
  step only makes the job faster. No app was built for that commit, and
  `just app-install --wait` would have ended with an error.
- **Since**: `556d929b5`.
- **Would have caught it first**: the change's own tests
  ([E](#checks-the-entries-call-for)): the script run with an
  `Add-MpPreference` that fails, judging that it exits 0.
- **Regression test**: none in CI; the script was run once with an
  `Add-MpPreference` that fails and once with one that works, and exited
  0 both times.
- **Fixed by**: this entry's commit: a failure is a warning.

### B1410. 2026-12-26, a ban the SDK can't read shows an unknown room as joined

- **Found by**: the shell review (D90) of bans from rooms one was never
  in (D439), before that landed.
- **Where**: `kyubi-matrix`'s `account/put_out.rs`, unverified shell,
  and matrix-sdk-base 0.20.1's `membership` for sliding sync.
- **What goes wrong**: a ban from a room the client never heard of,
  whose event has a number for a reason. The SDK can't read the event
  and takes the new room for joined, so it stands in the navigator. At
  the next connection the homeserver doesn't name it, and it is told
  like the end of a stay, as a mention, by a name a stranger chose.
- **Since**: D438 (9b0c16a5e); before it the room stayed in the
  navigator for good. That a homeserver passes such an event on is
  inferred, not tried.
- **Would have caught it first**: A fuzzer over the events the shell
  reads by itself: one with a membership is read whatever its other
  fields hold, and the room's state follows it.
  ([F](#checks-the-entries-call-for)).
- **Regression test**: `a_ban_that_the_sdk_cannot_read_is_quiet`.
- **Fixed by**: this entry's commit: of a room the SDK has as joined the
  own membership event is read where the SDK couldn't.

### B1411. 2026-12-26, of two accounts in a room the one with the longer list answers a request

- **Found by**: the audit (D89) of the specification of the inbox's tab
  of requests to join (D1080), which read its callers too.
- **Where**: `kyubi-ui`'s `Workspace::requests`, unverified shell.
- **What goes wrong**: where two accounts of a profile are in a room,
  its requests stand under one of them. Which one was the sum of rights
  over the people listed, so an account that may only let people in, and
  has read seven, went before a moderator whose list had two. The row
  then offered "Let in" alone, and the answer went out as that account.
- **Since**: D742 (6c3841e73), on master for a day; nothing used the
  list yet but a snapshot.
- **Would have caught it first**: the audit, had the rule been in the
  core: a decision over plain data stood in the shell (D15)
  ([A](#checks-the-entries-call-for)).
- **Regression test**: `the_account_that_may_do_more_answers`.
- **Fixed by**: this entry's commit: the core decides it (IB-33), and
  the number of people is no input.

### B1412. 2026-12-26, a reason typed at once turns a person down without it and lets the next one in

- **Found by**: the look at the inbox's tab of requests in the running
  app (D1080): `d`, "Not this year", `ctrl-enter`.
- **Where**: `kyubi-ui`'s `Workspace::show_acting` and `act_on_people`.
- **What goes wrong**: the question began at its buttons, though its
  field for a reason is what one sees. The first `y` of the text turned
  the person down without the reason, and the `a` after it let in the
  next person in the list. In the members view the same keys do the
  same.
- **Since**: D742 (6c3841e73) in the members view.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), if it typed whole sentences
  wherever a field is drawn and asked that no letter of them sends
  anything.
- **Regression test**: `a_reason_typed_at_once_answers_nobody`.
- **Fixed by**: this entry's commit: a question about people who ask to
  join begins in the field, and is there at once. Before the review it
  waited for the homeserver, and what was typed until then was commands.

### B1413. 2026-12-26, "Let in" invites somebody who no longer asks, or the next person in the list

- **Found by**: the review of the inbox's tab of requests (D90, D1080).
- **Where**: `kyubi-ui`'s `answer_requests` and `kyubi-matrix`'s
  `Run::judge`; in the members view too, for the first of the two.
- **What goes wrong**: an invitation asks nothing. Somebody who withdrew
  or was turned down by another moderator since the list was read was
  invited all the same. And the key that agreed to turn one person down,
  pressed once more, a held `a` or a double click on "Let in" met the
  next person, whose row had moved up.
- **Since**: D742 (6c3841e73) in the members view; the rest never
  landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)), with answers of the homeserver
  between two presses, judged by "nobody is let in but whom the user had
  selected before the last answer, and who still asks".
- **Regression test**: `an_answer_lets_in_only_who_still_asks`,
  `a_second_press_lets_in_nobody`.
- **Fixed by**: this entry's commit (MO-24, IB-34).

### B1414. 2026-12-26, a long sender name is drawn over the rows above and below in the inbox

- **Found by**: the owner, in the running app.
- **Where**: `kyubi-ui`'s `workspace/inbox_view.rs`, unverified shell;
  the same in `workspace/pins.rs`, `other_bans.rs` and the picture
  viewer's head.
- **What goes wrong**: a sender's name of several words that is wider
  than its 160 pixels wraps, and its lines cover the rows above and
  below. The name was drawn by `id_draw::name_or_id`, which lays each
  word out by itself so that a user ID never breaks (D130), and on which
  "cut it on one line" has no effect.
- **Since**: single messages in the inbox (D433), the list of pinned
  messages, and the picture viewer.
- **Would have caught it first**: a test that fills every list whose
  rows have a fixed height with names and texts of many words, and
  checks that nothing in a row is drawn outside of it.
- **Regression test**: `a_long_sender_stays_on_one_line`.
- **Fixed by**: this entry's commit: `id_draw::name_on_one_line` cuts a
  name at its end and a user ID in its localpart, and the four places
  use it.

### B1415. 2026-12-26, a receipt goes out publicly though the setting has just forbidden it

- **Found by**: the shell-reviewer, in the change that made marking
  rooms read a task (D1082), before it landed.
- **Where**: `kyubi_matrix::account::mark_read`, unverified shell.
- **What goes wrong**: whether a room's receipts are public, private or
  none was read before the receipt stood in line for the account's turn.
  Other work of the account can have the turn for minutes. A user who
  set receipts to none meanwhile still sent a public one.
- **Since**: never on master.
- **Would have caught it first**: a check that what a step reads and
  what it then sends share one turn (D681): a lint for a `Tries` that
  acts without `Stop::keep`, with the exceptions listed.
- **Regression test**:
  `a_setting_that_changes_in_a_pause_holds_for_the_rest`.
- **Fixed by**: this entry's commit: the turn is kept first, and the
  settings are read in it.

### B1416. 2026-12-26, "Try again" and "Mark all read" let two accounts send at once

- **Found by**: the shell-reviewer, in the same change (D1082), before
  it landed.
- **Where**: `kyubi-ui`'s `workspace/read_rooms.rs`, unverified shell.
- **What goes wrong**: only the question looked for a run that goes on.
  "Try again" on an earlier run, or a question that was open already,
  began a second one beside it, and two accounts sent in one moment,
  which links them (D11). It is B371 by a new way in.
- **Since**: never on master.
- **Would have caught it first**: a random walk over all actions of a
  window with several accounts, which checks the times of what the
  accounts are asked to send against the core's gaps.
- **Regression test**: `marking_many_rooms_read_is_a_task`.
- **Fixed by**: this entry's commit: the function that begins such a run
  refuses while one goes on.

### B1417. 2026-12-26, a deletion with a malformed reason is not heard of

- **Found by**: `who_deleted_a_message_and_why_is_told_and_kept`, a test
  written with the change that lists deletions by others (D1081), before
  it landed.
- **Where**: `kyubi_matrix::account::missed::deletes`, unverified shell.
- **What goes wrong**: which event a deletion names was read by parsing
  the whole deletion with ruma. One whose `reason` is a number, or that
  has any other field of the wrong type, does not parse, so a moderator
  could delete a message unnoticed. The look at what a cut sync left out
  also took such a deletion for none, and so did the handler that takes
  a deleted message out of the inbox (`notify::hear_reading`).
- **Since**: the look at cut syncs (D432); the list of deletions was
  never on master.
- **Would have caught it first**: a property test that gives each reader
  of a received event one field of a wrong type, and asserts that only
  what depends on the field is missing.
- **Regression test**: `who_deleted_a_message_and_why_is_told_and_kept`.
- **Fixed by**: this entry's commit: the two places of the event's ID
  are read by themselves, in the order the room's version asks for, by
  one function for all three.

### B1418. 2026-12-27, deletions by others are lost behind a receipt, a slow event cache or a stop

- **Found by**: the shell-reviewer, in the change that lists deletions
  by others (D1081), before it landed.
- **Where**: `kyubi_matrix::account::own_deleted`, `missed` and `actor`,
  unverified shell.
- **What goes wrong**: a deletion that a cut sync left out was not heard
  of where another app had sent a receipt past it. One whose sync the
  event cache took more than half a second to take in was refused for
  good, as its message had no copy yet. One that came just before the
  account stopped was gone with the task that read it, and no later sync
  brings it again. While it waited for the cache the task also held the
  list, so that the account's actor stood still for a user who marked an
  entry read.
- **Since**: never on master.
- **Would have caught it first**: a random walk of an account over a
  mock homeserver, with cut syncs, receipts, slow stores and restarts,
  which checks at its end that each deletion by somebody else was told.
- **Regression test**: `a_missed_deletion_of_an_own_message_is_told`,
  for the receipt; none for the times, which need a slow store.
- **Fixed by**: this entry's commit: all fetched deletions are handed
  on, the task waits up to ten seconds without holding the list, and a
  stop lets it finish for up to two.

### B1420. 2026-12-26, edits of some selected messages stayed when they were deleted

### B1170. 2026-12-26, a permit judged for other power levels than were shown is used

- **Found by**: the verus-auditor (Claude Fable 5.2), reading the first
  frozen spec of several rooms at once (MR-11), before its proof.
- **Where**: `kyubi-core::several_rooms::levels_write`, a spec with stub
  bodies ([175](verification.md#175-several-rooms-at-once)).
- **What goes wrong**: the contract compared the new levels of
  moderation's permit with the changes agreed to, and not the old ones.
  A default level that falls from 50 to 0 could go out with a permit
  that was asked for as if the room had none, which is 0 and so no fall:
  nobody would have been asked about the account's own level falling.
- **Since**: `b54b49df`; never landed, and nothing calls it.
- **Would have caught it first**: the audit of each spec before its
  proof ([A](#checks-the-entries-call-for)), as it did.
- **Regression test**: `lemma_mr11_in_values`, whose first example it
  is, and `lemma_mr11_what_was_judged_is_what_was_shown`.
- **Fixed by**: this entry's commit.

### B1171. 2026-12-26, the "Manage" view names the wrong default for a right about widgets

- **Found by**: an agent reading the code, for the page for several
  rooms.
- **Where**: `kyubi-matrix`'s table of a room's rights (`is_setting`),
  unverified shell.
- **What goes wrong**: the state event for widgets,
  `im.vector.modular.widgets`, was not known as a state event. A room
  that gives it no level of its own was shown the level for messages
  there, not the one for settings that the server uses.
- **Since**: the "Manage" view (D471).
- **Would have caught it first**: independent tests
  ([I](#checks-the-entries-call-for)): for every state event type kyubi
  names, the level shown agrees with the one ruma's own power levels
  give for it. It does not exist.
- **Regression test**: `a_right_follows_its_default` in
  `account/room_admin.rs`.
- **Fixed by**: this entry's commit.

### B1172. 2026-12-26, the page for several rooms shows old values after its side was hidden

- **Found by**: the `shell-reviewer`, before the change landed.
- **Where**: `kyubi-ui`'s `workspace/several/everyone.rs`, unverified
  shell.
- **What goes wrong**: the page stopped hearing of changes in its rooms
  when the account's actor was replaced, when the page was closed and
  opened again, or when a run ended while the other side was shown. It
  went on showing what the rooms had before. Nothing wrong could be
  sent, since each room is read again before its request.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: a workspace walk
  ([W](#checks-the-entries-call-for)) with an account restarted between
  any two steps, judged by "what a page shows is what a new page would
  read". It exists in part.
- **Regression test**: `the_other_side_is_read_again`,
  `a_run_ends_on_the_other_side` and
  `the_rooms_are_read_while_the_page_is_shown`.
- **Fixed by**: this entry's commit.

### B1173. 2026-12-26, the page for several rooms is not told that the account was removed from a room

- **Found by**: the `shell-reviewer`, before the change landed.
- **Where**: `kyubi-matrix`'s `account/several_rooms.rs`, unverified
  shell.
- **What goes wrong**: the page heard of the state events it shows, but
  not of the account's own membership, nor of a space that names one of
  the rooms as its child. The room stayed on the page as one that can be
  changed, and the choice "members of its spaces" kept the old spaces.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: randomised peers
  ([P](#checks-the-entries-call-for)), whose peers remove the account
  and add rooms to spaces, judged by "what a page shows is what a new
  page would read". It does not exist.
- **Regression test**: `a_room_the_account_was_removed_from` and
  `another_space_for_a_room_is_heard_of`.
- **Fixed by**: this entry's commit.

### B1174. 2026-12-26, two topics that differ only in their line breaks look the same in the list of changes

- **Found by**: the `shell-reviewer`, before the change landed.
- **Where**: `kyubi-ui`'s `workspace/several/everyone.rs`, unverified
  shell.
- **What goes wrong**: the list draws a topic on one line and turned
  line breaks into spaces, so a change of the line breaks alone read as
  a change from a text to the same text.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: hostile text
  ([U](#checks-the-entries-call-for)), judged by "two values that differ
  are drawn differently". It does not exist with that rule.
- **Regression test**: `a_topic_is_written_for_all`.
- **Fixed by**: this entry's commit.

### B1175. 2026-12-26, the page for several rooms asks an account that has ended over and over

- **Found by**: a view test,
  `every_entry_does_something_from_several_rooms` (check ledger, the
  same day).
- **Where**: `kyubi-ui`'s `workspace/several/everyone.rs`, unverified
  shell.
- **What goes wrong**: when the account's actor ended the reading, the
  page asked again at once, and the answer to that was the end again. It
  went on for as long as the page was shown.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: an idle soak
  ([S](#checks-the-entries-call-for)) with an account that has stopped,
  judged by a budget on requests a minute. It does not exist.
- **Regression test**: `an_ended_reading_waits_for_the_next_actor`.
- **Fixed by**: this entry's commit.

### B1176. 2026-12-26, the command palette offers acts on ticked rooms that are then refused

- **Found by**: two view tests,
  `every_entry_does_something_from_the_navigator` and
  `every_entry_does_something_without_an_account` (check ledger, the
  same day).
- **Where**: `kyubi-ui`'s `workspace/commands.rs`, unverified shell.
- **What goes wrong**: ticking, opening and marking read were offered
  with no room listed, none ticked or nothing unread, and then did
  nothing but say so.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: the tests that found it, which run
  every entry the palette offers from every kind of place
  ([W](#checks-the-entries-call-for)).
- **Regression test**: the same two tests.
- **Fixed by**: this entry's commit.

### B1220. 2026-12-26, edits of some selected messages stayed when they were deleted

- **Found by**: the shell review (D90) of deleting the selected messages
  (D1011), before it landed.
- **Where**: `kyubi-matrix`'s `account/deleting.rs` and `kyubi-ui`'s
  `workspace/deleting.rs`, unverified shell.
- **What goes wrong**: the edits of a message were deleted only if its
  row said "edited" as the question opened. A message that was edited
  since, or that the account cannot decrypt, lost its first wording and
  kept the later ones readable for whoever asks for them.
- **Since**: the change itself; it never landed. `/delete` finds the
  edits in the history itself.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with rows that change between any
  two steps, over an account that answers from a kept history: of a
  message that is said to be deleted, no event with its text is left.
- **Regression test**: `a_row_takes_its_edits_along`, whose rows say
  nothing of edits any more.
- **Fixed by**: this entry's commit: the edits of every selected message
  are looked up once it is deleted.

### B1421. 2026-12-26, a menu about what was selected acted on the row under it

- **Found by**: another agent, who met the same case in the navigator
  while building several rooms on these ticks (D1020), before it landed;
  reproduced here in the member list and the timeline.
- **Where**: `kyubi-ui`'s `workspace/context_menu.rs`, unverified shell.
- **What goes wrong**: a menu opened with the keys is about everything
  ticked, wherever the selection is. Where all of that left the list
  while the menu was open, choosing an entry first selected the menu's
  row. That is a step of the user's, which ends that the ticks are lost
  (TC-9), so the act took this one row: a ban asked about somebody who
  was never ticked, and a quick reaction went out without a question.
- **Since**: the change itself; it never landed.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with a list that loses rows while
  a menu is open: a press acts on what the menu said it is about, or on
  nothing.
- **Regression test**: `a_menu_of_people_who_left_is_about_nobody`,
  `a_menu_of_messages_that_are_gone_does_nothing`.
- **Fixed by**: this entry's commit: a menu remembers whether it was
  opened about what is ticked, and its entries do nothing once that is
  not so any more.

### B1422. 2026-12-30, no run of an account ends in order, so each start asks for its rooms again

- **Found by**: the shell-reviewer, in the joining of history sharing
  (D1103) with the fetching of old messages (D893), before either
  landed.
- **Where**: `kyubi_matrix::account::actor`, unverified shell.
- **What goes wrong**: the account's links are told whom to tell of the
  rooms it joins, which holds a client. They live on in the account's
  handle, so the last client never went with the actor. The index waited
  2 seconds for it at each stop and noted no orderly end, and the next
  start took it for one after a crash. A paused account's client stayed
  in memory with its session.
- **Since**: never on master.
- **Would have caught it first**: a check over every actor test that no
  client is left once a `Stop` was answered.
- **Regression test**: the tests of `fetching.rs` that start twice,
  which now have the parts for sharing, as every account has.
- **Fixed by**: this entry's commit: the actor takes that back as it
  ends.

### B1423. 2026-12-30, a room made read-only during a long upload still shares its older messages

- **Found by**: the shell-reviewer, reviewing the same joining.
- **Where**: `kyubi_matrix::account::history_share`, unverified shell.
- **What goes wrong**: whether the account may write in the room was
  asked when the user confirmed, and not again after the file's upload,
  though everything else is. Sharing ahead with a space's invitation did
  ask again.
- **Since**: never on master.
- **Would have caught it first**: a test that changes each input of a
  permit while the step before it waits.
- **Regression test**:
  `a_room_made_read_only_during_the_upload_keeps_the_key_here`, since
  2026-12-30.
- **Fixed by**: this entry's commit: it is asked again before the key of
  the file goes out.

### B1424. 2026-12-30, a bot's button is pressed by what it said before an edit

- **Found by**: the shell-reviewer, reviewing the joining of the
  features that waited to land.
- **Where**: `kyubi_matrix::account::actor` and `buttons`, unverified
  shell.
- **What goes wrong**: the message was read before the questions that a
  send asks, which can take a while, so an edit that came meanwhile was
  missed. And whoever waited for a press held the client after its
  account had stopped.
- **Since**: never on master.
- **Would have caught it first**: as B1423's.
- **Regression test**: `an_edit_during_the_questions_of_a_press_counts`,
  since 2026-12-30.
- **Fixed by**: this entry's commit: the message is read after them, and
  what waits for a press ends with the account's actor.

### B1425. 2026-12-30, a room's encrypted state goes to somebody whose verified identity changed

- **Found by**: the shell-reviewer, reviewing the joining of the
  features that waited to land.
- **Where**: `kyubi_matrix::account::read_only`, `room_admin` and
  `resend_state`, unverified shell, and the core's CK-4, for which a pin
  is never encrypted.
- **What goes wrong**: while a member's verified identity is replaced,
  messages are held back (D871). A pin, a new name or topic, and sending
  the state again are not, though a room can have them encrypted since
  D1090. With `encryption.send_to = all-devices` the replaced identity's
  devices get their key. With the default, matrix-sdk refuses to
  encrypt.
- **Since**: D1090, 2026-12-30 on master.
- **Would have caught it first**: a test that sends every kind of event
  into a room with encrypted state while an identity is replaced, and
  looks at who gets a key.
- **Regression test**: `a_state_that_leaves_encrypted_is_held_back`.
- **Fixed by**: this entry's update, 2026-12-30
  ([D1097](architecture.md#decision-records)): the one place that sends
  a room's state asks the core before anything leaves encrypted.

### B1426. 2026-12-30, the settings list Labs twice, and a debug build ends there

- **Found by**: `a11y-linux.yml`, run 52697977152, on the features that
  waited to land, joined.
- **Where**: `kyubi_ui::settings_editor`, unverified shell.
- **What goes wrong**: encrypted room state brought the core's own group
  under Labs, with an order before the modules' groups. The settings of
  threads came between it and the experiments of modules, so the list of
  sections had Labs twice, under one identifier. A release build leaves
  the second out of the accessibility tree. A debug build panics.
- **Since**: never on master.
- **Would have caught it first**: the test that no section comes twice,
  run in a binary that links the app's modules. Kyubi's own tests link
  one module, whose group comes right after the core's.
- **Regression test**:
  `a11y::a_fresh_window_exposes_its_tree_and_takes_press_and_set_value`.
- **Fixed by**: the landing of encrypted room state (D1090) itself:
  every group of Labs comes after all others.

### B1427. 2026-12-30, an offer of older messages that needs no answer asks for a moment

- **Found by**:
  `offers::tests::keys_that_come_late_to_an_open_room_wait`, which
  failed in about one round of eight on Windows on CI.
- **Where**: `kyubi_matrix::account::history_share::offers`, unverified
  shell.
- **What goes wrong**: what is known of an offer's sender was read
  twice, once to decide whether the offer is taken without a question
  (D1107) and once to decide whether it is shown. When the room's
  members came between the two, the notice asked about an offer that was
  taken by itself a moment later. Nothing was taken or kept wrongly.
- **Since**: the sharing of older messages (D1107), 2026-12-30.
- **Would have caught it first**: the same test, repeated on a slow
  machine, or one that changes each input of a decision between two of
  its uses, as for B1423.
- **Regression test**: the test above, which finds it by chance only.
- **Fixed by**: this entry's commit: the facts are read once for both.

### B1428. 2026-12-30, a room that opens asks about older messages that are taken once it is gone to

- **Found by**: the shell-reviewer, reviewing the fix of B1427, and
  `offers::tests::what_came_with_a_space_invitation_is_taken_when_the_room_opens`
  on Windows on CI.
- **Where**: `kyubi_matrix::account::history_share::offers`, unverified
  shell.
- **What goes wrong**: the account hears that a room is open before it
  hears that the user went there, up to about a second before. For a
  room joined more than an hour ago the core answers `WhenOpened` until
  then. The shell shows that like `Ask`, so the notice asks about an
  offer that it takes a moment later, and a press on "Not now" meanwhile
  declines it. The same shows after an invitation to a space was
  accepted, until the homeserver has said whose it was. No key is taken
  wrongly.
- **Since**: the sharing of older messages (D1107), 2026-12-30.
- **Would have caught it first**: a test that opens a room and goes to
  it in the app's order, judged by "an offer that is taken without a
  question is never asked about".
- **Regression test**:
  `what_came_with_a_space_invitation_is_taken_when_the_room_opens`,
  which goes to the room only after it opened,
  `a_room_the_user_left_asks_nothing` and
  `nothing_is_asked_while_the_inviter_is_looked_up`.
- **Fixed by**: this entry's update, 2026-12-31. The account hears when
  the user leaves a room too, and asks about an offer that waits for
  them only while they are there. While the homeserver is asked for the
  inviter's identity nothing is asked about what that answer decides.

### B1429. 2026-12-31, a room opened with the mouse doesn't count as gone to

- **Found by**: the shell-reviewer, reviewing the fix of B1428.
- **Where**: `kyubi_ui::workspace::visits`, unverified shell.
- **What goes wrong**: older messages that come with an invitation to a
  space are taken once the user goes to the room (D1107). A press
  counted for the next frame alone, and a click opens a room as the
  button goes up. Where a frame was drawn while it was down, the press
  went to the room they were in, and the new one counted only with the
  next key or click in it. An account that got another actor, after a
  change of its network settings, say, never heard where the user
  already was. Until then the notice asked by hand for what should have
  come by itself.
- **Since**: the sharing of older messages (D1107), 2026-12-30.
- **Would have caught it first**: a random walk of the workspace that
  draws a frame between a button going down and up, judged by "the
  account knows which room the user is in".
- **Regression test**: `a_room_opened_by_a_click_counts`,
  `the_mouse_counts_only_in_the_room` and
  `the_account_hears_that_the_user_left`.
- **Fixed by**: this entry's commit: the button going up counts in place
  of its going down, for the room it is in or the one it opens, and so
  does the wheel in a room. Another actor is told again.

### B1430. 2026-12-31, a hint's letters stand one below the other, each cut off

- **Found by**: the owner, in the installed build.
- **Where**: `kyubi_ui::workspace::hints` (`render_hints`), unverified
  shell.
- **What goes wrong**: each letter of a hint is on a line of its own,
  and the label is only as wide as the space around its text, so that
  about half of a letter is on it.
- **Since**: the fix of B569 (`07cc2e3b52`, 2026-12-27), which gave what
  holds the labels no size, so that a press goes to what lies under
  them. A text wraps at the width that is there for it, which was none.
- **Would have caught it first**: a check of every frame that a test
  draws, that no text without a space in it has more than one line. The
  tests of hints looked at what is labelled, and not at the labels.
- **Regression test**: `a_label_is_one_line`.
- **Fixed by**: this entry's commit: a label does not wrap.

### B1431. 2026-12-31, the inbox lists rooms where nothing notifies

- **Found by**: the owner, in the installed build.
- **Where**: `kyubi_core::inbox` (IB-6, IB-7), verified, by a rule that
  was wrong.
- **What goes wrong**: after a start, a room that was not looked through
  back to where the user stopped reading had a heading in the inbox,
  under "Mentions" too, whatever its level and whatever its account
  counted there. The heading shows the room's latest message, so the
  inbox looked like a list of every message, with "There may be older
  unread messages" under nearly each.
- **Since**: D434, 2026-12-23.
- **Would have caught it first**: a property test of the inbox over
  rooms with levels and counts, that a room in the list has a message in
  it or a number in the navigator.
- **Regression test**:
  `a_room_that_may_have_older_messages_is_not_listed_for_that`.
- **Fixed by**: this entry's commit (D1145).

### B1432. 2026-12-31, a message that two accounts receive pops up twice

- **Found by**: the owner, in the installed build on Windows.
- **Where**: `kyubi_ui::workspace::notifier` (`Notifier::post`),
  unverified shell.
- **What goes wrong**: the second account's notification takes the place
  of the first, to name both accounts. Windows shows it as a new one, so
  each account in a room pops up by itself.
- **Since**: notifications of several accounts were first merged.
- **Would have caught it first**: a check of the notifier over accounts
  that receive one event with the same settings, that the desktop is
  given one notification. The test there was took two for right.
- **Regression test**:
  `a_shared_notification_does_not_tie_two_user_ids`.
- **Fixed by**: this entry's commit (D1145).
