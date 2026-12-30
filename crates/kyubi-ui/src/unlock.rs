// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The window before the first window
//! ([D392, D634](../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md](../../docs/ui-and-keyboard.md#the-passphrase-window)):
//! it asks for the passphrase that opens the keys, or for a new one at the
//! first start of a system without a keyring, or says why kyubi cannot
//! start. It is also where the keys are put behind a passphrase, get another
//! one, or go back to the keyring: no account runs yet then.
//!
//! It opens nothing itself but the key file, and hands the opened store to
//! the start that waits for it. What it may ask for is the core's answer
//! (`passphrase_start`, ST-20), and so is whether a new passphrase will do
//! (`check_new_passphrase`, ST-22), whether the keys may move (ST-29) and
//! how long wrong tries wait (`passphrase_wait_secs`, ST-26). The passphrase
//! goes from its masked field to the key file and nowhere else: no value is
//! published, logged or kept.

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, App, AppContext as _, Bounds, Context, Div, Entity, FocusHandle,
    Focusable as _, InteractiveElement as _, IntoElement, ParentElement as _, PathPromptOptions,
    Pixels, Point, Render, Role, ScrollHandle, SharedString, Size, StatefulInteractiveElement as _,
    Styled as _, Task, Window, WindowBounds, WindowHandle, WindowOptions, div, point, px, size,
};
use gpui_base::input::{Input, InputAccessibility, InputState};
use gpui_component::{Root, TitleBar};
use kyubi_core::storage::{
    KeyMoveRefusal, PassphraseRefusal, PassphraseStart, check_new_passphrase, passphrase_wait_secs,
};
use kyubi_matrix::storage::key_move::{self, MoveError};
use kyubi_matrix::storage::{
    AcctId, KeyFileError, KeyFiles, PassphraseStore, SecretStore, Stretch, Unlocking,
};
use zeroize::Zeroizing;

use crate::a11y::Pressable as _;
use crate::os_contrast::SystemContrast;
use crate::theme::{
    OUTLINE, RADIUS_CONTROL, Tokens, Wanted, field_frame, scaled, shape::Depth as _, spaced,
};

/// The window's actions.
pub mod actions {
    gpui::actions!(
        unlock,
        [
            /// Open Kyubi with the passphrase typed, or make the typed one
            /// the new passphrase.
            Submit,
            /// Quit Kyubi without opening it.
            Quit,
            /// Go back without doing what was asked.
            Back,
            /// Choose a file that has to be there beside the passphrase.
            AddKeyFile,
            /// Use the passphrase without the files chosen.
            ForgetKeyFiles,
            /// Choose a file that has to be there beside the new passphrase.
            AddNewKeyFile,
            /// Use the new passphrase without the files chosen.
            ForgetNewKeyFiles,
            /// Put the locked accounts aside and begin anew.
            StartOver,
            /// Show more of a text that the window has no room for.
            PageDown,
            /// Go back up in a text that the window has no room for.
            PageUp,
        ]
    );
}

/// What the window is opened for.
pub enum Ask {
    /// What a start without an open store has to ask.
    Start(PassphraseStart),
    /// Put the keys of these accounts, now in `keyring`, behind a passphrase.
    Protect {
        /// Where the keys are.
        keyring: Arc<dyn SecretStore>,
        /// Whose they are.
        accounts: Vec<AcctId>,
    },
    /// Give the key file another passphrase.
    Change,
    /// Move the keys from the key file into `keyring`.
    ToKeyring {
        /// Where they go.
        keyring: Arc<dyn SecretStore>,
    },
}

impl std::fmt::Debug for Ask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Start(_) => "Start(..)",
            Self::Protect { .. } => "Protect(..)",
            Self::Change => "Change",
            Self::ToKeyring { .. } => "ToKeyring(..)",
        })
    }
}

/// What the window ends with.
pub enum Opened {
    /// The key file is open.
    File(Arc<PassphraseStore>),
    /// The keys are in this keyring.
    Keyring(Arc<dyn SecretStore>),
    /// The accounts were put aside, and kyubi has to start again.
    StartedOver,
}

impl std::fmt::Debug for Opened {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::File(_) => "File(..)",
            Self::Keyring(_) => "Keyring(..)",
            Self::StartedOver => "StartedOver",
        })
    }
}

/// How wide the window opens at a zoom of 100 %.
const WIDE: f32 = 540.;

/// What takes the end of the window, once.
type Done = Box<dyn FnOnce(Opened, &mut App)>;

