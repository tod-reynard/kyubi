# Audit RT: components 16, 37 and 39

At b8a11795. No build was run; every finding rests on reading and on
values worked by hand or in a script of mine.

## Coverage

- `rich_text.rs`: `Limits::standard`, `RichText::tokens`,
  `RichText::shortened`, `RichText::is_empty`, `sanitize`, the spec
  functions under them, and the statements of the public lemmas.
  `luminance` (crate-internal, used by `theme`).
- `theme.rs`: `meets`, `contrast_findings`, and the statements of the BC
  lemmas.
- `custom_event.rs`: `applied_edit`, `reaction_row`, and the statements
  of the CE lemmas.
- Shell callers: `kyubi-ui`'s `html.rs` and `workspace/rich_rows.rs`.
  `theme` and `custom_event` have no caller outside tests.
- Not covered: proof bodies; the link and `mxc://` parsers the sanitizer
  calls (component 4).

## Findings

### RT-1. WRONG. A spoiler nested 32 nodes deep is shown in the clear

- **Where:** `spec_step`, crates/kyubi-core/src/rich_text.rs:1336
  (`run.depth >= limits.max_depth`), so `sanitize` (3244).
- **Design:** "a message whose formatted body names `data-mx-spoiler`
  [...] never shows its `body` until the panel reveals it [...]; once
  read, its label and snapshot text are the parsed text with each
  spoiler read as "(spoiler)"" (docs/ui-and-keyboard.md, Rich text,
  Spoilers).
- **Input:** 32 nested `<div>`, then
  `<span data-mx-spoiler>secret</span>`, under `Limits::standard()`.
- **Spec gives:** the element at the limit "keeps only its content"
  whatever its kind, so the output has `Text("secret")` and no
  `Spoiler`. `rich_rows.rs` masks only what has that node: the row draws
  "secret", its label and snapshot say it, `timeline::ToggleSpoilers`
  answers "the message has no spoilers", and the `>` quote puts the text
  into the composer to be sent.
- **Wanted:** text inside a spoiler is never kept without its spoiler.
  The cap sentence ("deeper content flattened into its parent block")
  and the spoiler sentence conflict here; "never" is the stronger.
  Matrix v1.19 allows 100 levels, so such a body is legal, if rare.
- **Confidence:** high on the behaviour, medium-high that the design
  wants otherwise.
- **Wrong body:** none; the contract is an equality, so the fault is in
  the spec function.
- **Known:** no. Q326 notes that a message whose spoiler markup the
  sanitizer dropped takes no toggle, not that its text then shows.

### RT-2. WRONG. A body that leaves only empty nodes counts as not empty, and the row is blank

- **Where:** `RichText::is_empty`, rich_text.rs:2093
  (`empty == (models().len() == 0)`); HS-8.
- **Design:** "Without `formatted_body`, or when sanitizing leaves
  nothing, `body` is shown as plain text" (docs/ui-and-keyboard.md, Rich
  text, Fallback).
- **Input:** `<p><img src="https://example.org/cat.png" alt="cat"></p>`
  with `body` "cat"; or `<p></p>` with any `body`.
- **Spec gives:** `[Open Paragraph, Close]`, so `is_empty()` is false.
  `prepare` returns a `Prepared` with no block and `render_body` draws
  an empty column: the reader sees a message with no text, while its
  accessible label says `body`. A generic-fallback row shows "" where it
  should say "Formatted text with nothing to show".
- **Wanted:** empty whenever the output has nothing to draw (no text
  run, image, break or rule). Whether white space alone is something to
  draw needs saying too.
- **Confidence:** high on the behaviour; medium-high on the reading of
  "leaves nothing".
- **Wrong body:** none (equality).
- **Known:** no.

### RT-3. DOUBT, shell. A kept colour is adjusted for a background it is often not drawn on

- **Where:** `spec_span` / `spec_adjust`, rich_text.rs:1076 and 752;
  `background(&self.tokens)`,
  crates/kyubi-ui/src/workspace/rich_rows.rs:742.
- **Design:** "adjusted to keep 4.5:1 contrast against the theme's
  background" (docs/ui-and-keyboard.md, Limits). The field the shell
  fills is documented as "The background a message is drawn on"
  (`Theme::background`, rich_text.rs:1781).
- **Input:** dark theme, a colour the rule turns into `#b06c83`: 4.50:1
  on `bg` `#16181d`.
