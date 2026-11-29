# Elements and views

Entities, `Render`, `Context`, element styling, the two virtualized
lists, and images, as they exist in `gpui-pre` 0.3.14 and
`gpui-component` 0.11.0. Snippets are adapted from the cited files and
are unchecked against a compiler. Paths are relative to the pinned
crate's root.

## Contents

- [Entities and views](#entities-and-views)
- [Starting the app and a window](#starting-the-app-and-a-window)
- [The workspace reconciles from the layout tree](#the-workspace-reconciles-from-the-layout-tree)
- [Styling with div](#styling-with-div)
- [uniform_list for fixed-height rows](#uniform_list-for-fixed-height-rows)
- [list and ListState for the timeline](#list-and-liststate-for-the-timeline)
- [Images](#images)

## Entities and views

GPUI state lives in entities owned by the `App`. A view is an entity
whose type implements `Render`.

| Need | API | Source |
|---|---|---|
| Create an entity | `cx.new(\|cx: &mut Context<T>\| T { … }) -> Entity<T>` | `src/app.rs` (`AppContext::new`) |
| Read or mutate | `entity.read(cx)`, `entity.update(cx, \|this, cx\| …)` | `src/app/entity_map.rs` |
| Hold without keeping alive | `entity.downgrade() -> WeakEntity<T>`; `weak.update(cx, …)` returns `Result` | `src/app/entity_map.rs` |
| Redraw after a change | `cx.notify()` | `src/app/context.rs` |
| Typed events | `impl EventEmitter<E> for T {}`, `cx.emit(e)`, `cx.subscribe(&other, \|this, other, e, cx\| …)` | `src/app/context.rs` |
| React to another entity's `notify` | `cx.observe(&other, \|this, other, cx\| …)` | `src/app/context.rs` |
| Adapt a method into an element callback | `cx.listener(Self::method)`: `Fn(&mut T, &E, &mut Window, &mut Context<T>)` becomes `Fn(&E, &mut Window, &mut App)` | `src/app/context.rs` |
| Same, for callbacks that return a value | `cx.processor(…)`; it holds a strong `Entity`, so use it only in render-time closures | `src/app/context.rs` |

`subscribe`, `observe` and the window observers return a `Subscription`.
Dropping it unsubscribes, so store it in a field
(`_subscriptions: Vec<Subscription>`).

A view:

```rust
// Adapted from gpui-pre/examples/testing.rs. Unchecked against a compiler.
use gpui::{prelude::*, App, Context, FocusHandle, Focusable, Window, actions, div};

actions!(room_info, [ToggleDetails]);

pub struct RoomInfoView {
    context: PanelContext,      // kyubi's (account, room); illustrative
    focus_handle: FocusHandle,
    expanded: bool,
}

impl RoomInfoView {
    pub fn new(context: PanelContext, cx: &mut Context<Self>) -> Self {
        Self { context, focus_handle: cx.focus_handle(), expanded: false }
    }

    fn toggle(&mut self, _: &ToggleDetails, _window: &mut Window, cx: &mut Context<Self>) {
        self.expanded = !self.expanded;
        cx.notify();
    }
}

impl Focusable for RoomInfoView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for RoomInfoView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("room-info")
            .key_context("RoomInfo")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::toggle))
            .size_full()
            .flex()
            .flex_col()
            .child(if self.expanded { "Details shown" } else { "Details hidden" })
    }
}
```

`PanelContext` stands for whatever type `kyubi-ui` uses for a panel's
context. Every panel view takes it at construction and never changes it.

## Starting the app and a window

`gpui-pre-platform` (lib name `gpui_platform`) provides `application()`,
which builds an `Application` on the current OS's platform with
`NullHttpClient` (`gpui-pre-platform/src/gpui_platform.rs`;
`gpui-pre/src/app.rs` `Application::with_platform`). gpui-component
wants its `init` called first and every window's root view wrapped in
`gpui_base::Root`, re-exported as `gpui_component::Root`
(`gpui-component/src/lib.rs`, `gpui-base/src/root.rs`).

```rust
// Adapted from gpui-pre/examples/hello_world.rs and
// gpui-component/src/setting/tests.rs. Unchecked against a compiler.
fn run(tokio: tokio::runtime::Handle) {
    gpui_platform::application().run(move |cx: &mut gpui::App| {
        gpui_component::init(cx);
        gpui_tokio::init_from_handle(cx, tokio);   // kyubi owns the runtime
        kyubi_ui::keymap::load_all(cx);            // illustrative
        let bounds = gpui::Bounds::centered(None, gpui::size(gpui::px(1200.), gpui::px(800.)), cx);
        cx.open_window(
            gpui::WindowOptions {
                window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |window, cx| {
                let workspace = cx.new(|cx| Workspace::new(window, cx));
                cx.new(|cx| gpui_component::Root::new(workspace, window, cx))
            },
        )
        .unwrap();
        cx.activate(true);
    });
}
```

Never chain `.with_http_client(…)` onto the `Application`: GPUI must
have no network path (SKILL.md, "GPUI never touches the network").

## The workspace reconciles from the layout tree

**Decided (D8, D17):** the workspace lives in `kyubi-core`, and
`kyubi-ui` reconciles GPUI entities from it. Under D17 the workspace has
regions (the free centre and the left, right and bottom docks), each
holding its own layout tree, and links between panels
([glossary](../../../../docs/architecture.md#glossary)). The mechanics
are **proposed** in
[ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#reconcile-into-gpui-entities):
`kyubi-ui`'s `Workspace` entity owns the core's `Workspace` value and a
map from `PanelId` to the panel's view; an action handler calls a core
edit, and on `Ok` creates views for new panel IDs, drops views for
removed ones, and calls `cx.notify()`.

Rules when writing that code:

- `render` asks the core which docks are drawn and at what size in text
  units (`dock_extents` in ui-and-keyboard.md), converts the text units
  to pixels, lays out the docks and the centre, then walks each drawn
  region's tree. Converting text units to pixels is rendering; which
  docks are shown, auto-hidden or yield to a narrow window is the core's
  answer ([Regions](../../../../docs/ui-and-keyboard.md#regions)). Zoom
  hides the docks because the core's state says so.
- A split is a flex row or column whose children get `flex_grow` from
  the integer weights. A tab group is a tab bar plus the active panel's
  view. Inactive panels and the panels of hidden docks keep their
  entities and are not drawn. A collapsed child draws as a fixed strip.
- A navigation panel's header shows the link chips for its target and
  filter links as the core reports them. Opening an entry is a core
  `open` edit given the workspace, the opening panel, the context key
  and the kind of open; the core answers where it lands, whether it
  focuses an existing panel and whether it replaces a preview panel
  ([Where an open lands](../../../../docs/ui-and-keyboard.md#where-an-open-lands)).
  The view never picks the tab group or the region.
- Element IDs come from the region and a `NodeId`, or from a `PanelId`
  (index and generation), never from a position in a `Vec`, so they stay
  stable across frames.
- A divider drag produces one `resize` edit when the drag ends, and a
  dock-edge drag one `resize_dock` edit in whole text units. Turning the
  pixel delta into weights or text units is floating-point pixel
  geometry, a D15 exception, and stays in `kyubi-ui`; clamping and the
  new sizes are the core's. Nothing writes pixel sizes back into a view.
- What a panel shows for its context is the core's answer. A view that a
  feature module enables (thread panel, thread list, space browser) is
  offered only while `kyubi-core`'s gate evaluation says the module's
  gate is open for that context
  ([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#views)). The
  workspace does not check flags, spec versions or room state itself.
- gpui-component's `DockArea`, `PaneTree` and `DockAreaState` are not
  used for layout data. Kyubi's docks are core regions, not these types
  ([gpui-component.md](gpui-component.md#the-dock-data-model)).

## Styling with div

`div()` is a flexbox container styled by chained methods (`Styled` in
`src/styled.rs`; helpers generated by `gpui-pre-macros/src/styles.rs`).
The common ones: `flex`, `flex_col`, `flex_row`, `flex_1`, `flex_grow`,
`gap_2`, `p_2`, `px_3`, `size_full`, `w(px(…))`, `h(…)`, `items_center`,
`justify_center`, `bg(…)`, `text_color(…)`, `border_1`,
`border_color(…)`, `rounded_md`, `overflow_hidden`, `text_sm`.
Conditional styling is `.when(cond, |this| …)` and
`.when_some(opt, |this, v| …)` from `prelude::FluentBuilder`
(`src/util.rs`).

- `hover(|s| …)` styles on hover; `focus(|s| …)` on any focus;
  `focus_visible(|s| …)` on keyboard focus only (`src/elements/div.rs`).
- Stateful behaviour needs an ID: `on_click`, `role`, `aria_*`,
  `tooltip` and scrolling (`overflow_y_scroll`) are on
  `StatefulInteractiveElement`, which `div().id(…)` returns
  (`src/elements/div.rs`).
- Colours come from the theme, not literals:
  `use gpui_component::ActiveTheme;` then `cx.theme().background`,
  `.foreground`, `.border`, `.accent`, `.muted_foreground`, `.ring`
  (`gpui-component/src/theme/theme_color.rs`; `Theme` derefs to
  `ThemeColor`). Kyubi's token names map onto these at theme load
  ([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#theme-files-and-tokens),
  proposed).

## uniform_list for fixed-height rows

Room lists, member lists and the keymap editor have rows of one height.
Use
`uniform_list(id, item_count, |range, window, cx| -> Vec<impl IntoElement>)`.
It measures one row and renders only the visible range
(`src/elements/uniform_list.rs`).

```rust
// Adapted from gpui-pre/examples/uniform_list.rs. Unchecked against a compiler.
uniform_list(
    "room-list",
    self.rows.len(),
    cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
        range
            .map(|ix| {
                let row = &this.rows[ix];
                div()
                    .id(row.element_key)        // interned integer, never a room ID
                    .px_2()
                    .when(this.selected == Some(ix), |d| d.bg(cx.theme().accent))
                    .child(row.label.clone())
            })
            .collect::<Vec<_>>()
    }),
)
.track_scroll(&self.scroll_handle)
.h_full()
```

`scroll_handle` is a `UniformListScrollHandle::new()` stored on the
view. Keyboard selection calls
`scroll_handle.scroll_to_item(ix, ScrollStrategy::Nearest)` (`Top`,
`Center`, `Bottom` and `Nearest` exist).

## list and ListState for the timeline

The timeline has rows of different heights. Use
`list(state, render_item)` with a `ListState` stored on the view
(`src/elements/list.rs`). The list keeps row heights in a sum tree; it
renders only rows in the viewport plus `overdraw`.

```rust
// Adapted from gpui-pre/examples/list_example.rs and
// gpui-component/src/message_scroller.rs. Unchecked against a compiler.
let list_state = ListState::new(0, ListAlignment::Bottom, px(400.));
list_state.set_follow_mode(FollowMode::Tail);

// in render:
list(
    self.list_state.clone(),
    cx.processor(|this, ix: usize, window, cx| this.render_row(ix, window, cx).into_any_element()),
)
.flex_1()
```

What each call does (all in `src/elements/list.rs`):

| Call | Effect |
|---|---|
| `ListState::new(count, alignment, overdraw)` | `ListAlignment::Bottom` is documented as "like a chat log"; `overdraw` is extra measured space above and below the viewport |
| `set_follow_mode(FollowMode::Tail)` | Scrolls with new items while at the end; re-engages when the user returns to the end. Scrolling up stops following |
| `pause_following_tail()` | Freezes the position but stays in `Tail` mode |
| `splice(old_range, count)` | Items in `old_range` replaced by `count` unmeasured items |
| `splice_focusable(old_range, handles)` | Same, with optional `FocusHandle`s; a focused row keeps rendering after it scrolls off screen |
| `reset(count)` | Replaces everything; scroll events are dropped until the next paint |
| `remeasure_items(range)` | Marks rows for remeasurement, keeping the scroll position |
| `set_item_measurement_readiness(fn)` | Rows reported not ready keep a provisional height; request a frame when they become ready |
| `scroll_to_reveal_item(ix)`, `scroll_to(ListOffset)`, `logical_scroll_top()` | Programmatic scrolling and position |
| `set_scroll_handler(fn(&ListScrollEvent, …))` | Called on scroll **inside the `ListState` borrow**: read only the event's `visible_range`, `count`, `is_scrolled`, `is_following_tail`, or `cx.defer` anything that touches the `ListState` |

Rules for the timeline (design in
[ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#the-timeline),
proposed):

- Each `VectorDiff` batch is applied to the view's row mirror and the
  `ListState` together, then `cx.notify()` once. The diff-to-splice
  table is in
  [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#applying-vectordiffs).
  The mapping is a `kyubi-core` function over row IDs and kinds (D15);
  the view makes the `ListState` calls it returns. A stored `cx.spawn`
  task drains the account stream and applies the batches
  ([async-and-tokio.md](async-and-tokio.md#applying-vectordiff-batches)).
- Rows that hold a focus handle are always spliced with
  `splice_focusable`, passing the existing handle, so a `Set` diff does
  not drop focus.
- Selection is the row's stable ID. Re-resolving it to an index after
  each batch, and selection moves that skip virtual items, are core
  functions too.
- A row whose height can change later (media, link previews, an edit)
  either reserves its final size up front or is remeasured with
  `remeasure_items`.
- Back-pagination is triggered from the scroll handler. The handler
  reads `event.visible_range` and passes it, with the loaded count and
  whether a request is in flight, to `kyubi-core`, which answers
  paginate or not; the view does not compare against a threshold itself.
  On "paginate", it sends one command through `AccountHandle`. Calling
  `list_state.logical_scroll_top()` inside the handler panics on the
  borrow.
- gpui-component's `MessageScrollerState` uses `ListAlignment::Top` with
  `FollowMode::Tail` and a 400 px overdraw. Kyubi's design uses
  `Bottom`; both are valid inputs to the same API.

## Images

`img(source)` takes anything `Into<ImageSource>`
(`src/elements/img.rs`):

| Variant | Loaded by | kyubi use |
|---|---|---|
| `Resource(Uri)` | `App`'s `HttpClient` | never; the client is `NullHttpClient` |
| `Resource(Path \| Embedded)` | the file system or the asset source | bundled icons only |
| `Image(Arc<Image>)` | GPUI's app-wide asset cache, decoding the bytes | decrypted media, avatars |
| `Render(Arc<RenderImage>)` | nothing; already decoded | media kyubi decodes itself |
| `Custom(…)` | a closure | not planned |

A `&str`, `String` or `SharedString` converts to `Resource(Uri)` if it
parses as a URL and to `Resource(Embedded)` otherwise. Never pass an
`mxc://` or `https://` string.

```rust
// Adapted from gpui-pre/src/platform.rs (Image::from_bytes) and src/elements/img.rs.
// Unchecked against a compiler.
let image = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Jpeg, decrypted_bytes));
div()
    .w(px(scaled.width))
    .h(px(scaled.height))       // reserved from the event's info.w/h
    .child(img(image.clone()).size_full())
```

- `Image::from_bytes` sets the image's ID to a hash of the bytes.
  `ImageSource::Image` is loaded through `window.use_asset` and ignores
  any `.image_cache(…)` (`ImageSource::use_data`). No eviction tied to a
  view's release was found in `src/asset_cache.rs`, so call
  `image.remove_asset(cx)` when the row or panel that showed it goes
  away. Whether that actually frees the decoded data and textures is
  [Q59](../../../../docs/open-questions.md#settled-by-a-test-or-prototype).
- For media kyubi decodes on the background executor, pass
  `Arc<RenderImage>` and release its GPU textures with
  `cx.drop_image(render_image, Some(window))` (`src/app.rs`).
- `ImageFormat` (in `src/platform.rs`) has variants for PNG, JPEG, WebP,
  GIF, SVG, BMP, TIFF, ICO and Netpbm; pass the format the event's
  `mimetype` names after checking it against the bytes.