/// What the window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    /// The passphrase opens the keys.
    Enter,
    /// The same, right after the keys went behind it: only once it opened
    /// them does the keyring forget them (D634).
    EnterAgain,
    /// The first start.
    New,
    /// The keys are in a keyring that did not open.
    Refuse,
    /// The same, where the key file from before they moved there is kept
    /// (D634).
    RefuseOrGoBack,
    /// The passphrase from then goes back to that file.
    GoBack,
    Protect,
    Change,
    ToKeyring,
    /// Whether to begin anew.
    Over,
    /// The accounts were put aside.
    PutAside,
}

/// Which key files a row of the window holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Files {
    /// Those of the passphrase there is.
    Now,
    /// Those of the new one.
    New,
}

impl Form {
    /// The labels of its fields, and their IDs.
    fn fields(self) -> &'static [(&'static str, &'static str)] {
        const PASSPHRASE: (&str, &str) = ("Passphrase", "kyubi.unlock.passphrase");
        const NEW: (&str, &str) = ("New passphrase", "kyubi.unlock.new");
        const AGAIN: (&str, &str) = ("The same passphrase again", "kyubi.unlock.again");
        match self {
            Self::Enter | Self::EnterAgain | Self::ToKeyring | Self::GoBack => &[PASSPHRASE],
            Self::New | Self::Protect => &[NEW, AGAIN],
            Self::Change => &[("Passphrase now", "kyubi.unlock.passphrase"), NEW, AGAIN],
            Self::Refuse | Self::RefuseOrGoBack | Self::Over | Self::PutAside => &[],
        }
    }

    /// Its rows of key files.
    fn files(self) -> &'static [Files] {
        match self {
            Self::Enter | Self::EnterAgain | Self::ToKeyring | Self::GoBack => &[Files::Now],
            Self::New | Self::Protect => &[Files::New],
            Self::Change => &[Files::Now, Files::New],
            Self::Refuse | Self::RefuseOrGoBack | Self::Over | Self::PutAside => &[],
        }
    }

    /// What its first button does.
    fn submit(self) -> Option<&'static str> {
        Some(match self {
            Self::Enter | Self::EnterAgain => "Open Kyubi",
            Self::New | Self::Protect => "Use this passphrase",
            Self::Change => "Change the passphrase",
            Self::ToKeyring => "Move the keys",
            Self::Over => "Start over",
            Self::RefuseOrGoBack => "Use my earlier passphrase\u{2026}",
            Self::GoBack => "Go back to it",
            Self::PutAside => "Start Kyubi again",
            Self::Refuse => return None,
        })
    }

    /// How tall the window opens for it at a zoom of 100 %, so that all of it
    /// is in sight with a line or two to spare. A test holds these to what
    /// the forms take.
    fn tall(self) -> f32 {
        match self {
            Self::Refuse => 300.,
            Self::Enter | Self::Over | Self::PutAside => 350.,
            Self::EnterAgain | Self::ToKeyring => 370.,
            // The first leads to the second.
            Self::RefuseOrGoBack | Self::GoBack => 470.,
            Self::New | Self::Protect => 580.,
            Self::Change => 620.,
        }
    }

    /// Whether there is something to go back to.
    fn has_back(self) -> bool {
        matches!(
            self,
            Self::Protect | Self::Change | Self::ToKeyring | Self::Over | Self::GoBack
        )
    }
}

/// The view of the window.
pub struct Unlock {
    form: Form,
    data: PathBuf,
    /// The keyring the keys are in or go to, if a move was asked for.
    keyring: Option<Arc<dyn SecretStore>>,
    /// The accounts whose keys a move takes along.
    accounts: Vec<AcctId>,
    /// The form's fields.
    fields: Vec<Entity<InputState>>,
    /// The key files chosen beside the passphrase there is, and beside the
    /// new one.
    files: [Vec<PathBuf>; 2],
    /// Why the last try did not open the keys, or what was done.
    said: Option<SharedString>,
    /// Whether a passphrase is being stretched.
    working: bool,
    /// The wrong tries in a row.
    failures: u32,
    /// Whether the next try has to wait.
    waiting: bool,
    done: Option<Done>,
    /// What has the keys while there is no field, so that the window's own
    /// keys work.
    focus: FocusHandle,
    /// Where the part above the buttons is scrolled to.
    scroll: ScrollHandle,
    /// The row of key files last changed, and the field that had the keys
    /// then: the row stays in sight until another field has them.
    files_changed: Option<(Files, Option<usize>)>,
    tokens: Tokens,
}

/// What a try came to.
enum Outcome {
    Done(Opened),
    /// The keys are behind the new passphrase.
    Protected,
    /// The accounts are in the folder of this name.
    PutAside(String),
}

/// Why a try came to nothing.
#[derive(Debug)]
enum Failure {
    KeyFile(KeyFileError),
    Move(MoveError),
    PutAside,
}