- **What happens:** the shell always passes `bg`, but draws the text on
  `accent_bg` `#1f3354` in a selected row, in inline code, in a code
  block and in a revealed spoiler. There the ratio is 3.20:1 (light
  theme, worst found: 4.13:1).
- **Wanted:** unclear. The literal sentence is met. HS-7 drops
  `data-mx-bg-color` because text "would be drawn on a background the
  adjustment did not see", and kyubi's own fills are the same case. For
  the owner: adjust against every fill a message's text is drawn on, or
  accept it.
- **Confidence:** high on the values, medium that it is unwanted.
- **Wrong body:** none.
- **Known:** no. Q142 asks about a message's own background colours, not
  about kyubi's fills.

### RT-4. WEAK. `user_colors` is never checked, though the design says this component checks it

- **Where:** `ThemeColours` and `spec_checked`,
  crates/kyubi-core/src/theme.rs:233 and 74.
- **Design:** "Every colour in `user_colors` is checked by
  `kyubi-core::theme` (`BC-1` to `BC-5`) for 4.5:1 text contrast against
  `background` and `surface`" (docs/ui-and-keyboard.md, User colours,
  proposed 2026-12-09).
- **Input:** a theme whose `user_colors` holds `#777777` with a white
  `background` (4.48:1).
- **Spec gives:** no way to pass the list, and BC-2 says "Nothing else
  is checked", so no finding.
- **Wanted:** a finding for that colour on each of the two surfaces. The
  section is younger than the component and says "is checked" of
  something that is not.
- **Confidence:** high on the mismatch. No user effect until user
  colours are built.
- **Wrong body:** none; the input is missing from the type.
- **Known:** yes, TODO.md, "Deterministic hashed user colours from theme
  palette" (open; its done condition adds `user_colors` to the check).

### RT-5. DOUBT. The focus indicators are not held against every colour they are adjacent to

- **Where:** `spec_checked`, theme.rs:74.
- **Design:** "Both indicators must reach 3:1 contrast against adjacent
  colours [...]; the theme validator checks this", after "The focused
  tab group gets a 1 px accent frame and an active-coloured tab bar"
  (docs/ui-and-keyboard.md, Focus rules).
- **Input:** `focus_ring` and `selection` both `#0969da`, the four
  surfaces white.
- **Spec gives:** no finding for the pair, yet a focus ring inside a
  selected row is invisible. The accent frame runs beside the
  active-coloured tab bar, whose colour is not among the validator's
  inputs either.
- **Wanted:** unclear, since the design names neither the tab bar's
  token nor the fills. verification.md reads "adjacent colours" as the
  four surfaces.
- **Confidence:** medium.
- **Wrong body:** none.
- **Known:** in part, Q177: it asks whether `selection` and `hover`
  should be checked, not whether the indicators are held against them.

### RT-6. WRONG, minor. A code language is lost when the class attribute holds a second class

- **Where:** `spec_language`, rich_text.rs:866.
- **Design:** "`code` with `language-*` classes"
  (docs/ui-and-keyboard.md, Allowlist); Matrix v1.19: "`class` (only
  classes which start with `language-` for syntax highlighting)". Both
  filter the classes of a list.
- **Input:** `<code class="language-rust hljs">`.
- **Spec gives:** `None`, as the space is outside the language alphabet.
  HS-2's "and nothing else" is the author's reading.
- **Wanted:** `Some("rust")`, the other class dropped.
- **Confidence:** medium-high. No visible effect today: the renderer
  does not read the language.
- **Wrong body:** none (equality).
- **Known:** no.

### RT-7. DOUBT, minor. A list's `start` that is negative or longer than nine digits is dropped

- **Where:** `spec_start`, rich_text.rs:840.
- **Design:** "`ol` with `start`" (docs/ui-and-keyboard.md, Allowlist).
  Matrix (since v1.18): clients that number lists "MUST also support the
  `start` attribute in order to prevent loss of meaning of a message".
- **Input:** `<ol start="-1">`, a valid HTML integer.
- **Spec gives:** `None`, and the renderer numbers the list from 1
  instead of -1.
- **Wanted:** -1, or the owner's word that only zero and positive starts
  count. `Option<u64>` cannot hold it.
- **Confidence:** medium that it matters.
- **Wrong body:** none (equality).
- **Known:** no.

### RT-8. WEAK, minor, shell. The text of a `style` or `script` inside an SVG is shown

