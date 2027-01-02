// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel at a link that asks which browser opens it (D900 to D902;
//! [ui-and-keyboard.md, Links and mentions](../../../../docs/ui-and-keyboard.md#links-and-mentions)).
//!
//! A web, mail or FTP link of a message, or of a text file in the media
//! viewer, comes here ([`Workspace::open_followed`]). The core's `decide` says
//! what becomes of it (LB-1 to LB-6): it opens in the browser that
//! `general.links.open_with` names, or this panel asks. The panel stands at the link
//! and shows the whole address, what the site learns of an account over Tor
//! or a proxy, and the browsers of this computer, of which one press opens
//! it. The user is told and never prevented.
//!
//! What was asked is kept with the panel: the address, the browsers and the
//! warning as they were drawn. A press opens that address, and the core is
//! asked again with the account's connection as it is then
//! (`link_opener::hand_over`). Where it would by then leave more behind than
//! the panel said, nothing opens and the panel is drawn anew.
//!
//! "Don't ask again" writes `general.links.open_with` for the room, the account or
//! the profile, and `general.links.leave_unasked` with it where the panel warned
//! (LB-14). `link::AskAgain` takes both back.
//!
//! One panel is open at most, over the focused panel of messages. The keys
//! stay in that panel, whose key context says `link_asking`; a press
//! elsewhere closes it, and so does whatever takes the focus away.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, App, AppContext as _, BorrowAppContext as _, Context, FontWeight,
    HighlightStyle, InteractiveElement as _, IntoElement as _, MouseButton, ParentElement as _,
    PathPromptOptions, Pixels, Point, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledText, Window, div, point, px,
};
use kyubi_core::app_link::{self, AppLink};
use kyubi_core::egress::PanelPolicy;
use kyubi_core::layout::PanelId;
use kyubi_core::link_browser::{
    Click, Decision, Leaves, Rule, Target, consent_after, decide, leaves_behind,
    may_set_for_profile, offered,
};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::room_settings::{LookupFor, RoomChange};
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_settings::edit::EditOp;
use kyubi_settings::groups::{LeaveUnasked, LinkBrowser, Links, OpenLinksWith};
use kyubi_settings::store::{
    Context as SettingsContext, Origin, Place as SettingsPlace, Role as Layer,
};
use kyubi_settings::write::{Edit, Target as File};

use self::settings::{BROWSERS, LEAVE_UNASKED, OPEN_WITH};
use super::link_address::Address;
use super::link_browsers::{self, LinkBrowsers, Listed, browser_icon, for_core};
use super::link_opener::{Agreed, Handed, Handing, LinkAsk, actions, facts, hand_over};
use super::pointed::{Thing, pointed};
use super::questions::keep_focus;
use super::room_settings::in_words;
use super::staged::InPlace as _;
use super::status::{Serial, StatusLine};
use super::{PanelKind, Workspace, rich_rows};
use crate::a11y::{Pressable as _, Pressables, click_handler, shortcut};
use crate::assets::{Icon, icon};
use crate::clipboard;
use crate::settings::SettingsGlobal;
use crate::snapshot::{LinkAskSnap, LinkBrowserSnap, OfferSnap};
use crate::theme::{OUTLINE, RADIUS_CONTROL, RADIUS_OVERLAY, scaled, shape::Depth as _, spaced};

/// The settings a link opens by, which each room is asked for.
pub(crate) mod settings {
    /// Which browser opens a link.
    pub(crate) const OPEN_WITH: &str = "general.links.open_with";
    /// What a link may leave behind without a question (D902).
    pub(crate) const LEAVE_UNASKED: &str = "general.links.leave_unasked";
    /// The browsers offered, in their order.
    pub(crate) const BROWSERS: &str = "general.links.browsers";
}

/// How wide the panel is, in design pixels.
const WIDTH: f32 = 430.;
/// The least the panel keeps from the window's edges.
const MARGIN: f32 = 8.;
/// How many offers have a digit.
const DIGITS: usize = 9;

/// What the status line says of a link that is no whole address.
const NO_ADDRESS: &str = "Refused: this link is not a whole address";
/// What it says of a link the core refuses.
pub(super) const NEVER_OPENED: &str = "Refused: this link is never opened";

/// A link the user followed.
#[derive(Clone)]
pub(super) struct Followed {
    /// The panel with the message, by `PanelId`.
    pub(super) panel: u64,
    /// The account the panel is bound to.
    pub(super) account: usize,
    /// The room.
    pub(super) room: RoomKey,
    /// Whether the message is in a thread's panel.
    pub(super) thread: bool,
    /// The message, or the one whose file the viewer shows.
    pub(super) row: Option<RowKey>,
    /// Where the link goes.
    pub(super) href: String,
    /// What the message shows for it.
    pub(super) text: Option<String>,
    /// The end of the ID it is drawn under.
    pub(super) drawn: String,
    /// Whether only another account could read the message when the link was
    /// followed (D46).
    pub(super) pooled: bool,
}

/// A room whose links a panel shows.
struct LinksOf {
    account: usize,
    room: RoomKey,
    /// Whether the panel shows a thread.
    thread: bool,
}

/// Where "Don't ask again" holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Scope {
    Room,
    Account,
    Profile,
}

impl Scope {
    /// As the panel and the status line name it.
    fn says(self) -> &'static str {
        match self {
            Self::Room => "this room",
            Self::Account => "this account",
            Self::Profile => "this profile",
        }
    }

    /// The next one, with the profile only where it may be set.
    fn next(self, profile: bool) -> Self {
        match self {
            Self::Room => Self::Account,
            Self::Account if profile => Self::Profile,
            Self::Account | Self::Profile => Self::Room,
        }
    }
}

/// The two settings a link is opened by, as one scope has them.
#[derive(Clone, PartialEq, Eq)]
struct Rules {
    with: String,
    leave: LeaveUnasked,
}

impl Default for Rules {
    /// What is so where the settings cannot be read.
    fn default() -> Self {
        Self {
            with: OpenLinksWith::ASK.to_owned(),
            leave: LeaveUnasked::Never,
        }
    }
}

/// The rules in the values that `read` gives.
fn rules_read<'a>(read: impl Fn(&str) -> Option<&'a serde_json::Value>) -> Rules {
    let with = read(OPEN_WITH).and_then(serde_json::Value::as_str);
    let leave = read(LEAVE_UNASKED).and_then(|v| serde_json::from_value(v.clone()).ok());
    with.zip(leave).map_or_default(|(with, leave)| Rules {
        with: with.to_owned(),
        leave,
    })
}

/// Which of a room's settings count for a message in a thread, or in none.
const fn lookup(thread: bool) -> LookupFor {
    if thread {
        LookupFor::Thread
    } else {
        LookupFor::Room
    }
}