impl From<KeyFileError> for Failure {
    fn from(e: KeyFileError) -> Self {
        Self::KeyFile(e)
    }
}

impl From<MoveError> for Failure {
    fn from(e: MoveError) -> Self {
        match e {
            MoveError::KeyFile(e) => Self::KeyFile(e),
            other => Self::Move(other),
        }
    }
}

/// What was typed and chosen, for one try.
struct Typed {
    /// Of the passphrase there is, empty where the form asks for none.
    now: Zeroizing<String>,
    /// Of the new one.
    new: Zeroizing<String>,
    files: [Vec<PathBuf>; 2],
}

/// Does what `form` asks for, off the window's thread. Stretching takes a
/// good part of a second and 64 MiB on purpose.
fn work(
    form: Form,
    data: &Path,
    typed: &Typed,
    keyring: Option<Arc<dyn SecretStore>>,
    accounts: &[AcctId],
) -> Result<Outcome, Failure> {
    let [now, new] = &typed.files;
    let (now, new) = (KeyFiles::read(now)?, KeyFiles::read(new)?);
    let now = Unlocking {
        passphrase: &typed.now,
        key_files: &now,
    };
    let new = Unlocking {
        passphrase: &typed.new,
        key_files: &new,
    };
    let opened = |store| Ok(Outcome::Done(Opened::File(Arc::new(store))));
    match (form, keyring) {
        (Form::New, _) => opened(PassphraseStore::create(data, new)?),
        (Form::Change, _) => {
            let store = PassphraseStore::open(data, now)?;
            store.change_passphrase(now, new, Stretch::CHOSEN)?;
            opened(store)
        }
        (Form::Protect, Some(keyring)) => {
            key_move::to_passphrase(&*keyring, data, accounts, new, Stretch::CHOSEN)?;
            Ok(Outcome::Protected)
        }
        (Form::ToKeyring, Some(keyring)) => {
            let store = PassphraseStore::open(data, now)?;
            key_move::to_keyring(&store, &*keyring, data)?;
            Ok(Outcome::Done(Opened::Keyring(keyring)))
        }
        (Form::Over, _) => key_move::put_aside(data)
            .map(Outcome::PutAside)
            .map_err(|_io| Failure::PutAside),
        (Form::GoBack, _) => opened(key_move::go_back(data, now)?),
        _ => opened(PassphraseStore::open(data, now)?),
    }
}

impl std::fmt::Debug for Unlock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Unlock")
            .field("working", &self.working)
            .finish_non_exhaustive()
    }
}

/// Opens the window for `ask`, over the data directory `data`; `note` is what
/// it says before any try. `done` gets
/// what it ended with; the caller closes this window after it has opened its
/// own, since the last window's end is the application's.
///
/// # Errors
///
/// The task fails when the platform cannot open a window.
pub fn open_window(
    ask: Ask,
    note: Option<&'static str>,
    data: PathBuf,
    done: impl FnOnce(Opened, &mut App) + 'static,
    cx: &mut App,
) -> Task<anyhow::Result<WindowHandle<Root>>> {
    let form = form_of(&ask, &data);
    let bounds = Bounds::centered(None, room_for(form, cx), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(320.), px(260.))),
            titlebar: Some(TitleBar::title_bar_options()),
            app_owns_titlebar_drag: true,
            app_id: Some(crate::notify::DESKTOP_ID.to_owned()),
            ..WindowOptions::default()
        },
        move |window, cx| {
            window.set_window_title("Kyubi");
            let view = cx.new(|cx| {
                let mut view = Unlock::new(ask, data, Box::new(done), window, cx);
                view.said = note.map(SharedString::new_static);
                view
            });
            cx.new(|cx| Root::new(view, window, cx))
        },
    )
}

/// The form the window begins with.
fn form_of(ask: &Ask, data: &Path) -> Form {
    match ask {
        Ask::Start(PassphraseStart::AskExisting) => Form::Enter,
        Ask::Start(PassphraseStart::AskNew) => Form::New,
        Ask::Start(PassphraseStart::Refuse) if key_move::old_file_left(data) => {
            Form::RefuseOrGoBack
        }
        Ask::Start(PassphraseStart::Refuse) => Form::Refuse,
        Ask::Protect { .. } => Form::Protect,
        Ask::Change => Form::Change,
        Ask::ToKeyring { .. } => Form::ToKeyring,
    }
}

/// How large the window opens for `form` at the zoom the settings ask for.
/// `Bounds::centered` makes it no larger than the screen, less the taskbar
/// where the system says what that takes; there the form scrolls.
fn room_for(form: Form, cx: &mut App) -> Size<Pixels> {
    let (wanted, _) = Wanted::with_theme(
        kyubi_core::settings::DEFAULT_PROFILE,
        &crate::theme::draft::Draft::default(),
        cx,
    );
    let rem = crate::theme::text_size(wanted.appearance.zoom);
    size(
        scaled(WIDE).to_pixels(rem),
        scaled(form.tall()).to_pixels(rem),
    )
}

