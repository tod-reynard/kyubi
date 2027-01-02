# GPUI in kyubi

This is the kyubi-specific companion to the generic
[gpui skill](../../.agents/skills/gpui/SKILL.md). An agent loads the
skill for GPUI itself: the API facts, the gotchas, where to read the
pinned source. It reads this document for the choices kyubi has made on
top: the pinned versions, which crate holds what, the names kyubi uses,
worked examples in kyubi's terms, and the traps that exist only because
of kyubi's design. Where this document and the skill disagree on a kyubi
matter, this document and the design records it links win. Where they
disagree on what GPUI does, the pinned source wins, as the skill says.

Status: **built in part**, checked 2026-12-18. `kyubi-ui` holds the GPUI
shell since milestone M1 (2026-11-30) and the feature crates' views
since 2026-12-03 ([milestones.md](../milestones.md)); drift between this
file and the code is fixed in the same commit that finds it
([AGENTS.md, Skills](../../AGENTS.md#skills)). A convention here is
**proposed** unless it names an accepted D-record. Status words follow
[AGENTS.md](../../AGENTS.md#changing-the-design). The design itself is
in [ui-and-keyboard.md](../ui-and-keyboard.md),
[architecture.md](../architecture.md) and
[testing-and-automation.md](../testing-and-automation.md). This document
links to them rather than restating them, and states only what an
implementer needs at the keyboard. Snippets are illustrative and
**unchecked against a compiler**, and the kyubi types and `kyubi-core`
functions they call may differ from those in the code.

## Contents

- [Pins and the one GPUI](#pins-and-the-one-gpui)
- [Crate placement](#crate-placement)
- [Startup](#startup)
- [Decisions go to kyubi-core](#decisions-go-to-kyubi-core)
- [Panels, contexts and AccountHandle](#panels-contexts-and-accounthandle)
- [The workspace and its docks](#the-workspace-and-its-docks)
- [Actions, key contexts and keymaps](#actions-key-contexts-and-keymaps)
- [Focus](#focus)
- [The timeline](#the-timeline)
- [Images](#images)
- [Selecting text](#selecting-text)
- [The composer](#the-composer)
- [Emoji faces](#emoji-faces)
- [Appearance and themes](#appearance-and-themes)
- [Accessibility](#accessibility)
- [gpui-component pieces](#gpui-component-pieces)
- [Testing](#testing)
- [Bumping GPUI](#bumping-gpui)
- [Review checklist additions](#review-checklist-additions)

## Pins and the one GPUI

Kyubi depends on GPUI through the official crates.io release that
gpui-component pins exactly
([D137](../architecture.md#decision-records), accepted 2026-12-21,
superseding D2's `gpui-pre` snapshot). The versions below were recorded
in [dependencies.md](../dependencies.md#kyubi-ui-gpui-and-components) on
2026-12-21. Check them there, and against the crates.io API, before
relying on them.

| Crate | Pin | Notes |
|---|---|---|
| `gpui` | `=0.3.0`, from `zed-industries/gpui` commit `531fd5d` | the only GPUI in the graph |
| `gpui_platform` | `=0.3.0`, features `font-kit`, `wayland`, `x11` | used only by the `kyubi` binary, for `application()` |
| `gpui_util` | `=0.3.0` | used by the vendored `gpui_tokio` |
| `gpui-component`, `gpui-base` | `=1.0.0` | `kyubi-ui` only; default features (their `gpui-pre` feature now selects the official `gpui`); never the `gpui-fast` feature |

The workspace alias is `gpui = "=0.3.0"`. `deny.toml` bans `gpui-pre`,
`gpui-pre-platform`, `gpui-pre-util`, `gpui-unofficial`, `gpui-fast` and
`gpui-ce`. The skill's first-move grep
(`grep -A2 -E '^name = "gpui[a-z_-]*"$' Cargo.lock`) should show `gpui`,
`gpui-macros` and the `gpui_*` crates at one version, `gpui-component`,
`gpui-base`, `gpui-component-macros` and `gpui-kit-assets`, and one
`gpui-pre-macros` (0.3.16, which gpui-component and gpui-base 1.0.0
still derive with), all from the crates.io registry. Any other
`gpui-pre*`, a `gpui-unofficial`, `gpui-fast`, `gpui-ce` or `gpui-kit`
package, or a `git+` source, is a defect.

Two calls changed shape with 0.3.0 and kyubi depends on both:
`App::open_window` returns a `Task` whose build closure is `'static`, so
`kyubi_ui::open_main_window` returns a task too (of a `MainWindow`,
whose `Stage` holds the active profiles' workspaces, D240) and the
binary's start continues when it resolves; and
`Window::is_action_available_in` takes `cx` and counts app-wide action
handlers, which the automation endpoint's `do --panel` check inherits.

## Crate placement

The [crate map](../architecture.md#crate-map) decides where GPUI code
lives. What that means while writing it:

- **`kyubi-ui`** holds every GPUI view: the workspace, panels, room
  list, timeline, composer, palette, which-key overlay, settings and
  keymap editors, themes. It also hosts the views that feature modules
  enable but that need its components: the thread panel, thread list and
  space browser ([Views](../ui-and-keyboard.md#views)). It is the only
  crate that depends on `gpui-component` and `gpui-base`
  ([D2](../architecture.md#decision-records)).
- **`kyubi-feature-api` and every `kyubi-feature-*` crate** declare the
  `gpui` workspace alias directly, because `actions!`, `derive(Action)`
  and `#[gpui::test]` expand to literal `gpui::` paths. Modules draw
  with plain GPUI elements and the widget-kit trait that
  `kyubi-feature-api` defines and `kyubi-ui` implements
  ([features-and-mscs.md](../features-and-mscs.md#the-featuremodule-trait)).
  A module that needs a gpui-component widget gets its view hosted in
  `kyubi-ui`. It never adds gpui-component to its own crate.
- **`gpui_tokio`** is vendored at `crates/gpui_tokio`, copied from Zed's
  `crates/gpui_tokio` at the commit that published the pinned `gpui`
  (`d68056d` for 0.3.0; GPUI's own repository does not hold it), with
  its Apache-2.0 notice and an origin comment
  ([dependencies.md](../dependencies.md#gpui_tokio-vendored);
  [D21](../architecture.md#decision-records), accepted). Take it from
  Zed, not from another client that also vendored it: theGrid did, and
  its origin record would then name the wrong source
  ([research/gpui.md](../research/gpui.md#8-async-executors-tokio-v)).
  It compiles with only the renames (the first MSVC build, 2026-11-29,
  [Q52](../open-questions.md#settled-by-a-test-or-prototype)).
- **`kyubi-core`** never sees a GPUI type. `kyubi-ui` converts GPUI
  values to plain data at the boundary
  ([below](#decisions-go-to-kyubi-core)).
- **`kyubi-automation`** reads the hooks described under
  [Testing](#testing). It does not define them.
- **Zed's GPL crates** (`ui`, `workspace`, `theme`, `settings`,
  `picker`, `which_key`, ...) are never Cargo dependencies: they need
  GPUI at Zed's commit, not the `gpui-pre` snapshot. The pieces kyubi
  takes are adapted into its own crates under
  [D21](../architecture.md#decision-records) and
  [D24](../architecture.md#decision-records) (both accepted), with
  notices kept and origins recorded; the source for a public build is
  [Q4](../open-questions.md#settled-by-a-test-or-prototype). theGrid and
  Huddle (GPL-3.0) may be adapted the same way, and Huddle's rich-text
  rendering is D24's reference for the timeline's HTML conversion.

## Startup

The `kyubi` binary creates one multi-thread tokio runtime and hands its
handle to `gpui_tokio::init_from_handle`. It never calls
`gpui_tokio::init`, which would create a second runtime
([Runtimes and threads](../architecture.md#runtimes-and-threads)). The
vendored bridge's dependencies are the `gpui` alias, `gpui_util`,
`anyhow` and the workspace's tokio.

```rust
// Illustrative; GPUI calls adapted from gpui-pre/examples/hello_world.rs.
// Unchecked against a compiler.
fn run(tokio: tokio::runtime::Handle) {
    // `kyubi_ui::platform` puts the emoji faces under GPUI's text (D640).
    let platform = kyubi_ui::platform::with_emoji_faces(gpui_platform::current_platform(false));
    gpui::Application::with_platform(platform).run(move |cx: &mut gpui::App| {
        gpui_component::init(cx);                 // before any window, and before kyubi's keymap
        gpui_tokio::init_from_handle(cx, tokio);  // kyubi owns the runtime
        kyubi_ui::keymap::load_all(cx);           // snapshot component bindings, then layer kyubi's
        // open the window with the last saved layout, root view wrapped in
        // gpui_component::Root; `open_window` returns a Task (gpui 0.3.0),
        // so whatever needs the window continues in a spawned task
    });
}
```

Two calls never appear:

- `Application::with_http_client`. GPUI's client stays `NullHttpClient`
  so that no view can fetch a URL
  ([Shape of the system](../architecture.md#shape-of-the-system),
  boundary 3). Whether gpui-component fetches URLs itself is
  [Q42](../open-questions.md#settled-by-a-test-or-prototype).
- `Application::new_inaccessible`. Kyubi keeps AccessKit on
  ([Accessibility](../ui-and-keyboard.md#accessibility)).

## Decisions go to kyubi-core

Under [D15](../architecture.md#decision-records) (accepted), a GPUI
handler converts, calls a `kyubi-core` function and carries out the
answer.
[What kyubi-core decides](../ui-and-keyboard.md#what-kyubi-core-decides)
is the full list of placements. The ones a GPUI handler is most often
tempted to compute itself:

| Tempting in the view | Goes to `kyubi-core` as |
|---|---|
| Picking a focus target from element bounds | `focus_move` over the layout tree's integer geometry |
| Picking the tab group an open lands in | the `open` edit over the workspace, opening panel, context key and kind of open |
| Filtering or grouping `possible_bindings_for_input` for which-key | the which-key entries function ([example](#which-key)) |
| Assigning hint labels | the hint-label function ([Hint mode](../ui-and-keyboard.md#hint-mode)) |
| Ranking palette or switcher entries | the ranking function, over case-folded strings |
| Mapping a `VectorDiff` to a `ListState` call, or deciding to back-paginate | the timeline functions ([example](#the-timeline)) |
| Light or dark | `kyubi-core::appearance` ([below](#appearance-and-themes)) |
| Whether a receipt or typing notice goes out, and from which account | the receipt permit ([verification.md](../verification.md#9-sending-account-checks)) |
| Which announcements to speak | the announcement policy ([below](#announcements)) |

What stays in `kyubi-ui` is GPUI calls and rendering plus the
[exception classes](../verification.md#exception-classes): pixel
geometry before rounding (EX-1), text shaping (EX-2), Unicode case
folding (EX-3), and async control flow (EX-4). A comment at the code
names the class by ID. Timers fall under EX-4: a stored
`background_executor().timer(…)` task waits, and when it fires the view
asks the core again with the elapsed time as input. The timer never
decides on its own.

If the core function a handler needs does not exist yet, add it with its
property in [verification.md](../verification.md) or leave an open,
failing item. Never write a stand-in in the view to be moved later.

## Panels, contexts and AccountHandle

A panel is created with its context and keeps it for life. The context
is (account, room), (account, space), (account, room, thread root), or a
set of accounts for views such as the navigator's all-accounts view
([glossary](../architecture.md#glossary)). Actions, settings lookups,
receipts and typing resolve their account from the focused panel's
context. There is no "current account" global
([D11](../architecture.md#decision-records), proposed;
[Focus rules](../ui-and-keyboard.md#focus-rules)). The type name for a
panel's context is not designed yet. The skill's examples call it
`PanelContext`.

Views reach accounts only through the `AccountHandle` trait. No view
holds a `matrix_sdk::Client`, a tokio handle or an SDK stream. Commands
go out through the handle. `Vec<VectorDiff<TimelineRow>>` batches and
status values come back over channels
([Runtimes and threads](../architecture.md#runtimes-and-threads)). The
handle's methods are not defined yet. Timeline items cross as kyubi's
own `TimelineRow`, converted by the account actor, because
matrix-sdk-ui's `TimelineItem::new` is `pub(crate)`, so neither kyubi
nor a test fake can build one
([What the timeline stream carries](../ui-and-keyboard.md#what-the-timeline-stream-carries)).

A panel view in kyubi's terms:

```rust
// Illustrative: PanelContext and AccountHandle are not designed yet.
// Unchecked against a compiler.
actions!(room_info, [ToggleDetails]);

pub struct RoomInfoView {
    panel_id: PanelId,               // from the core's workspace; stable element IDs derive from it
    context: PanelContext,           // (account, room); set at construction, never changed
    account: Rc<dyn AccountHandle>,  // the only route to the account actor
    focus_handle: FocusHandle,
    expanded: bool,
}

impl Render for RoomInfoView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(("panel", self.panel_id.raw()))               // from the PanelId, never a room ID
            .key_context("RoomInfo")                         // view's key context from the Views table
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::toggle))
    }
}
```

## The workspace and its docks

The workspace is `kyubi-core` data: its regions (the free centre and the
left, right and bottom docks), the layout tree in each, the panels in
them and the links between them
([D8](../architecture.md#decision-records),
[D17](../architecture.md#decision-records), both accepted). `kyubi-ui`
reconciles GPUI entities from it after every edit. The reconcile
mechanics are in
[Reconcile into GPUI entities](../ui-and-keyboard.md#reconcile-into-gpui-entities):
the `Workspace` entity owns the core's `Layout`, a version counter and
the `PanelId` to `PanelEntry` map.

What an implementer must hold to:

- **No layout state in an entity.** Split sizes, tab order, panel
  membership, dock size and visibility, and links are never stored in a
  GPUI entity or in gpui-component's `DockArea`, `PaneTree` or
  `DockAreaState`.
- **Views never decide placement.** Where an open lands, whether it
  focuses an existing panel or replaces a preview, where a thread opens,
  what a filter link filters, and every move between regions are core
  edits
  ([Where an open lands](../ui-and-keyboard.md#where-an-open-lands),
  [Navigation panels and links](../ui-and-keyboard.md#navigation-panels-and-links)).
- **`render` draws what the core says.** Which docks are drawn and at
  what size come from the core's `dock_extents`, in text units that
  `kyubi-ui` converts to pixels. Auto-hide, the narrow-window yield and
  zoom are core answers ([Regions](../ui-and-keyboard.md#regions)).
- **Drags that resize make an edit for each move**
  ([D161](../architecture.md#decision-records)). A divider drag turns
  where the pointer is in the split's drawn bounds into a weight and
  makes one `resize` edit; a dock-edge drag turns it into whole text
  units and makes one `resize_dock` edit (`workspace/dividers.rs`).
  Neither keeps where the drag began. The conversion is EX-1 and the
  clamping is the core's. The handle is a GPUI drag (`on_drag` with an
  empty view), so `escape` ends it, at the size it has reached.
- **Module views follow the gate.** A feature module's view is offered
  only while the core's gate evaluation says the module's gate is open
  for the panel's context.

**Directional focus.** `ctrl-w h/j/k/l` calls the core's `focus_move` on
the tree's integer geometry. It never hit-tests pixels. Zed's
`PaneGroup::find_pane_in_direction` hit-tests pixels, so it is no model,
even though D21 would allow adapting it. A move across the centre never
stops in a dock. At the centre's edge it may step into the dock on that
side (the core's `edge_step`, off when
`controls.keyboard.focus_enters_docks` is false). The handler adds no
fallback when the core finds no target
([Directional focus](../ui-and-keyboard.md#directional-focus)).

**"Dock" means two things.** In gpui-base, a dock is its `PaneTree` and
`DockArea`. In kyubi, a dock is a region of the workspace
([glossary](../architecture.md#glossary)). No gpui-base dock type holds
any of kyubi's dock state. Kyubi's tree differs from gpui-base's on
purpose: integer weights, generational IDs in a flat arena, Verus-proved
edits and directional focus. gpui-base's normalization is still a useful
reference for the reconcile step
([What gpui-component's dock is and is not used for](../ui-and-keyboard.md#what-gpui-components-dock-is-and-is-not-used-for)).

## Actions, key contexts and keymaps

**Every behaviour is a named action** with a key binding, reachable from
the palette. Every mouse handler dispatches a registered action, and a
new button or drag target ships with its action in the same change
([Requirements covered](../ui-and-keyboard.md#requirements-covered), R2;
[Mouse gestures](../ui-and-keyboard.md#mouse-gestures-and-their-keyboard-equivalents)).
The same registry is the automation surface that `kyubi-ctl actions`
lists and `kyubi-ctl do` dispatches
([D25](../architecture.md#decision-records), accepted, which keeps D19's
rule).

**The mouse has its own side**
([D200](../architecture.md#decision-records)). What ordinary use needs
is reached by a click where people look for it: a button, on hover or
always, or the right-click menu of the thing it acts on. An action that
only a power user wants may be a key and a palette entry alone
([For newcomers and power users alike](../ui-and-keyboard.md#for-newcomers-and-power-users-alike)).

**Names** are `namespace::Name`, as in the
[glossary](../architecture.md#glossary). A feature module's actions, and
its keymap fragment's bindings, use only the module's own namespace
([Feature-module bindings](../ui-and-keyboard.md#feature-module-bindings)).

**Key contexts** are listed in
[Key contexts](../ui-and-keyboard.md#key-contexts) and the
[Views](../ui-and-keyboard.md#views) table: `Workspace`, `TabGroup`,
`Panel` (with `view=`, `region=` and `preview`), `Navigation`,
`RoomList`, `Timeline`, `TimelineEvent`, `Composer`, `ThreadPanel`,
`Palette`, `HintMode` and the rest. Context values never carry an MXID,
room ID or `acct-id`. Two kyubi rules shape every binding:

- A binding whose first keystroke is a printable key without `ctrl`,
  `alt` or `cmd` carries `!Input` in its predicate.
- Every `ctrl-w` sequence is bound `TabGroup && !Input`. Overrides of
  gpui-base's `Input` bindings are written `Composer > Input`,
  `Palette > Input` or `RoomList > Input`, and kyubi's layers are bound
  after `gpui_component::init` so they win at equal depth.

The reasons, and the four rules for multi-stroke sequences under GPUI's
fixed 1 s timeout, are in
[Multi-stroke sequences and the 1 s timeout](../ui-and-keyboard.md#multi-stroke-sequences-and-the-1-s-timeout).
Q43 is still open there; Q109 was answered by a test on 2026-12-14.

**Feature-module gating.** Fragments are installed for every compiled-in
module whose flag is on. A view registers a module's action listeners
only when the core's gate evaluation says the gate is open for that
panel's context. The view never tests spec versions, flags or room state
itself
([Feature-module bindings](../ui-and-keyboard.md#feature-module-bindings);
gate evaluation is a core decision,
[glossary](../architecture.md#glossary)).

### Shifted digits

How a chord of `shift` and a digit reaches the keymap, read in the
pinned `gpui-pre` 0.3.14 sources on 2026-12-18 and not tried on a
keyboard ([Q344](../open-questions.md#for-the-user)):

- **Linux** (`gpui-pre-linux`, `linux/platform.rs`,
  `keystroke_from_xkb`): the key is the keysym's character, `!` for
  `shift-1` on a US layout, and `shift` is dropped for a one-character
  key with no case. The keyboard mapper is `DummyKeyboardMapper`, so a
  binding is matched as written: `ctrl-shift-1` never matches, `ctrl-!`
  does.
- **macOS** (`gpui-pre-macos`, `events.rs`, `parse_keystroke`): with
  `shift` and a key that is not a lowercase letter, the key is the
  shifted character and `shift` is dropped, so `cmd-shift-1` arrives as
  `cmd-!`. Its mapper changes a binding only for key equivalents, which
  kyubi does not ask for (`KeyBinding::load(.., false, ..)`). macOS
  keeps `cmd-shift-3` to `-5` for screenshots by default.
- **Windows** (`gpui-pre-windows`, `keyboard.rs`, `get_keystroke_key`
  and `WindowsKeyboardMapper::map_key_equivalent`): an event of `shift`
  and a digit (or an OEM key) arrives as the layout's shifted character
  with `shift` dropped, and `KeyBinding::load` maps a binding's key
  through the layout the same way, so `ctrl-shift-1` and `ctrl-!` both
  load as `ctrl-!` on a US layout and as the layout's own shifted `1`
  elsewhere. GPUI notes that `ctrl-shift-0` cannot be triggered on
  Windows.
- **Tests** run on GPUI's test platform with `DummyKeyboardMapper` and
  `simulate_keystrokes` parses what it is given, so a test proves that a
  binding is there for both forms, not what a platform reports.

So `kyubi`'s shifted digit chords are bound as written and, on Linux,
again with the US layout's shifted character (`keymap.rs`, `list_rows`).
Linux on other layouts reports other characters, which neither form
matches. Since D119 (2026-12-20) Windows has the written form alone: the
layout mapping already makes it match, and a typed form such as `ctrl-@`
would map to the key that types `@`, which is `AltGr` (`ctrl-alt`) on
German and other layouts. Since D860 (2026-12-23) the only such chords
are `alt-shift-1` … `alt-shift-9`, which open rooms; macOS has none. The
keymap is built for the system `cx.platform_info().os` names
(`keymap::defaults_for`), so a test can walk each system's table.

### Which-key

The overlay design is in
[Which-key overlay](../ui-and-keyboard.md#which-key-overlay). The show
delay is the setting `controls.keyboard.which_key_delay`, proposed
default 300 ms
([configuration.md](../configuration.md#initial-registry-outline)). It
is unrelated to GPUI's fixed timeout. The grouping is adapted from Zed's
`which_key` under [D24](../architecture.md#decision-records) (accepted),
with the grouping in the core and the rendering in `kyubi-ui`. The
intended shape of the call:

```rust
// Illustrative: the kyubi-core function and the plain-data types are not designed yet.
// GPUI calls from gpui-pre src/app/context.rs and src/window.rs. Unchecked against a compiler.
let sub = cx.observe_pending_input(window, |this: &mut Workspace, window, cx| {
    let Some(keys) = window.pending_input_keystrokes() else {
        this.which_key = None;
        cx.notify();
        return;
    };
    let pending: Vec<String> = keys.iter().map(keystroke_text).collect();   // conversion
    let candidates: Vec<PendingBinding> = window
        .possible_bindings_for_input(keys)
        .iter()
        .map(PendingBinding::from_gpui)                                    // conversion
        .collect();
    this.which_key = kyubi_core::which_key::entries(                        // decision
        &pending, &candidates, &this.key_groups, this.pending_elapsed_ms(), this.delay_ms,
    );
    if this.which_key.is_some() && window.pending_input().and_then(|p| p.timeout()).is_some() {
        window.set_pending_input_timeout_paused(&cx.entity(), true, cx);
    }
    cx.notify();
});
```

The overlay never takes focus, because pending input belongs to the
focus it started in.

### Palette and switcher

The palette and the quick switcher are built on Zed's `picker` core,
adapted under [D24](../architecture.md#decision-records) item 2, with
Zed's `fuzzy` as the reference for the core's integer-scored ranking
(item 5). Availability is checked against the focus the palette will
restore, entries carry preset arguments, and the order is the core's
([Command palette](../ui-and-keyboard.md#command-palette)). Bindings are
rendered with gpui-component's `Kbd`.

### The keymap loader

The file format, values, layers and schema are designed in
[User keymap files](../ui-and-keyboard.md#user-keymap-files). For the
implementer:

- **Origin.** Zed's `keymap_file.rs` (GPL-3.0-or-later) may be adapted
  for action-schema generation and binding validation
  ([D24](../architecture.md#decision-records) item 3,
  [D21](../architecture.md#decision-records)), keeping its notices and
  recording its origin (crate, commit, path). Its code is bound to Zed's
  settings crates and to GPUI at Zed's commit, so it is adapted, never
  depended on
  ([research/gpl-zed-crates.md](../research/gpl-zed-crates.md)).
- **Where the parts go.** Parsing JSONC, YAML and TOML is
  `kyubi-settings`' work, through its format adapters. Building bindings
  needs GPUI (`App::build_action`, `KeyBindingContextPredicate::parse`,
  the fallible `KeyBinding::load`), and so does schema generation
  (`App::action_schemas`). The crate map puts "the keymap loader" in
  `kyubi-ui`, D24 item 3 puts it in `kyubi-settings`, and
  `kyubi-settings` has no `gpui` dependency in the crate map. The design
  has not settled which crate makes the GPUI calls.
- **Layers**, rebuilt with `clear_key_bindings` and `bind_keys` on every
  reload, in this order: the snapshot of gpui-component's and
  gpui-base's bindings taken right after `gpui_component::init`, kyubi's
  defaults, feature modules in ID order, the user file, then a profile's
  keymap. Restoring the component bindings this way is untried
  ([Q60](../open-questions.md#settled-by-a-test-or-prototype)).
- **The defaults, as built (2026-12-07).** `kyubi-ui`'s `keymap.rs` is
  one table of rows (keystrokes, predicate, boxed action), each marked
  with the presets that have it
  ([D28](../architecture.md#decision-records),
  [D50](../architecture.md#decision-records)). `bind_preset` loads a
  preset's rows with `KeyBinding::load`, so `secondary-` resolves for
  the OS, and records a row that fails in `DefaultFailures`; `texts`
  gives the same rows as text for the startup duplicate check. A new
  default binding is a row with its preset mark, never a separate
  `bind_keys` call: a test counts that binding a preset adds exactly its
  rows.
- **Conflicts.** `kyubi-ui` collects `Keymap::bindings_for_input`
  results for every registered context stack and passes them, with each
  binding's source layer, to a `kyubi-core` function that returns the
  findings and their severities
  ([Conflict detection](../ui-and-keyboard.md#conflict-detection)).

## Focus

The rules are in [Focus rules](../ui-and-keyboard.md#focus-rules). What
they mean for GPUI code:

- **Focus moves only on user action.** Sync, incoming messages and
  notifications never call `focus`. Moving focus between panels of
  different accounts changes which account may send receipts and typing
  notices (D11), so it is a privacy-relevant act.
- **Receipts and typing notices.** The view passes the focus, composer,
  draft, tail and window-activity facts to the core's `receipt_permit`
  and sends only what it allows, through the panel's `AccountHandle`
  ([verification.md](../verification.md#9-sending-account-checks), SA-1
  to SA-3).
- **Focus ring and frame.** The keyboard focus ring uses
  `.focus_visible(…)` with the `focus_ring` token. The focused tab
  group's 1 px accent frame and active-coloured tab bar are drawn
  unconditionally, mouse or not, because the user must always see which
  account receipts go from.
- **Tab stops.** Each panel's root element is a GPUI `.tab_group()`,
  which is unrelated to kyubi's tab groups, so a panel's stops stay
  together. Inside a text input, `tab` belongs to the input.
- **Overlays** trap GPUI focus and restore it on close: the palette, the
  switcher, hint mode, dialogs and the media viewer. They are mounted
  under `Root`, outside `Workspace`, and never change the workspace's
  `focus` field ([Key contexts](../ui-and-keyboard.md#key-contexts)).

## The timeline

Each timeline panel owns a `gpui::ListState` created with
`ListAlignment::Bottom` and `FollowMode::Tail`, and a mirror of its
`TimelineRow`s
([Rendering with ListState](../ui-and-keyboard.md#rendering-with-liststate)).
A `cx.spawn` loop drains the panel's stream from its `AccountHandle`,
applies each batch to the mirror and the list together, and calls
`cx.notify()` once per batch. Three things that look like view logic are
core functions over row IDs and kinds: the `VectorDiff`-to-`ListState`
mapping
([Applying VectorDiffs](../ui-and-keyboard.md#applying-vectordiffs) has
the table), re-resolving the selected stable ID after each batch, and
selection moves that skip virtual items
([Keyboard selection and focusable rows](../ui-and-keyboard.md#keyboard-selection-and-focusable-rows)).

```rust
// Illustrative. kyubi_core::timeline_list is verified (verification.md, 36. Timeline
// list, 2026-12-07); kyubi-ui's workspace/timeline_list.rs and
// AccountModel::apply_timeline are the built form. ListState calls from gpui-pre
// src/elements/list.rs.
fn apply_diff(&mut self, diff: VectorDiff<TimelineRow>) {
    let shape = list_diff(&diff);                             // conversion: variant, place or count
    let step = kyubi_core::timeline_list::list_call(self.rows.len(), shape);   // decision
    if step.call == ListCall::Unfit {
        return self.out_of_step();                            // neither the mirror nor the list changes
    }
    self.update_mirror(diff);                                 // on Set, keeps the row's focus handle
    match step.call {
        ListCall::Splice { start, end, count } => self.list.splice(start..end, count),
        ListCall::Replace { index } => {
            let handle = self.rows[index].focus_handle.clone();
            self.list.splice_focusable(index..index + 1, [handle]);
        }
        ListCall::Reset { count } => self.list.reset(count),
        ListCall::Nothing | ListCall::Unfit => {}
    }
}
// Before the batch: keep the rows' keys as they are. After it: pass them, the rows as
// they are now (key and kind) and the selected key to selection_after, and store the
// key of the row at the place it answers. Inserted rows have no focus handle yet, so
// the core answers Splice for them.
```

**Back-pagination.** The panel reads its rows on screen from what its
list drew in its latest layout, not from scroll events
([verification.md §36](../verification.md#36-timeline-list), readings 38
to 44; `kyubi-ui`'s `workspace/timeline_list.rs`, since 2026-12-19).
Each row's element carries a `canvas` that records the row's place and
bounds when the list prepaints it; a render after a prepaint begins a
new record, so of the passes an autoscroll request makes in one frame
only the last counts (`gpui-pre` 0.3.14, `list.rs`, `prepaint_items`).
The rows on screen are the recorded rows whose bounds meet
`ListState::viewport_bounds()`, which leaves out a focused row the list
draws off screen. The topmost of them, with the mirror's rows and the
selected row's place, goes to the panel's
`kyubi_core::timeline_list::PageWatch`, `None` while the rows have
changed since the record. The watch answers paginate or not and keeps
whether a request is in flight and whether the timeline's start is
reached (TL-11 to TL-13). On "paginate" the panel sends one command
through its `AccountHandle`, and reports the answer to the watch. A
panel steps the watch after each frame whose layout drew other rows on
screen, or other rows, than its previous step saw (its first layout
included; deferred out of the draw), at once after a move of the
selection, and, for every panel of the account and room, after an answer
for which `answered` says so (TL-19). The requests one frame's steps ask
of more than one account go out one after another by the core's
`fan_out_schedule` with a fresh seed per account and gaps of
`FAN_OUT_MIN_GAP_MS` to `FAN_OUT_MAX_GAP_MS`, one to five seconds, until
[Q378](../open-questions.md#for-the-user) is answered (D11). `j` and `k`
pressed while the record is stale wait for the next layout; the paging
keys have no actions yet ([Q272](../open-questions.md#for-the-user)).
The scroll handler reads nothing (the skill's gotcha "The scroll handler
runs inside the `ListState` borrow"): it asks for a frame, deferred, and
the layout that follows steps the watch. `ListState::logical_scroll_top`
is no substitute for it: at the tail of a bottom-aligned list it gives
the item count (`gpui-pre` 0.3.14, `StateInner::logical_scroll_top`,
read 2026-12-07). The thresholds (within 10 items,
`paginate_backwards(20)`, one request in flight) are in
[Applying VectorDiffs](../ui-and-keyboard.md#applying-vectordiffs). A
thread panel's list keeps the same record and steps a watch of its
thread the same way (`workspace/thread_paging.rs`, since 2026-12-25).

Do not use gpui-component's `MessageScroller` for the timeline: it fixes
`ListAlignment::Top`, and kyubi needs direct control of
`splice_focusable` and the diff mapping. Read it for its scroll-handler
`cx.defer` pattern.

**A scroll glides without the element knowing** (`gpui` 0.3.0, D1041).
`workspace/wheel.rs` keeps back a wheel's event (`ScrollDelta::Lines`)
and sends it again in parts from `Window::on_next_frame`, so a new
scroller needs nothing. The parts are `ScrollDelta::Pixels`, and so is a
turn that does not glide (D1310): `gpui::list` takes a line for 20
pixels whatever the zoom, and a `div` for the height of its text, so no
element is given lines. What counts notches, as a zoom does, would take
each part for one: name it in `counts_notches` there, and it gets the
event as it came. A new place that jumps to a row of a `ListState` puts
`jump_begins` and `jump_ends` (`workspace/slide.rs`) around the calls
that jump, and one that moves a selection by key calls `end_slide`
first. View tests ask for less motion; one that turns it off makes its
own frames (`view_tests/smooth.rs`), since a test window has none.

**What lies over a list lets the wheel through** (`gpui` 0.3.0, B1672).
`.occlude()` keeps the wheel from everything behind an element, also
from the list it is a child of. Something small drawn over what scrolls,
such as a message's buttons, takes `.block_mouse_except_scroll()`:
clicks and hover stop there, the wheel does not. `.occlude()` is for
what scrolls itself and for what covers the view, such as a menu or a
dialog.

**A list's scroll bar needs a height for every row** (`gpui` 0.3.0,
`list.rs`, read 2026-12-22). A `ListState` counts a row it has not drawn
as nothing, so a bar over it spans only the rows drawn so far, and a
drag to the top stops at the first of those. `splice` and a change of
the list's width each forget heights. `scroll.rs`'s `list_scroll_bar`
gives such rows a guess with `with_uniform_item_height` whenever
`is_scrolled_to_end` says that a height is unknown; `measure_all` would
draw every loaded message instead. A new `ListState` with a scroll bar
uses it.

## Selecting text

Messages take part in gpui-base's window text selection
(`text_selection.rs`, read in 1.0.0 on 2026-12-22), through
`workspace/text_select.rs`
([D207](../architecture.md#decision-records)).

- **Give every participant `copy_with`.** Without it gpui-base copies
  the run's own text, a masked spoiler's too. The callback gets no
  range, so what it gives is worked out when the block is painted, from
  the text and the masks of that paint.
- **`Root` copies on `input::Copy`** and says nothing of the outcome.
  The workspace's own handler comes first, copies through `clipboard.rs`
  and says so in the status line.
- **`contain_text_selection` goes on a list**, not on a row: the window
  keeps every ID it was given, and rows come and go.
- **`keep_text_selection` goes on what acts on a selection**, such as
  the context menu, since a press anywhere else clears it.
- **A click handler inside selectable text** asks
  `text_select::selecting` first, so that a drag which ends on it does
  not press it.

## Images

Media is fetched by the account actor (authenticated media, over Tor
when the account uses it), decrypted, decoded on GPUI's background
executor, and handed to `img()` as bytes
([Late media and remeasuring](../ui-and-keyboard.md#late-media-and-remeasuring)).
Never pass an `mxc://` or `https://` string: a string that parses as a
URL becomes `Resource::Uri`. Kyubi's use of each `ImageSource` variant:

| Variant | Kyubi use |
|---|---|
| `Resource(Uri)` | never; GPUI's client is `NullHttpClient` |
| `Resource(Path)`, `Resource(Embedded)` | bundled icons only |
| `Image` | decrypted media, until it is drawn through `picture` |
| `Render` | not used: `picture` paints its `RenderImage`s itself |
| `Custom` | not planned |

- **Never shrink an image on the GPU**
  ([D143](../architecture.md#decision-records), B92). GPUI 0.3.0 keeps
  one mip level in its atlas and samples once per screen pixel, so an
  `img()` drawn at less than about half its size aliases. Draw raster
  images through `kyubi_ui::picture`: `pictured` is a `canvas` that, at
  paint, counts the device pixels its bounds cover the way
  `Window::paint_image` snaps them (`device_px::device_span`, half
  towards zero per edge), and paints a `RenderImage` of exactly that
  size, made by `kyubi_media::sized::cover` and swizzled to BGRA, which
  is what `RenderImage` holds. `gpui` does not re-export `image::Frame`,
  so `kyubi-ui` depends on `image` itself. Corners are cut by
  `paint_image`'s own radii; an `overflow_hidden` parent clips only to
  its rectangle.
- **Avatars** (built 2026-12-16): `kyubi-media::avatar_png` decodes the
  server's bytes in the actor, scales them down and writes a PNG, and
  `workspace/avatars.rs` decodes that PNG once into a `Picture` (D143),
  kept by account and interned key. Drawing only reads the workspace, so
  a missing avatar is asked for over a channel and not in the frame.
- **Size.** When the event's `info` carries `w` and `h`, the row
  reserves the scaled box at once, so its height never changes. Without
  them it reports itself not ready with `set_item_measurement_readiness`
  and calls `remeasure_items` after decoding.
- **Format.** The format passed with the bytes is the one the event's
  `info.mimetype` names, checked against the bytes first: the sender
  controls `mimetype`.
- **Release.** Whether `Image::remove_asset`, or `Render` plus
  `App::drop_image`, frees decoded data and textures when a panel closes
  is [Q59](../open-questions.md#settled-by-a-test-or-prototype).

Received HTML is never rendered with gpui-component's Markdown or HTML
`text` module. `formatted_body` goes through `kyubi-core`'s sanitizer
into kyubi's span model, drawn with `StyledText` and `InteractiveText`
([Rich text](../ui-and-keyboard.md#rich-text-formatted_body-to-kyubis-span-model)).

## The composer

The design is in [The composer](../ui-and-keyboard.md#the-composer) and
its bindings in the
[Composer keymap table](../ui-and-keyboard.md#composer). In code:

- **Spelling.** Don't use gpui-base's `spell_checker`: it asks its
  dictionary on the window's thread while it draws, keeps the answer by
  the text's revision, and its `CorrectSpelling` carries the word. The
  composer's marks are decorations (`workspace/composer_marks.rs`), and
  `workspace/spelling.rs` asks in the background (D1386).
- **Field.** gpui-base's `TextareaState` drawn by `Textarea`. It pushes
  the `Input` key context, so the `Composer > Input` overrides apply.
- **Send route.** The key binding, never the event route: `enter` and
  `secondary-enter` under `Composer > Input` dispatch `composer::Send`,
  the second with `secondary: true` so the handler can pass the core the
  key that was pressed, bound after the snapshot of gpui-component's
  bindings with `KeyBinding::load`, because `KeyBinding::new` rejects
  `secondary-` (the skill's gotcha "`KeyBinding::new` panics"). The
  composer leaves `submit_on_enter` unset and ignores `PressEnter`.
  While the context carries `completing`, `enter` accepts the completion
  instead, which the core decides. The test for
  [Q44](../open-questions.md#settled-by-a-test-or-prototype) kept this
  route ([D87](../architecture.md#decision-records), proposed); never
  both routes at once. Its view tests, in
  `kyubi-ui/src/workspace/view_tests/composer.rs`, build a field of
  their own with test-only actions for keys the keymap does not bind yet
  (`up`, `tab`, sequences), since the real composer has no `empty` or
  `completing` context.
- **Sending.** The `composer::Send` handler reads the draft, asks the
  core's send-as check for a `SendPermit`, and sends through the panel's
  `AccountHandle`
  ([verification.md](../verification.md#9-sending-account-checks), SA-4
  to SA-7). The view never decides which account sends.
- **Typing notices** are asked of the core's receipt permit with the
  composer's focus and draft state as input ([Focus](#focus)).
- **Label.** The composer's accessible label is "Message to `<room>` as
  `<account>`", and its header names the sending account with its marker
  ([Accessibility](../ui-and-keyboard.md#accessibility) role table).

## Emoji faces

Emoji are drawn in the face `appearance.icons.emoji` names
([D133, D640, D641](../architecture.md#decision-records)), in two ways:

- **Text of kyubi's own elements** goes through `crate::emoji::text` or
  `styled`, never to a `div` as a plain string.
- **Input fields** can't be told a face for part of their text
  (gpui-base 1.0.0 and 1.1.0). `kyubi_ui::platform::with_emoji_faces`
  wraps the platform `main` hands to GPUI, and its text system
  (`emoji/faces.rs`) cuts each line into emoji runs as it lays it out,
  if the line's font asks for it.

A font asks through `.emoji_faces()`, which goes right after
`.font_family(SANS)` and is inherited. A new window, and anything drawn
outside the workspace's root such as what is dragged, needs it too. Text
that is measured by hand takes `emoji::faces::with_emoji(font)`. The
mark travels as a font fallback, so a `.font(..)` further down that sets
its own fallbacks drops it, while `.font_family(..)` keeps it.

The same wrapper draws the bundled faces' glyphs at four times their
size and averages them. After a bump of GPUI, `clippy` names each new
method of `Platform` and `PlatformTextSystem` that the wrappers must
pass on (`missing_trait_methods`), on each OS.

GPUI keeps a laid-out line by its text and font, so a test that reads
what the platform was asked for needs a text that no other field shows.

## Appearance and themes

The mode is decided by `kyubi-core::appearance` over two enums: the
setting `appearance.colours.mode` (`system`, `light`, `dark`) and the OS
appearance ([Following the OS](../ui-and-keyboard.md#following-the-os);
[verification.md](../verification.md#12-appearance-resolution), AP-1).
The `Workspace` entity of every window subscribes with
`cx.observe_window_appearance`. The callback only calls
`on_os_appearance(os, window, cx)` with `window.appearance()`, which
converts to the core's enum, asks the core and applies the answer with
`Theme::change`. Never call `Theme::sync_system_appearance`: it chooses
the mode without `appearance.colours.mode`.

Sizes go through `crate::theme::scaled(px)`, which gives them in text
units, so they follow the interface zoom
([D170](../architecture.md#decision-records)). `px` is for one-pixel
lines, pointer distances and window geometry alone. The zoom is applied
by setting gpui-component's `Theme::font_size`: its `Root` calls
`Window::set_rem_size` with it before every frame, so a call of kyubi's
own would not last, and a test that needs the zoom drawn puts the
workspace under a `Root`. A `list` keeps each row's height, so a new
zoom needs `ListState::remeasure`. A paint closure turns a size into
pixels with `to_pixels(window.rem_size())`. A new button takes its
tooltip and its key's badge from `Workspace::badge_tip`, passed to
`key_tipped`; a button that each row has takes `Workspace::key_tip`, the
tooltip with its key alone. The bundled faces are
`crate::assets::{SANS, MONO}`, added to the text system before the first
window. A row's parts that depend on its width, such as its buttons, ask
a `container_query`.

Themes are read by `kyubi_settings::theme` (files, schema, colours) and
`kyubi_ui::theme::library` (bundled and user themes, `extends`, faults).
A view takes its colours from `Tokens` and never writes one itself. A
mark that says something about encryption or verification is drawn by
`theme::mark_icon`, or takes its ink from `theme::mark_over` with every
surface it can lie on (D885). The tokens are mapped onto
gpui-component's `Theme` at load
([Theme files and tokens](../ui-and-keyboard.md#theme-files-and-tokens)).
gpui-component's `ThemeRegistry` is not exposed to users, because it
reads only JSON and kyubi's theme files are JSONC, YAML or TOML through
`kyubi-settings` (R7). Kyubi's own transitions read
`App::reduce_motion`, which gpui-base's `init` fills from the OS.

## Accessibility

The rules are in [Accessibility](../ui-and-keyboard.md#accessibility),
and
[What kyubi's UI must do for automation](../testing-and-automation.md#what-kyubis-ui-must-do-for-automation)
summarises them for tests. In code:

- **Element IDs** come from stable keys: `NodeId` and `PanelId` for
  workspace elements, the `TimelineRow` stable ID for events, and a
  per-process interned integer for each (account, room) entry. They
  never carry a Matrix identifier.
- **`gpui::text!` is banned** through clippy's `disallowed_macros`, in
  favour of a `label(id, text)` helper whose ID argument is required.
- **`accessibility_id`** comes from the dotted scheme that
  [Accessibility](../ui-and-keyboard.md#accessibility) owns:
  `kyubi.region.centre`, `kyubi.dock.left|right|bottom`,
  `kyubi.group.<i>.<g>`, `kyubi.panel.<view>.<p>`,
  `kyubi.panel.<view>.<p>.composer`, `kyubi.palette.item.<action-name>`
  with `.<j>` for preset entries, and `.entry.<k>` and `.row.<k>`
  suffixes with per-process interned integers. It is unique per window
  and a public test contract, which `kyubi-ctl a11y` drives by. It
  leaves the process, so it never holds an MXID, room ID, `acct-id` or
  message text. A change to the scheme is a change to the tests that
  select on it.
- **Masked inputs.** Password, passphrase and recovery-key fields set
  `InputAccessibility::with_value_exposed(false)`.
- **Reading history.** `j` and `k`, which move real focus, are the
  supported way for a screen reader to read the timeline, because rows
  outside the overdraw are not in the tree. How NVDA, Orca and VoiceOver
  cope is [Q11](../open-questions.md#settled-by-a-test-or-prototype).
- **No `.cached(..)` views** for anything a test or assistive technology
  must see, while zed issue #66690 drops their nodes (upstream wait
  `gpui-cached-views`).
- **Inputs carry their own semantics.** gpui-base's `Input` and
  `Textarea` take role, label, placeholder and `accessibility_id` from
  `InputBaseState::set_accessibility(InputAccessibility)`, which also
  registers the `Focus` and `SetValue` handlers. Without it the input
  has no node. The composer sets it on every frame, because its label
  names the room and the account.
- **Selection moves are active descendants.** `j` and `k` move a
  selection while focus stays on the panel's `TabPanel`, so the selected
  entry, row or setting calls `aria_active_descendant()`. GPUI honours
  that only under a focused ancestor.
- **What a11y actions reach** (read in `gpui-pre` 0.3.14,
  `accesskit_consumer` 0.38 and `accesskit_windows` 0.34, and tested
  2026-12-03,
  [Q88](../open-questions.md#settled-by-a-test-or-prototype)):
  - **Click.** An AccessKit Click with no handler of its own becomes a
    synthesized mouse click at the node's centre
    (`Window::handle_a11y_action`), despite the guide's claim that
    `on_click` registers a Click handler. That fallback reaches
    `on_click` in a minimized window too (Q88, answered 2026-12-14 by
    the `a11y` tier's Invoke test in CI run 49297622598). Palette
    entries register `on_a11y_action(Click)` themselves, so they do not
    depend on hit-testing.
  - **Invoke.** UIA Invoke exists only on clickable nodes with no
    selected, toggled or expanded state. A selectable option gets
    SelectionItem, whose `Select` sends Click only when the option is
    not already selected.
  - **RangeValue.** A `Splitter`'s RangeValue is read-only to UIA,
    because `accesskit_consumer` 0.38's `is_read_only_supported` does
    not list `Splitter`, and UIA refuses its `SetValue`
    ([Q314](../open-questions.md#waiting-on-upstream), AccessKit issue
    866). A divider's SetValue handler is reached through AT-SPI only.
  - **Minimized windows.** A minimized window updates its tree only when
    it draws.
  - **The debug dump.** `debug_a11y_tree_json` records no author ID, so
    `accessibility_id`s are read from the OS tree.

### Announcements

No pinned crate has `LiveRegion`
([Q66](../open-questions.md#waiting-on-upstream)). Until one does,
`kyubi-ui` carries its own announcer element on `Element::a11y_role` and
`write_a11y_info`: role `Status`, `live` polite or assertive, text
written to label and value. Vendoring gpui-kit's Apache-2.0
`live_region.rs` with its notice and an origin comment naming crate,
commit and path is equally acceptable (D21). Which events are announced,
how they are coalesced and rate-limited, and at which politeness, is a
core decision over the focused panel's events and the clock:
`kyubi_core::announce::Announcer::step`, built 2026-12-05
([verification.md §34](../verification.md#34-announcements)). The
element steps it with each new message, failed send and lost Tor
connection, and again with no event when the wake time it named has
passed or the focus has moved, and writes what it says at the politeness
`kyubi_core::announce::politeness` gives. The timer that waits stays in
`kyubi-ui` (EX-4). The policy is in
[Accessibility](../ui-and-keyboard.md#accessibility): focused room only,
coalesced, at most once every 2 s; send failures and Tor loss assertive;
typing not announced.

## gpui-component pieces

Every piece below is proposed. The design references are in
[ui-and-keyboard.md](../ui-and-keyboard.md).

| Piece | Kyubi use |
|---|---|
| `Root` | every window's root; binds `tab` and `shift-tab` to focus traversal |
| `InputState` + `Input` | filters, the palette query, single-line fields |
| `TextareaState` + `Textarea` | the composer |
| `Theme`, `ActiveTheme`, `ThemeMode` | the palette every widget reads; kyubi's tokens are mapped onto it |
| `Kbd` | shortcut hints in the palette, which-key and menus |
| `TabBar`, `Tab` | tab-group chrome, fed from the core's layout tree |
| `TitleBar` | the themed caption on Windows and macOS, without its window buttons, whose width is fixed in pixels: kyubi's are `workspace/window_buttons.rs` ([Forcing light or dark](../ui-and-keyboard.md#forcing-light-or-dark-and-the-windows-title-bar)) |
| `FocusTrapElement` | overlays |
| reduce-motion | read through `App::reduce_motion` |

Not used:

| Piece | Why |
|---|---|
| `DockArea`, `PaneTree`, `DockAreaState`, `PanelRegistry` | the workspace in `kyubi-core` is the source of truth (D8, D17); pixel sizes break its integer geometry and text-unit dock sizes |
| `ThemeRegistry` for user themes | JSON only; kyubi's themes follow R7's three formats |
| Markdown and HTML `text` module | `formatted_body` goes through kyubi's sanitizer and span model |
| `MessageScroller` | see [The timeline](#the-timeline) |
| `LiveRegion` | not in 0.11.0 ([Q66](../open-questions.md#waiting-on-upstream)) |
| the `gpui-fast` feature | it swaps in a second GPUI |
| `gpui-kit` as a normal dependency, `gpui-webview`, `gpui-shell` | not needed; the umbrella changes macro paths ([above](#pins-and-the-one-gpui) for gpui-kit in tests) |

gpui-component's `Command` and `List` widgets are not the palette:
[D24](../architecture.md#decision-records) adapts Zed's `picker` for the
palette, the switcher and other pickers.

GPUI's own `uniform_list` serves the lists whose rows have one height:
room lists, member lists and the keymap editor
([Views](../ui-and-keyboard.md#views)). Its element ID is a fixed string
such as `"room-list"`, and each row's ID is the entry's per-process
interned integer, never a room ID. The timeline uses `gpui::ListState`
instead ([The timeline](#the-timeline)).

## Testing

The test plan is in [ui-and-keyboard.md](../ui-and-keyboard.md#testing)
and
[testing-and-automation.md](../testing-and-automation.md#4-gpui-view-tests).
The kyubi-specific parts:

- **The fake.** A `FakeAccount` implements `AccountHandle` with scripted
  streams (room-list diffs, `TimelineRow` batches, send results,
  pagination responses, status values) and records every command the
  view sends. A view test that needs `allow_parking()` is reaching past
  `AccountHandle`. `kyubi-matrix` is tested separately under
  `#[tokio::test]` against a mock homeserver.
- **Rows.** Tests build `TimelineRow` values directly.
- **Assertions** are on kyubi's state: the core's regions, trees and
  links, the focused `PanelId`, the commands the fake recorded, the
  semantic snapshot. Never on pixels. The decisions themselves (which
  panel is to the left, which which-key entries show, which labels hint
  mode assigns) are proved in `kyubi-core`. A view test checks the
  wiring. If a view test is the only check on a decision, the decision
  is in the wrong crate.
- **Tests the design requires:** a `Set` keeps the selected row's focus;
  a `Reset` re-selects by stable ID; with two fake accounts, only the
  focused panel's account receives typing and receipt commands (D11; the
  property test in
  [testing-and-automation.md](../testing-and-automation.md#5-property-and-model-based-tests)).
  The D17 scenario tests are listed in
  [Testing](../ui-and-keyboard.md#testing).
- **Appearance.** A `#[gpui::test]` calls `on_os_appearance` directly
  and asserts the global `Theme`'s mode. The one line of glue from the
  callback is untested in CI
  ([Q58](../open-questions.md#settled-by-a-test-or-prototype)).
- **Accessibility contract.** Every workspace fixture calls
  `contract_tests::hold`, which judges each frame of the test by the
  tree GPUI makes for a screen reader
  ([testing-and-automation.md](../testing-and-automation.md#4-gpui-view-tests)).
  A new fixture that opens a window calls it too. A new list whose
  selection keys move marks its entry with `Pressable::keys_on`, or,
  steered from a text field or drawn with `deferred`, says it through
  `live_region::selection`. Screen-reader behaviour (Q11) is checked
  outside the gate. Orca's is automated by the `orca-linux` workflow,
  which judges Orca's speech log for `j`/`k` over the timeline and
  drives its flat review
  ([Q131](../open-questions.md#settled-by-a-test-or-prototype)). NVDA's
  was a local session and VoiceOver's needs a Mac and a person
  ([Q127](../open-questions.md#settled-by-a-test-or-prototype)).
- **Automation hooks**
  ([The semantic snapshot](../testing-and-automation.md#the-semantic-snapshot)).
  The `Snapshot` trait lives in `kyubi-feature-api`, because feature
  crates cannot depend on `kyubi-ui`. Each panel's view model implements
  it, returning `{ref, role, name, value?, states[], children}` nodes,
  and the workspace walks the core's regions and asks each panel. The
  state revision lives in `kyubi-ui` and the busy counter in `kyubi-ui`
  and `kyubi-matrix`
  ([Waiting for idle](../testing-and-automation.md#waiting-for-idle)).
  All three exist in every build, not only behind the `automation`
  feature, because view tests use them. `kyubi-automation` only reads
  and serves them, and redacts text by default
  ([D16](../architecture.md#decision-records)). `kyubi-ctl` prints them
  (`actions`, `do`, `keys`, `snapshot`, `wait idle`;
  [D25](../architecture.md#decision-records)).

A view test in kyubi's terms:

```rust
// Illustrative: kyubi_ui::keymap, FakeAccount, Workspace::new_for_test and the layout
// accessors are not designed yet. Unchecked against a compiler.
#[gpui::test]
fn ctrl_w_v_splits_and_moves_focus(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        kyubi_ui::keymap::load_defaults(cx);
    });
    let (fake, script) = FakeAccount::new("acct-a");          // synthetic acct-id
    let mut workspace = None;
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let ws = cx.new(|cx| Workspace::new_for_test([fake.clone()], window, cx));
        workspace = Some(ws.clone());
        gpui_component::Root::new(ws, window, cx)
    });
    let workspace = workspace.unwrap();
    // ... open a timeline panel for (acct-a, a fixture room) and select an event ...
    script.timeline_tx.unbounded_send(vec![VectorDiff::Append { values: rows(3) }]).unwrap();
    cx.run_until_parked();
    cx.simulate_keystrokes("ctrl-w v ctrl-w l");             // from a timeline event, not the composer
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.layout().panel_count(), 2);             // the core's tree, not pixels
        assert_eq!(ws.layout().focused_panel(), ws.layout().panels()[1]);
    });
    // the fake recorded the commands the view sent, for example the timeline subscription
    assert!(fake.commands().iter().any(|c| c.is_open_timeline()));
}
```

A test presses a chord as its binding is written. Where the row says
`secondary-`, so does the test: `simulate_keystrokes("secondary-enter")`
is Command on macOS, and `ctrl-enter` there reaches nothing. Only a row
that says `ctrl-` itself, as the answers to questions do, is pressed
with `ctrl-`. Where macOS has another chord or another layout (rooms by
number, the bell, the corner of the system's buttons), the test asks
`cfg!(target_os = "macos")`. Nothing but the nightly run tells when this
goes wrong: 90 tests and more had by 2027-01-01.

## Bumping GPUI

Follow the skill's
[upgrading checklist](../../.agents/skills/gpui/references/versions-and-sources.md#upgrading-the-pin),
with kyubi's additions:

- Bump only when gpui-component publishes a release that pins a new
  `gpui`, never `gpui` alone
  ([Bump cadence](../dependencies.md#bump-cadence)). The workspace's
  seven-day publish-age cooldown applies: a release resolves a week
  after it is published.
- Run the source check in
  [GPUI releases: source checks](../dependencies.md#gpui-releases-source-checks)
  on every bump, recording it with `cargo vet`, before the bump lands.
  The supply-chain choice of source for a public build is
  [Q4](../open-questions.md#settled-by-a-test-or-prototype).
- Compare `crates/gpui_tokio` with Zed's file at the commit that
  published the release, and copy it again if it changed, in the same
  commit as the bump.
- In that same commit, update the version table in
  [dependencies.md](../dependencies.md#kyubi-ui-gpui-and-components),
  the [Pins](#pins-and-the-one-gpui) table here, and the gpui skill's
  version line.

## Review checklist additions

On top of the skill's checklist, a kyubi GPUI change is not finished
until:

- an open, a dock toggle or resize, a focus move and a move between
  regions each go through a `kyubi-core` edit, with no fallback in the
  view;
- every new structural control has its ID, role, label,
  `accessibility_id` from the scheme, and a `Snapshot` node, none
  carrying a Matrix identifier or `acct-id`;
- every new mouse affordance dispatches a named action with a default
  binding, documented so the action-registry drift test passes (an
  absolute select that only the accessibility tree dispatches goes in
  the test's `UNREACHED` list instead, with the relative actions the
  keyboard reaches its effect through);
- every new behaviour that ordinary use needs has a visible mouse path,
  not a key and a palette entry alone, and a window with one room open
  shows nothing new that only a power user wants
  ([D200](../architecture.md#decision-records));
- any account-side effect (send, receipt, typing) goes through a core
  permit and the panel's `AccountHandle`;
- no border has a thickness of its own: `OUTLINE`, `FOCUS` or `MARK`,
  which clippy asks for in place of `border_1` and its sides (D1133);
- code under a D15 exception names its class by ID in a comment, and
  adapted Zed, gpui-kit or Huddle code keeps its notices and names its
  origin.
