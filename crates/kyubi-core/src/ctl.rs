// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What `kyubi-ctl` decides over plain data: which instance a call talks
//! to, whether a `wait` condition holds, whether a dialog blocks, and
//! which account a `fixture login` made.
//!
//! Component 35 of [verification.md](../../../docs/verification.md),
//! properties CT-1 to CT-14. `kyubi-ctl` is the development tool agents
//! drive kyubi with
//! ([testing-and-automation.md](../../../docs/testing-and-automation.md#subcommands)).
//! It reads flags, the environment, discovery files and the app's answers,
//! converts them to the plain data below and asks (D15):
//!
//! - [`root_source`] says where a call's data root comes from: `--data-root`,
//!   the root `--fixture` and `--instance` name, `KYUBI_DATA_ROOT`, or the
//!   scan of this worktree's fixture roots, in that order (CT-1).
//! - [`discovery_choice`] picks the discovery file a call uses in a root:
//!   the newest, of `--pid`'s process when one is given (CT-2).
//! - [`scan_choice`] reads the scan: one root whose instance answered is
//!   used, none is `NoInstance`, several are `AmbiguousInstance` (CT-3).
//! - [`text_present`], [`text_gone`], [`focus_matches`],
//!   [`account_in_state`], [`revision_reached`], [`text_contains`] and
//!   [`action_available`] say whether a `wait` condition holds of what the
//!   app answered (CT-4 to CT-9).
//! - [`open_dialogs`] names the dialogs the panels hold open and says
//!   whether one blocks, for `snapshot --only focus` (CT-10).
//! - [`find_panel`] finds the panel a ref names in a snapshot's layout, for
//!   `do --panel` and `snapshot --panel`: the panel of the ref's number,
//!   when the ref names no view or that panel's view (CT-12).
//! - [`login_known`] finds the account an earlier `fixture login` of a user
//!   made, and [`login_made`] says whether a new login's account syncs
//!   (CT-13, CT-14).
//!
//! Text is given as its UTF-8 bytes and compared byte for byte. Nothing
//! here holds a Matrix identifier: the refs are the automation aliases the
//! snapshot writes.
#![expect(
    clippy::byte_char_slices,
    reason = "Verus gives a byte-string literal no value in a specification, and an array of byte literals has one"
)]
use crate::settings::bytes_eq;
use vstd::prelude::*;

verus! {

/// CT-1. Where a call's data root comes from, or why the call is refused.
/// `--data-root` comes first and goes with neither a named root nor
/// `launch`; then the root `--fixture` and `--instance` name, which `launch`
/// always takes; then a `KYUBI_DATA_ROOT` that holds a value; then the scan.
pub closed spec fn spec_root_source(given: RootGiven) -> Result<RootSource, RootRefusal> {
    if given.data_root && (given.fixture || given.instance) {
        Err(RootRefusal::DataRootWithName)
    } else if given.data_root && given.launch {
        Err(RootRefusal::LaunchWithDataRoot)
    } else if given.data_root {
        Ok(RootSource::DataRoot)
    } else if given.fixture || given.instance || given.launch {
        Ok(RootSource::Named)
    } else if given.environment is Value {
        Ok(RootSource::Environment)
    } else {
        Ok(RootSource::Scan)
    }
}

/// CT-2. Whether a discovery file is one the call may use: any file when no
/// `--pid` was given, and otherwise only the file of that process.
pub closed spec fn spec_of_process(file: DiscoveryFile, pid: Option<u32>) -> bool {
    match pid {
        None => true,
        Some(wanted) => file.pid == wanted,
    }
}

/// CT-2. The discovery file a call uses among the first `n` of a root's, by
/// its place in the list: the newest of those the call may use, and of two
/// equally new ones the one listed first; none when it may use none.
pub closed spec fn spec_discovery_choice(
    files: Seq<DiscoveryFile>,
    pid: Option<u32>,
    n: nat,
) -> Option<int>
    decreases n,
{
    if n == 0 || n > files.len() {
        None
    } else {
        let before = spec_discovery_choice(files, pid, (n - 1) as nat);
        let file = files[n - 1];
        if !spec_of_process(file, pid) {
            before
        } else if before matches Some(i) && files[i].started_at >= file.started_at {
            before
        } else {
            Some(n - 1)
        }
    }
}

/// CT-3. The roots of a scan whose instance answered, among the first `n`,
/// by their places in the list and in its order.
pub closed spec fn spec_live(roots: Seq<RootSeen>, n: nat) -> Seq<int>
    decreases n,
{
    if n == 0 || n > roots.len() {
        Seq::empty()
    } else {
        let before = spec_live(roots, (n - 1) as nat);
        if roots[n - 1] is Answered {
            before.push(n - 1)
        } else {
            before
        }
    }
}

/// CT-4. Whether a text is present: some string of the snapshot is the
/// text, byte for byte.
pub closed spec fn spec_text_present(strings: Seq<&[u8]>, wanted: Seq<u8>) -> bool {
    exists|i: int| 0 <= i < strings.len() && (#[trigger] strings[i])@ == wanted
}

/// CT-5. Whether the focus is what a ref names. A group's ref names the
/// focused group by its id as written. A panel's ref names the focused
/// panel when the layout holds a panel of the focused number, the ref gives
/// that number, and the view it names, if it names one, is that panel's.
/// Text that is neither ref names nothing.
pub closed spec fn spec_focus_matches(seen: FocusSeen<'_>, wanted: FocusRef<'_>) -> bool {
    match wanted {
        FocusRef::Group(id) => seen.group@ == id@,
        FocusRef::Panel { id, view } => seen.view matches Some(shown) && id == seen.panel && (
        view matches Some(named) ==> named@ == shown@),
        FocusRef::Other => false,
    }
}

/// The bytes of `acct:`, with which an account's ref begins.
pub open spec fn spec_acct_prefix() -> Seq<u8> {
    seq![b'a', b'c', b'c', b't', b':']
}

/// CT-6. The ref an account argument names: the argument itself when it
/// begins with `acct:`, and otherwise `acct:` followed by it.
pub closed spec fn spec_account_ref(account: Seq<u8>) -> Seq<u8> {
    if spec_acct_prefix().is_prefix_of(account) {
        account
    } else {
        spec_acct_prefix() + account
    }
}

/// CT-6. Whether an account is in a state: the snapshot lists an account
/// whose ref is the one the argument names and whose state is the state
/// asked for, byte for byte.
pub closed spec fn spec_account_in_state(
    accounts: Seq<AccountSeen<'_>>,
    account: Seq<u8>,
    state: Seq<u8>,
) -> bool {
    exists|i: int|
        0 <= i < accounts.len() && (#[trigger] accounts[i]).reference@ == spec_account_ref(account)
            && accounts[i].state@ == state
}

/// CT-8. Whether `pattern` stands in `text` at the place `at`: its bytes
/// are the bytes of `text` from there on.
pub closed spec fn spec_occurs_at(text: Seq<u8>, pattern: Seq<u8>, at: int) -> bool {
    0 <= at && at + pattern.len() <= text.len() && text.subrange(at, at + pattern.len()) == pattern
}

/// CT-8. Whether a text contains a pattern: the pattern stands in it at
/// some place. The empty pattern stands at the start of every text.
pub closed spec fn spec_contains(text: Seq<u8>, pattern: Seq<u8>) -> bool {
    exists|at: int| spec_occurs_at(text, pattern, at)
}

/// CT-9. Whether an action is available: the list names it, byte for byte,
/// in an entry that says so.
pub closed spec fn spec_action_available(actions: Seq<ActionSeen<'_>>, name: Seq<u8>) -> bool {
    exists|i: int|
        0 <= i < actions.len() && (#[trigger] actions[i]).name@ == name && actions[i].available
}

/// CT-10. Whether a role is a dialog's: `dialog` or `alertdialog`.
pub closed spec fn spec_dialog_role(role: Seq<u8>) -> bool {
    role == seq![b'd', b'i', b'a', b'l', b'o', b'g'] || role == seq![
        b'a',
        b'l',
        b'e',
        b'r',
        b't',
        b'd',
        b'i',
        b'a',
        b'l',
        b'o',
        b'g',
    ]
}

/// CT-10. Whether a node is a dialog a panel holds open: its role is a
/// dialog's and it stands under a panel.
pub closed spec fn spec_open_dialog(node: NodeSeen<'_>) -> bool {
    spec_dialog_role(node.role@) && node.in_panel
}

/// CT-10. The dialogs the panels hold open among the first `n` nodes of
/// the tree, by their places in the list and in its order.
pub closed spec fn spec_open_dialogs(nodes: Seq<NodeSeen<'_>>, n: nat) -> Seq<int>
    decreases n,
{
    if n == 0 || n > nodes.len() {
        Seq::empty()
    } else {
        let before = spec_open_dialogs(nodes, (n - 1) as nat);
        if spec_open_dialog(nodes[n - 1]) {
            before.push(n - 1)
        } else {
            before
        }
    }
}

/// CT-12. The place of the first panel with the number `id` among the first
/// `n` panels of a layout, or none when none of them has it.
pub closed spec fn spec_panel_numbered(panels: Seq<PanelSeen<'_>>, id: u64, n: nat) -> Option<int>
    decreases n,
{
    if n == 0 || n > panels.len() {
        None
    } else {
        let before = spec_panel_numbered(panels, id, (n - 1) as nat);
        if before is Some {
            before
        } else if panels[n - 1].id == id {
            Some(n - 1)
        } else {
            None
        }
    }
}

/// CT-12. Whether a ref's view allows a panel: the ref names no view, or it
/// names the panel's view, byte for byte.
pub closed spec fn spec_view_allows(view: Option<&[u8]>, panel: PanelSeen<'_>) -> bool {
    view matches Some(named) ==> named@ == panel.view@
}

/// CT-12. The panel a ref names in a layout, by its place: the first panel
/// with the ref's number, when the ref names no view or names that panel's
/// view. None when no panel has the number, and none when the ref names
/// another view than that panel's.
pub closed spec fn spec_find_panel(
    panels: Seq<PanelSeen<'_>>,
    id: u64,
    view: Option<&[u8]>,
) -> Option<int> {
    match spec_panel_numbered(panels, id, panels.len()) {
        Some(at) => if spec_view_allows(view, panels[at]) {
            Some(at)
        } else {
            None
        },
        None => None,
    }
}

/// CT-13. Whether a listed account is one an earlier login made and the
/// user still has: it has the recorded `acct-id`, byte for byte, and its
/// state is not `removed`.
pub closed spec fn spec_login_kept(seen: LoginSeen<'_>, id: Seq<u8>) -> bool {
    seen.id@ == id && seen.state@ != seq![b'r', b'e', b'm', b'o', b'v', b'e', b'd']
}

/// CT-13. The place of the first account among the first `n` of a snapshot
/// that an earlier login made under the `acct-id` `id` and the user still
/// has, or none when none of them is such a one.
pub closed spec fn spec_login_among(accounts: Seq<LoginSeen<'_>>, id: Seq<u8>, n: nat) -> Option<
    int,
>
    decreases n,
{
    if n == 0 || n > accounts.len() {
        None
    } else {
        let before = spec_login_among(accounts, id, (n - 1) as nat);
        if before is Some {
            before
        } else if spec_login_kept(accounts[n - 1], id) {
            Some(n - 1)
        } else {
            None
        }
    }
}

/// CT-13. The account an earlier `fixture login` of a user made, by its
/// place in a snapshot's list: the first listed account that has the
/// recorded `acct-id` and is not `removed`. None when nothing is recorded,
/// and none when the snapshot lists no such account.
pub closed spec fn spec_login_known(
    accounts: Seq<LoginSeen<'_>>,
    recorded: Option<&[u8]>,
) -> Option<int> {
    match recorded {
        Some(id) => spec_login_among(accounts, id@, accounts.len()),
        None => None,
    }
}

/// CT-14. The account a login made, by its place in a snapshot's list: the
/// one at the place `before`, the number of accounts listed before the
/// login was asked for, once the snapshot lists an account there and its
/// state is `syncing`. None until then.
pub closed spec fn spec_login_made(accounts: Seq<LoginSeen<'_>>, before: usize) -> Option<int> {
    if before < accounts.len() && accounts[before as int].state@ == seq![
        b's',
        b'y',
        b'n',
        b'c',
        b'i',
        b'n',
        b'g',
    ] {
        Some(before as int)
    } else {
        None
    }
}

/// What `KYUBI_DATA_ROOT` holds in the call's environment.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EnvRoot {
    /// The variable is not set.
    Unset,
    /// It is set to the empty string.
    Empty,
    /// It holds a value.
    Value,
}

/// What a call gives that bears on its data root.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RootGiven {
    /// Whether `--data-root` was given.
    pub data_root: bool,
    /// Whether `--fixture` was given.
    pub fixture: bool,
    /// Whether `--instance` was given.
    pub instance: bool,
    /// Whether the subcommand is `launch`.
    pub launch: bool,
    /// What `KYUBI_DATA_ROOT` holds.
    pub environment: EnvRoot,
}

/// Where a call's data root comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RootSource {
    /// The directory `--data-root` gives.
    DataRoot,
    /// The root `--fixture` and `--instance` name under the fixture
    /// parent, with the tool's defaults for what was not given.
    Named,
    /// The directory `KYUBI_DATA_ROOT` gives.
    Environment,
    /// The scan of this worktree's fixture roots.
    Scan,
}

/// Why a call's flags name no root: a usage error.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RootRefusal {
    /// `--data-root` was given with `--fixture` or `--instance`.
    DataRootWithName,
    /// `launch` was given `--data-root`: it makes its roots itself.
    LaunchWithDataRoot,
}

/// One discovery file of a root: the process that wrote it and when that
/// process started, in milliseconds since the Unix epoch.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DiscoveryFile {
    /// The process ID the file records.
    pub pid: u32,
    /// When the instance started.
    pub started_at: u64,
}

/// What the scan found at one root.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RootSeen {
    /// The root has no discovery file the call may use.
    NoDiscovery,
    /// It has one, and its endpoint did not answer `hello`.
    Silent,
    /// It has one, and its endpoint answered `hello`.
    Answered,
}

/// What the scan chooses.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ScanChoice {
    /// The one root whose instance answered, by its place in the list.
    Use(usize),
    /// No instance answered.
    NoInstance,
    /// Several answered: the caller has to choose.
    AmbiguousInstance,
}

