# Plan: the words the window uses

Status: **proposed** (researched 2026-12-18). It surveys how editors and
tiling tools name their parts and recommends user-visible words for
[Q346](../open-questions.md#for-the-user). It does not answer Q346 and
changes nothing in the [glossary](../architecture.md#glossary): a rename
starts there, in one commit with every document and skill that uses the
name (AGENTS.md). Its own open question is Q362. Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans).

## Problem

The glossary names the parts of a window: a **window** has one
**workspace**, made of **regions** (the **centre** and three **docks**);
each region holds a **layout tree** whose **splits** end in
**tab groups**; each tab group holds **panels**, one active; a **view**
is a kind of panel. The owner says *tab*, *pane* and *view*, and asked
on 2026-12-18 whether Vim's *buffer* fits a room shown in several places
(Q346). As Q346 records, kyubi keeps one matrix-sdk-ui timeline per
(account, room) however many panels show it, one copy of its rows in the
window, one shared draft (Q108), and per panel its own scroll,
selection, reply target and shown spoilers: Vim's buffer and window,
without hidden buffers.

The question is which words the user reads: labels, palette entries,
action descriptions, status lines, accessible names and the user
documentation. Action *names* (`workspace::FocusGroup`) are API for
keymaps and `kyubi-ctl`; renaming them breaks users' keymap files, so
they change only with a reason.

## Survey

Read 2026-12-18 in each tool's own documentation. Two quotes rest on
search snippets because the page did not load (Emacs' Windows node,
Apple's HIG).

| Tool | OS window | Split area | Tab holds | Thing shown | Tabs sharing an area | Side areas | Same thing twice |
|---|---|---|---|---|---|---|---|
| Vim, Neovim | the Vim window | **window** | a **tab page**: a set of windows | **buffer** | none | none | "multiple windows on one buffer" |
| GNU Emacs | **frame** | **window** | Tab Bar: a window configuration; Tab Line: a buffer | **buffer** | the Tab Line | none | "different parts of one buffer" |
| VS Code | window | **editor group** | an **editor** | editor | editor group | **Primary** and **Secondary Side Bar** (holding **views**), the **Panel** region (holding panels) | "Split Editor" |
| Zed | window | **pane** (in the centre) | an **item** | item | pane | **docks** holding **panels**: "A dock contains one or more Panels, not Panes" | not documented |
| Helix | terminal | **split** (a `View` in code) | none | **document** | none | none | "Multiple views are able to display the same document" |
| tmux | the terminal | **pane** | a **window**: a whole screen | the pane's terminal | window | none | a window may be linked to several sessions |
| i3 | output | **container** | a window in a **tabbed** container | an X11 **window** | tabbed or stacking container | dock areas (bars) | no |
| JetBrains IDEs | main window | split ("splitter", "Opposite Group") | an editor tab | editor | group | **tool windows** | not stated |
| Sublime Text | window | **group** | a **sheet** | a **view** of a **buffer** | group | side bar | **clones**: views sharing one buffer |
| Obsidian | window | **tab group** | a tab "contains a view" | **view** | tab group | sidebars of tabs and tab groups | linked views |
| kitty | **OS window** | kitty window | a tab of kitty windows | program | none | none | no |
| WezTerm, Windows Terminal | window | **pane** | a tab of panes | pane | none | none | no |

Platform and accessibility terms:

- WAI-ARIA's tabs pattern: `tablist`, `tab`, `tabpanel`, "the element
  that contains the content associated with a tab": kyubi's *panel* in
  ARIA's own sense.
- WAI-ARIA's window splitter: "a moveable separator between two
  sections, or panes, of a window"; role `separator`; F6 cycles panes.
- Apple's split views manage "multiple adjacent panes" (snippet);
  WinUI's split view has "an expandable/collapsible pane", meaning a
  drawer.
- AccessKit's `Role` has `Window`, `Pane`, `Splitter`, `Tab`, `TabList`,
  `TabPanel`, `Group` and `Document` (docs.rs, latest 0.25.2; kyubi's
  locked version not compared).

### Words that mislead

- **window**: the OS window in VS Code, Zed, JetBrains, Obsidian, Slack
  and kitty; a split in Vim and Emacs; a whole tab-like screen in tmux;
  an X11 window in i3. Anything but the OS window misleads most users.
- **tab**: one thing shown, nearly everywhere; a layout in Vim and
  Emacs' tab bar; a set of splits in tmux, kitty and WezTerm.
- **pane**: a split area in Zed (with tabs), tmux, WezTerm, Windows
  Terminal and ARIA; a sidebar or drawer in Apple's and WinUI's guides.
  One letter from *panel*.
- **panel**: a dock's content in VS Code and Zed, and VS Code's bottom
  region itself; ARIA's tab content. Kyubi's panel is ARIA's.
- **view**: a split in Helix, a document view in Sublime and Obsidian,
  side-bar content in VS Code.
- **group**: the one consistent word: VS Code's editor group, Obsidian's
  tab group, Sublime's groups, JetBrains' "Opposite Group" all mean tabs
  sharing one area.
- **buffer**: understood by Vim and Emacs users; meaningless or wrong (a
  network buffer) to others.

## Options for the user-visible words

| Glossary term | Option 1: keep the glossary's words | Option 2: editor words | Option 3 (recommended) |
|---|---|---|---|
| window | window | window | **window** |
| tab group | tab group | pane | **tab group** in labels and docs, "group" in short labels ("Next group") |
| panel | panel | tab / editor | **tab** wherever the user acts on one in its group ("Close tab", "Move tab right", "Pin tab"); **panel** only where a doc explains what a tab shows |
| view | view | view | **view** ("Open view…", "Log view") |
| region / dock | dock | sidebar, panel | Q362: **left dock**, **right dock**, **bottom dock**; "sidebar" kept for the navigator's sidebar (D94) and the timeline's member sidebar |
| split (noun) | split | split | **split** as the verb ("Split right"); no noun shown |
| the shared per-room state | none | buffer | **none shown**: "the room is open in two tabs"; drafts say they are shared |

### Why option 3

- **Tab group over pane.** "Group" is the only word the surveyed tools
  agree on for tabs sharing an area, and the glossary already uses it.
  "Pane" is the more common word for a split area in general (Zed,
  terminals, ARIA), and the owner uses it; but beside *panel* it is a
  near-homonym in speech and screen-reader output, and in Apple's and
  WinUI's guides it means a sidebar. If the owner prefers *pane*, it
  should replace *tab group* everywhere the user reads it, and *panel*
  should then not be shown to users at all, to keep the two apart.
- **Tab for a panel in the user's hands.** Every panel sits in a tab
  group and shows as a tab, in a dock as in the centre (D17), so the
  user acts on tabs. Kyubi's accessible roles stay ARIA's (`tab`,
  `tabpanel`), which already pair the two words this way.
- **No buffer.** The shared state is invisible except through the shared
  draft; naming it would teach a concept the user never acts on. Vim's
  word also implies hidden buffers and a buffer list, which kyubi does
  not have: a room no panel shows is closed (`Command::CloseTimeline`).
  Inside the code and design documents a name may still help; if the
  glossary wants one, "room mirror" says what it is without borrowing
  Vim's.
- **Keep action names.** `workspace::FocusGroup`, `tab_group::Close` and
  the rest already say group; their palette labels change, their names
  do not, so no keymap breaks.

## Open questions

- [Q346](../open-questions.md#for-the-user) (existing): pane or tab
  group, and buffer.
- **Q362.** What the docks are called where the user reads them: "left
  dock", "left sidebar", or "left panel"; and whether the bottom dock is
  "the bottom panel", as VS Code calls its region.

## Work

One TODO item, after Q346 and Q362 are answered: the glossary changed
first if the owner's words differ from it, then the palette labels,
action descriptions, accessible labels, status texts and
[ui-and-keyboard.md](../ui-and-keyboard.md) in the same commit, with a
test that lists the palette's labels so the words stay consistent.

## Sources

All read 2026-12-18.

- Vim 9.2 [windows.txt](https://vimhelp.org/windows.txt.html) ("A buffer
  is the in-memory text of a file. A window is a viewport on a buffer. A
  tab page is a collection of windows.") and
  [tabpage.txt](https://vimhelp.org/tabpage.txt.html); Neovim
  [windows](https://neovim.io/doc/user/windows.html).
- Emacs:
  [Frames](https://www.gnu.org/software/emacs/manual/html_node/emacs/Frames.html),
  [Tab Bars](https://www.gnu.org/software/emacs/manual/html_node/emacs/Tab-Bars.html),
  [Windows](https://www.gnu.org/software/emacs/manual/html_node/emacs/Windows.html)
  (snippet).
- VS Code:
  [user interface](https://code.visualstudio.com/docs/getstarted/userinterface),
  [custom layout](https://code.visualstudio.com/docs/configure/custom-layout).
- Zed:
  [development glossary](https://zed.dev/docs/development/glossary),
  [docs](https://zed.dev/docs/),
  [terminal](https://zed.dev/docs/terminal).
- Helix:
  [architecture.md](https://raw.githubusercontent.com/helix-editor/helix/master/docs/architecture.md),
  [keymap](https://docs.helix-editor.com/keymap.html),
  [usage](https://docs.helix-editor.com/usage.html).
- tmux: [man page](https://man7.org/linux/man-pages/man1/tmux.1.html).
- i3: [user guide](https://i3wm.org/docs/userguide.html).
- JetBrains:
  [tool windows](https://www.jetbrains.com/help/idea/tool-windows.html),
  [code editor](https://www.jetbrains.com/help/idea/using-code-editor.html).
- Sublime Text:
  [API reference](https://www.sublimetext.com/docs/api_reference.html).
- kitty: [overview](https://sw.kovidgoyal.net/kitty/overview/); WezTerm:
  [SplitPane](https://wezterm.org/config/lua/keyassignment/SplitPane.html);
  Windows Terminal:
  [panes](https://learn.microsoft.com/en-us/windows/terminal/panes).
- Obsidian: [glossary](https://obsidian.md/help/glossary),
  [tabs](https://obsidian.md/help/tabs).
- WAI-ARIA APG: [tabs](https://www.w3.org/WAI/ARIA/apg/patterns/tabs/),
  [window splitter](https://www.w3.org/WAI/ARIA/apg/patterns/windowsplitter/).
- Apple HIG
  [split views](https://developer.apple.com/design/human-interface-guidelines/split-views)
  (snippet); WinUI
  [split view](https://learn.microsoft.com/en-us/windows/apps/design/controls/split-view);
  AccessKit
  [`Role`](https://docs.rs/accesskit/latest/accesskit/enum.Role.html).