/// The settings' word for what the core calls `Leaves`.
const fn agreed(leave: LeaveUnasked) -> Leaves {
    match leave {
        LeaveUnasked::Never => Leaves::Nothing,
        LeaveUnasked::Proxy => Leaves::Proxy,
        LeaveUnasked::Tor => Leaves::Tor,
    }
}

/// The other way round.
const fn consent(leaves: Leaves) -> LeaveUnasked {
    match leaves {
        Leaves::Nothing => LeaveUnasked::Never,
        Leaves::Proxy => LeaveUnasked::Proxy,
        Leaves::Tor => LeaveUnasked::Tor,
    }
}

fn leave_value(leave: LeaveUnasked) -> serde_json::Value {
    serde_json::to_value(leave).unwrap_or_default()
}

/// The open panel.
#[derive(Clone)]
pub(super) struct LinkPanel {
    from: Followed,
    address: Address,
    /// Whether the address passes for another site's.
    doubtful: bool,
    /// The site the message's text names, where it is another.
    says: Option<String>,
    leaves: Leaves,
    /// Whether the account's connection is not known, which counts as Tor.
    unknown: bool,
    /// Whether the link is for a program of the system's, as mail is.
    program: bool,
    /// The browsers as they were when the panel was drawn first.
    listed: Vec<Listed>,
    offers: Vec<Target>,
    marked: Option<usize>,
    /// Whether "Don't ask again" is offered.
    may_remember: bool,
    /// Whether that may be for the whole profile.
    may_profile: bool,
    remember: bool,
    scope: Scope,
    /// Whether the link was copied, since Tor Browser runs and may not take
    /// it.
    copied: bool,
    /// Whether it is over the media viewer.
    in_viewer: bool,
    /// What it stands beside and points at.
    at: Thing,
}

impl LinkPanel {
    /// Whether it is over panel `panel`.
    pub(super) fn is_for(&self, panel: u64) -> bool {
        self.from.panel == panel
    }

    /// Whether it says that the link was copied.
    pub(super) fn is_copied(&self) -> bool {
        self.copied
    }

    /// The address it shows.
    pub(super) fn address(&self) -> &str {
        self.address.as_str()
    }

    /// The browser `target` is, among those the panel was drawn with.
    fn browser(&self, target: Target) -> Option<&Listed> {
        let Target::Browser(key) = target else {
            return None;
        };
        self.listed.iter().find(|one| one.key == key)
    }

    /// The name of `target` for a reader.
    fn name(&self, target: Target) -> SharedString {
        self.browser(target).map_or_else(
            || {
                if self.program {
                    "The system\u{2019}s program".into()
                } else {
                    "The system\u{2019}s browser".into()
                }
            },
            |one| one.known.name.clone().into(),
        )
    }

    /// What it warns of, if anything.
    fn warning(&self) -> Option<&'static str> {
        let tor = self
            .offers
            .iter()
            .any(|offer| self.browser(*offer).is_some_and(|one| one.known.tor));
        Some(match (self.leaves, self.program) {
            (Leaves::Nothing, _) => return None,
            (Leaves::Tor, _) if self.unknown => {
                "Kyubi cannot tell how this account connects just now. Only Tor Browser is sure \
                 to hide your real address."
            }
            (Leaves::Tor, true) => {
                "Programs outside Kyubi do not use this account\u{2019}s Tor connection: the \
                 other side may see your real address."
            }
            (Leaves::Tor, false) if tor => {
                "Only Tor Browser keeps this on Tor. Any other browser shows the site your real \
                 address."
            }
            (Leaves::Tor, false) => {
                "This account uses Tor. None of these browsers does: the site sees your real \
                 address."
            }
            (Leaves::Proxy, true) => {
                "Programs outside Kyubi do not use this account\u{2019}s proxy: the other side \
                 may see your real address."
            }
            (Leaves::Proxy, false) => {
                "Browsers do not use this account\u{2019}s proxy: the site sees your real address."
            }
        })
    }

    /// What it asks, without the address and what the message says.
    fn label(&self) -> String {
        if self.copied {
            return TOR_RUNS.to_owned();
        }
        let asks = if self.program {
            "Open this link in another program?"
        } else {
            "Choose a browser for this link."
        };
        let doubt = match (self.doubtful, &self.says) {
            (true, Some(_)) => " The message names another site than the link goes to.",
            (true, None) => HIDES,
            (false, _) => "",
        };
        let warning = self.warning().map(|text| format!(" {text}"));
        format!("{asks}{doubt}{}", warning.unwrap_or_default())
    }
}

/// Said once the link was copied for a Tor Browser that takes none.
const TOR_RUNS: &str = "Tor Browser is already open and may not take links from other programs. \
                        The link is copied, so you can paste it there.";

/// Said of an address with a user name or a password in it.
const HIDES: &str = " This address has a user name in it, which can pass for the name of a site.";

/// What the workspace knows of links.
#[derive(Default)]
pub(super) struct LinkUi {
    pub(super) panel: Option<LinkPanel>,
    /// The browser used last, by its name in the settings. It is kept with
    /// the window's layout, sealed.
    pub(super) last: Option<String>,
    /// The room whose link opened without a question, and the line that
    /// says so.
    unasked: Option<(usize, RoomKey, Serial)>,
}

/// What "Don't ask again" is to write.
#[derive(Clone)]
struct Remember {
    scope: Scope,
    /// The browser's name for a reader.
    name: SharedString,
    /// The new `general.links.open_with`.
    with: String,
    warned: Leaves,
    tor: bool,
}

impl Workspace {
    /// Does with a link what the core says: opens it in Kyubi, copies it,
    /// refuses it, opens it in the browser the settings name, or asks which.
    /// With `ask` the panel comes whatever the settings say.
    pub(super) fn open_followed(
        &mut self,
        from: Followed,
        ask: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // A Matrix link is read from what the message has: the parser of
        // the core knows both of its forms. Any other is taken as the URL
        // library writes it (D902).
        let own = facts(&from.href);
        let address = (!own.matrix).then(|| Address::read(&from.href)).flatten();
        let link = address.as_ref().map_or(own, Address::facts);
        let click = self.link_click(&from, address.as_ref(), ask, cx);
        // It asks no account and leaves nothing behind (D710). The core
        // refuses a pooled message's below.
        if !click.pooled
            && let Some(link) = app_link::parse(&from.href)
        {
            // The settings would open behind the viewer.
            if self.viewer.is_some() && matches!(link, AppLink::Setting { .. }) {
                self.close_viewer(window, cx);
            }
            return self.open_app_link(&link, window, cx);
        }
        // No browser counts for what is settled here (LB-1, LB-3).
        match (decide(&link, &[], click), address) {
            (Decision::InApp, address) => {
                let href = address.map_or(from.href, |a| a.as_str().to_owned());
                if self.viewer.is_some() {
                    self.close_viewer(window, cx);
                }
                // A link to a person shows them (D714).
                if rich_rows::names_a_person(&href) {
                    return self.show_linked_person(from.panel, from.account, href, window, cx);
                }
                let at = (from.panel, from.row);
                self.send_link_from(at, from.account, href, Agreed::No, window, cx);
            }
            (Decision::Refuse, _) if click.pooled => self.say(rich_rows::POOLED_LINK, cx),
            (Decision::Refuse, _) => self.say(NEVER_OPENED, cx),
            (_, None) => self.say(NO_ADDRESS, cx),
            (Decision::CopyOnly, Some(address)) => {
                let href = address.as_str().to_owned();
                self.ask_link(from.panel, LinkAsk::copy(href), cx);
            }
            (Decision::AskSystem { leaves }, Some(address)) => {
                self.open_link_panel(from, address, None, leaves, window, cx);
            }
            (Decision::Open { .. } | Decision::Ask { .. }, Some(address)) => {
                self.follow_web(from, address, ask, window, cx);
            }
        }
    }