/// The answer to a scan.
pub struct Scan {
    /// The roots whose instance answered, by their places in the list and
    /// in its order: the candidates an `AmbiguousInstance` names.
    pub live: Vec<usize>,
    /// What the call does.
    pub choice: ScanChoice,
}

/// What a snapshot says of the focus.
#[derive(Clone, Copy)]
pub struct FocusSeen<'a> {
    /// The focused group's id, as the snapshot writes it.
    pub group: &'a [u8],
    /// The focused panel's number.
    pub panel: u64,
    /// The view of the panel with that number in the snapshot's layout, or
    /// `None` when the layout holds no such panel.
    pub view: Option<&'a [u8]>,
}

/// The ref `wait focus` was given, as `kyubi-ctl` parsed it.
#[derive(Clone, Copy)]
pub enum FocusRef<'a> {
    /// `group:<id>`: the id as written after the prefix.
    Group(&'a [u8]),
    /// A panel's ref: its number, and the view a full ref
    /// (`panel:<view>#<id>`) names.
    Panel {
        /// The panel's number.
        id: u64,
        /// The view the ref names, if it names one.
        view: Option<&'a [u8]>,
    },
    /// Text that is neither.
    Other,
}

/// One account of a snapshot.
#[derive(Clone, Copy)]
pub struct AccountSeen<'a> {
    /// Its ref, such as `acct:1`.
    pub reference: &'a [u8],
    /// Its state, by the name the snapshot writes.
    pub state: &'a [u8],
}

/// One entry of the app's action list.
#[derive(Clone, Copy)]
pub struct ActionSeen<'a> {
    /// The action's name.
    pub name: &'a [u8],
    /// Whether it is available from the focused element now.
    pub available: bool,
}

/// One node of the semantic tree.
#[derive(Clone, Copy)]
pub struct NodeSeen<'a> {
    /// Its role.
    pub role: &'a [u8],
    /// Whether it stands under a panel's node.
    pub in_panel: bool,
}

/// One panel of a snapshot's layout.
#[derive(Clone, Copy)]
pub struct PanelSeen<'a> {
    /// The panel's number.
    pub id: u64,
    /// Its view, by the name the snapshot writes.
    pub view: &'a [u8],
}

/// One account of a snapshot, as `fixture login` reads it.
#[derive(Clone, Copy)]
pub struct LoginSeen<'a> {
    /// Its `acct-id`, the `id` the snapshot writes.
    pub id: &'a [u8],
    /// Its state, by the name the snapshot writes.
    pub state: &'a [u8],
}

/// The dialogs of a tree.
pub struct Dialogs {
    /// The dialogs the panels hold open, by their places in the list of
    /// nodes and in its order.
    pub open: Vec<usize>,
    /// Whether a dialog waits for an answer.
    pub blocking: bool,
}