- **Where:** `tag_name`, crates/kyubi-ui/src/html.rs:225, feeding
  `spec_classify`, rich_text.rs:1124.
- **Design:** "`mx-reply` is stripped together with its content, as are
  `script` and `style`" (docs/ui-and-keyboard.md, Allowlist).
- **Input:** `<svg><style>.a{fill:red}</style></svg>hi`.
- **What happens:** the shell names the element `svg:style`, the core
  knows only `style`, and the row reads ".a{fill:red}hi". Nothing runs
  and nothing is fetched; it is stray text.
- **Wanted:** the content dropped.
- **Confidence:** medium-high, from reading html5ever's handling of
  foreign content; not run.
- **Wrong body:** none.
- **Known:** no.

### RT-9. DOUBT. Someone else's reaction can renumber the groups between the look and the key

- **Where:** `spec_earlier` and `spec_row`,
  crates/kyubi-core/src/custom_event.rs:62 and 204.
- **Design:** "`1` … `9` | toggle the nth existing reaction"
  (docs/ui-and-keyboard.md, TimelineEvent). The order is not stated.
  CE-9's reason for this order is that no group should move "between the
  look and the key press when someone else reacts".
- **Input:** a row of 👍 (arrived) and the account's own ❤ (still on its
  way), then another user's 🎉 arrives. Or any reaction whose server
  dated it 0.
- **Spec gives:** 👍, ❤ becomes 👍, 🎉, ❤, so `2`, meant to take back ❤,
  sends 🎉. A reaction dated 0 puts its group first and moves every
  other.
- **Wanted:** for the owner. The order gives the stated reason only for
  reactions dated after all others, and the sending server picks the
  date. Binding the key to the group the user saw would settle both in
  the shell.
- **Confidence:** high on the values, medium that it matters. Nothing
  calls the function yet.
- **Wrong body:** none; CE-11 makes the row unique.
- **Known:** in part, Q224 (1): it asks about the order, and says a
  later reaction moves nothing; neither case here is in it.

## Considered and dropped

- Fail-closed classification: every scheme, remote `img`, `font`, event
  handler and unknown tag tried comes out as the design says.
- Dropped elements, unbalanced `Close`, void elements: counters followed
  through `<mx-reply>a<br>b</mx-reply>c`; right.
- Text cut: `spec_cut` at 65,535 inside a three-byte character steps
  back to its start; right.
- The luminance table, in spec and exec, equals the rounded sRGB
  function at all 256 values. Rounding lets a pair at 4.4977:1 pass;
  verification.md says so.
- Adjustment loses hue, and `data-mx-bg-color` is not kept: disclosed,
  Q142.
- A span with both `data-mx-spoiler` and `data-mx-color` loses its
  colour: the design is silent. For the owner, harmless.
- `data-mx-maths` is not kept though the allowlist names it: the list
  limits and does not oblige, and the element's fallback text stays.
- Alternative texts, link targets and spoiler reasons are outside HS-5's
  text limit: the design counts text runs only, and the event's size
  bounds them.
- Blocks flattened at the depth limit run together without a break ("ab"
  from two paragraphs): the design asks for flattening and is silent on
  separators.
- The shell passes `high_contrast: false` always: no high-contrast theme
  exists yet. It must change with them.
- `text_disabled` at 4.5:1, text on `code_background`, and the danger,
  warning and success colours unchecked: disclosed, Q177.
- Order and uniqueness of `contrast_findings`, any number of account
  colours: exact.
- Validity of an edit: the six Matrix conditions, the redactions and the
  encryption rule are all there and agree with the v1.19 text and with
  matrix-sdk-common 0.20.0. An invalid newest edit does not hide a valid
  older one.
- An undecryptable later edit is passed over without notice: disclosed,
  Q223 (3).
- An event held twice with different facts (one copy redacted) lets the
  stale copy count: verification.md puts deduplication on the service,
  and the core has no better input than the ID.
- Two reactions of the account's own with one key: `mine` names the
  earliest, so taking it back leaves the other. Servers refuse the
  duplicate; the toggle rule, not yet written, must redact both.
- Reactions on state events are counted: Matrix allows them.
- Grouping by key alone, no row for a redacted item, variation
  selectors: disclosed, Q224.
- custom_event.rs's module doc still calls Q49 unsettled; it was
  answered on 2026-12-14. A stale comment, no finding.
- `theme` and `custom_event` have no finding of class WRONG.