    /// [`Self::open_followed`] for a web link, once the browsers of this
    /// computer are known.
    fn follow_web(
        &mut self,
        from: Followed,
        address: Address,
        ask: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let list = self.browser_list(cx);
        let known = cx.default_global::<LinkBrowsers>().knows(&list);
        let looking = link_browsers::look(&list, false, cx);
        match looking {
            Some(looking) if !known => {
                let asked = self.panel_numbered(from.panel).map(|p| self.asked_at(p));
                let in_viewer = self.viewer.is_some();
                cx.spawn_in(window, async move |this, cx| {
                    looking.await;
                    let _updated = this.in_place(cx, |this, window, cx| {
                        // The user went elsewhere: nothing opens for a click
                        // of before.
                        if asked.is_some_and(|asked| this.still_reading(asked, in_viewer)) {
                            this.decide_web(from, address, ask, window, cx);
                        }
                    });
                })
                .detach();
            }
            looking => {
                // One that only refreshes what is known serves the next link.
                if let Some(looking) = looking {
                    looking.detach();
                }
                self.decide_web(from, address, ask, window, cx);
            }
        }
    }

    fn decide_web(
        &mut self,
        from: Followed,
        address: Address,
        ask: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let listed = self.link_browsers(cx);
        let browsers = for_core(&listed);
        let click = self.link_click(&from, Some(&address), ask, cx);
        match decide(&address.facts(), &browsers, click) {
            Decision::Open { with } => {
                let to = Handing {
                    target: with,
                    listed: &listed,
                    warned: click.agreed,
                    policy: self.panel_policy(from.account, cx),
                    pooled: self.is_pooled(&from),
                };
                match hand_over(&address, &to, cx) {
                    Some(handed) => {
                        // Should the browser take no link, the panel offers
                        // the others too.
                        let asked = self.new_link_panel(from, address, listed, click, window, cx);
                        self.after_handing(asked, with, None, true, handed, window, cx);
                    }
                    // The connection changed since: the panel says how.
                    None if !ask => self.decide_web(from, address, true, window, cx),
                    None => self.say(NEVER_OPENED, cx),
                }
            }
            Decision::Ask { marked, leaves } => {
                self.open_link_panel(from, address, Some((listed, marked)), leaves, window, cx);
            }
            Decision::InApp
            | Decision::Refuse
            | Decision::CopyOnly
            | Decision::AskSystem { .. } => self.say(NEVER_OPENED, cx),
        }
    }

    /// Whether the user is still where they followed a link: the panel shows
    /// the same and has the focus, and nothing came over it since.
    fn still_reading(&self, asked: super::saved_layouts::AskedAt, in_viewer: bool) -> bool {
        if in_viewer {
            self.viewer.is_some() && self.shows(asked.at)
        } else {
            self.still_asking(asked)
        }
    }

    /// What the core decides a click on `from` by.
    fn link_click(
        &self,
        from: &Followed,
        address: Option<&Address>,
        ask: bool,
        cx: &mut Context<'_, Self>,
    ) -> Click {
        // Values from before a setting changed count for nothing here: the
        // consent may just have been taken back.
        let place = lookup(from.thread);
        let rules = rules_read(|key| {
            self.features
                .current_room_value(from.account, from.room, place, key)
        });
        let (doubtful, _) = address.map_or_default(|a| a.doubt(from.text.as_deref()));
        let listed = self.link_browsers(cx);
        let last = self.links.last.clone();
        let browsers = cx.default_global::<LinkBrowsers>();
        let rule = match rules.with.as_str() {
            OpenLinksWith::ASK => Rule::Ask,
            OpenLinksWith::LAST => Rule::Last,
            OpenLinksWith::SYSTEM => Rule::System,
            id => Rule::Browser(browsers.key(id)),
        };
        Click {
            policy: self.panel_policy(from.account, cx),
            system: listed
                .iter()
                .find(|one| one.known.system)
                .map(|one| one.key),
            rule,
            agreed: agreed(rules.leave),
            last: last.map(|id| cx.default_global::<LinkBrowsers>().key(&id)),
            doubtful,
            ask,
            pooled: self.is_pooled(from),
        }
    }

    /// Whether only another account could read the message the link is in
    /// (D46): as its row says, or where that is not loaded any more, as it
    /// said when the link was followed.
    fn is_pooled(&self, from: &Followed) -> bool {
        let Some(row) = from.row else {
            return false;
        };
        let at = self
            .panel_numbered(from.panel)
            .and_then(|panel| self.message_panel(panel));
        at.and_then(|at| self.rows_of(at))
            .and_then(|rows| rows.iter().find(|r| r.key == row))
            .map_or(from.pooled, |row| row.pool.is_some())
    }

    /// The user's list of browsers.
    fn browser_list(&self, cx: &App) -> Vec<LinkBrowser> {
        let profile = self.window_profile();
        cx.try_global::<SettingsGlobal>()
            .and_then(|settings| {
                let stack = settings
                    .0
                    .stack(&SettingsContext::Window { profile })
                    .ok()?;
                Some(stack.group::<Links>().ok()?.browsers)
            })
            .unwrap_or_default()
    }

    /// Looks for the browsers of this computer for the settings, which list
    /// them; `again` where the user asks for it.
    pub(super) fn look_for_browsers(&mut self, again: bool, cx: &mut Context<'_, Self>) {
        let list = self.browser_list(cx);
        let Some(looking) = link_browsers::look(&list, again, cx) else {
            return;
        };
        if again {
            self.status = Some("Looking for browsers\u{2026}".into());
            cx.notify();
        }
        cx.spawn(async move |this, cx| {
            looking.await;
            let _updated = this.update(cx, |this, cx| {
                if again {
                    let found = cx.default_global::<LinkBrowsers>().count();
                    this.status = Some(
                        match found {
                            0 => "No browser was found on this computer".to_owned(),
                            1 => "Found 1 browser".to_owned(),
                            found => format!("Found {found} browsers"),
                        }
                        .into(),
                    );
                }
                this.changed_links(cx);
            });
        })
        .detach();
    }