/// Decides where a call's data root comes from, from what the call gives.
///
/// CT-1: `--data-root` comes first; then the root `--fixture` and
/// `--instance` name, which `launch` always takes; then `KYUBI_DATA_ROOT`
/// when it holds a value, so an empty one is no root; and with none of them
/// the scan. A flag beats the environment (D26), which beats the scan. The
/// function has no precondition and never panics.
///
/// # Errors
///
/// CT-1: `--data-root` with `--fixture` or `--instance` is refused, and so
/// is `--data-root` with `launch`; the first is reported when both apply.
pub fn root_source(given: RootGiven) -> (source: Result<RootSource, RootRefusal>)
    ensures
        source == spec_root_source(given),
        // A root given directly is used, and goes with no name and no launch.
        source == Ok::<RootSource, RootRefusal>(RootSource::DataRoot) <==> given.data_root && !(
        given.fixture || given.instance || given.launch),
        source is Err <==> given.data_root && (given.fixture || given.instance || given.launch),
        // A flag beats the environment, and `launch` reads neither it nor
        // the scan.
        !given.data_root && (given.fixture || given.instance || given.launch) ==> source == Ok::<
            RootSource,
            RootRefusal,
        >(RootSource::Named),
        // The environment beats the scan, and an empty variable is no root.
        source == Ok::<RootSource, RootRefusal>(RootSource::Environment) <==> !given.data_root
            && !given.fixture && !given.instance && !given.launch && given.environment is Value,
        source == Ok::<RootSource, RootRefusal>(RootSource::Scan) <==> !given.data_root
            && !given.fixture && !given.instance && !given.launch && !(given.environment is Value),
{
    let named = given.fixture || given.instance;
    if given.data_root && named {
        Err(RootRefusal::DataRootWithName)
    } else if given.data_root && given.launch {
        Err(RootRefusal::LaunchWithDataRoot)
    } else if given.data_root {
        Ok(RootSource::DataRoot)
    } else if named || given.launch {
        Ok(RootSource::Named)
    } else if matches!(given.environment, EnvRoot::Value) {
        Ok(RootSource::Environment)
    } else {
        Ok(RootSource::Scan)
    }
}

/// Whether a discovery file is one the call may use (CT-2).
fn of_process(file: DiscoveryFile, pid: Option<u32>) -> (r: bool)
    ensures
        r == spec_of_process(file, pid),
{
    match pid {
        None => true,
        Some(wanted) => file.pid == wanted,
    }
}