impl Unlock {
    fn new(
        ask: Ask,
        data: PathBuf,
        done: Done,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let form = form_of(&ask, &data);
        let (keyring, accounts) = match ask {
            Ask::Protect { keyring, accounts } => (Some(keyring), accounts),
            Ask::ToKeyring { keyring } => (Some(keyring), Vec::new()),
            Ask::Start(_) | Ask::Change => (None, Vec::new()),
        };
        // What the taskbar and the window switcher call it.
        window.set_window_title(crate::notify::APP_NAME);
        let tokens = look(window, cx);
        cx.observe_global_in::<SystemContrast>(window, |this, window, cx| {
            this.tokens = look(window, cx);
            cx.notify();
        })
        .detach();
        cx.observe_window_appearance(window, |this, window, cx| {
            this.tokens = look(window, cx);
            cx.notify();
        })
        .detach();
        let mut this = Self {
            form,
            data,
            keyring,
            accounts,
            fields: Vec::new(),
            files: [Vec::new(), Vec::new()],
            said: None,
            working: false,
            failures: 0,
            waiting: false,
            done: Some(done),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            files_changed: None,
            tokens,
        };
        this.show(form, window, cx);
        this
    }

    /// Changes to `form`, with empty fields and the focus in the first.
    fn show(&mut self, form: Form, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.form = form;
        self.said = None;
        self.files_changed = None;
        self.scroll.set_offset(Point::default());
        self.fields = form
            .fields()
            .iter()
            .map(|(label, id)| masked_field(label, id, window, cx))
            .collect();
        self.focus_first(window, cx);
        cx.notify();
    }

    fn focus_first(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let first = self.fields.first().map(|f| f.read(cx).focus_handle(cx));
        window.focus(first.as_ref().unwrap_or(&self.focus), cx);
    }