    /// `link::AddBrowser`: adds the program at `path`, or the one the
    /// system's file dialog gives, to the browsers of the window's profile.
    /// The path may name the user, so nothing says it.
    pub(super) fn add_browser(path: Option<String>, window: &Window, cx: &mut Context<'_, Self>) {
        let chosen = path.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: cfg!(target_os = "macos"),
                multiple: false,
                prompt: None,
            })
        });
        cx.spawn_in(window, async move |this, cx| {
            let path = match (path, chosen) {
                (Some(path), _) => Some(PathBuf::from(path)),
                (None, Some(chosen)) => match chosen.await {
                    Ok(Ok(Some(paths))) => paths.into_iter().next(),
                    _ => None,
                },
                (None, None) => None,
            };
            let Some(path) = path else {
                return;
            };
            let found = cx
                .background_spawn(async move { link_browsers::program_at(&path) })
                .await;
            let _updated = this.update(cx, |this, cx| this.browser_added(found, cx));
        })
        .detach();
    }

    fn browser_added(&mut self, found: Option<(String, String)>, cx: &mut Context<'_, Self>) {
        let Some((id, name)) = found else {
            return self.say("Refused: that is no program that can be started", cx);
        };
        let mut list = self.browser_list(cx);
        if list.iter().any(|entry| entry.browser == id) {
            return self.say(format!("{name} is in the list already"), cx);
        }
        list.push(LinkBrowser {
            browser: id,
            show: true,
            private: false,
        });
        let file = File::Profile(self.window_profile().to_owned());
        let value = serde_json::to_value(list).unwrap_or_default();
        self.status = Some(match write(file, BROWSERS, EditOp::Set(value), cx) {
            Ok(()) => format!("{name} is offered for links now").into(),
            Err(why) => StatusLine::failed(why),
        });
        self.look_for_browsers(false, cx);
        self.changed_links(cx);
    }

    /// The browsers found, in the user's order.
    fn link_browsers(&self, cx: &mut App) -> Vec<Listed> {
        let list = self.browser_list(cx);
        cx.default_global::<LinkBrowsers>().listed(&list)
    }

    /// How links open in `room` of `account`, as was last heard of it.
    fn link_rules(&self, account: usize, room: RoomKey, thread: bool) -> Rules {
        let place = lookup(thread);
        rules_read(|key| self.features.room_value(account, room, place, key))
    }

    /// The same for the account outside its rooms, or for the profile.
    fn rules_of(&self, scope: Scope, account: usize, cx: &App) -> Rules {
        let acct = self.accounts.get(account).map(|m| m.acct.to_string());
        let context = match (scope, acct.as_deref()) {
            (Scope::Profile, _) => SettingsContext::Window {
                profile: self.window_profile(),
            },
            (_, Some(account)) => SettingsContext::Account {
                account,
                place: SettingsPlace::Account,
            },
            (_, None) => return Rules::default(),
        };
        cx.try_global::<SettingsGlobal>()
            .and_then(|settings| {
                let links = settings.0.stack(&context).ok()?.group::<Links>().ok()?;
                Some(Rules {
                    with: links.open_with.0,
                    leave: links.leave_unasked,
                })
            })
            .unwrap_or_default()
    }

    /// Whether something the user cannot set aside here decides `key` for
    /// `account`: a policy, the command line or this session.
    fn link_rule_held(&self, account: usize, key: &str, cx: &App) -> bool {
        let Some(model) = self.accounts.get(account) else {
            return true;
        };
        let account = model.acct.to_string();
        let context = SettingsContext::Account {
            account: &account,
            place: SettingsPlace::Account,
        };
        let winner = cx.try_global::<SettingsGlobal>().and_then(|settings| {
            let layers = settings.0.stack(&context).ok()?.inspect(key).ok()?.layers;
            layers.into_iter().find(|layer| layer.role == Layer::Winner)
        });
        winner.is_some_and(|layer| {
            matches!(
                layer.origin,
                Origin::Session
                    | Origin::CommandLine
                    | Origin::UserPolicy
                    | Origin::MachinePolicy
                    | Origin::Derived
            )
        })
    }

    fn new_link_panel(
        &self,
        from: Followed,
        address: Address,
        listed: Vec<Listed>,
        click: Click,
        window: &Window,
        cx: &App,
    ) -> LinkPanel {
        let (doubtful, says) = address.doubt(from.text.as_deref());
        let held = [OPEN_WITH, LEAVE_UNASKED]
            .iter()
            .any(|key| self.link_rule_held(from.account, key, cx));
        LinkPanel {
            doubtful,
            says,
            leaves: leaves_behind(click.policy),
            unknown: click.policy == PanelPolicy::Unknown,
            program: false,
            offers: offered(&for_core(&listed)),
            listed,
            marked: None,
            may_remember: !held,
            may_profile: may_set_for_profile(click.policy),
            remember: false,
            scope: Scope::Room,
            copied: false,
            in_viewer: self.viewer.is_some(),
            at: place_of(&from.drawn, window, cx),
            from,
            address,
        }
    }

    /// Opens the panel for `address`. `browsers` are those there are, with
    /// the one the core marks; none where the link is for another program.
    fn open_link_panel(
        &mut self,
        from: Followed,
        address: Address,
        browsers: Option<(Vec<Listed>, Option<Target>)>,
        leaves: Leaves,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.link_waits(from.panel) {
            return self.say(super::link_opener::LINK_WAITS, cx);
        }
        let click = self.link_click(&from, Some(&address), true, cx);
        let program = browsers.is_none();
        let (listed, marked) = browsers.unwrap_or_default();
        let panel = self.new_link_panel(from, address, listed, click, window, cx);
        self.links.panel = Some(LinkPanel {
            marked: marked.and_then(|marked| panel.offers.iter().position(|o| *o == marked)),
            leaves,
            program,
            // What the connection is by the next click, nobody knows, so
            // no lasting consent is taken for it (D904).
            may_remember: panel.may_remember && !program && !panel.unknown,
            ..panel
        });
        self.status = None;
        self.changed_links(cx);
    }

    fn changed_links(&mut self, cx: &mut Context<'_, Self>) {
        self.data_revision += 1;
        cx.notify();
    }

    /// The room whose links panel `panel` shows: in its messages, or in the
    /// room's topic (D950).
    fn links_shown(&self, panel: PanelId) -> Option<LinksOf> {
        match self.panel_kind(panel) {
            PanelKind::RoomInfo(account, room) | PanelKind::Manage(account, room) => {
                Some(LinksOf {
                    account,
                    room,
                    thread: false,
                })
            }
            _ => self.message_panel(panel).map(|at| LinksOf {
                account: at.account,
                room: at.room,
                thread: matches!(at.shows, super::focused_row::Shows::Thread(_)),
            }),
        }
    }

    /// Closes the panel where what has the link has not the focus any more,
    /// or the viewer it was over is gone.
    pub(super) fn reconcile_link_panel(&mut self) {
        let there = self.links.panel.as_ref().is_none_or(|panel| {
            let focused = self.layout.focused_panel();
            let at = self.links_shown(focused);
            focused.raw() == panel.from.panel
                && at.is_some_and(|at| {
                    (at.account, at.room) == (panel.from.account, panel.from.room)
                })
                && self.viewer.is_some() == panel.in_viewer
        });
        if !there {
            self.links.panel = None;
            self.data_revision += 1;
        }
    }

    /// `link::OpenWith`: opens the link in the panel's `nth` browser, from 1.
    pub(super) fn link_open_with(
        &mut self,
        nth: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let target = self.links.panel.as_ref().and_then(|panel| {
            let at = nth.checked_sub(1).filter(|_| !panel.copied)?;
            panel.offers.get(at).copied()
        });
        match target {
            Some(target) => self.open_offered(target, window, cx),
            None => self.say("Refused: no browser has this number", cx),
        }
    }

    /// `link::Confirm` in the panel: opens the link in the marked browser.
    pub(super) fn link_open_marked(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(panel) = &self.links.panel else {
            return;
        };
        if panel.copied {
            self.links.panel = None;
            return self.changed_links(cx);
        }
        // A program is asked about alone: there is nothing to choose.
        let only = panel.program.then_some(0);
        let marked = panel.marked.or(only).and_then(|at| panel.offers.get(at));
        match marked.copied() {
            Some(target) => self.open_offered(target, window, cx),
            None => self.say(
                "Refused: no browser is marked. Press its number, or mark it with an arrow key",
                cx,
            ),
        }
    }

    /// Opens the panel's link in `target`, one of those it offers.
    fn open_offered(&mut self, target: Target, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.links.panel.take() else {
            return;
        };
        let to = Handing {
            target,
            listed: &panel.listed,
            warned: panel.leaves,
            policy: self.panel_policy(panel.from.account, cx),
            pooled: self.is_pooled(&panel.from),
        };
        let Some(handed) = hand_over(&panel.address, &to, cx) else {
            // It would leave more behind by now than the panel said, or the
            // message is another account's to read: asked anew.
            let LinkPanel { from, at, .. } = panel;
            self.open_followed(from, true, window, cx);
            if let Some(panel) = &mut self.links.panel {
                panel.at = at;
                self.status = Some("The connection changed: choose again".into());
            }
            return self.changed_links(cx);
        };
        let browser = panel.browser(target);
        let remember = (panel.remember && panel.may_remember).then(|| Remember {
            scope: panel.scope,
            name: panel.name(target),
            with: browser.map_or_else(
                || OpenLinksWith::SYSTEM.to_owned(),
                |one| one.known.id.clone(),
            ),
            warned: panel.leaves,
            tor: browser.is_some_and(|one| one.known.tor),
        });
        self.after_handing(panel, target, remember, false, handed, window, cx);
        self.changed_links(cx);
    }

    /// Says what came of handing the link of `panel` to `target`, and writes
    /// what the user wants remembered once it is known that it went well.
    #[expect(clippy::too_many_arguments, reason = "each is one fact of the press")]
    fn after_handing(
        &mut self,
        panel: LinkPanel,
        target: Target,
        remember: Option<Remember>,
        unasked: bool,
        handed: gpui::Task<Handed>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.status = None;
        cx.spawn_in(window, async move |this, cx| {
            let handed = handed.await;
            let _updated = this.update_in(cx, |this, window, cx| {
                this.handed(panel, target, remember, unasked, &handed, window, cx);
            });
        })
        .detach();
    }

    #[expect(clippy::too_many_arguments, reason = "each is one fact of the press")]
    fn handed(
        &mut self,
        mut panel: LinkPanel,
        target: Target,
        remember: Option<Remember>,
        unasked: bool,
        handed: &Handed,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let name = panel.name(target);
        if let (Some(one), Handed::Opened { .. } | Handed::TakesNone) =
            (panel.browser(target), handed)
        {
            let id = one.known.id.clone();
            if self.links.last.as_ref() != Some(&id) {
                self.links.last = Some(id);
                self.open_state_changed(cx);
            }
        }
        match handed {
            Handed::Failed(why) => {
                self.status = Some(StatusLine::failed(format!("{name} did not start: {why}")));
            }
            Handed::TakesNone => {
                let from = self.origin(panel.from.account);
                let copied = clipboard::copy(panel.address.as_str(), from.as_ref(), cx);
                let went = copied.is_ok();
                self.status = Some(StatusLine::copied("Link", copied));
                let here = self.layout.focused_panel().raw() == panel.from.panel
                    && self.viewer.is_some() == panel.in_viewer
                    && !self.link_waits(panel.from.panel)
                    && !(self.viewer.is_none() && self.holds_the_keys());
                if went && here {
                    panel.copied = true;
                    panel.remember = false;
                    // The panel says it.
                    self.status = None;
                    self.links.panel = Some(panel.clone());
                } else if went {
                    self.status = Some(TOR_RUNS.into());
                }
                if let Some(remember) = remember {
                    self.remember(&panel.from, &remember, None, window, cx);
                }
            }
            Handed::Opened { tor_started } => {
                if *tor_started {
                    cx.default_global::<LinkBrowsers>().note_tor();
                }
                let opened = if unasked {
                    format!("Opened in {name} without asking.")
                } else {
                    format!("Opened in {name}.")
                };
                let line = StatusLine::from(opened.clone());
                if unasked {
                    let (account, room) = (panel.from.account, panel.from.room);
                    self.links.unasked = Some((account, room, line.serial()));
                }
                self.status = Some(line);
                if let Some(remember) = remember {
                    self.remember(&panel.from, &remember, Some(opened), window, cx);
                }
            }
        }
        self.changed_links(cx);
    }

    /// Writes what "Don't ask again" says: `general.links.open_with`, and the consent
    /// it takes (LB-14). Where a narrower place, such as the room of an
    /// account that is set, already had something else, it gets the same,
    /// or the user would be asked on in the very room they said this in. A
    /// value of its own that equals the wider one does not show, so there it
    /// is taken away in any case. `opened` is what the status line says
    /// already.
    fn remember(
        &mut self,
        from: &Followed,
        what: &Remember,
        opened: Option<String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let account = self.rules_of(Scope::Account, from.account, cx);
        let profile = self.rules_of(Scope::Profile, from.account, cx);
        let room = self.link_rules(from.account, from.room, from.thread);
        let raised = |rules: &Rules| {
            let had = agreed(rules.leave);
            let now = consent_after(had, what.warned, what.tor);
            (now != had).then(|| leave_value(consent(now)))
        };
        let with = || EditOp::Set(what.with.clone().into());
        // A narrower place follows the wider one, or gets the same.
        let below = |follows: bool| if follows { EditOp::Remove } else { with() };
        let mut written = Ok(());
        if what.scope == Scope::Profile {
            let file = File::Profile(self.window_profile().to_owned());
            written = write(file, OPEN_WITH, with(), cx);
        }
        let own = self.accounts.get(from.account).map(|m| m.acct.to_string());
        let in_account = what.scope != Scope::Room;
        if let (true, true, Some(own)) = (written.is_ok(), in_account, own) {
            // The consent first: without it the browser would not open
            // unasked, and with it alone nothing changes.
            if what.scope == Scope::Account
                && let Some(leave) = raised(&account)
            {
                let leave = EditOp::Set(leave);
                written = write(File::Account(own.clone()), LEAVE_UNASKED, leave, cx);
            }
            if written.is_ok() {
                let follows = what.scope == Scope::Profile && account.with == profile.with;
                written = write(File::Account(own), OPEN_WITH, below(follows), cx);
            }
        }
        if what.scope != Scope::Room {
            // Each account reads its rooms' settings again.
            self.settings_written(window, cx);
        }
        if let Err(why) = written {
            self.status = Some(StatusLine::failed(why));
            return;
        }
        let whole = what.scope == Scope::Room;
        let mut changes = vec![(OPEN_WITH, below(!whole && room.with == account.with))];
        if what.scope == Scope::Account && room.leave == account.leave {
            changes.push((LEAVE_UNASKED, EditOp::Remove));
        } else if what.scope != Scope::Profile
            && let Some(leave) = raised(&room)
        {
            changes.push((LEAVE_UNASKED, EditOp::Set(leave)));
        }
        let scope = what.scope.says();
        let says = match opened {
            Some(opened) => format!("{opened} Links in {scope} now open there without asking."),
            None => format!("Links in {scope} now open in {} without asking.", what.name),
        };
        self.write_room_rules((from.account, from.room), changes, says, window, cx);
    }

    /// Has the account make `changes` for a room, and says `says` once that
    /// is done.
    fn write_room_rules(
        &mut self,
        (account, room): (usize, RoomKey),
        changes: Vec<(&'static str, EditOp)>,
        says: String,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Where the room only follows what is written by now, an account that
        // cannot be asked takes nothing from what `says` says.
        let follows = changes.iter().all(|(_, op)| *op == EditOp::Remove);
        let changes = changes
            .into_iter()
            .map(|(key, op)| RoomChange {
                key: key.to_owned(),
                value: match op {
                    EditOp::Set(value) => Some(value),
                    EditOp::Remove => None,
                },
            })
            .collect();
        let answer = self.ask_room(account, |done| Command::ChangeRoomSettings {
            room,
            changes,
            done,
        });
        cx.spawn_in(window, async move |this, cx| {
            let answer = in_words(answer.await);
            let _updated = this.update(cx, |this, cx| {
                this.status = Some(match answer {
                    Err(why) if !follows => StatusLine::failed(why),
                    Ok(()) | Err(_) => says.into(),
                });
                this.changed_links(cx);
            });
        })
        .detach();
    }

    /// `link::AskAgain`: links of the focused panel's room ask again which
    /// browser opens them. What says otherwise is taken back where it was
    /// said: for the room, else for the account, else for the profile.
    pub(super) fn link_ask_again(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(at) = self.links_shown(self.layout.focused_panel()) else {
            return self.say("Refused: the focused panel shows no messages", cx);
        };
        let room = self.link_rules(at.account, at.room, at.thread);
        let ask = OpenLinksWith::ASK;
        if room.with == ask && room.leave == LeaveUnasked::Never {
            return self.say("Refused: links in this room ask already", cx);
        }
        if self.link_rule_held(at.account, OPEN_WITH, cx) {
            return self.say("Refused: a policy decides how links open", cx);
        }
        let account = self.rules_of(Scope::Account, at.account, cx);
        let profile = self.rules_of(Scope::Profile, at.account, cx);
        let scope = if room != account {
            Scope::Room
        } else if account != profile {
            Scope::Account
        } else {
            Scope::Profile
        };
        self.links.unasked = None;
        let ask = EditOp::Set(ask.into());
        let never = EditOp::Set(leave_value(LeaveUnasked::Never));
        let says = format!(
            "Links in {} ask again which browser opens them.",
            scope.says()
        );
        let file = match scope {
            Scope::Room => {
                let changes = vec![(OPEN_WITH, ask), (LEAVE_UNASKED, never)];
                return self.write_room_rules((at.account, at.room), changes, says, window, cx);
            }
            Scope::Account => {
                let Some(model) = self.accounts.get(at.account) else {
                    return;
                };
                File::Account(model.acct.to_string())
            }
            Scope::Profile => File::Profile(self.window_profile().to_owned()),
        };
        let written = write(file.clone(), OPEN_WITH, ask, cx)
            .and_then(|()| write(file, LEAVE_UNASKED, never, cx));
        self.settings_written(window, cx);
        self.status = Some(match written {
            Ok(()) => says.into(),
            Err(why) => StatusLine::failed(why),
        });
        self.changed_links(cx);
    }

    /// Whether links of the focused panel's room open without a question,
    /// or some would.
    pub(super) fn links_open_unasked(&self) -> bool {
        self.links_shown(self.layout.focused_panel())
            .is_some_and(|at| self.link_rules(at.account, at.room, at.thread) != Rules::default())
    }

    /// Whether the message in the status line is of a link that opened
    /// unasked in the focused panel's room, so that the line offers to ask
    /// again.
    pub(super) fn offers_ask_again(&self, line: &StatusLine) -> bool {
        let at = self.links_shown(self.layout.focused_panel());
        self.links
            .unasked
            .zip(at)
            .is_some_and(|((account, room, serial), at)| {
                (at.account, at.room) == (account, room) && serial.is(line.serial())
            })
    }

    /// `link::NextBrowser` and `link::PrevBrowser`.
    pub(super) fn link_mark(&mut self, next: bool, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.links.panel.as_mut().filter(|panel| !panel.copied) else {
            return;
        };
        let count = panel.offers.len().max(1);
        panel.marked = Some(match (panel.marked, next) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(at), true) => (at + 1) % count,
            (Some(at), false) => (at + count - 1) % count,
        });
        self.changed_links(cx);
    }

    /// `link::ToggleRemember`.
    pub(super) fn link_toggle_remember(&mut self, cx: &mut Context<'_, Self>) {
        match &mut self.links.panel {
            Some(panel) if panel.may_remember && !panel.copied => {
                panel.remember = !panel.remember;
                self.changed_links(cx);
            }
            Some(panel) if panel.program => {
                self.say("Refused: such links ask every time", cx);
            }
            Some(_) => self.say("Refused: a policy decides how links open", cx),
            None => {}
        }
    }

    /// `link::NextScope`: "Don't ask again" for the next wider place.
    pub(super) fn link_next_scope(&mut self, cx: &mut Context<'_, Self>) {
        let Some(panel) = &mut self.links.panel else {
            return;
        };
        if panel.may_remember && !panel.copied {
            panel.scope = panel.scope.next(panel.may_profile);
            self.changed_links(cx);
        }
    }

    /// `link::ChooseAnother`: from the note that Tor Browser runs back to the
    /// browsers.
    pub(super) fn link_choose_another(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(panel) = &mut self.links.panel {
            panel.copied = false;
            self.changed_links(cx);
        }
    }

    /// The open panel, as snapshots show it.
    pub(super) fn link_panel_snap(&self, panel: u64) -> Option<LinkAskSnap> {
        let panel = self
            .links
            .panel
            .as_ref()
            .filter(|p| p.from.panel == panel)?;
        let browser = LinkBrowserSnap {
            leaves: match panel.leaves {
                Leaves::Nothing => "nothing",
                Leaves::Proxy => "proxy",
                Leaves::Tor => "tor",
            },
            doubtful: panel.doubtful,
            offers: panel
                .offers
                .iter()
                .enumerate()
                .map(|(at, offer)| OfferSnap {
                    name: panel.name(*offer).to_string(),
                    marked: panel.marked == Some(at),
                })
                .collect(),
            remember: panel.may_remember.then_some(panel.remember),
            scope: panel.scope.says(),
            copied: panel.copied,
        };
        Some(LinkAskSnap {
            ask: if panel.program { "program" } else { "browser" },
            text: panel.label(),
            browser: Some(Box::new(browser)),
        })
    }

    /// The panel, over everything but the hints, which label its buttons.
    pub(super) fn render_link_panel(
        &self,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> Option<AnyElement> {
        let panel = self.links.panel.as_ref()?;
        let t = &self.tokens;
        let focus = self.link_focus(window, cx);
        let key = |action: &dyn Action| shortcut(action, focus.as_ref()?, window, cx);
        let wide = window.viewport_size() - gpui::size(px(2. * MARGIN), px(2. * MARGIN));
        let body = if panel.copied {
            self.render_copied(panel, &key)
        } else {
            self.render_offers(panel, &key)
        };
        let card = div()
            .id("link-panel")
            .role(Role::AlertDialog)
            .aria_label(panel.label())
            .accessibility_id("kyubi.link")
            .debug_selector(|| "link-panel".to_owned())
            .relative()
            .child(crate::paint::overlay_mark())
            .occlude()
            .w(scaled(WIDTH))
            .max_w(wide.width)
            .max_h(wide.height)
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(scaled(10.))
            .pt(spaced(11.))
            .px(scaled(12.))
            .pb(spaced(10.))
            .bg(t.overlay)
            .border(OUTLINE)
            .border_color(t.border)
            .rounded(RADIUS_OVERLAY)
            .floats()
            .text_size(scaled(12.5))
            // The keys stay with the messages.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            // A press outside closes it, and then acts where it fell.
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.links.panel = None;
                this.changed_links(cx);
            }))
            .children(body);
        let corner = RADIUS_OVERLAY.to_pixels(window.rem_size());
        Some(pointed(panel.at, px(MARGIN), corner, t, card).into_any_element())
    }

    /// Where the keys of the panel are read.
    fn link_focus(&self, window: &Window, cx: &App) -> Option<gpui::FocusHandle> {
        window.focused(cx).or_else(|| {
            let panel = self.layout.focused_panel().raw();
            self.focus_handles.get(&panel).cloned()
        })
    }

    /// A line that warns.
    fn link_warning(&self, text: impl Into<SharedString>) -> AnyElement {
        let t = &self.tokens;
        div()
            .flex()
            .flex_row()
            .gap(scaled(8.))
            .child(
                div()
                    .flex_none()
                    .pt(spaced(1.))
                    .child(icon(Icon::Warning, 14.).text_color(t.warning)),
            )
            .child(div().min_w_0().child(crate::emoji::text(text.into())))
            .into_any_element()
    }

    /// The whole address with its host standing out: as text without a role
    /// or a label, since it may hold a Matrix identifier.
    fn link_address(&self, panel: &LinkPanel) -> AnyElement {
        let t = &self.tokens;
        let bold = HighlightStyle {
            color: Some(t.text),
            font_weight: Some(FontWeight::BOLD),
            ..HighlightStyle::default()
        };
        let host = panel.address.host_range();
        let marks = (!host.is_empty()).then_some((host, bold));
        let text = SharedString::from(panel.address.as_str().to_owned());
        div()
            .id("link-panel-address")
            .debug_selector(|| "link-panel-address".to_owned())
            .max_h(scaled(112.))
            .overflow_y_scroll()
            .font_family(crate::assets::MONO)
            .text_size(scaled(11.6))
            .line_height(scaled(17.))
            .text_color(t.text_muted)
            .child(StyledText::new(text).with_highlights(marks))
            .into_any_element()
    }

    /// The panel's rows while it asks.
    fn render_offers(
        &self,
        panel: &LinkPanel,
        key: &dyn Fn(&dyn Action) -> Option<SharedString>,
    ) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        if panel.doubtful {
            rows.push(match &panel.says {
                Some(says) => self.link_warning(format!(
                    "The message says {says}, but the link goes to another site:"
                )),
                None => self.link_warning(HIDES.trim_start()),
            });
        }
        rows.push(self.link_address(panel));
        rows.extend(panel.warning().map(|text| self.link_warning(text)));
        let tiles = panel
            .offers
            .iter()
            .enumerate()
            .map(|(at, offer)| self.render_offer(panel, at, *offer, key));
        rows.push(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(scaled(6.))
                .children(tiles)
                .into_any_element(),
        );
        rows.push(self.render_foot(panel, key));
        rows
    }

    /// One browser: its icon, its name and the digit that opens it.
    fn render_offer(
        &self,
        panel: &LinkPanel,
        at: usize,
        offer: Target,
        key: &dyn Fn(&dyn Action) -> Option<SharedString>,
    ) -> AnyElement {
        let t = &self.tokens;
        let nth = at + 1;
        let marked = panel.marked == Some(at);
        let name = panel.name(offer);
        let action = actions::OpenWith { nth };
        let keys = (nth <= DIGITS).then(|| key(&action)).flatten();
        let id = format!("kyubi.link.browser.{nth}");
        let known = panel.browser(offer).map(|one| &one.known);
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label(if marked {
                format!("Open in {name}, marked")
            } else {
                format!("Open in {name}")
            })
            .when_some(
                keys.clone(),
                gpui::StatefulInteractiveElement::aria_keyshortcuts,
            )
            .debug_selector(|| id.clone())
            .on_mouse_down(MouseButton::Left, keep_focus)
            .pressable(id, click_handler(None, Box::new(action)))
            .cursor_pointer()
            .w(scaled(94.))
            .flex()
            .flex_col()
            .items_center()
            .gap(scaled(5.))
            .px(scaled(5.))
            .pt(spaced(9.))
            .pb(spaced(7.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(if marked { t.link } else { t.divider })
            .stands_out(marked)
            .bg(if marked {
                t.selection
            } else {
                t.surface_raised
            })
            .when(!marked, |d| d.hover(|d| d.bg(t.hover)))
            .child(browser_icon(known.map(Rc::as_ref), 30., t))
            .child(
                div()
                    .w_full()
                    .text_center()
                    .text_size(scaled(11.4))
                    .line_height(scaled(15.))
                    .line_clamp(2)
                    .child(crate::emoji::text(name)),
            )
            .children(keys.map(|keys| self.key_cap(&keys)))
            .into_any_element()
    }

    /// "Don't ask again", where that holds, and "Copy link".
    fn render_foot(
        &self,
        panel: &LinkPanel,
        key: &dyn Fn(&dyn Action) -> Option<SharedString>,
    ) -> AnyElement {
        let foot = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(8.));
        let foot = if panel.may_remember {
            let keys = key(&actions::ToggleRemember);
            let id = "kyubi.link.remember";
            let tick = div()
                .id(id)
                .role(Role::CheckBox)
                .aria_label(format!("Don\u{2019}t ask again in {}", panel.scope.says()))
                .aria_toggled(panel.remember.into())
                .debug_selector(|| id.to_owned())
                .on_mouse_down(MouseButton::Left, keep_focus)
                .pressable(id, click_handler(None, Box::new(actions::ToggleRemember)))
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(7.))
                .text_size(scaled(12.))
                .child(self.tick_mark(panel.remember))
                .child("Don\u{2019}t ask again")
                .children(keys.map(|keys| self.key_cap(&keys)));
            let scope = self.foot_button(
                "scope",
                (
                    panel.scope.says(),
                    format!("Where: {}. Press for another", panel.scope.says()),
                ),
                Some(Icon::ChevronDown),
                &actions::NextScope,
                key,
            );
            let place = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(8.))
                .text_size(scaled(12.))
                .child("in")
                .child(scope);
            foot.child(tick).child(place)
        } else {
            foot
        };
        foot.child(div().flex_1())
            .child(self.foot_button(
                "copy",
                ("Copy link", "Copy link".to_owned()),
                None,
                &actions::Copy,
                key,
            ))
            .into_any_element()
    }

    /// A small button of the panel, `text` with a label for a screen reader.
    fn foot_button(
        &self,
        name: &str,
        (text, label): (&'static str, String),
        after: Option<Icon>,
        action: &dyn Action,
        key: &dyn Fn(&dyn Action) -> Option<SharedString>,
    ) -> AnyElement {
        let t = &self.tokens;
        let id = format!("kyubi.link.{name}");
        let keys = key(action);
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label(label)
            .when_some(
                keys.clone(),
                gpui::StatefulInteractiveElement::aria_keyshortcuts,
            )
            .debug_selector(|| id.clone())
            .on_mouse_down(MouseButton::Left, keep_focus)
            .pressable(id, click_handler(None, action.boxed_clone()))
            .cursor_pointer()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .px(scaled(8.))
            .py(spaced(3.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(t.divider)
            .bg(t.surface_raised)
            .stands_out(false)
            .hover(|d| d.bg(t.hover))
            .text_size(scaled(12.))
            .child(text)
            .children(after.map(|after| icon(after, 10.).text_color(t.text_muted)))
            .children(keys.map(|keys| self.key_cap(&keys)))
            .into_any_element()
    }

    /// The panel's rows once the link was copied for a running Tor Browser.
    fn render_copied(
        &self,
        panel: &LinkPanel,
        key: &dyn Fn(&dyn Action) -> Option<SharedString>,
    ) -> Vec<AnyElement> {
        let t = &self.tokens;
        let tor = panel.listed.iter().find(|one| one.known.tor);
        let says = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(9.))
            .child(browser_icon(tor.map(|one| one.known.as_ref()), 24., t))
            .child(div().min_w_0().child(TOR_RUNS));
        let foot = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .child(self.foot_button(
                "another",
                (
                    "Choose another browser",
                    "Choose another browser".to_owned(),
                ),
                None,
                &actions::ChooseAnother,
                key,
            ))
            .child(div().flex_1())
            .child(self.foot_button("ok", ("OK", "OK".to_owned()), None, &actions::Confirm, key));
        vec![says.into_any_element(), foot.into_any_element()]
    }
}

/// Writes one setting or takes it away, or says why it was not saved.
fn write(target: File, key: &str, op: EditOp, cx: &mut App) -> Result<(), String> {
    if !cx.has_global::<SettingsGlobal>() {
        return Err("Not saved: the settings are not loaded".to_owned());
    }
    let edit = Edit {
        target,
        condition: None,
        key: key.to_owned(),
        op,
    };
    cx.update_global::<SettingsGlobal, _>(|g, _| g.0.write(&edit))
        .map_err(|e| format!("Not saved: {e}"))
}

/// What the panel for the link drawn under an ID that ends in `drawn`
/// stands beside and points at: the pointer, where it is on the link; the
/// link, where a key opened it; else the middle of the window.
fn place_of(drawn: &str, window: &Window, cx: &App) -> Thing {
    let unit = window.rem_size() / 16.;
    let link = Pressables::drawn(window, cx)
        .into_iter()
        .find(|pressed| pressed.id.ends_with(drawn))
        .map(|pressed| pressed.bounds);
    let pointer = window.mouse_position();
    let by_key = window.last_input_was_keyboard();
    match link {
        Some(link) if by_key || !link.contains(&pointer) && beside(link, pointer) => {
            Thing::whole(link, unit)
        }
        None if by_key => {
            let size = window.viewport_size();
            Thing::pointer(point(size.width / 2., size.height / 3.), None, unit)
        }
        _ => {
            let line = link.filter(|link| link.contains(&pointer));
            Thing::pointer(pointer, line, unit)
        }
    }
}

/// Whether `pointer` is on no line of the link that begins in `link`: a link
/// that wraps is recorded by its first line alone.
fn beside(link: gpui::Bounds<Pixels>, pointer: Point<Pixels>) -> bool {
    pointer.y < link.top() || pointer.y > link.bottom() + link.size.height * 4.
}