/// Decides which discovery file of a root a call uses. `files` holds the
/// root's discovery files in the order they were listed, and `pid` is the
/// call's `--pid`.
///
/// CT-2: the newest of the files the call may use, by its place in the
/// list: any file without `--pid`, and only the file of that process with
/// it. Of two equally new ones the one listed first is used. Where the call
/// may use none the answer is none, and the root holds no instance for the
/// call. The function has no precondition and never panics.
pub fn discovery_choice(files: &[DiscoveryFile], pid: Option<u32>) -> (chosen: Option<usize>)
    ensures
        chosen matches Some(i) ==> spec_discovery_choice(files@, pid, files@.len()) == Some(
            i as int,
        ),
        chosen is None ==> spec_discovery_choice(files@, pid, files@.len()) is None,
        // None exactly when the call may use no file of the root.
        chosen is None <==> forall|j: int|
            0 <= j < files@.len() ==> !spec_of_process(#[trigger] files@[j], pid),
        // The file chosen is one the call may use, none it may use is
        // newer, and none listed before it is as new.
        chosen matches Some(i) ==> {
            &&& i < files@.len()
            &&& spec_of_process(files@[i as int], pid)
            &&& forall|j: int|
                0 <= j < files@.len() && spec_of_process(#[trigger] files@[j], pid)
                    ==> files@[j].started_at <= files@[i as int].started_at
            &&& forall|j: int|
                0 <= j < i && spec_of_process(#[trigger] files@[j], pid) ==> files@[j].started_at
                    < files@[i as int].started_at
        },
{
    let mut chosen: Option<usize> = None;
    let mut at: usize = 0;
    while at < files.len()
        invariant
            at <= files@.len(),
            chosen matches Some(i) ==> i < at && spec_discovery_choice(files@, pid, at as nat)
                == Some(i as int),
            chosen is None ==> spec_discovery_choice(files@, pid, at as nat) is None,
        decreases files.len() - at,
    {
        let file = files[at];
        if of_process(file, pid) {
            let newer = match chosen {
                Some(i) => file.started_at > files[i].started_at,
                None => true,
            };
            if newer {
                chosen = Some(at);
            }
        }
        at += 1;
    }
    proof {
        lemma_ct2_the_newest_file_of_the_process(files@, pid);
    }
    chosen
}

/// Reads a scan of this worktree's fixture roots. `roots` holds what the
/// scan found at each root, in the order the roots were listed.
///
/// CT-3: only a root whose instance answered `hello` is live. `live` names
/// the live roots by their places, in order. One live root is used; none is
/// `NoInstance`; several are `AmbiguousInstance`, and `live` names the
/// candidates. The function has no precondition and never panics.
pub fn scan_choice(roots: &[RootSeen]) -> (scan: Scan)
    ensures
        scan.live@.map_values(|i: usize| i as int) == spec_live(roots@, roots@.len()),
        match scan.choice {
            ScanChoice::Use(i) => scan.live@ == seq![i],
            ScanChoice::NoInstance => scan.live@.len() == 0,
            ScanChoice::AmbiguousInstance => scan.live@.len() >= 2,
        },
{
    let mut live: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    while at < roots.len()
        invariant
            at <= roots@.len(),
            live@.len() == spec_live(roots@, at as nat).len(),
            forall|k: int|
                0 <= k < live@.len() ==> #[trigger] live@[k] as int == spec_live(
                    roots@,
                    at as nat,
                )[k],
        decreases roots.len() - at,
    {
        if matches!(roots[at], RootSeen::Answered) {
            live.push(at);
        }
        at += 1;
    }
    proof {
        assert(live@.map_values(|i: usize| i as int) =~= spec_live(roots@, roots@.len()));
    }
    let choice = match live.len() {
        0 => ScanChoice::NoInstance,
        1 => {
            proof {
                assert(live@ =~= seq![live@[0]]);
            }
            ScanChoice::Use(live.as_slice()[0])
        },
        _ => ScanChoice::AmbiguousInstance,
    };
    Scan { live, choice }
}

/// Decides `wait text`: whether the text is present in a snapshot.
/// `strings` holds every string of the snapshot, in any order.
///
/// CT-4: present exactly when some string is the text, byte for byte: the
/// whole string, not a part of one. The function has no precondition and
/// never panics.
pub fn text_present(strings: &[&[u8]], wanted: &[u8]) -> (present: bool)
    ensures
        present == spec_text_present(strings@, wanted@),
{
    let mut at: usize = 0;
    while at < strings.len()
        invariant
            at <= strings@.len(),
            forall|k: int| 0 <= k < at ==> (#[trigger] strings@[k])@ != wanted@,
        decreases strings.len() - at,
    {
        if bytes_eq(strings[at], wanted) {
            return true;
        }
        at += 1;
    }
    false
}

/// Decides `wait gone`: whether the text is gone from a snapshot.
///
/// CT-4: gone exactly when it is not present: no string of the snapshot is
/// the text. The function has no precondition and never panics.
pub fn text_gone(strings: &[&[u8]], wanted: &[u8]) -> (gone: bool)
    ensures
        gone == !spec_text_present(strings@, wanted@),
{
    !text_present(strings, wanted)
}

/// Decides `wait focus`: whether the focus a snapshot shows is what the ref
/// names.
///
/// CT-5: a group's ref matches when the focused group's id is the id it
/// gives. A panel's ref matches when the layout holds a panel of the focused
/// number, the ref gives that number, and the view it names, if any, is
/// that panel's view. Text that is neither ref matches nothing. The function
/// has no precondition and never panics.
pub fn focus_matches(seen: FocusSeen<'_>, wanted: FocusRef<'_>) -> (matches: bool)
    ensures
        matches == spec_focus_matches(seen, wanted),
        wanted is Other ==> !matches,
        wanted is Panel && seen.view is None ==> !matches,
        wanted matches FocusRef::Panel { id, .. } ==> (matches ==> id == seen.panel),
{
    match wanted {
        FocusRef::Group(id) => bytes_eq(seen.group, id),
        FocusRef::Panel { id, view } => match seen.view {
            None => false,
            Some(shown) => {
                let view_matches = match view {
                    None => true,
                    Some(named) => bytes_eq(named, shown),
                };
                id == seen.panel && view_matches
            },
        },
        FocusRef::Other => false,
    }
}

/// Whether `text` begins with `acct:` (CT-6).
fn has_acct_prefix(text: &[u8]) -> (has: bool)
    ensures
        has == spec_acct_prefix().is_prefix_of(text@),
{
    text.len() >= 5 && text[0] == b'a' && text[1] == b'c' && text[2] == b'c' && text[3] == b't'
        && text[4] == b':'
}

/// Whether `reference` is the ref the argument `account` names (CT-6).
fn names_account(reference: &[u8], account: &[u8]) -> (names: bool)
    ensures
        names == (reference@ == spec_account_ref(account@)),
{
    if has_acct_prefix(account) {
        bytes_eq(reference, account)
    } else if !has_acct_prefix(reference) || reference.len() - 5 != account.len() {
        proof {
            lemma_the_prefix_begins_a_ref(account@);
        }
        false
    } else {
        let mut at: usize = 0;
        while at < account.len()
            invariant
                at <= account@.len(),
                reference@.len() == account@.len() + 5,
                spec_acct_prefix().is_prefix_of(reference@),
                forall|k: int| 0 <= k < at ==> reference@[k + 5] == #[trigger] account@[k],
            decreases account.len() - at,
        {
            if reference[at + 5] != account[at] {
                return false;
            }
            at += 1;
        }
        proof {
            assert(reference@ =~= spec_acct_prefix() + account@);
        }
        true
    }
}

/// Decides `wait account`: whether a snapshot shows the account in the
/// state. `account` is the argument as given, a ref (`acct:1`) or the part
/// after `acct:` alone.
///
/// CT-6: the snapshot lists an account whose ref is the one the argument
/// names and whose state is the state asked for, byte for byte. An argument
/// that does not begin with `acct:` names the ref `acct:` followed by it.
/// The function has no precondition and never panics.
pub fn account_in_state(accounts: &[AccountSeen<'_>], account: &[u8], state: &[u8]) -> (found: bool)
    ensures
        found == spec_account_in_state(accounts@, account@, state@),
{
    let mut at: usize = 0;
    while at < accounts.len()
        invariant
            at <= accounts@.len(),
            forall|k: int|
                0 <= k < at ==> !((#[trigger] accounts@[k]).reference@ == spec_account_ref(account@)
                    && accounts@[k].state@ == state@),
        decreases accounts.len() - at,
    {
        let seen = accounts[at];
        if names_account(seen.reference, account) && bytes_eq(seen.state, state) {
            return true;
        }
        at += 1;
    }
    false
}

/// Decides `wait revision`: whether the workspace's edit revision has
/// reached the one asked for.
///
/// CT-7: reached exactly when the revision is the one asked for or a later
/// one, so a wait for a revision the app has passed does not hang. The
/// function has no precondition and never panics.
pub fn revision_reached(revision: u64, wanted: u64) -> (reached: bool)
    ensures
        reached <==> revision >= wanted,
{
    revision >= wanted
}

/// Whether `pattern` stands in `text` at `at` (CT-8).
fn occurs_at(text: &[u8], pattern: &[u8], at: usize) -> (occurs: bool)
    requires
        at + pattern@.len() <= text@.len(),
    ensures
        occurs == spec_occurs_at(text@, pattern@, at as int),
{
    let mut i: usize = 0;
    while i < pattern.len()
        invariant
            i <= pattern@.len(),
            at + pattern@.len() <= text.len(),
            forall|k: int| 0 <= k < i ==> text@[at + k] == #[trigger] pattern@[k],
        decreases pattern.len() - i,
    {
        if text[at + i] != pattern[i] {
            return false;
        }
        i += 1;
    }
    proof {
        assert(text@.subrange(at as int, at + pattern@.len()) =~= pattern@);
    }
    true
}

/// Decides whether `text` contains `pattern`, byte for byte. `wait layout`
/// passes the layout part's ARIA text and the pattern, both in lower case.
///
/// CT-8: contained exactly when the pattern's bytes stand in the text at
/// some place, as one run. The empty pattern is contained in every text,
/// the empty text included, and a pattern longer than the text in none. The
/// function has no precondition and never panics.
pub fn text_contains(text: &[u8], pattern: &[u8]) -> (found: bool)
    ensures
        found == spec_contains(text@, pattern@),
        pattern@.len() == 0 ==> found,
        pattern@.len() > text@.len() ==> !found,
{
    if pattern.len() > text.len() {
        return false;
    }
    let last = text.len() - pattern.len();
    let mut at: usize = 0;
    while at <= last
        invariant
            pattern@.len() <= text@.len(),
            last == text@.len() - pattern@.len(),
            at <= last,
            forall|k: int| 0 <= k < at ==> !#[trigger] spec_occurs_at(text@, pattern@, k),
        decreases last - at,
    {
        if occurs_at(text, pattern, at) {
            return true;
        }
        proof {
            if pattern@.len() == 0 {
                assert(text@.subrange(at as int, at as int) =~= pattern@);
            }
        }
        if at == last {
            return false;
        }
        at += 1;
    }
    false
}

/// Decides `wait action`: whether an action is available. `actions` is the
/// app's action list.
///
/// CT-9: available exactly when an entry of the list has the name, byte
/// for byte, and says the action is available from the focused element.
/// An action the list does not name is not available. The function has no
/// precondition and never panics.
pub fn action_available(actions: &[ActionSeen<'_>], name: &[u8]) -> (available: bool)
    ensures
        available == spec_action_available(actions@, name@),
{
    let mut at: usize = 0;
    while at < actions.len()
        invariant
            at <= actions@.len(),
            forall|k: int|
                0 <= k < at ==> !((#[trigger] actions@[k]).name@ == name@ && actions@[k].available),
        decreases actions.len() - at,
    {
        let action = actions[at];
        if action.available && bytes_eq(action.name, name) {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether a role is a dialog's (CT-10).
fn dialog_role(role: &[u8]) -> (dialog: bool)
    ensures
        dialog == spec_dialog_role(role@),
{
    let dialog: [u8; 6] = [b'd', b'i', b'a', b'l', b'o', b'g'];
    let alert: [u8; 11] = [b'a', b'l', b'e', b'r', b't', b'd', b'i', b'a', b'l', b'o', b'g'];
    bytes_eq(role, dialog.as_slice()) || bytes_eq(role, alert.as_slice())
}

/// Names the dialogs the panels hold open, and says whether one blocks, for
/// `snapshot --only focus`. `nodes` holds every node of the semantic tree,
/// in document order.
///
/// CT-10: a node is an open dialog exactly when its role is `dialog` or
/// `alertdialog` and it stands under a panel. `open` names those nodes by
/// their places, in order, and `blocking` is true exactly when there is
/// one: a panel holds a dialog open. The function has no precondition and
/// never panics.
pub fn open_dialogs(nodes: &[NodeSeen<'_>]) -> (dialogs: Dialogs)
    ensures
        dialogs.open@.map_values(|i: usize| i as int) == spec_open_dialogs(nodes@, nodes@.len()),
        dialogs.blocking <==> dialogs.open@.len() > 0,
        dialogs.blocking <==> exists|i: int|
            0 <= i < nodes@.len() && spec_open_dialog(#[trigger] nodes@[i]),
{
    let mut open: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    while at < nodes.len()
        invariant
            at <= nodes@.len(),
            open@.len() == spec_open_dialogs(nodes@, at as nat).len(),
            forall|k: int|
                0 <= k < open@.len() ==> #[trigger] open@[k] as int == spec_open_dialogs(
                    nodes@,
                    at as nat,
                )[k],
        decreases nodes.len() - at,
    {
        let node = nodes[at];
        if node.in_panel && dialog_role(node.role) {
            open.push(at);
        }
        at += 1;
    }
    proof {
        assert(open@.map_values(|i: usize| i as int) =~= spec_open_dialogs(nodes@, nodes@.len()));
        lemma_ct10_the_open_dialogs_are_those_a_panel_holds(nodes@);
    }
    let blocking = !open.is_empty();
    Dialogs { open, blocking }
}

/// The place of the first panel with the number `id` (CT-12).
fn panel_numbered(panels: &[PanelSeen<'_>], id: u64) -> (place: Option<usize>)
    ensures
        place matches Some(at) ==> at < panels@.len() && spec_panel_numbered(
            panels@,
            id,
            panels@.len(),
        ) == Some(at as int),
        place is None ==> spec_panel_numbered(panels@, id, panels@.len()) is None,
{
    let mut at: usize = 0;
    while at < panels.len()
        invariant
            at <= panels@.len(),
            forall|j: int| 0 <= j < at ==> (#[trigger] panels@[j]).id != id,
        decreases panels.len() - at,
    {
        if panels[at].id == id {
            proof {
                lemma_ct12_numbered_among_the_first(panels@, id, panels@.len());
            }
            return Some(at);
        }
        at += 1;
    }
    proof {
        lemma_ct12_numbered_among_the_first(panels@, id, panels@.len());
    }
    None
}

/// Whether a ref's view allows a panel (CT-12).
fn view_allows(view: Option<&[u8]>, panel: PanelSeen<'_>) -> (allows: bool)
    ensures
        allows == spec_view_allows(view, panel),
{
    match view {
        None => true,
        Some(named) => bytes_eq(named, panel.view),
    }
}

/// Finds the panel a ref names in a snapshot's layout, for `do --panel` and
/// `snapshot --panel`. `panels` holds the layout's panels in the order the
/// snapshot lists them, each with its number and its view; `id` and `view`
/// are the ref's number and the view it names, as `kyubi-ctl` parsed them.
///
/// CT-12: the answer is the place of the first panel with the ref's number,
/// when the ref names no view or names that panel's view, byte for byte. It
/// is none when no panel has the number, and none when the ref names another
/// view, so a full ref with the wrong view finds nothing. It is CT-5's rule
/// for a panel's ref, without the focus. The function has no precondition
/// and never panics.
pub fn find_panel(panels: &[PanelSeen<'_>], id: u64, view: Option<&[u8]>) -> (found: Option<usize>)
    ensures
        found matches Some(at) ==> spec_find_panel(panels@, id, view) == Some(at as int),
        found is None ==> spec_find_panel(panels@, id, view) is None,
        // The panel found has the ref's number, no panel listed before it
        // has, and its view is the one the ref names, if it names one.
        found matches Some(at) ==> {
            &&& at < panels@.len()
            &&& panels@[at as int].id == id
            &&& forall|j: int| 0 <= j < at ==> (#[trigger] panels@[j]).id != id
            &&& view matches Some(named) ==> named@ == panels@[at as int].view@
        },
        // A ref that names no view finds a panel exactly when one has its
        // number.
        view is None ==> (found is Some <==> exists|j: int|
            0 <= j < panels@.len() && (#[trigger] panels@[j]).id == id),
{
    proof {
        lemma_ct12_a_ref_finds_the_panel_of_its_number_and_view(panels@, id, view);
    }
    match panel_numbered(panels, id) {
        Some(at) if view_allows(view, panels[at]) => Some(at),
        _ => None,
    }
}

/// Finds the account an earlier `fixture login` of a user made, in a
/// snapshot read after the app settled. `accounts` holds the snapshot's
/// accounts in its order, each with its `acct-id` and its state; `recorded`
/// is the `acct-id` that login recorded for the user in this root, if one
/// did.
///
/// CT-13: the answer is the place of the first listed account that has the
/// recorded `acct-id`, byte for byte, and whose state is not `removed`. It
/// is none when nothing is recorded, when no listed account has the
/// `acct-id`, and when every listed account that has it is `removed`: an
/// account removed in this session is not the user's any more, and the
/// login is made again. The account found may be in any other state, so
/// finding it does not say that it syncs (CT-6 says that). The function has
/// no precondition and never panics.
pub fn login_known(accounts: &[LoginSeen<'_>], recorded: Option<&[u8]>) -> (known: Option<usize>)
    ensures
        known matches Some(at) ==> spec_login_known(accounts@, recorded) == Some(at as int),
        known is None ==> spec_login_known(accounts@, recorded) is None,
        // Nothing recorded finds nothing.
        recorded is None ==> known is None,
        // The account found has the recorded `acct-id` and is not
        // `removed`, and no account listed before it is such a one.
        known matches Some(at) ==> (recorded matches Some(id) && {
            &&& at < accounts@.len()
            &&& accounts@[at as int].id@ == id@
            &&& accounts@[at as int].state@ != seq![b'r', b'e', b'm', b'o', b'v', b'e', b'd']
            &&& forall|j: int|
                0 <= j < at ==> !((#[trigger] accounts@[j]).id@ == id@ && accounts@[j].state@
                    != seq![b'r', b'e', b'm', b'o', b'v', b'e', b'd'])
        }),
        // None is answered for a record only when no listed account is
        // such a one.
        known is None ==> (recorded matches Some(id) ==> forall|j: int|
            0 <= j < accounts@.len() ==> !((#[trigger] accounts@[j]).id@ == id@
                && accounts@[j].state@ != seq![b'r', b'e', b'm', b'o', b'v', b'e', b'd'])),
{
    let id = recorded?;
    let mut at: usize = 0;
    while at < accounts.len()
        invariant
            recorded == Some(id),
            at <= accounts@.len(),
            forall|j: int| 0 <= j < at ==> !spec_login_kept(#[trigger] accounts@[j], id@),
        decreases accounts.len() - at,
    {
        if login_kept(accounts[at], id) {
            proof {
                lemma_ct13_kept_among_the_first(accounts@, id@, accounts@.len());
            }
            return Some(at);
        }
        at += 1;
    }
    proof {
        lemma_ct13_kept_among_the_first(accounts@, id@, accounts@.len());
    }
    None
}

/// Whether a listed account is one an earlier login made under the
/// `acct-id` `id` and the user still has (CT-13).
fn login_kept(seen: LoginSeen<'_>, id: &[u8]) -> (kept: bool)
    ensures
        kept == spec_login_kept(seen, id@),
{
    let removed: [u8; 7] = [b'r', b'e', b'm', b'o', b'v', b'e', b'd'];
    bytes_eq(seen.id, id) && !bytes_eq(seen.state, removed.as_slice())
}

/// Says whether a login made its account, in a snapshot read after
/// `fixture login` asked the app to add it. `accounts` holds that
/// snapshot's accounts in its order; `before` is the number of accounts the
/// snapshot read before the request listed.
///
/// CT-14: the account the login made is the one at the place `before`, the
/// first past the old list. The answer is that place exactly when the
/// snapshot lists an account there and its state is `syncing`, byte for
/// byte, and none otherwise: while the list has not grown, and while the
/// account there is in another state. It is never another place. The
/// function has no precondition and never panics.
pub fn login_made(accounts: &[LoginSeen<'_>], before: usize) -> (made: Option<usize>)
    ensures
        made matches Some(at) ==> spec_login_made(accounts@, before) == Some(at as int),
        made is None ==> spec_login_made(accounts@, before) is None,
        // The login is made exactly when the account at the first new
        // place syncs.
        made is Some <==> before < accounts@.len() && accounts@[before as int].state@ == seq![
            b's',
            b'y',
            b'n',
            b'c',
            b'i',
            b'n',
            b'g',
        ],
        // And the answer is that place and no other.
        made matches Some(at) ==> at == before,
{
    let syncing: [u8; 7] = [b's', b'y', b'n', b'c', b'i', b'n', b'g'];
    if before < accounts.len() && bytes_eq(accounts[before].state, syncing.as_slice()) {
        Some(before)
    } else {
        None
    }
}

/// CT-1. The order of the sources: `--data-root` alone names its
/// directory; any name, or `launch`, takes the named root whatever the
/// environment holds; a `KYUBI_DATA_ROOT` with a value is read only by a
/// call that gives none of them; and only then the scan. An unset and an
/// empty variable are alike. Each refusal is a `--data-root` beside a name
/// or beside `launch`.
pub proof fn lemma_ct1_the_order_of_the_sources(given: RootGiven, environment: EnvRoot)
    ensures
        given.data_root && !given.fixture && !given.instance && !given.launch ==> spec_root_source(
            given,
        ) == Ok::<RootSource, RootRefusal>(RootSource::DataRoot),
        !given.data_root && (given.fixture || given.instance || given.launch) ==> spec_root_source(
            given,
        ) == Ok::<RootSource, RootRefusal>(RootSource::Named),
        // The environment changes nothing for a call that gives a flag.
        given.data_root || given.fixture || given.instance || given.launch ==> spec_root_source(
            RootGiven { environment, ..given },
        ) == spec_root_source(given),
        // An unset and an empty variable are alike.
        spec_root_source(RootGiven { environment: EnvRoot::Unset, ..given }) == spec_root_source(
            RootGiven { environment: EnvRoot::Empty, ..given },
        ),
        !given.data_root && !given.fixture && !given.instance && !given.launch ==> spec_root_source(
            given,
        ) == (if given.environment is Value {
            Ok::<RootSource, RootRefusal>(RootSource::Environment)
        } else {
            Ok::<RootSource, RootRefusal>(RootSource::Scan)
        }),
        given.data_root && (given.fixture || given.instance) ==> spec_root_source(given) == Err::<
            RootSource,
            RootRefusal,
        >(RootRefusal::DataRootWithName),
        given.data_root && !given.fixture && !given.instance && given.launch ==> spec_root_source(
            given,
        ) == Err::<RootSource, RootRefusal>(RootRefusal::LaunchWithDataRoot),
{
}

/// CT-2. The discovery file a call uses: with `--pid`, only a file of that
/// process, so a root whose files are all other processes' holds no
/// instance for the call; without it, any file. The file used is the newest
/// the call may use, and the first listed of the newest.
pub proof fn lemma_ct2_the_newest_file_of_the_process(files: Seq<DiscoveryFile>, pid: Option<u32>)
    ensures
        forall|file: DiscoveryFile| #[trigger] spec_of_process(file, None),
        forall|file: DiscoveryFile, wanted: u32| #[trigger]
            spec_of_process(file, Some(wanted)) <==> file.pid == wanted,
        spec_discovery_choice(files, pid, files.len()) is None <==> forall|j: int|
            0 <= j < files.len() ==> !spec_of_process(#[trigger] files[j], pid),
        spec_discovery_choice(files, pid, files.len()) matches Some(i) ==> {
            &&& 0 <= i < files.len()
            &&& spec_of_process(files[i], pid)
            &&& forall|j: int|
                0 <= j < files.len() && spec_of_process(#[trigger] files[j], pid)
                    ==> files[j].started_at <= files[i].started_at
            &&& forall|j: int|
                0 <= j < i && spec_of_process(#[trigger] files[j], pid) ==> files[j].started_at
                    < files[i].started_at
        },
{
    lemma_ct2_choice_among_the_first(files, pid, files.len());
}

/// CT-2, by induction over the first `n` files: what
/// [`lemma_ct2_the_newest_file_of_the_process`] states of the whole list.
proof fn lemma_ct2_choice_among_the_first(files: Seq<DiscoveryFile>, pid: Option<u32>, n: nat)
    requires
        n <= files.len(),
    ensures
        spec_discovery_choice(files, pid, n) is None <==> forall|j: int|
            0 <= j < n ==> !spec_of_process(#[trigger] files[j], pid),
        spec_discovery_choice(files, pid, n) matches Some(i) ==> {
            &&& 0 <= i < n
            &&& spec_of_process(files[i], pid)
            &&& forall|j: int|
                0 <= j < n && spec_of_process(#[trigger] files[j], pid) ==> files[j].started_at
                    <= files[i].started_at
            &&& forall|j: int|
                0 <= j < i && spec_of_process(#[trigger] files[j], pid) ==> files[j].started_at
                    < files[i].started_at
        },
    decreases n,
{
    if n > 0 {
        lemma_ct2_choice_among_the_first(files, pid, (n - 1) as nat);
    }
}

/// CT-3, by induction over the first `n` roots: the live roots among them
/// are in the list and answered, every one that answered is live, and they
/// stand in increasing order.
proof fn lemma_ct3_live_among_the_first(roots: Seq<RootSeen>, n: nat)
    requires
        n <= roots.len(),
    ensures
        spec_live(roots, n).len() <= n,
        forall|k: int|
            0 <= k < spec_live(roots, n).len() ==> 0 <= #[trigger] spec_live(roots, n)[k] < n
                && roots[spec_live(roots, n)[k]] is Answered,
        forall|i: int|
            0 <= i < n && (#[trigger] roots[i]) is Answered ==> spec_live(roots, n).contains(i),
        forall|a: int, b: int|
            #![trigger spec_live(roots, n)[a], spec_live(roots, n)[b]]
            0 <= a < b < spec_live(roots, n).len() ==> spec_live(roots, n)[a] < spec_live(
                roots,
                n,
            )[b],
    decreases n,
{
    if n > 0 {
        let m = (n - 1) as nat;
        lemma_ct3_live_among_the_first(roots, m);
        let before = spec_live(roots, m);
        if roots[n - 1] is Answered {
            let after = before.push(n - 1);
            assert(spec_live(roots, n) == after);
            assert forall|i: int|
                0 <= i < n && (#[trigger] roots[i]) is Answered implies after.contains(i) by {
                if i < n - 1 {
                    assert(before.contains(i));
                    let k = choose|k: int| 0 <= k < before.len() && before[k] == i;
                    assert(after[k] == i);
                } else {
                    assert(after[before.len() as int] == i);
                }
            }
        }
    }
}

/// CT-3. The live roots of a scan are exactly the roots whose instance
/// answered, each once and in the order listed. So the scan uses a root
/// only when that root answered and no other did, reports no instance
/// exactly when none answered, and is ambiguous exactly when two or more
/// did.
pub proof fn lemma_ct3_the_live_roots_are_those_that_answered(roots: Seq<RootSeen>)
    ensures
        forall|i: int| #[trigger]
            spec_live(roots, roots.len()).contains(i) <==> 0 <= i < roots.len()
                && roots[i] is Answered,
        forall|a: int, b: int|
            #![trigger spec_live(roots, roots.len())[a], spec_live(roots, roots.len())[b]]
            0 <= a < b < spec_live(roots, roots.len()).len() ==> spec_live(roots, roots.len())[a]
                < spec_live(roots, roots.len())[b],
        spec_live(roots, roots.len()).len() <= roots.len(),
        spec_live(roots, roots.len()).len() == 1 ==> {
            let i = spec_live(roots, roots.len())[0];
            &&& 0 <= i < roots.len()
            &&& roots[i] is Answered
            &&& forall|j: int|
                0 <= j < roots.len() && j != i ==> !((#[trigger] roots[j]) is Answered)
        },
        spec_live(roots, roots.len()).len() == 0 <==> forall|j: int|
            0 <= j < roots.len() ==> !((#[trigger] roots[j]) is Answered),
        spec_live(roots, roots.len()).len() >= 2 ==> exists|a: int, b: int|
            0 <= a < b < roots.len() && (#[trigger] roots[a]) is Answered && (
            #[trigger] roots[b]) is Answered,
{
    lemma_ct3_live_among_the_first(roots, roots.len());
    let live = spec_live(roots, roots.len());
    if live.len() >= 2 {
        assert(live[0] < live[1]);
        assert(roots[live[0]] is Answered && roots[live[1]] is Answered);
    }
}

/// CT-4. `wait text` is whole-string equality: a text is present in a list
/// that holds it, a list with one string holds only that string, and no
/// text is present in an empty snapshot. `wait gone` is its negation.
pub proof fn lemma_ct4_a_text_is_present_when_a_string_is_it(
    strings: Seq<&[u8]>,
    wanted: Seq<u8>,
    i: int,
)
    ensures
        0 <= i < strings.len() && strings[i]@ == wanted ==> spec_text_present(strings, wanted),
        strings.len() == 0 ==> !spec_text_present(strings, wanted),
        strings.len() == 1 ==> (spec_text_present(strings, wanted) <==> strings[0]@ == wanted),
        spec_text_present(strings, wanted) <==> exists|j: int|
            0 <= j < strings.len() && (#[trigger] strings[j])@ == wanted,
{
}

/// CT-5. What `wait focus` matches: a group's ref only the focused group;
/// a panel's ref only the focused panel, and only while the layout holds
/// it; a ref that names a view only a panel of that view; and other text
/// nothing.
pub proof fn lemma_ct5_only_the_focused_group_or_panel_matches(
    seen: FocusSeen<'_>,
    group: &[u8],
    id: u64,
    view: Option<&[u8]>,
)
    ensures
        spec_focus_matches(seen, FocusRef::Group(group)) <==> seen.group@ == group@,
        !spec_focus_matches(seen, FocusRef::Other),
        spec_focus_matches(seen, FocusRef::Panel { id, view }) ==> id == seen.panel
            && seen.view is Some,
        seen.view is None ==> !spec_focus_matches(seen, FocusRef::Panel { id, view }),
        spec_focus_matches(seen, FocusRef::Panel { id, view: None }) <==> id == seen.panel
            && seen.view is Some,
        view matches Some(named) ==> (spec_focus_matches(seen, FocusRef::Panel { id, view }) <==> id
            == seen.panel && (seen.view matches Some(shown) && shown@ == named@)),
{
}

/// CT-6. The ref an account argument names: a ref names itself, anything
/// else names `acct:` followed by it, the ref named always begins with
/// `acct:`, and an argument and the ref it names name the same account.
pub proof fn lemma_ct6_the_ref_an_argument_names(account: Seq<u8>)
    ensures
        spec_acct_prefix().is_prefix_of(account) ==> spec_account_ref(account) == account,
        !spec_acct_prefix().is_prefix_of(account) ==> spec_account_ref(account)
            == spec_acct_prefix() + account,
        spec_acct_prefix().is_prefix_of(spec_account_ref(account)),
        spec_account_ref(spec_account_ref(account)) == spec_account_ref(account),
{
}

/// CT-8. What containment means: a pattern is contained exactly when it
/// stands at some place; the empty pattern in every text; a text contains
/// itself and every part of itself; and a pattern longer than the text is
/// contained in none.
pub proof fn lemma_ct8_a_pattern_is_contained_where_it_stands(
    text: Seq<u8>,
    pattern: Seq<u8>,
    from: int,
    to: int,
)
    ensures
        spec_contains(text, pattern) <==> exists|at: int|
            0 <= at && at + pattern.len() <= text.len() && #[trigger] text.subrange(
                at,
                at + pattern.len(),
            ) == pattern,
        spec_contains(text, Seq::<u8>::empty()),
        spec_contains(text, text),
        0 <= from <= to <= text.len() ==> spec_contains(text, text.subrange(from, to)),
        pattern.len() > text.len() ==> !spec_contains(text, pattern),
{
    if spec_contains(text, pattern) {
        let at = choose|at: int| spec_occurs_at(text, pattern, at);
        assert(text.subrange(at, at + pattern.len()) == pattern);
    }
    if exists|at: int|
        0 <= at && at + pattern.len() <= text.len() && #[trigger] text.subrange(
            at,
            at + pattern.len(),
        ) == pattern {
        let at = choose|at: int|
            0 <= at && at + pattern.len() <= text.len() && #[trigger] text.subrange(
                at,
                at + pattern.len(),
            ) == pattern;
        assert(spec_occurs_at(text, pattern, at));
    }
    assert(text.subrange(0, 0) =~= Seq::<u8>::empty());
    assert(spec_occurs_at(text, Seq::<u8>::empty(), 0));
    assert(text.subrange(0, text.len() as int) =~= text);
    assert(spec_occurs_at(text, text, 0));
    if 0 <= from <= to <= text.len() {
        assert(spec_occurs_at(text, text.subrange(from, to), from));
    }
}

/// CT-9. An action is available only when the list names it as available:
/// an entry that names it as unavailable gives nothing, and neither does a
/// list that does not name it.
pub proof fn lemma_ct9_only_a_listed_available_action(actions: Seq<ActionSeen<'_>>, name: Seq<u8>)
    ensures
        spec_action_available(actions, name) <==> exists|i: int|
            0 <= i < actions.len() && (#[trigger] actions[i]).name@ == name && actions[i].available,
        actions.len() == 0 ==> !spec_action_available(actions, name),
        (forall|i: int| 0 <= i < actions.len() ==> !(#[trigger] actions[i]).available)
            ==> !spec_action_available(actions, name),
{
}

/// CT-10. The open dialogs are exactly the nodes with a dialog's role that
/// stand under a panel, each once and in document order. A dialog outside
/// every panel is not one of them, and neither is a panel's node of another
/// role.
pub proof fn lemma_ct10_the_open_dialogs_are_those_a_panel_holds(nodes: Seq<NodeSeen<'_>>)
    ensures
        forall|i: int| #[trigger]
            spec_open_dialogs(nodes, nodes.len()).contains(i) <==> 0 <= i < nodes.len()
                && spec_dialog_role(nodes[i].role@) && nodes[i].in_panel,
        forall|a: int, b: int|
            #![trigger spec_open_dialogs(nodes, nodes.len())[a], spec_open_dialogs(nodes, nodes.len())[b]]
            0 <= a < b < spec_open_dialogs(nodes, nodes.len()).len() ==> spec_open_dialogs(
                nodes,
                nodes.len(),
            )[a] < spec_open_dialogs(nodes, nodes.len())[b],
        spec_open_dialogs(nodes, nodes.len()).len() > 0 <==> exists|i: int|
            0 <= i < nodes.len() && spec_open_dialog(#[trigger] nodes[i]),
        spec_dialog_role(seq![b'd', b'i', b'a', b'l', b'o', b'g']),
        spec_dialog_role(seq![b'a', b'l', b'e', b'r', b't', b'd', b'i', b'a', b'l', b'o', b'g']),
        !spec_dialog_role(seq![b'p', b'a', b'n', b'e', b'l']),
        !spec_dialog_role(Seq::<u8>::empty()),
{
    lemma_ct10_open_among_the_first(nodes, nodes.len());
    assert(seq![b'd', b'i', b'a', b'l', b'o', b'g'].len() == 6);
    assert(seq![b'a', b'l', b'e', b'r', b't', b'd', b'i', b'a', b'l', b'o', b'g'].len() == 11);
    let open = spec_open_dialogs(nodes, nodes.len());
    if open.len() > 0 {
        assert(spec_open_dialog(nodes[open[0]]));
    }
    if exists|i: int| 0 <= i < nodes.len() && spec_open_dialog(#[trigger] nodes[i]) {
        let i = choose|i: int| 0 <= i < nodes.len() && spec_open_dialog(#[trigger] nodes[i]);
        assert(open.contains(i));
    }
}

/// CT-12. What a panel's ref finds. The panel found has the ref's number
/// and is the first that has it, and its view is the one the ref names, if
/// it names one. A ref that names no view finds a panel exactly when one
/// has its number. A ref that names a view finds the panel its bare number
/// finds, when that panel has the view, and nothing otherwise, so it never
/// finds another panel than its number's.
pub proof fn lemma_ct12_a_ref_finds_the_panel_of_its_number_and_view(
    panels: Seq<PanelSeen<'_>>,
    id: u64,
    view: Option<&[u8]>,
)
    ensures
        spec_find_panel(panels, id, view) matches Some(at) ==> {
            &&& 0 <= at < panels.len()
            &&& panels[at].id == id
            &&& forall|j: int| 0 <= j < at ==> (#[trigger] panels[j]).id != id
            &&& view matches Some(named) ==> named@ == panels[at].view@
        },
        spec_find_panel(panels, id, None) is Some <==> exists|j: int|
            0 <= j < panels.len() && (#[trigger] panels[j]).id == id,
        spec_find_panel(panels, id, view) is Some ==> spec_find_panel(panels, id, view)
            == spec_find_panel(panels, id, None),
        view matches Some(named) ==> (spec_find_panel(panels, id, view) is Some <==> (
        spec_find_panel(panels, id, None) matches Some(at) && panels[at].view@ == named@)),
{
    lemma_ct12_numbered_among_the_first(panels, id, panels.len());
}

/// CT-12, by induction over the first `n` panels: the place found among
/// them has the number and is the first that has it, and there is none
/// exactly when none of them has the number.
proof fn lemma_ct12_numbered_among_the_first(panels: Seq<PanelSeen<'_>>, id: u64, n: nat)
    requires
        n <= panels.len(),
    ensures
        spec_panel_numbered(panels, id, n) is None <==> forall|j: int|
            0 <= j < n ==> (#[trigger] panels[j]).id != id,
        spec_panel_numbered(panels, id, n) matches Some(at) ==> {
            &&& 0 <= at < n
            &&& panels[at].id == id
            &&& forall|j: int| 0 <= j < at ==> (#[trigger] panels[j]).id != id
        },
    decreases n,
{
    if n > 0 {
        lemma_ct12_numbered_among_the_first(panels, id, (n - 1) as nat);
    }
}

/// CT-12 and CT-5. `wait focus` on a panel's ref is this rule with the
/// focus. Where a snapshot's focus carries the view of the panel of the
/// focused number, and none when the layout holds no such panel, a panel's
/// ref matches the focus exactly when it gives the focused number and
/// finds a panel.
pub proof fn lemma_ct12_the_focus_matches_a_ref_that_finds_the_focused_panel(
    panels: Seq<PanelSeen<'_>>,
    seen: FocusSeen<'_>,
    id: u64,
    view: Option<&[u8]>,
)
    requires
        seen.view matches Some(shown) ==> (spec_find_panel(panels, seen.panel, None) matches Some(
            at,
        ) && panels[at].view@ == shown@),
        seen.view is None ==> spec_find_panel(panels, seen.panel, None) is None,
    ensures
        spec_focus_matches(seen, FocusRef::Panel { id, view }) <==> id == seen.panel
            && spec_find_panel(panels, id, view) is Some,
{
}

/// CT-13. What `login_known`'s rule answers. Nothing recorded finds
/// nothing. The account found has the recorded `acct-id` and is not
/// `removed`, and it is the first listed that is such a one; and there is
/// none exactly when no listed account is. So a removed entry neither
/// counts nor hides a later one, and the state of the account found is
/// otherwise not read.
pub proof fn lemma_ct13_the_account_an_earlier_login_made(
    accounts: Seq<LoginSeen<'_>>,
    recorded: Option<&[u8]>,
)
    ensures
        recorded is None ==> spec_login_known(accounts, recorded) is None,
        recorded matches Some(id) ==> {
            &&& spec_login_known(accounts, recorded) matches Some(at) ==> {
                &&& 0 <= at < accounts.len()
                &&& accounts[at].id@ == id@
                &&& accounts[at].state@ != seq![b'r', b'e', b'm', b'o', b'v', b'e', b'd']
                &&& forall|j: int|
                    0 <= j < at ==> !((#[trigger] accounts[j]).id@ == id@ && accounts[j].state@
                        != seq![b'r', b'e', b'm', b'o', b'v', b'e', b'd'])
            }
            &&& spec_login_known(accounts, recorded) is None <==> forall|j: int|
                0 <= j < accounts.len() ==> !((#[trigger] accounts[j]).id@ == id@
                    && accounts[j].state@ != seq![b'r', b'e', b'm', b'o', b'v', b'e', b'd'])
        },
{
    match recorded {
        Some(id) => lemma_ct13_kept_among_the_first(accounts, id@, accounts.len()),
        None => {},
    }
}

/// CT-13 in seven lists written out. `id` is the recorded `acct-id` and
/// `other` another one; `removed`, `starting` and `syncing` are those
/// states' names.
pub proof fn lemma_ct13_cases<'a>(
    id: &'a [u8],
    other: &'a [u8],
    removed: &'a [u8],
    starting: &'a [u8],
    syncing: &'a [u8],
)
    requires
        id@ != other@,
        removed@ == seq![b'r', b'e', b'm', b'o', b'v', b'e', b'd'],
        starting@ == seq![b's', b't', b'a', b'r', b't', b'i', b'n', b'g'],
        syncing@ == seq![b's', b'y', b'n', b'c', b'i', b'n', b'g'],
    ensures
// The account is found while it starts: found does not mean that
// it syncs.

        spec_login_known(seq![LoginSeen { id, state: starting }], Some(id)) == Some(0int),
        // A removed account is not the user's.
        spec_login_known(seq![LoginSeen { id, state: removed }], Some(id)) is None,
        // A removed entry does not hide the live one listed after it.
        spec_login_known(
            seq![LoginSeen { id, state: removed }, LoginSeen { id, state: syncing }],
            Some(id),
        ) == Some(1int),
        // Another account is not found, whatever its state.
        spec_login_known(seq![LoginSeen { id: other, state: syncing }], Some(id)) is None,
        // Nothing recorded finds nothing, also beside an account that
        // syncs.
        spec_login_known(seq![LoginSeen { id, state: syncing }], None) is None,
        // Of two that count the first listed is the answer, after an
        // account of another id.
        spec_login_known(
            seq![
                LoginSeen { id: other, state: syncing },
                LoginSeen { id, state: starting },
                LoginSeen { id, state: syncing },
            ],
            Some(id),
        ) == Some(1int),
        // A snapshot that lists no account finds none.
        spec_login_known(Seq::<LoginSeen<'a>>::empty(), Some(id)) is None,
{
    reveal_with_fuel(spec_login_among, 4);
}

/// CT-13, by induction over the first `n` accounts: the place found among
/// them holds an account an earlier login made under `id` that the user
/// still has, and is the first that does; and there is none exactly when
/// none of them is such a one.
proof fn lemma_ct13_kept_among_the_first(accounts: Seq<LoginSeen<'_>>, id: Seq<u8>, n: nat)
    requires
        n <= accounts.len(),
    ensures
        spec_login_among(accounts, id, n) is None <==> forall|j: int|
            0 <= j < n ==> !spec_login_kept(#[trigger] accounts[j], id),
        spec_login_among(accounts, id, n) matches Some(at) ==> {
            &&& 0 <= at < n
            &&& spec_login_kept(accounts[at], id)
            &&& forall|j: int| 0 <= j < at ==> !spec_login_kept(#[trigger] accounts[j], id)
        },
    decreases n,
{
    if n > 0 {
        lemma_ct13_kept_among_the_first(accounts, id, (n - 1) as nat);
    }
}

/// CT-14. What `login_made`'s rule answers: the place `before` and no
/// other, exactly when the snapshot lists an account there whose state is
/// `syncing`. No account at another place is read: two snapshots that agree
/// at the place `before`, or that both list nothing there, get the same
/// answer.
pub proof fn lemma_ct14_the_account_a_login_made(
    accounts: Seq<LoginSeen<'_>>,
    other: Seq<LoginSeen<'_>>,
    before: usize,
)
    ensures
        spec_login_made(accounts, before) is Some <==> before < accounts.len()
            && accounts[before as int].state@ == seq![b's', b'y', b'n', b'c', b'i', b'n', b'g'],
        spec_login_made(accounts, before) matches Some(at) ==> at == before,
        before >= accounts.len() ==> spec_login_made(accounts, before) is None,
        before < accounts.len() && before < other.len() && other[before as int].state@
            == accounts[before as int].state@ ==> spec_login_made(other, before) == spec_login_made(
            accounts,
            before,
        ),
{
}

/// CT-14 in six lists written out, for a login asked for when the snapshot
/// listed one account. `id` and `added` are two `acct-id`s; `starting` and
/// `syncing` are those states' names.
pub proof fn lemma_ct14_cases<'a>(
    id: &'a [u8],
    added: &'a [u8],
    starting: &'a [u8],
    syncing: &'a [u8],
)
    requires
        starting@ == seq![b's', b't', b'a', b'r', b't', b'i', b'n', b'g'],
        syncing@ == seq![b's', b'y', b'n', b'c', b'i', b'n', b'g'],
    ensures
// The list has not grown: the earlier account syncs, and that is
// not the new one.

        spec_login_made(seq![LoginSeen { id, state: syncing }], 1) is None,
        // The new account is listed and starts.
        spec_login_made(
            seq![LoginSeen { id, state: syncing }, LoginSeen { id: added, state: starting }],
            1,
        ) is None,
        // The new account syncs.
        spec_login_made(
            seq![LoginSeen { id, state: syncing }, LoginSeen { id: added, state: syncing }],
            1,
        ) == Some(1int),
        // It syncs while the earlier account does not.
        spec_login_made(
            seq![LoginSeen { id, state: starting }, LoginSeen { id: added, state: syncing }],
            1,
        ) == Some(1int),
        // A later account that syncs is not it.
        spec_login_made(
            seq![
                LoginSeen { id, state: syncing },
                LoginSeen { id: added, state: starting },
                LoginSeen { id, state: syncing },
            ],
            1,
        ) is None,
        // The first login of a root: nothing was listed before it.
        spec_login_made(seq![LoginSeen { id: added, state: syncing }], 0) == Some(0int),
{
}

/// CT-10, by induction over the first `n` nodes: the open dialogs among
/// them are in the list and open, every open one is among them, and they
/// stand in increasing order.
proof fn lemma_ct10_open_among_the_first(nodes: Seq<NodeSeen<'_>>, n: nat)
    requires
        n <= nodes.len(),
    ensures
        spec_open_dialogs(nodes, n).len() <= n,
        forall|k: int|
            0 <= k < spec_open_dialogs(nodes, n).len() ==> 0 <= #[trigger] spec_open_dialogs(
                nodes,
                n,
            )[k] < n && spec_open_dialog(nodes[spec_open_dialogs(nodes, n)[k]]),
        forall|i: int|
            0 <= i < n && spec_open_dialog(#[trigger] nodes[i]) ==> spec_open_dialogs(
                nodes,
                n,
            ).contains(i),
        forall|a: int, b: int|
            #![trigger spec_open_dialogs(nodes, n)[a], spec_open_dialogs(nodes, n)[b]]
            0 <= a < b < spec_open_dialogs(nodes, n).len() ==> spec_open_dialogs(nodes, n)[a]
                < spec_open_dialogs(nodes, n)[b],
    decreases n,
{
    if n > 0 {
        let m = (n - 1) as nat;
        lemma_ct10_open_among_the_first(nodes, m);
        let before = spec_open_dialogs(nodes, m);
        if spec_open_dialog(nodes[n - 1]) {
            let after = before.push(n - 1);
            assert(spec_open_dialogs(nodes, n) == after);
            assert forall|i: int|
                0 <= i < n && spec_open_dialog(#[trigger] nodes[i]) implies after.contains(i) by {
                if i < n - 1 {
                    assert(before.contains(i));
                    let k = choose|k: int| 0 <= k < before.len() && before[k] == i;
                    assert(after[k] == i);
                } else {
                    assert(after[before.len() as int] == i);
                }
            }
        }
    }
}

/// CT-6: `acct:` begins the ref `acct:` followed by any text.
proof fn lemma_the_prefix_begins_a_ref(account: Seq<u8>)
    ensures
        spec_acct_prefix().is_prefix_of(spec_acct_prefix() + account),
        (spec_acct_prefix() + account).len() == account.len() + 5,
{
    assert((spec_acct_prefix() + account).subrange(0, 5) =~= spec_acct_prefix());
}

} // verus!