    /// `unlock::Submit`.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.working || self.waiting || self.done.is_none() || self.form.submit().is_none() {
            return;
        }
        match self.form {
            Form::PutAside => return self.end(Opened::StartedOver, cx),
            Form::RefuseOrGoBack => return self.show(Form::GoBack, window, cx),
            _ => {}
        }
        let mut typed: Vec<Zeroizing<String>> = self
            .fields
            .iter()
            .map(|field| Zeroizing::new(field.read(cx).value().to_string()))
            .collect();
        let new = if self.form.files().contains(&Files::New) {
            let (again, new) = (typed.pop(), typed.pop().unwrap_or_default());
            let alike = again.is_some_and(|again| *again == *new);
            if let Err(why) = check_new_passphrase(new.chars().count(), alike) {
                self.say(refusal(why), cx);
                return;
            }
            new
        } else {
            Zeroizing::default()
        };
        let typed = Typed {
            now: typed.pop().unwrap_or_default(),
            new,
            files: self.files.clone(),
        };
        self.working = true;
        self.said = None;
        cx.notify();
        let (form, data) = (self.form, self.data.clone());
        let (keyring, accounts) = (self.keyring.clone(), self.accounts.clone());
        let work =
            cx.background_spawn(async move { work(form, &data, &typed, keyring, &accounts) });
        cx.spawn_in(window, async move |this, cx| {
            let outcome = work.await;
            let _closed = this.update_in(cx, |this, window, cx| {
                this.answered(outcome, window, cx);
            });
        })
        .detach();
    }

    /// The try ended.
    fn answered(
        &mut self,
        outcome: Result<Outcome, Failure>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.working = false;
        for field in &self.fields {
            field.update(cx, |field, cx| field.set_value("", window, cx));
        }
        match outcome {
            Ok(Outcome::Done(opened)) => self.end(opened, cx),
            Ok(Outcome::Protected) => {
                // The files are asked for again, as the passphrase is.
                self.files = [Vec::new(), Vec::new()];
                self.show(Form::EnterAgain, window, cx);
            }
            Ok(Outcome::PutAside(folder)) => {
                self.show(Form::PutAside, window, cx);
                self.say(
                    format!(
                        "Your accounts are now in the folder \u{201c}{folder}\u{201d}, inside the \
                         folder where Kyubi keeps its data."
                    ),
                    cx,
                );
            }
            Err(e) => {
                self.focus_first(window, cx);
                let why = failure(&e);
                if !matches!(e, Failure::KeyFile(KeyFileError::Closed)) {
                    self.say(why, cx);
                    return;
                }
                self.failures = self.failures.saturating_add(1);
                match passphrase_wait_secs(self.failures) {
                    0 => self.say(why, cx),
                    1 => self.wait(1, format!("{why} Wait a second before the next try."), cx),
                    secs => self.wait(
                        secs,
                        format!("{why} Wait {secs} seconds before the next try."),
                        cx,
                    ),
                }
            }
        }
    }

    /// Takes no try for `secs`.
    fn wait(&mut self, secs: u32, why: String, cx: &mut Context<'_, Self>) {
        self.waiting = true;
        self.say(why, cx);
        let over = cx
            .background_executor()
            .timer(Duration::from_secs(u64::from(secs)));
        cx.spawn(async move |this, cx| {
            over.await;
            let _closed = this.update(cx, |this, cx| {
                this.waiting = false;
                cx.notify();
            });
        })
        .detach();
    }

    /// Hands `opened` on, once.
    fn end(&mut self, opened: Opened, cx: &mut Context<'_, Self>) {
        if let Some(done) = self.done.take() {
            // Not inside this view's own update: what follows opens the main
            // window and closes this one.
            cx.defer(move |cx| done(opened, cx));
        }
        cx.notify();
    }

    /// `unlock::Back`: the start goes on as if nothing had been asked.
    fn back(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.working || !self.form.has_back() {
            return;
        }
        match self.keyring.take_if(|_| self.form == Form::Protect) {
            Some(keyring) => self.end(Opened::Keyring(keyring), cx),
            None if self.form == Form::GoBack => self.show(Form::RefuseOrGoBack, window, cx),
            None => self.show(Form::Enter, window, cx),
        }
    }

    /// `unlock::StartOver`: asks first.
    fn start_over(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.form == Form::Enter && !self.working {
            self.show(Form::Over, window, cx);
            if key_move::forgetting_owed(&self.data) {
                self.say(COPIES_LEFT, cx);
            }
        }
    }

    fn files_of(&mut self, which: Files) -> &mut Vec<PathBuf> {
        let [now, new] = &mut self.files;
        match which {
            Files::Now => now,
            Files::New => new,
        }
    }

    /// Asks the system for files to use beside a passphrase.
    fn add_files(&mut self, which: Files, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.working || !self.form.files().contains(&which) {
            return;
        }
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let _closed = this.update_in(cx, |this, window, cx| {
                this.take_files(which, paths, window, cx);
            });
        })
        .detach();
    }

    fn take_files(
        &mut self,
        which: Files,
        paths: Vec<PathBuf>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let files = self.files_of(which);
        for path in paths {
            if !files.contains(&path) {
                files.push(path);
            }
        }
        self.files_changed = Some((which, self.typed_in(window, cx)));
        cx.notify();
    }

    fn forget_files(&mut self, which: Files, cx: &mut Context<'_, Self>) {
        if !self.working {
            self.files_of(which).clear();
            cx.notify();
        }
    }

    /// The row that names the key files of a passphrase.
    fn files_row(&self, which: Files) -> AnyElement {
        let [now, new] = &self.files;
        let (files, two) = match which {
            Files::Now => (now, self.form.files().len() > 1),
            Files::New => (new, self.form.files().len() > 1),
        };
        let names: Vec<String> = files
            .iter()
            .filter_map(|path| path.file_name())
            .map(|name| name.display().to_string())
            .collect();
        let what = match (which, two) {
            (Files::New, true) => "Key files of the new one",
            (Files::Now, true) => "Key files now",
            _ => "Key files",
        };
        let text: SharedString = if names.is_empty() {
            format!("{what}: none").into()
        } else {
            format!("{what}: {}", names.join(", ")).into()
        };
        let (add, forget): (Box<dyn Action>, Box<dyn Action>) = match which {
            Files::Now => (
                Box::new(actions::AddKeyFile),
                Box::new(actions::ForgetKeyFiles),
            ),
            Files::New => (
                Box::new(actions::AddNewKeyFile),
                Box::new(actions::ForgetNewKeyFiles),
            ),
        };
        let (add_id, forget_id) = match which {
            Files::Now => ("kyubi.unlock.add-file", "kyubi.unlock.forget-files"),
            Files::New => ("kyubi.unlock.add-new-file", "kyubi.unlock.forget-new-files"),
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(scaled(12.))
                    .text_color(self.tokens.text_muted)
                    .child(text),
            )
            .child(self.button(add_id, "Add a file\u{2026}", false, add))
            .when(!files.is_empty(), |d| {
                d.child(self.button(forget_id, "Use none", false, forget))
            })
            .into_any_element()
    }

    /// The field that has the keys.
    fn typed_in(&self, window: &Window, cx: &App) -> Option<usize> {
        self.fields
            .iter()
            .position(|field| field.read(cx).focus_handle(cx).is_focused(window))
    }

    /// The heading, the text, the fields and the key files. They scroll where
    /// the window is too small for them, and what has the keys stays in
    /// sight.
    fn above(
        &self,
        heading: &'static str,
        paragraphs: &'static [&'static str],
        window: &Window,
        cx: &App,
    ) -> crate::scroll::Scrolled {
        let t = &self.tokens;
        let first = 1 + paragraphs.len();
        let typed_in = self.typed_in(window, cx);
        let row = self.files_changed.filter(|(_, then)| *then == typed_in);
        let row = row.and_then(|(which, _)| self.form.files().iter().position(|f| *f == which));
        let shown = match row {
            Some(row) => Some(first + self.fields.len() + row),
            None => typed_in.map(|field| first + field),
        };
        let area = div()
            .id("unlock-text")
            .px(scaled(28.))
            .pt(scaled(28.))
            .flex()
            .flex_col()
            .gap(scaled(14.))
            .child(
                div()
                    .id("unlock-heading")
                    .role(Role::Heading)
                    .aria_label(heading)
                    .flex_none()
                    .text_size(scaled(19.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(heading),
            )
            .children(
                paragraphs
                    .iter()
                    .map(|text| div().flex_none().text_color(t.text_muted).child(*text)),
            )
            .children(
                self.fields
                    .iter()
                    .zip(self.form.fields())
                    .map(|(field, (label, _))| self.field(label, field, window, cx)),
            )
            .children(self.form.files().iter().map(|which| self.files_row(*which)));
        // Another value whenever this part gets shorter or its lines more.
        let mut turn = DefaultHasher::new();
        let height = window.viewport_size().height.to_f64().to_bits();
        (height, &self.files, &self.said).hash(&mut turn);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "any bits of the hash tell two values apart"
        )]
        let turn = turn.finish() as usize;
        crate::scroll::scrolled(
            "unlock-scroll",
            div().flex_initial().min_h_0().w_full(),
            area,
        )
        .track(&self.scroll)
        .follow(shown)
        .turn(turn)
    }

    /// What was said last and the buttons, which are always in sight.
    fn below(&self, submit: Option<&'static str>) -> Div {
        let t = &self.tokens;
        let done = self.form == Form::PutAside;
        div()
            .flex_none()
            .px(scaled(28.))
            .pt(scaled(14.))
            .pb(scaled(24.))
            .flex()
            .flex_col()
            .gap(scaled(14.))
            .when_some(self.said.clone(), |d, said| {
                d.child(
                    div()
                        .id("unlock-said")
                        .role(Role::Alert)
                        .aria_label(said.clone())
                        .text_color(if done { t.text } else { t.danger })
                        .child(said),
                )
            })
            .child(
                div()
                    .debug_selector(|| "unlock-buttons".to_owned())
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(8.))
                    .when_some(submit, |d, label| {
                        d.child(self.button(
                            "kyubi.unlock.submit",
                            label,
                            true,
                            Box::new(actions::Submit),
                        ))
                    })
                    .when(self.form.has_back(), |d| {
                        d.child(self.button(
                            "kyubi.unlock.back",
                            "Back",
                            false,
                            Box::new(actions::Back),
                        ))
                    })
                    .when(self.form == Form::Enter && self.failures > 0, |d| {
                        d.child(self.button(
                            "kyubi.unlock.over",
                            "I lost my passphrase\u{2026}",
                            false,
                            Box::new(actions::StartOver),
                        ))
                    })
                    .child(self.button(
                        "kyubi.unlock.quit",
                        "Quit",
                        submit.is_none(),
                        Box::new(actions::Quit),
                    )),
            )
    }

    /// Scrolls by most of what is in sight, down for a negative `by`.
    fn page(&self, by: f32, cx: &mut Context<'_, Self>) {
        let step = self.scroll.bounds().size.height * 0.8 * by;
        let now = self.scroll.offset();
        let least = -self.scroll.max_offset().y;
        let y = (now.y + step).clamp(least.min(px(0.)), px(0.));
        self.scroll.set_offset(point(now.x, y));
        cx.notify();
    }

    fn say(&mut self, text: impl Into<SharedString>, cx: &mut Context<'_, Self>) {
        self.said = Some(text.into());
        cx.notify();
    }

    fn button(
        &self,
        id: &'static str,
        label: &'static str,
        strong: bool,
        action: Box<dyn Action>,
    ) -> AnyElement {
        let t = &self.tokens;
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .pressable(id, move |_, window, cx| {
                window.dispatch_action(action.boxed_clone(), cx);
            })
            .cursor_pointer()
            .flex_none()
            .px(scaled(12.))
            .py(spaced(5.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .stands_out(false)
            .border_color(if strong { t.accent } else { t.border })
            .bg(t.surface_raised)
            .when(strong, |d| d.font_weight(gpui::FontWeight::SEMIBOLD))
            .child(label)
            .into_any_element()
    }

    fn field(
        &self,
        label: &'static str,
        field: &Entity<InputState>,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let t = &self.tokens;
        let focused = field.read(cx).focus_handle(cx).is_focused(window);
        div()
            .flex()
            .flex_col()
            .gap(scaled(4.))
            .child(
                div()
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .child(label),
            )
            .child(
                div()
                    .key_context("UnlockPassphrase")
                    .h(scaled(32.))
                    .px(scaled(8.))
                    .flex()
                    .items_center()
                    .rounded(RADIUS_CONTROL)
                    .relative()
                    .bg(t.background)
                    .child(field_frame(
                        focused,
                        if focused { t.accent } else { t.border },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(Input::new(field)),
                    ),
            )
            .into_any_element()
    }
}

/// What starting over says where a move to a passphrase has not yet deleted
/// the keyring's copies: then the passphrase is not the only way.
const COPIES_LEFT: &str = "The system's keyring may still hold a copy of your keys. To go back to it, move the file keys.enc out of Kyubi's data folder and start Kyubi again.";

/// What the window says above its fields: a heading, then paragraphs.
fn words(form: Form) -> (&'static str, &'static [&'static str]) {
    const NEW: &str = "Use at least 8 characters; several random words are better. A lost passphrase cannot be recovered: you would sign in to your accounts again.";
    const FILES: &str = "A key file is optional: any file that must be there too, for example on a USB stick. Kyubi reads it and never changes it. If it is lost or changed, the passphrase alone opens nothing.";
    match form {
        Form::Enter => (
            "Enter your passphrase",
            &["It opens the keys of the accounts on this computer."],
        ),
        Form::EnterAgain => (
            "Enter your new passphrase once more",
            &[
                "Your keys are behind it now. Once it has opened them, Kyubi deletes them from the system's keyring.",
            ],
        ),
        Form::New => (
            "Choose a passphrase",
            &[
                "A passphrase protects the keys of your accounts on this computer. Kyubi asks for it each time it starts.",
                NEW,
                FILES,
            ],
        ),
        Form::Protect => (
            "Protect Kyubi with a passphrase",
            &[
                "The keys of your accounts move from the system's keyring behind this passphrase. Kyubi asks for it each time it starts.",
                NEW,
                FILES,
            ],
        ),
        Form::Change => (
            "Change the passphrase",
            &[
                "The keys stay the same. A copy of the old key file, in a backup for example, still opens with the old passphrase.",
                NEW,
            ],
        ),
        Form::ToKeyring => (
            "Keep the keys in the system's keyring",
            &[
                "Kyubi will open without a passphrase then, for whoever is logged in to this computer. Enter the passphrase to move the keys.",
            ],
        ),
        Form::Over => (
            "Start over without these accounts?",
            &[
                "Without the passphrase nobody can open the accounts stored here, and nobody can recover it. Kyubi can put them aside in a folder of their own and begin anew; you would sign in again, and need your recovery key for older encrypted messages.",
                "Nothing is deleted. Should you remember the passphrase, the folder can be put back by hand.",
            ],
        ),
        Form::PutAside => ("The accounts were put aside", &["Kyubi starts anew now."]),
        Form::Refuse => (
            "Kyubi cannot open your accounts",
            &[
                "Their keys are in this computer's keyring, and it did not open. Start or unlock the keyring, then start Kyubi again.",
                "Nothing was changed.",
            ],
        ),
        Form::RefuseOrGoBack => (
            "Kyubi cannot open your accounts",
            &[
                "Their keys are in this computer's keyring, and it did not open. Start or unlock the keyring, then start Kyubi again.",
                "If the keyring is gone for good, the passphrase that you used before still opens a copy of the keys from that time.",
                "Nothing was changed.",
            ],
        ),
        Form::GoBack => (
            "Go back to your earlier passphrase?",
            &[
                "Enter it to go back. Kyubi then asks for it each time it starts, and no longer looks for the keys in the keyring. If that opens again one day, Kyubi deletes its copies of the keys.",
                "An account that you added since then has its key in the keyring alone, and stays locked. Moving the keys back into the keyring opens it again; if the keyring is gone for good, you would sign in to that account again.",
            ],
        ),
    }
}

/// Why a new passphrase will not do.
fn refusal(why: PassphraseRefusal) -> &'static str {
    match why {
        PassphraseRefusal::TooShort => "That is too short: use at least 8 characters.",
        PassphraseRefusal::NotAlike => "The two passphrases are not the same.",
    }
}

/// Why a try came to nothing.
fn failure(e: &Failure) -> &'static str {
    let e = match e {
        Failure::KeyFile(e) => e,
        Failure::PutAside => {
            return "The accounts could not all be put aside. What was moved is in a folder beside the others; try again.";
        }
        Failure::Move(MoveError::Refused(KeyMoveRefusal::AnothersKeys)) => {
            return "The keyring holds the keys of another Kyubi folder on this computer. Your keys stay where they are.";
        }
        Failure::Move(MoveError::Refused(KeyMoveRefusal::AlreadyThere)) => {
            return "The keys are there already.";
        }
        Failure::Move(MoveError::Session(_)) => {
            return "The accounts' files could not be written. Your keys stay where they are.";
        }
        Failure::Move(_) => {
            return "The system's keyring could not be used. Your keys stay where they are.";
        }
    };
    match e {
        KeyFileError::Closed => {
            "That does not open your keys. Check the passphrase, and the key files if you use any."
        }
        KeyFileError::Damaged => "The file with your keys is damaged. Nothing was changed.",
        KeyFileError::Exists => {
            "Keys have been stored here in the meantime. Start Kyubi again to open them."
        }
        KeyFileError::Accounts => {
            "Accounts have been added here in the meantime. Start Kyubi again to open them."
        }
        KeyFileError::KeyFile(_) => "A key file could not be read.",
        KeyFileError::EmptyKeyFile => {
            "A key file is empty, so it protects nothing. Choose another."
        }
        KeyFileError::Memory => {
            "There is not enough free memory. Close other programs and try again."
        }
        KeyFileError::Random => "The system gave no random numbers for a key. Try again.",
        KeyFileError::Io(..) => "The file with your keys could not be read or written.",
    }
}

/// A masked field that publishes no value.
fn masked_field(
    label: &'static str,
    id: &'static str,
    window: &mut Window,
    cx: &mut Context<'_, Unlock>,
) -> Entity<InputState> {
    cx.new(|cx| {
        let mut state = InputState::new(window, cx).masked(true);
        state.set_accessibility(
            InputAccessibility::new(Some(Role::TextInput))
                .with_label(Some(label.into()))
                .with_accessibility_id(Some(id.into()))
                .with_value_exposed(false),
        );
        state
    })
}

/// The colours the settings ask for, applied to the window with its zoom.
fn look(window: &mut Window, cx: &mut App) -> Tokens {
    let (wanted, _) = Wanted::with_theme(
        kyubi_core::settings::DEFAULT_PROFILE,
        &crate::theme::draft::Draft::default(),
        cx,
    );
    crate::theme::shape::set(&wanted.shape);
    wanted.draw_fonts_locked(cx);
    let (look, tokens, _) = wanted.colours(false, None, window, cx);
    crate::theme::apply_to_components(&tokens, look.mode, wanted.appearance.zoom, window, cx);
    tokens
}

impl Render for Unlock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        crate::a11y::Pressables::begin_frame(window, cx);
        let t = &self.tokens;
        let (heading, paragraphs) = words(self.form);
        let submit = self.form.submit().map(|label| match self.form {
            _ if !self.working => label,
            Form::Enter | Form::EnterAgain => "Opening",
            _ => "Working",
        });
        div()
            .id("unlock")
            .role(Role::Dialog)
            .aria_label(heading)
            .accessibility_id("kyubi.unlock")
            .key_context(if self.focus.is_focused(window) {
                "Unlock plain"
            } else {
                "Unlock"
            })
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &actions::Submit, window, cx| {
                this.submit(window, cx);
            }))
            .on_action(cx.listener(|_, _: &actions::Quit, _, cx| cx.quit()))
            .on_action(cx.listener(|this, _: &actions::Back, window, cx| {
                this.back(window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::StartOver, window, cx| {
                this.start_over(window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::AddKeyFile, window, cx| {
                this.add_files(Files::Now, window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::AddNewKeyFile, window, cx| {
                this.add_files(Files::New, window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ForgetKeyFiles, _, cx| {
                this.forget_files(Files::Now, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ForgetNewKeyFiles, _, cx| {
                this.forget_files(Files::New, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::PageDown, _, cx| {
                this.page(-1., cx);
            }))
            .on_action(cx.listener(|this, _: &actions::PageUp, _, cx| this.page(1., cx)))
            .size_full()
            .flex()
            .flex_col()
            .bg(t.surface)
            .text_color(t.text)
            .text_size(scaled(crate::theme::TEXT))
            .child(TitleBar::new())
            .child(self.above(heading, paragraphs, window, cx))
            .child(self.below(submit))
    }
}

#[cfg(test)]
mod tests;
