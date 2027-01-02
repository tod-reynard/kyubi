// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The dev-only automation endpoint that `kyubi-ctl` drives (D25;
//! [testing-and-automation.md](../../docs/testing-and-automation.md#live-automation-of-the-running-app)).
//! Never part of a release build.
//!
//! It listens on a per-user local socket (a named pipe on Windows whose
//! descriptor admits only its owner), writes a discovery file with a
//! 256-bit token into the isolated data root, and answers line-delimited
//! JSON requests. The socket runs on kyubi's tokio runtime; every request
//! crosses to the GPUI main thread over a channel and is answered there.
//! [`start`] takes the core's `AutomationPermit` by value, so the endpoint
//! cannot start unless `kyubi_core::dirs::automation_may_start` allowed it
//! (AG-1, AG-2).

#![forbid(unsafe_code)]

#[cfg(not(debug_assertions))]
compile_error!("kyubi-automation is dev-only and never part of a release build (D25)");

use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use gpui::{AnyWindowHandle, App, AsyncApp, Entity, Keystroke};
use interprocess::local_socket::tokio::prelude::*;
use interprocess::local_socket::{GenericFilePath, GenericNamespaced, ListenerOptions};
use kyubi_automation_proto::{
    AccountSnapshot, ActedOnSnapshot, ActingSnapshot, ActionInfo, AddAccountSnapshot,
    AttachmentReviewSnapshot, BlockAskSnapshot, BlockFailedSnapshot, BroadcastFlowSnapshot,
    BroadcastRowSnapshot, BroadcastRunSnapshot, BroadcastShareSnapshot, BroadcastSnapshot,
    ChatAskSnapshot, CircuitSnapshot, CommandSnapshot, CommonRoomSnapshot, CompletionSnapshot,
    ConfirmSnapshot, ConnectionSnapshot, CreateJoinSnapshot, DISCOVERY_DIR, DeedSnapshot,
    DeletedSnapshot, DeletingSnapshot, DeletionSnapshot, DeviceSnapshot, DevicesSnapshot,
    Discovery, EmojiPickerSnapshot, EmojiSnapshot, EntrySnapshot, ErrorCode, ExitListSnapshot,
    ExitsSnapshot, FailedInviteSnapshot, FeatureRowSnapshot, FieldOutline, FlowSnapshot,
    FoundSnapshot, HintSnapshot, IdentitySnapshot, InCommonSnapshot, InboxRowSnapshot,
    InvitationSnapshot, InviteDialogSnapshot, KnockSnapshot, LONGEST_STALL_MS, LackingKeysSnapshot,
    LeavingSnapshot, LinkAskSnapshot, LinkBrowserSnapshot, LinkQuestionSnapshot, LogOutline,
    LogRowSnapshot, LongMessageSnapshot, ManageLineSnapshot, MemberSnapshot, MetadataSnapshot,
    NewTabEntrySnapshot, NodeSnapshot, NotificationsSnapshot, OfferedHistorySnapshot,
    PROTOCOL_VERSION, PanelModel, PanelSnapshot, PersonDeviceSnapshot, PersonRoomSnapshot,
    PinnedEntrySnapshot, PinnedSnapshot, PollDraftSnapshot, PoolRowSnapshot,
    PrivacyAccountSnapshot, PrivacyFindingSnapshot, ProfileSnapshot, PutOutSnapshot,
    QuietDialogSnapshot, RailSnapshot, RegionSnapshot, RemovalSnapshot, RenameSnapshot, Reply,
    ReportSnapshot, Request, RequestsSnapshot, ResetSnapshot, Response, RichSnapshot,
    RoomPreviewSnapshot, RoomsSnapshot, RowSnapshot, RowThreadSnapshot, SENTINEL,
    SelectedNetworkNodeSnapshot, SendAsSnapshot, ServiceStatusSnapshot, SettingRowSnapshot,
    SettingsTargetSnapshot, SeveralChangeSnapshot, SeveralLineSnapshot, SharingAheadRoomSnapshot,
    SharingAheadSnapshot, SharingHistorySnapshot, Snapshot, SpaceEntrySnapshot, Stamp,
    SwitcherSnapshot, TabSnapshot, TaskSnapshot, TextEditSnapshot, ThemeRowSnapshot,
    ThreadEntrySnapshot, UnsentSnapshot, ViewerSnapshot, VimSnapshot,
};
use kyubi_core::action_answer::{DoAnswer, after_edits};
use kyubi_core::dirs::{AutomationPermit, BuildKind, Reveal, RevealPermit, RootSource};
use kyubi_core::network::UrlParts;
use kyubi_ui::snapshot::{
    CompletionSnap, ConfirmSnap, EmojiPickerSnap, IdentitySnap, ModelSnap, NodeSnap,
    PersonRoomSnap, ReportSnap, UnsentSnap, VimSnap, WorkspaceSnap,
};
use kyubi_ui::workspace::{CommandSnap, ReviewSnap, RoomsSnap};
use kyubi_ui::{ActionAnswer, Stage};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};

// Linked for later requests (layout readout through the feature API).
use kyubi_feature_api as _;
use kyubi_matrix as _;

#[cfg(test)]
mod planted_tests;

/// What the core's reveal decision is asked on every request that would
/// show something in clear: the gate's inputs from startup. Each such
/// request asks `kyubi_core::dirs::may_reveal` with them and with the
/// homeservers of the accounts the session holds at that moment, and shows
/// nothing in clear without the `RevealPermit` it answers with (AG-5 to
/// AG-8; testing-and-automation.md, Redaction and the D16 review).
#[derive(Debug)]
pub struct RevealInputs {
    /// Where the data root came from.
    pub root: RootSource,
    /// The harness file's homeserver allowlist, split as the core compares
    /// it.
    pub harness: Vec<UrlParts>,
}

/// The build ID `hello` reports. It carries the release-check sentinel, so the
/// string is reachable from code that always runs when the endpoint exists.
fn build_id() -> String {
    format!("{SENTINEL}+{}", env!("CARGO_PKG_VERSION"))
}

type Job = (Request, oneshot::Sender<Reply>);

/// Starts the endpoint for `window`'s `stage`, with its discovery file
/// under `data_root`.
///
/// # Errors
///
/// When the socket, the token or the discovery file cannot be made.
pub fn start(
    // Taking the core's permit by value is the whole check: only
    // `automation_may_start` can make one (AG-1, AG-2).
    _permit: AutomationPermit,
    data_root: &Path,
    tokio: &tokio::runtime::Handle,
    window: AnyWindowHandle,
    stage: Entity<Stage>,
    reveal: RevealInputs,
    cx: &mut App,
) -> anyhow::Result<()> {
    let dir = data_root.join(DISCOVERY_DIR);
    create_private_dir(&dir)?;
    let mut raw = [0u8; 32];
    getrandom::fill(&mut raw).map_err(|e| anyhow::anyhow!("no randomness for the token: {e}"))?;
    let token = hex(&raw);
    let pid = std::process::id();
    let (endpoint, listener) = {
        let _guard = tokio.enter();
        listen(&dir, pid, &raw)?
    };

    let (jobs_tx, mut jobs_rx) = mpsc::channel::<Job>(16);
    tokio.spawn(accept_loop(listener, token.clone(), jobs_tx, dir.clone()));

    // The GPUI side: one job at a time, on the main thread.
    let screenshots = dir.join("screenshots");
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Some((request, reply)) = jobs_rx.recv().await {
            let response = handle(request, window, &stage, &screenshots, &reveal, cx).await;
            // Where the app stood when it answered, on every reply from
            // the main thread (testing-and-automation.md, Subcommands).
            let at = cx.update(|cx| {
                let stage = stage.read(cx);
                Stamp {
                    revision: stage.revision(cx),
                    frame: stage.frames(cx),
                }
            });
            let _sent = reply.send(Reply {
                at: Some(at),
                response,
            });
        }
    })
    .detach();

    let started_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    let discovery = Discovery {
        pid,
        started_at,
        endpoint,
        token,
        protocol_version: PROTOCOL_VERSION,
        build_id: build_id(),
    };
    let file = dir.join(format!("{pid}.json"));
    let temp = dir.join(format!("{pid}.json.tmp"));
    write_private(&temp, serde_json::to_string(&discovery)?.as_bytes())?;
    std::fs::rename(&temp, &file)?;
    let on_quit = file.clone();
    cx.on_app_quit(move |_| {
        let _removed = std::fs::remove_file(&on_quit);
        async {}
    })
    .detach();
    Ok(())
}

/// Accepts connections for as long as the app runs, each served on a task
/// of its own, so a client that leaves early (one that connects and closes,
/// or a `kyubi-ctl` that times out mid-request and exits) costs only its
/// own connection. A failed accept is retried after a pause, so an error
/// that repeats cannot spin a runtime thread.
async fn accept_loop(
    listener: interprocess::local_socket::tokio::Listener,
    expected: String,
    jobs: mpsc::Sender<Job>,
    owner_dir: PathBuf,
) {
    loop {
        let Ok(stream) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(50)).await;
            continue;
        };
        // A client that runs as another user is dropped before it reads
        // a byte; the token is the second, independent check.
        if !same_user(&stream, &owner_dir) {
            continue;
        }
        let jobs = jobs.clone();
        let expected = expected.clone();
        tokio::spawn(async move { serve(stream, &expected, jobs).await });
    }
}

/// The listening socket and its endpoint string for the discovery file.
fn listen(
    dir: &Path,
    pid: u32,
    raw: &[u8; 32],
) -> anyhow::Result<(String, interprocess::local_socket::tokio::Listener)> {
    let suffix = hex(raw.get(..4).unwrap_or_default());
    if cfg!(windows) {
        let name = format!("kyubi-automation-{pid}-{suffix}");
        let options = ListenerOptions::new().name(name.clone().to_ns_name::<GenericNamespaced>()?);
        let options = owner_only(options)?;
        Ok((format!("ns:{name}"), options.create_tokio()?))
    } else {
        let path = socket_path(dir, pid, &suffix)?;
        let text = path.display().to_string();
        let options = ListenerOptions::new().name(text.clone().to_fs_name::<GenericFilePath>()?);
        Ok((format!("fs:{text}"), options.create_tokio()?))
    }
}

/// Where the Unix socket goes: the 0700 automation directory, unless the
/// path would not fit a socket address. `sun_path` holds 108 bytes on Linux
/// and 104 on macOS, the terminating NUL included, and a fixture root under
/// a long home directory plus a long instance name exceeds that (the Linux
/// a11y tier did, 2026-12-03). The socket then goes in a new 0700 directory
/// of its own under the temporary directory; the discovery file still
/// lives in `dir` and names the socket, so `kyubi-ctl` finds it.
fn socket_path(dir: &Path, pid: u32, suffix: &str) -> anyhow::Result<PathBuf> {
    const MAX: usize = 103;
    let path = dir.join(format!("{pid}-{suffix}.sock"));
    if path.as_os_str().len() <= MAX {
        return Ok(path);
    }
    let short = std::env::temp_dir().join(format!("kyubi-automation-{pid}-{suffix}"));
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt as _;
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(0o700);
        builder
    };
    #[cfg(not(unix))]
    let builder = std::fs::DirBuilder::new();
    builder.create(&short)?;
    let path = short.join("s.sock");
    anyhow::ensure!(
        path.as_os_str().len() <= MAX,
        "the automation socket path does not fit a socket address"
    );
    Ok(path)
}

/// A named pipe whose descriptor admits only its owner, the user kyubi runs
/// as, and which refuses remote clients (interprocess sets
/// `PIPE_REJECT_REMOTE_CLIENTS`).
#[cfg(windows)]
fn owner_only(options: ListenerOptions<'_>) -> anyhow::Result<ListenerOptions<'_>> {
    use interprocess::os::windows::local_socket::ListenerOptionsExt;
    use interprocess::os::windows::security_descriptor::SecurityDescriptor;
    // Protected DACL: generic all for OWNER RIGHTS, nothing for anyone else.
    let sddl = widestring::U16CString::from_str("D:P(A;;GA;;;OW)")?;
    let sd = SecurityDescriptor::deserialize(&sddl)?;
    Ok(options.security_descriptor(sd))
}

#[cfg(not(windows))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "one signature for both platforms: the Windows variant can fail"
)]
fn owner_only(options: ListenerOptions<'_>) -> anyhow::Result<ListenerOptions<'_>> {
    // The socket lives in a 0700 directory, which keeps other users out.
    Ok(options)
}

#[cfg(unix)]
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    // A protected DACL for the current user, SYSTEM and Administrators,
    // which the discovery file inherits; nothing from the directory's parent
    // reaches it (privacy-and-security.md, File permissions; D35).
    std::fs::create_dir_all(dir)?;
    kyubi_platform::set_owner_only(dir)
}

#[cfg(unix)]
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)
}

#[cfg(not(unix))]
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, bytes)
}

/// Whether the client on `stream` runs as the user this app runs as. On
/// Unix the peer's effective UID (`SO_PEERCRED`, or `getpeereid` on macOS,
/// through interprocess's safe `peer_creds`) must equal the owner of the
/// 0700 automation directory this process created, which is the app's own
/// user, read without `unsafe` (Q101).
#[cfg(unix)]
fn same_user(stream: &interprocess::local_socket::tokio::Stream, dir: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let peer = stream.peer_creds().ok().and_then(|creds| creds.euid());
    let own = std::fs::metadata(dir).ok().map(|meta| meta.uid());
    peer.is_some() && peer == own
}

/// On Windows the pipe's descriptor admits only its owner, and interprocess
/// exposes the client's process ID but not its SID, so the descriptor is
/// the user check (Q101).
#[cfg(not(unix))]
fn same_user(_stream: &interprocess::local_socket::tokio::Stream, _dir: &Path) -> bool {
    true
}

/// Lower-case hex of `bytes`.
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
            let _infallible = write!(out, "{b:02x}");
            out
        })
}

/// Compares two tokens in constant time over their length.
fn same_token(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

fn error(code: ErrorCode, message: &str) -> Response {
    Response::Error {
        code,
        message: message.to_owned(),
    }
}

/// One connection: `hello` with the token first, then one request per line.
async fn serve(
    stream: interprocess::local_socket::tokio::Stream,
    expected: &str,
    jobs: mpsc::Sender<Job>,
) {
    // `&Stream` reads and writes, so the two halves share the one stream.
    let mut lines = BufReader::new(&stream).lines();
    let mut write = &stream;
    let mut authorized = false;
    while let Ok(Some(line)) = lines.next_line().await {
        let response = match serde_json::from_str::<Request>(&line) {
            Err(_) if !authorized => {
                // Not a well-formed hello (an HTTP request line, say): close.
                let _ignored = write_line(
                    &mut write,
                    &error(ErrorCode::Unauthorized, "the first message must be hello"),
                )
                .await;
                return;
            }
            Err(_) => error(ErrorCode::BadRequest, "the line is not a valid request"),
            Ok(Request::Hello {
                token,
                protocol_version,
            }) => {
                if !same_token(&token, expected) {
                    let _ignored =
                        write_line(&mut write, &error(ErrorCode::Unauthorized, "wrong token"))
                            .await;
                    return;
                }
                if protocol_version > PROTOCOL_VERSION {
                    let _ignored = write_line(
                        &mut write,
                        &error(
                            ErrorCode::ProtocolMismatch,
                            "the client is newer than the app",
                        ),
                    )
                    .await;
                    return;
                }
                authorized = true;
                Response::Hello {
                    protocol_version: PROTOCOL_VERSION,
                    build_id: build_id(),
                }
            }
            Ok(_) if !authorized => {
                let _ignored = write_line(
                    &mut write,
                    &error(ErrorCode::Unauthorized, "the first message must be hello"),
                )
                .await;
                return;
            }
            Ok(request) => {
                let (tx, rx) = oneshot::channel();
                if jobs.send((request, tx)).await.is_err() {
                    return;
                }
                match rx.await {
                    Ok(reply) => {
                        if write_reply(&mut write, &reply).await.is_err() {
                            return;
                        }
                        continue;
                    }
                    Err(_) => error(ErrorCode::Failed, "the app dropped the request"),
                }
            }
        };
        if write_line(&mut write, &response).await.is_err() {
            return;
        }
    }
}

/// Writes a response the connection answers itself (`hello`, refusals),
/// which carries no stamp.
async fn write_line(
    write: &mut (impl AsyncWriteExt + Unpin),
    response: &Response,
) -> std::io::Result<()> {
    let mut line =
        serde_json::to_string(response).unwrap_or_else(|_| String::from("{\"result\":\"done\"}"));
    line.push('\n');
    write.write_all(line.as_bytes()).await?;
    write.flush().await
}

/// Writes a reply from the main thread, with its stamp.
async fn write_reply(
    write: &mut (impl AsyncWriteExt + Unpin),
    reply: &Reply,
) -> std::io::Result<()> {
    let mut line =
        serde_json::to_string(reply).unwrap_or_else(|_| String::from("{\"result\":\"done\"}"));
    line.push('\n');
    write.write_all(line.as_bytes()).await?;
    write.flush().await
}

/// Answers one request on the main thread. Input it sends copies nothing
/// unless the session may show its text in clear (D156): a copy would put
/// on the clipboard, where the client can read it, what the endpoint does
/// not show.
async fn handle(
    request: Request,
    window: AnyWindowHandle,
    stage: &Entity<Stage>,
    screenshots: &Path,
    reveal: &RevealInputs,
    cx: &mut AsyncApp,
) -> Response {
    let withheld = sends_input(&request) && cx.update(|cx| withhold_copies(reveal, stage, cx));
    let response = answer(request, window, stage, screenshots, reveal, cx).await;
    if withheld {
        cx.update(|cx| end_input(window, cx));
    }
    response
}

/// Whether answering `request` sends input to the window. Every kind is
/// named, so that a new one is decided here before it compiles.
fn sends_input(request: &Request) -> bool {
    match request {
        Request::Do { .. } | Request::Keys { .. } | Request::Type { .. } => true,
        Request::Hello { .. }
        | Request::Actions
        | Request::Snapshot { .. }
        | Request::Logs { .. }
        | Request::Idle
        | Request::Screenshot { .. }
        | Request::Shutdown
        | Request::Session
        | Request::A11yDump { .. }
        | Request::Stall { .. } => false,
    }
}

/// Blocks the calling thread: the function a report of the freeze names.
#[inline(never)]
#[expect(
    clippy::disallowed_methods,
    reason = "blocking the main thread is what was asked for"
)]
fn stall_on_purpose(ms: u32) {
    std::thread::sleep(Duration::from_millis(ms.min(LONGEST_STALL_MS).into()));
}

/// Withholds copies unless the core lets this session show its text in
/// clear; says whether it did.
fn withhold_copies(reveal: &RevealInputs, stage: &Entity<Stage>, cx: &mut App) -> bool {
    let homeservers = stage.read(cx).account_homeservers(cx);
    let clear = permit(reveal, &homeservers, Reveal::SnapshotText);
    let withhold = !text_in_clear(clear.as_ref());
    if withhold {
        kyubi_ui::clipboard::withhold(true, cx);
    }
    withhold
}

/// Whether a file written at `path` lands right in the directory `dir`: the
/// app writes only inside its own root. A `..` would lead out of it (B59),
/// and so would a link that stands at `path` already.
fn stays_in(path: &Path, dir: &Path) -> bool {
    let named = path.strip_prefix(dir).is_ok_and(|rest| {
        let mut parts = rest.components();
        matches!(
            (parts.next(), parts.next()),
            (Some(Component::Normal(_)), None)
        )
    });
    named && !path.is_symlink()
}

/// Ends input whose copies were withheld. Keys that begin a longer binding
/// wait for the rest, without a limit when they have none of their own, and
/// would run after this: they are dropped, as GPUI drops them when the
/// focus moves, which is the only way it offers.
fn end_input(window: AnyWindowHandle, cx: &mut App) {
    let _gone = window.update(cx, |_, window, cx| {
        if window.has_pending_keystrokes() {
            let focused = window.focused(cx);
            window.blur(cx);
            if let Some(handle) = focused {
                window.focus(&handle, cx);
            }
        }
    });
    kyubi_ui::clipboard::withhold(false, cx);
}

/// [`handle`]'s answer, whoever may copy.
async fn answer(
    request: Request,
    window: AnyWindowHandle,
    stage: &Entity<Stage>,
    screenshots: &Path,
    reveal: &RevealInputs,
    cx: &mut AsyncApp,
) -> Response {
    match request {
        Request::Hello { .. } => Response::Done,
        Request::Actions => cx.update(|cx| {
            let docs = cx.action_documentation().clone();
            let names: Vec<&'static str> = cx.all_action_names().to_vec();
            let mut generator = schemars::generate::SchemaSettings::draft2020_12().into_generator();
            let schemas: Vec<Option<serde_json::Value>> = names
                .iter()
                .map(|name| {
                    cx.action_schema_by_name(name, &mut generator)
                        .flatten()
                        .and_then(|schema| serde_json::to_value(schema).ok())
                })
                .collect();
            // What the focused element's path handles and which binding
            // reaches each action, read from a frame drawn now, as `do`
            // dispatches on one.
            let os = cx.platform_info().os;
            let reach = window.update(cx, |_, window, cx| {
                window.draw(cx).clear(cx);
                let available: std::collections::HashSet<&'static str> = window
                    .available_actions(cx)
                    .iter()
                    .map(|a| a.name())
                    .collect();
                // The focused element's own context stack: the frame-wide
                // lookup reads the context stack left at the end of the
                // frame, which matched no context-bound binding (seen
                // 2026-12-06: `tab_group::Close` had none).
                let focused = window.focused(cx);
                let bindings: Vec<Option<String>> = names
                    .iter()
                    .map(|name| {
                        let action = cx.build_action(name, None).ok()?;
                        let binding = match &focused {
                            Some(handle) => {
                                window.highest_precedence_binding_for_action_in(&*action, handle)
                            }
                            None => window.highest_precedence_binding_for_action(&*action),
                        }?;
                        let strokes: Vec<String> =
                            binding.keystrokes().iter().map(|k| k.unparse(os)).collect();
                        Some(strokes.join(" "))
                    })
                    .collect();
                (available, bindings)
            });
            let Ok((available, bindings)) = reach else {
                return error(ErrorCode::Failed, "the window is gone");
            };
            let mut actions: Vec<ActionInfo> = names
                .iter()
                .zip(schemas)
                .zip(bindings)
                .map(|((name, schema), binding)| ActionInfo {
                    name: (*name).to_owned(),
                    doc: docs
                        .get(name)
                        .and_then(|d| d.lines().next())
                        .map(str::to_owned),
                    schema,
                    binding,
                    available: available.contains(name),
                })
                .collect();
            actions.sort_by(|a, b| a.name.cmp(&b.name));
            Response::Actions { actions }
        }),
        Request::Do {
            action,
            args,
            panel,
        } => {
            let args = if args.is_null() { None } else { Some(args) };
            let dispatched = cx.update(|cx| {
                let action = cx
                    .build_action(&action, args)
                    .map_err(|e| error(ErrorCode::UnknownAction, &e.to_string()))?;
                let revision = stage.read(cx).revision(cx);
                let workspace = stage.read(cx).workspace().clone();
                let handle = match panel {
                    None => None,
                    Some(id) => {
                        Some(workspace.read(cx).panel_focus_handle(id).ok_or_else(|| {
                            error(ErrorCode::NotAvailable, "no panel with that ID is drawn")
                        })?)
                    }
                };
                // GPUI routes an action along the focus path of the last
                // frame drawn. A background window may not have drawn since
                // the previous edit moved focus, and the action would then
                // miss the focused group, so draw first, as GPUI's own key
                // dispatch does when the window is dirty.
                window
                    .update(cx, |_, window, cx| {
                        window.draw(cx).clear(cx);
                        // What the status line holds is an earlier
                        // action's, or the window's own (AG-9).
                        stage.update(cx, |stage, cx| stage.before_action(cx));
                        match handle {
                            None => {
                                if !window.is_action_available(&*action, cx) {
                                    return Err(error(
                                        ErrorCode::NotAvailable,
                                        "neither the focused element's dispatch path nor the app handles the action",
                                    ));
                                }
                                window.dispatch_action(action, cx);
                                Ok(())
                            }
                            // Along that panel's path, as if it were
                            // focused: `is_action_available` checks only the
                            // focused element's path. An action with an
                            // app-wide handler is available on every path
                            // and reaches that handler (gpui 0.3.0,
                            // `Window::is_action_available_in`).
                            Some(handle) => {
                                if !handle.is_rendered(window) {
                                    return Err(error(
                                        ErrorCode::NotAvailable,
                                        "the panel is not drawn",
                                    ));
                                }
                                if !window.is_action_available_in(&*action, &handle, cx) {
                                    return Err(error(
                                        ErrorCode::NotAvailable,
                                        "neither the panel's dispatch path nor the app handles the action",
                                    ));
                                }
                                handle.dispatch_action(&*action, window, cx);
                                Ok(())
                            }
                        }
                    })
                    .map_err(|e| error(ErrorCode::Failed, &format!("the window is gone: {e}")))??;
                Ok::<u64, Response>(revision)
            });
            match dispatched {
                Err(response) => response,
                Ok(before) => {
                    // The action ran as that update ended. Read before any
                    // task runs, so an earlier action's late result is not
                    // taken for this one's. The core drops the answer of an
                    // action that moved the edit revision (AG-11; Q331).
                    let (answer, text) = cx.update(|cx| {
                        let stage = stage.read(cx);
                        let ActionAnswer { answer, text } =
                            stage.workspace().read(cx).action_answer();
                        let homeservers = stage.account_homeservers(cx);
                        let clear = permit(reveal, &homeservers, Reveal::StatusText);
                        (
                            after_edits(answer, before, stage.revision(cx)),
                            answer_text(text, clear.as_ref()),
                        )
                    });
                    settle(window, cx).await;
                    match answer {
                        DoAnswer::Refused => error(ErrorCode::Refused, &text),
                        DoAnswer::Failed => error(ErrorCode::Failed, &text),
                        DoAnswer::Dispatched => {
                            let after = cx.update(|cx| stage.read(cx).revision(cx));
                            Response::Dispatched {
                                revision_changed: after != before,
                            }
                        }
                    }
                }
            }
        }
        Request::Keys { keys } => {
            let sent = cx.update(|cx| {
                let os = cx.platform_info().os;
                window.update(cx, |_, window, cx| {
                    for stroke in keys.split_whitespace() {
                        let keystroke = Keystroke::parse_with_os(stroke, os)
                            .map_err(|e| error(ErrorCode::BadRequest, &e.to_string()))?;
                        window.dispatch_keystroke(keystroke, cx);
                    }
                    Ok::<(), Response>(())
                })
            });
            match sent {
                Ok(Ok(())) => {
                    let before = cx.update(|cx| stage.read(cx).revision(cx));
                    settle(window, cx).await;
                    let after = cx.update(|cx| stage.read(cx).revision(cx));
                    Response::Dispatched {
                        revision_changed: after != before,
                    }
                }
                Ok(Err(response)) => response,
                Err(_) => error(ErrorCode::Failed, "the window is gone"),
            }
        }
        Request::Snapshot { unredacted } => cx.update(|cx| {
            let clear = if unredacted {
                let asked = permit(
                    reveal,
                    &stage.read(cx).account_homeservers(cx),
                    Reveal::SnapshotText,
                );
                if asked.is_none() {
                    return error(
                        ErrorCode::NotFixtureSession,
                        "text is revealed only in a fixture automation session",
                    );
                }
                asked
            } else {
                None
            };
            let stage = stage.read(cx);
            let mut snapshot = convert(&stage.workspace().read(cx).snapshot(cx), clear.as_ref());
            add_profiles(&mut snapshot, stage, clear.as_ref(), cx);
            Response::Snapshot(Box::new(snapshot))
        }),
        Request::Type { text } => {
            let before = cx.update(|cx| stage.read(cx).busy_and_data_revision(cx).1);
            let sent = cx.update(|cx| {
                window.update(cx, |_, window, cx| {
                    window.draw(cx).clear(cx);
                    for c in text.chars() {
                        window.dispatch_keystroke(keystroke_for(c), cx);
                    }
                })
            });
            if sent.is_err() {
                return error(ErrorCode::Failed, "the window is gone");
            }
            settle(window, cx).await;
            let after = cx.update(|cx| stage.read(cx).busy_and_data_revision(cx).1);
            Response::Dispatched {
                revision_changed: after != before,
            }
        }
        Request::Logs { since, show } => cx.update(|cx| {
            let clear = if show.is_empty() {
                None
            } else {
                let asked = permit(
                    reveal,
                    &stage.read(cx).account_homeservers(cx),
                    Reveal::LogField,
                );
                if asked.is_none() {
                    return error(
                        ErrorCode::NotFixtureSession,
                        "values are shown only in a fixture automation session",
                    );
                }
                asked
            };
            let Some(ring) = cx.try_global::<kyubi_ui::logs::LogRingGlobal>() else {
                return Response::Logs {
                    records: Vec::new(),
                };
            };
            let records = ring
                .0
                .since(since)
                .iter()
                .map(|r| LogOutline {
                    seq: r.seq,
                    time_ms: r.time_ms,
                    level: r.level.to_owned(),
                    target: r.target.clone(),
                    name: r.name.clone(),
                    spans: outline_fields(&r.spans, &show, clear.as_ref()),
                    fields: outline_fields(&r.fields, &show, clear.as_ref()),
                })
                .collect();
            Response::Logs { records }
        }),
        Request::Idle => cx.update(|cx| {
            // Observed after a frame, so a settled answer means the frame
            // after the last change has been drawn (Waiting for idle).
            let _gone = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
            let stage = stage.read(cx);
            let (busy, data_revision) = stage.busy_and_data_revision(cx);
            Response::Idle {
                busy,
                revision: stage.revision(cx),
                data_revision,
            }
        }),
        Request::Screenshot { path } => {
            // Pixels cannot be redacted: fixture automation sessions only.
            let pixels = cx.update(|cx| {
                permit(
                    reveal,
                    &stage.read(cx).account_homeservers(cx),
                    Reveal::Pixels,
                )
            });
            let Some(pixels) = pixels.filter(|permit| permit.reveals(Reveal::Pixels)) else {
                return error(
                    ErrorCode::NotFixtureSession,
                    "screenshots are taken only in a fixture automation session",
                );
            };
            let path = PathBuf::from(path);
            if !stays_in(&path, screenshots) {
                return error(
                    ErrorCode::BadRequest,
                    "screenshots are written only as files of the root's screenshot directory",
                );
            }
            if let Err(e) = std::fs::create_dir_all(screenshots) {
                return error(
                    ErrorCode::Failed,
                    &format!("could not create the screenshot directory: {e}"),
                );
            }
            // `render_to_image` rasterizes the last frame drawn. A window in
            // the background may not have drawn since the last edit, so draw
            // one now; otherwise the PNG can lag the snapshot by an edit.
            let image = cx.update(|cx| rasterize(pixels, window, cx));
            match image {
                Ok(Ok(image)) => {
                    let mut png = std::io::Cursor::new(Vec::new());
                    let written = image
                        .write_to(&mut png, image::ImageFormat::Png)
                        .map_err(|e| e.to_string())
                        .and_then(|()| {
                            std::fs::write(&path, png.get_ref()).map_err(|e| e.to_string())
                        });
                    match written {
                        Ok(()) => Response::Done,
                        Err(e) => {
                            error(ErrorCode::Failed, &format!("could not write the PNG: {e}"))
                        }
                    }
                }
                Ok(Err(e)) => error(ErrorCode::Failed, &format!("render_to_image failed: {e}")),
                Err(_) => error(ErrorCode::Failed, "the window is gone"),
            }
        }
        Request::Shutdown => {
            cx.update(|cx| cx.quit());
            Response::Done
        }
        Request::Stall { ms } => {
            stall_on_purpose(ms);
            Response::Done
        }
        Request::Session => cx.update(|cx| {
            // `kyubi-ctl` asks this before each read of the OS tree, which
            // GPUI updates only when it draws, and a minimized window does
            // not draw by itself (Q88): draw one frame so the tree is
            // current.
            let _gone = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
            // `kyubi-ctl` reads the OS tree itself, so the permit cannot
            // reach the reader: the answer crosses the socket as a flag.
            Response::Session {
                fixture: permit(
                    reveal,
                    &stage.read(cx).account_homeservers(cx),
                    Reveal::OsTree,
                )
                .is_some_and(|permit| permit.reveals(Reveal::OsTree)),
            }
        }),
        Request::A11yDump { unredacted } => cx.update(|cx| {
            let clear = if unredacted {
                let asked = permit(
                    reveal,
                    &stage.read(cx).account_homeservers(cx),
                    Reveal::SnapshotText,
                );
                if asked.is_none() {
                    return error(
                        ErrorCode::NotFixtureSession,
                        "text is revealed only in a fixture automation session",
                    );
                }
                asked
            } else {
                None
            };
            let unredacted = text_in_clear(clear.as_ref());
            // The dump is of the last frame GPUI built a tree for, so draw
            // one now: a background window may not have drawn since the
            // last edit.
            let dumped = window.update(cx, |_, window, cx| {
                window.draw(cx).clear(cx);
                window.debug_a11y_tree_json()
            });
            match dumped {
                Err(_) => error(ErrorCode::Failed, "the window is gone"),
                Ok(None) => error(
                    ErrorCode::A11yInactive,
                    "no assistive-technology client has activated the accessibility tree",
                ),
                Ok(Some(text)) => match serde_json::from_str::<serde_json::Value>(&text) {
                    Ok(mut tree) => {
                        if !unredacted {
                            redact_a11y(&mut tree);
                        }
                        Response::A11yTree { tree, unredacted }
                    }
                    Err(e) => error(
                        ErrorCode::Failed,
                        &format!("GPUI's accessibility dump is not JSON: {e}"),
                    ),
                },
            }
        }),
    }
}

/// The text fields of GPUI's accessibility dump: what a node says to a
/// screen reader, which carries room names, labels and message text.
const A11Y_TEXT_FIELDS: [&str; 6] = [
    "label",
    "description",
    "value",
    "placeholder",
    "tooltip",
    "role_description",
];

/// Redacts the dump's text to length markers: every node's text fields
/// and the window title. Element IDs, view type names and source locations
/// stay, because kyubi's element IDs hold no Matrix identifier
/// (ui-and-keyboard.md, Accessibility).
fn redact_a11y(tree: &mut serde_json::Value) {
    if let Some(title) = tree.pointer_mut("/frame/window_title")
        && let Some(text) = title.as_str()
    {
        *title = serde_json::Value::String(shown(text, None));
    }
    let Some(nodes) = tree
        .get_mut("nodes")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return;
    };
    for node in nodes.values_mut() {
        let Some(aria) = node
            .get_mut("aria")
            .and_then(serde_json::Value::as_object_mut)
        else {
            continue;
        };
        for field in A11Y_TEXT_FIELDS {
            if let Some(value) = aria.get_mut(field)
                && let Some(text) = value.as_str()
            {
                *value = serde_json::Value::String(shown(text, None));
            }
        }
    }
}

/// Lets the effects of a dispatched input run, then draws a frame before
/// answering. Waiting for idle is `kyubi-ctl`'s: it polls `idle`, whose
/// answer also comes after a frame (testing-and-automation.md, Waiting for
/// idle).
async fn settle(window: AnyWindowHandle, cx: &mut AsyncApp) {
    // One turn of the executor, so tasks the input started get to run.
    cx.background_executor()
        .timer(Duration::from_millis(1))
        .await;
    cx.update(|cx| {
        let _gone = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
    });
}

/// A record's fields as the outline gives them: names and JSON types, and
/// the stored (already redacted) value only of a field named in `show`,
/// and only under the core's permit to show a log field (AG-8).
fn outline_fields(
    fields: &[(String, kyubi_ui::logs::FieldValue)],
    show: &[String],
    clear: Option<&RevealPermit>,
) -> Vec<FieldOutline> {
    use kyubi_ui::logs::FieldValue;
    let show: &[String] = if clear.is_some_and(|permit| permit.reveals(Reveal::LogField)) {
        show
    } else {
        &[]
    };
    fields
        .iter()
        .map(|(name, value)| FieldOutline {
            name: name.clone(),
            kind: value.json_type().to_owned(),
            value: show.iter().any(|s| s == name).then(|| match value {
                FieldValue::Str(s) => s.redacted().to_owned(),
                FieldValue::Int(n) => n.to_string(),
                FieldValue::Uint(n) => n.to_string(),
                FieldValue::Float(n) => n.to_string(),
                FieldValue::Bool(b) => b.to_string(),
            }),
        })
        .collect()
}

/// Asks the core whether this session may show `what` in clear, with the
/// homeservers of the accounts it holds now. Only a fixture automation
/// session is answered with a permit (`kyubi_core::dirs::may_reveal`, AG-5
/// to AG-8), and nothing here shows anything in clear without one. The
/// build is a development build: this crate does not compile into another.
fn permit(reveal: &RevealInputs, homeservers: &[String], what: Reveal) -> Option<RevealPermit> {
    // A homeserver that is no URL with a host is on no allowlist (AG-1).
    let held: Vec<Option<UrlParts>> = homeservers
        .iter()
        .map(|url| kyubi_matrix::account::url_parts(url, "homeserver").ok())
        .collect();
    kyubi_core::dirs::may_reveal(
        BuildKind::Development,
        reveal.root,
        Some(&reveal.harness),
        &held,
        what,
    )
    .ok()
}

/// What the reply to a `do` says of an action that was refused or did not
/// succeed: the status line's text, which can name an account or a file,
/// only under the core's permit for it, and otherwise a fixed sentence
/// (AG-8).
fn answer_text(text: String, clear: Option<&RevealPermit>) -> String {
    if clear.is_some_and(|permit| permit.reveals(Reveal::StatusText)) {
        text
    } else {
        STATUS_WITHHELD.to_owned()
    }
}

/// What stands in a reply for the status line's text outside a fixture
/// session.
const STATUS_WITHHELD: &str =
    "the status line says why; its text is shown only in a fixture automation session";

/// Whether `clear` is the core's permit to show a snapshot's text.
fn text_in_clear(clear: Option<&RevealPermit>) -> bool {
    clear.is_some_and(|permit| permit.reveals(Reveal::SnapshotText))
}

/// The window's pixels, which no redaction reaches: taken only with the
/// core's permit for them, which this consumes. `render_to_image`
/// rasterizes the last frame drawn, so a frame is drawn first.
#[expect(
    clippy::needless_pass_by_value,
    reason = "taking the permit by value is the design: one permit, one image (docs/verification.md, component 19)"
)]
fn rasterize(
    pixels: RevealPermit,
    window: AnyWindowHandle,
    cx: &mut App,
) -> anyhow::Result<anyhow::Result<image::RgbaImage>> {
    if !pixels.reveals(Reveal::Pixels) {
        return Ok(Err(anyhow::anyhow!(
            "the permit is not for the window's pixels"
        )));
    }
    window.update(cx, |_, window, cx| {
        window.draw(cx).clear(cx);
        window.render_to_image()
    })
}

/// One keystroke that types `c`: its key and its character, so the focused
/// input inserts it unless a binding in its context consumes it.
fn keystroke_for(c: char) -> Keystroke {
    let key = match c {
        ' ' => "space".to_owned(),
        '\n' => "enter".to_owned(),
        '\t' => "tab".to_owned(),
        other => other.to_lowercase().collect(),
    };
    Keystroke {
        modifiers: gpui::Modifiers {
            shift: c.is_uppercase(),
            ..gpui::Modifiers::default()
        },
        key,
        key_char: (!c.is_control()).then(|| c.to_string()),
    }
}

/// The question about a long message, which quotes nothing of it.
fn long_message_snapshot(asked: &kyubi_ui::snapshot::LongMessageSnap) -> LongMessageSnapshot {
    LongMessageSnapshot {
        text: asked.text.clone(),
        note: asked.note.map(str::to_owned),
        message: asked.message,
        remember_in: asked.remember_in.map(str::to_owned),
        remember: asked.remember,
    }
}

/// A link's question as the protocol carries it.
fn link_ask(
    asked: &kyubi_ui::snapshot::LinkAskSnap,
    clear: Option<&RevealPermit>,
) -> LinkAskSnapshot {
    LinkAskSnapshot {
        ask: asked.ask.to_owned(),
        text: shown(&asked.text, clear),
        browser: asked.browser.as_ref().map(|panel| LinkBrowserSnapshot {
            leaves: panel.leaves.to_owned(),
            doubtful: panel.doubtful,
            offers: panel.offers.iter().map(|one| one.name.clone()).collect(),
            marked: panel
                .offers
                .iter()
                .position(|one| one.marked)
                .map(|at| at + 1),
            remember: panel.remember,
            scope: panel.scope.to_owned(),
            copied: panel.copied,
        }),
    }
}

/// A row's rich-text state as the protocol carries it.
fn rich(r: &kyubi_ui::snapshot::RichSnap) -> RichSnapshot {
    RichSnapshot {
        shortened: r.shortened,
        spoilers: r.spoilers.map(str::to_owned),
        details: r.details.iter().map(|d| (*d).to_owned()).collect(),
        drawings: r.drawings.iter().map(|d| (*d).to_owned()).collect(),
        image: r.image.map(str::to_owned),
        motion: r.motion.map(str::to_owned),
        file: r.file.map(str::to_owned),
        text: r.text.map(str::to_owned),
        metadata: r.metadata.as_ref().map(|m| MetadataSnapshot {
            state: m.state.to_owned(),
            open: m.open,
            warned: m.warned,
            marked: m.marked,
            asks_chat: m.asks_chat,
            kinds: m.kinds.iter().map(|k| (*k).to_owned()).collect(),
        }),
        quote: r.quote.map(str::to_owned),
    }
}

/// The open emoji picker.
/// The names of a pack and of its pictures are somebody's text, as `clear`
/// allows.
fn emoji_snapshot(picker: &EmojiPickerSnap, clear: Option<&RevealPermit>) -> EmojiPickerSnapshot {
    let named = |name: &String| {
        if picker.picture {
            shown(name, clear)
        } else {
            name.clone()
        }
    };
    EmojiPickerSnapshot {
        of: picker.of.to_owned(),
        shows: picker.shows.to_owned(),
        query_chars: picker.query_chars,
        listed: picker.listed,
        category: picker.category.as_ref().map(named),
        selected: picker.selected.as_ref().map(named),
    }
}

/// The composer's open completion menu, its names as `clear` allows.
fn completion_snapshot(menu: &CompletionSnap, clear: Option<&RevealPermit>) -> CompletionSnapshot {
    CompletionSnapshot {
        kind: menu.kind.to_owned(),
        entries: menu.entries.iter().map(|e| shown(e, clear)).collect(),
        selected: menu.selected,
    }
}

/// The mode of a composer, for the wire.
fn vim_snapshot(vim: &VimSnap) -> VimSnapshot {
    VimSnapshot {
        mode: vim.mode.to_owned(),
        pending: vim.pending.clone(),
    }
}

/// The slash command a composer holds. What is wrong with it can repeat a
/// word of the draft: a name no command has, or a flag's. How a bot's command
/// is written is a stranger's text.
fn command_snapshot(command: &CommandSnap, clear: Option<&RevealPermit>) -> CommandSnapshot {
    let written = |text: &str| {
        if command.bot.is_some() {
            shown(text, clear)
        } else {
            text.to_owned()
        }
    };
    CommandSnapshot {
        usage: written(&command.usage),
        here: command.here.as_deref().map(written),
        problem: command.problem.as_deref().map(|p| shown(p, clear)),
    }
}

/// A panel's report dialog.
fn report_snapshot(report: &ReportSnap) -> ReportSnapshot {
    ReportSnapshot {
        subject: report.subject.to_owned(),
        row: report.row.map(|k| format!("msg:{k}")),
        reason_chars: report.reason_chars,
    }
}

/// The question before a panel acts on a row that another account's keys
/// decrypted.
fn confirm_snapshot(confirm: &ConfirmSnap, clear: Option<&RevealPermit>) -> ConfirmSnapshot {
    ConfirmSnapshot {
        action: confirm.action.to_owned(),
        row: format!("msg:{}", confirm.row),
        by: confirm.by.map(|n| format!("acct:{n}")),
        text: shown(&confirm.text, clear),
    }
}

/// A panel's attachment review dialog.
fn review_snapshot(review: &ReviewSnap) -> AttachmentReviewSnapshot {
    AttachmentReviewSnapshot {
        stage: review.stage.to_owned(),
        done: review.done.map(str::to_owned),
        findings: review.findings.iter().map(|k| (*k).to_owned()).collect(),
        parse_ok: review.parse_ok,
        confirmed: review.confirmed,
        naming: review.naming.to_owned(),
        original_quality: review.original_quality,
        sending: review.sending,
        name: review.name.clone(),
        mime_type: review.mime_type.map(str::to_owned),
        len: review.len.and_then(|n| u64::try_from(n).ok()),
        width: review.dimensions.map(|(width, _)| width),
        height: review.dimensions.map(|(_, height)| height),
        animated: review.animated,
        pictured: review.pictured,
        caption_chars: review.caption_chars,
        replies: review.replies,
    }
}

/// The question before rooms are joined or left by a command.
fn rooms_snapshot(question: &RoomsSnap) -> RoomsSnapshot {
    RoomsSnapshot {
        act: question.act.to_owned(),
        stage: question.stage.to_owned(),
        dry_run: question.dry_run,
        rooms: question.rooms.iter().map(|r| (*r).to_owned()).collect(),
        left_out: question.left_out.clone(),
        selected: question.selected,
        reason_chars: question.reason_chars,
    }
}

/// What holds back the sends of a panel's room, for the wire.
fn unsent_snapshot(unsent: &UnsentSnap) -> UnsentSnapshot {
    UnsentSnapshot {
        what: unsent.what.to_owned(),
        failure: unsent.failure.to_owned(),
        retried: unsent.retried,
    }
}

/// What a panel's room says of changed identities, for the wire.
fn identity_snapshot(identity: &IdentitySnap, clear: Option<&RevealPermit>) -> IdentitySnapshot {
    IdentitySnapshot {
        change: identity.change.to_owned(),
        people: identity.people,
        holds: identity.holds,
        blockable: identity.blockable,
        asks: identity.asks.as_deref().map(|asks| shown(asks, clear)),
    }
}

/// Display text as the snapshot shows it: in clear only under the core's
/// permit to show a snapshot's text, otherwise a length marker.
fn shown(text: &str, clear: Option<&RevealPermit>) -> String {
    if text_in_clear(clear) {
        text.to_owned()
    } else {
        format!("(redacted, {} chars)", text.chars().count())
    }
}

/// Adds what the stage knows to the shown workspace's snapshot: the
/// profiles there are and the switcher. The revisions and what is in flight
/// are the stage's, as `idle` and every reply count them.
fn add_profiles(snapshot: &mut Snapshot, stage: &Stage, clear: Option<&RevealPermit>, cx: &App) {
    let (busy, data_revision) = stage.busy_and_data_revision(cx);
    snapshot.revision = stage.revision(cx);
    snapshot.data_revision = data_revision;
    snapshot.busy = busy;
    snapshot.profiles = stage
        .rows(cx)
        .iter()
        .map(|row| ProfileSnapshot {
            reference: row.number,
            label: shown(&row.title, clear),
            state: row.state.name().to_owned(),
            accounts: row.accounts,
            mentions: row.mentions,
            shares_address: row.shares_address_with.is_some(),
        })
        .collect();
    snapshot.switcher = stage
        .switcher(cx)
        .map(|(asking, selected)| SwitcherSnapshot {
            asking: asking.to_owned(),
            selected,
        });
    snapshot.link_question =
        stage
            .link_question(cx)
            .map(|(about, answers, chosen)| LinkQuestionSnapshot {
                about: about.to_owned(),
                answers,
                chosen,
            });
}

fn convert(snap: &WorkspaceSnap, clear: Option<&RevealPermit>) -> Snapshot {
    Snapshot {
        appearance: snap.appearance.to_owned(),
        regions: snap
            .regions
            .iter()
            .map(|r| RegionSnapshot {
                region: r.region.to_owned(),
                visibility: r.visibility.to_owned(),
                size: r.size,
                tree: r.tree.as_ref().map(|n| convert_node(n, clear)),
            })
            .collect(),
        focus_group: snap.focus_group.clone(),
        focus_panel: snap.focus_panel,
        zoomed: snap.zoomed.clone(),
        revision: snap.revision,
        data_revision: snap.data_revision,
        busy: snap.busy,
        unredacted: text_in_clear(clear),
        accounts: snap
            .accounts
            .iter()
            .map(|a| AccountSnapshot {
                reference: format!("acct:{}", a.index),
                id: a.id.clone(),
                label: shown(&a.label, clear),
                state: a.state.to_owned(),
                rooms: a.rooms,
                recovery: a.recovery.map(str::to_owned),
                marks: a.marks.iter().map(|m| (*m).to_owned()).collect(),
            })
            .collect(),
        hints: snap
            .hints
            .iter()
            .map(|h| HintSnapshot {
                label: h.label.clone(),
                target: h.target.clone(),
            })
            .collect(),
        announcement: snap.announcement.as_deref().map(|a| shown(a, clear)),
        notifications: NotificationsSnapshot {
            delivery: snap.notifications.delivery.to_owned(),
            posted: snap.notifications.posted,
            withheld: snap.notifications.withheld,
            do_not_disturb: snap.notifications.do_not_disturb,
            badge: snap.notifications.icon.total,
            icon_badge: snap.notifications.icon.badge.to_owned(),
            icon_flashing: snap.notifications.icon.flashing,
            icon_flashes: snap.notifications.icon.flashes,
            latest_title: snap
                .notifications
                .latest
                .as_ref()
                .map(|(title, _)| shown(title, clear)),
            latest_body: snap
                .notifications
                .latest
                .as_ref()
                .map(|(_, body)| shown(body, clear)),
            muted_accounts: snap.notifications.quiet.accounts,
            muted_rooms: snap.notifications.quiet.rooms,
            dialog: snap
                .notifications
                .quiet
                .dialog
                .as_ref()
                .map(|d| QuietDialogSnapshot {
                    title: shown(&d.title, clear),
                    text: d.text.clone(),
                    choices: d.choices.iter().map(|&id| id.to_owned()).collect(),
                    current: d.current.map(str::to_owned),
                    ticked: d.ticked.iter().map(|&id| id.to_owned()).collect(),
                    selected: d.selected,
                }),
        },
        profiles: Vec::new(),
        switcher: None,
        link_question: None,
        viewer: snap.viewer.as_ref().map(|v| ViewerSnapshot {
            panel: v.panel,
            row: v.row.map(|row| format!("msg:{row}")),
            image: v.image.to_owned(),
            motion: v.motion.to_owned(),
            text: v.text.map(str::to_owned),
            line: v.line,
            position_ms: v.time.map(|(at, _)| at),
            length_ms: v.time.and_then(|(_, length)| length),
            volume: v.volume.map(|(level, _)| level),
            muted: v.volume.map(|(_, muted)| muted),
            scale: v.scale,
            nth: v.nth,
            count: v.count,
        }),
        knock: snap.knock.as_ref().map(|q| KnockSnapshot {
            panel: q.panel,
            named: q.named,
            sending: q.sending,
            reason_chars: q.reason_chars,
        }),
        sharing_history: snap.sharing.as_ref().map(|q| SharingHistorySnapshot {
            panel: q.panel,
            room: format!("room:{}", q.room),
            user: format!("user:{}", q.user),
            sending: q.sending,
            not_signed: q.not_signed,
            blocked: q.blocked,
            same_name: q.same_name.to_owned(),
            known_as: q.known_as.to_owned(),
        }),
        requests: snap
            .requests
            .iter()
            .map(|list| RequestsSnapshot {
                account: format!("acct:{}", list.account),
                room: format!("room:{}", list.room),
                people: list.people.iter().map(|k| format!("user:{k}")).collect(),
                total: list.total,
            })
            .collect(),
        acting: snap.acting.as_ref().map(|q| ActingSnapshot {
            panel: q.panel,
            act: q.act.to_owned(),
            level: q.level,
            stage: q.stage.to_owned(),
            people: q
                .listed
                .iter()
                .map(|(room, user, answer)| ActedOnSnapshot {
                    room: format!("room:{room}"),
                    user: format!("user:{user}"),
                    answer: answer.map(str::to_owned),
                })
                .collect(),
            going: q.going,
            dry_run: q.dry_run,
            space_rooms: q.space_rooms,
            delete_past: q.delete_past.clone(),
            offers_delete: q.offers_delete,
            reason_chars: q.reason_chars,
            ahead: q.ahead.as_ref().map(convert_ahead),
        }),
        deleting: snap.deleting.as_ref().map(convert_deleting),
        broadcast: snap.broadcast.as_ref().map(convert_broadcast),
    }
}

/// What goes along with an invitation to a space.
fn convert_ahead(ahead: &kyubi_ui::workspace::AheadSnap) -> SharingAheadSnapshot {
    SharingAheadSnapshot {
        rooms: ahead
            .rooms
            .iter()
            .map(|&(room, ticked)| SharingAheadRoomSnapshot {
                room: format!("room:{room}"),
                ticked,
            })
            .collect(),
        listed: ahead.listed,
        selected: ahead.selected,
        after: ahead.after.to_owned(),
        left_out: ahead.left_out,
        without_identity: ahead.without_identity,
    }
}

/// The question before several messages are deleted.
fn convert_deleting(q: &kyubi_ui::workspace::DeletingSnap) -> DeletingSnapshot {
    DeletingSnapshot {
        panel: q.panel,
        stage: q.stage.to_owned(),
        read: q.read,
        messages: q.messages,
        edits: q.edits,
        going: q.going,
        people: q
            .people
            .iter()
            .map(|person| DeletedSnapshot {
                room: format!("room:{}", person.room),
                user: format!("user:{}", person.user),
                listed: person.listed,
                refused: person.refused,
                done: person.done,
                failed: person.failed,
            })
            .collect(),
        missed_rooms: q.missed_rooms,
        dry_run: q.dry_run,
        reason_chars: q.reason_chars,
    }
}

/// The window's messages to several rooms, which name nothing to redact.
fn convert_broadcast(snap: &kyubi_ui::workspace::BroadcastSnap) -> BroadcastSnapshot {
    BroadcastSnapshot {
        flow: snap.flow.as_ref().map(|flow| BroadcastFlowSnapshot {
            stage: flow.stage.to_owned(),
            picker: flow.picker,
            file: flow.file,
            rows: flow
                .rows
                .iter()
                .map(|row| BroadcastRowSnapshot {
                    kind: row.kind.to_owned(),
                    depth: row.depth,
                    checked: row.checked.to_owned(),
                    barred: row.barred.map(str::to_owned),
                    folded: row.folded,
                })
                .collect(),
            selected: flow.selected,
            accounts: flow
                .accounts
                .iter()
                .map(|(account, rooms)| BroadcastShareSnapshot {
                    account: format!("acct:{account}"),
                    rooms: *rooms,
                })
                .collect(),
            left_out: flow.left_out,
            passed_over: flow.passed_over,
            left_first: flow.left_first,
        }),
        run: snap.run.map(|run| BroadcastRunSnapshot {
            sent: run.sent,
            failed: run.failed,
            sending: run.sending,
            waiting: run.waiting,
        }),
        unsent: snap.unsent,
    }
}

fn common_snapshot(common: &kyubi_ui::workspace::CommonSnap) -> InCommonSnapshot {
    InCommonSnapshot {
        all: common.all,
        listed: common
            .listed
            .iter()
            .map(|(room, accounts)| CommonRoomSnapshot {
                reference: format!("shared:{room}"),
                accounts: accounts.iter().map(|n| format!("acct:{n}")).collect(),
            })
            .collect(),
    }
}

/// What a panel says of a room its account was put out of, for the wire.
fn put_out_snapshot(out: &kyubi_ui::workspace::PutOutSnap) -> PutOutSnapshot {
    PutOutSnapshot {
        how: out.how.to_owned(),
        lifted: out.lifted,
        by: out.by,
        reason_chars: out.reason_chars,
        rejoins: out.rejoins,
        rejoining: out.rejoining,
    }
}

fn leaving_snapshot(question: &kyubi_ui::workspace::LeavingSnap) -> LeavingSnapshot {
    LeavingSnapshot {
        room: format!("room:{}", question.room),
        ask: question.ask.to_owned(),
        state: question.state.to_owned(),
        warnings: question.warnings.iter().map(|w| (*w).to_owned()).collect(),
        reason_chars: question.reason_chars,
    }
}

fn convert_model(model: &ModelSnap, clear: Option<&RevealPermit>) -> PanelModel {
    match model {
        ModelSnap::Navigator {
            account,
            rail,
            tabs,
            filter,
            sort,
            sort_own,
            rows,
            create,
            leaving,
            rooms,
            entries,
            report,
        } => PanelModel::Navigator {
            rooms: rooms.as_ref().map(rooms_snapshot),
            leaving: leaving.as_ref().map(leaving_snapshot),
            create: create.as_ref().map(|c| CreateJoinSnapshot {
                page: c.page.to_owned(),
                chars: c.chars,
                encrypted: c.encrypted,
                encrypted_state: c.encrypted_state,
                submit: c.submit.to_owned(),
                sending: c.sending,
                problem: c.problem.map(str::to_owned),
            }),
            sort: Some((*sort).to_owned()),
            sort_own: *sort_own,
            rows: Some((*rows).to_owned()),
            account: account.map(|a| format!("acct:{a}")),
            rail: rail
                .iter()
                .map(|r| RailSnapshot {
                    reference: format!("acct:{}", r.account),
                    label: shown(&r.label, clear),
                    tag: r.tag.as_deref().map(|tag| shown(tag, clear)),
                    selected: r.selected,
                    count: r.count,
                    unread: r.unread,
                })
                .collect(),
            tabs: tabs
                .iter()
                .map(|t| TabSnapshot {
                    reference: if t.space {
                        format!("space:{}", t.key)
                    } else {
                        format!("tab:{}", t.key)
                    },
                    name: if t.space {
                        shown(&t.name, clear)
                    } else {
                        t.name.clone()
                    },
                    selected: t.selected,
                    marked: t.marked,
                    unread: t.unread,
                    mentions: t.mentions,
                })
                .collect(),
            filter: (!filter.is_empty()).then(|| shown(filter, clear)),
            entries: entries
                .iter()
                .map(|e| EntrySnapshot {
                    reference: format!("room:{}", e.room),
                    account: format!("acct:{}", e.account),
                    name: shown(&e.name, clear),
                    depth: e.depth,
                    space: e.space,
                    open: e.open,
                    selected: e.selected,
                    marked: e.marked,
                    unread: e.unread,
                    count: e.count,
                    mentions: e.mentions,
                    muted: e.muted,
                    level: e.level.map(str::to_owned),
                    sign: e.sign.map(str::to_owned),
                    membership: (e.membership != "joined").then(|| e.membership.to_owned()),
                    latest: e.latest.as_deref().map(|line| shown(line, clear)),
                })
                .collect(),
            report: report.as_ref().map(report_snapshot),
        },
        ModelSnap::Timeline {
            account,
            account_label,
            room,
            room_name,
            rows,
            typing,
            draft_chars,
            selected,
            selection_shown,
            pinned,
            report,
            reply_to,
            reply_bell,
            confirm,
            editing,
            deletion,
            unsent,
            identity,
            completion,
            vim,
            command,
            rooms,
            emoji_picker,
            send_as,
            long_message,
            read_only,
            put_out,
            paste,
            link,
            poll,
            attachment,
            invite,
            failed_invites,
            lacking_keys,
            offered_history,
            invitation,
            leaving,
            members,
            threads,
        } => PanelModel::Timeline {
            invitation: invitation.as_ref().map(|i| {
                Box::new(InvitationSnapshot {
                    state: i.kind.to_owned(),
                    space: i.space,
                    inviter: i.inviter,
                    reason_chars: i.reason_chars,
                    answered: i.answered.map(str::to_owned),
                    verified: i.verified.map(str::to_owned),
                    encrypted: i.encrypted,
                    rooms: common_snapshot(&i.rooms),
                    spaces: common_snapshot(&i.spaces),
                    sending: i.sending.map(str::to_owned),
                })
            }),
            leaving: leaving.as_ref().map(|q| Box::new(leaving_snapshot(q))),
            account: format!("acct:{account}"),
            account_label: shown(account_label, clear),
            room: format!("room:{room}"),
            room_name: shown(room_name, clear),
            rows: rows
                .iter()
                .map(|r| RowSnapshot {
                    reference: format!("msg:{}", r.key),
                    from: r.sender.map(|s| format!("user:{s}")),
                    time: r.time,
                    rich: r.rich.as_ref().map(rich),
                    own: r.own,
                    state: r.state.to_owned(),
                    failure: r.failure.map(str::to_owned),
                    text: r.text.as_deref().map(|t| shown(t, clear)),
                    undecryptable: r.undecryptable,
                    readers: r.readers,
                    pinned: r.pinned,
                    pool: r.pool.as_ref().map(|p| PoolRowSnapshot {
                        state: p.state.to_owned(),
                        by: p.by.map(|n| format!("acct:{n}")),
                        by_label: shown(&p.by_label, clear),
                        text: shown(&p.text, clear),
                    }),
                    thread: r.thread.as_ref().map(|t| RowThreadSnapshot {
                        thread: format!("thread:{}", t.thread),
                        role: t.role.to_owned(),
                        replies: t.replies,
                        latest_sender: t.latest.as_ref().map(|(s, _)| shown(s, clear)),
                        latest_text: t.latest.as_ref().map(|(_, b)| shown(b, clear)),
                        mark: t.mark.map(str::to_owned),
                        count: t.count,
                        mentions: t.mentions,
                    }),
                })
                .collect(),
            typing: *typing,
            draft_chars: *draft_chars,
            selected: selected.map(|k| format!("msg:{k}")),
            selection_shown: *selection_shown,
            reply_to: reply_to.map(|k| format!("msg:{k}")),
            reply_bell: reply_bell.map(str::to_owned),
            confirm: confirm.as_ref().map(|c| confirm_snapshot(c, clear)),
            editing: editing.map(|k| format!("msg:{k}")),
            deletion: deletion.as_ref().map(|d| {
                Box::new(DeletionSnapshot {
                    row: d.row.map_or_else(String::new, |k| format!("msg:{k}")),
                    unsent: d.unsent,
                    text: shown(&d.text, clear),
                    reason_chars: d.reason_chars,
                })
            }),
            unsent: unsent.as_ref().map(|u| Box::new(unsent_snapshot(u))),
            identity: identity
                .as_ref()
                .map(|i| Box::new(identity_snapshot(i, clear))),
            completion: completion
                .as_ref()
                .map(|c| Box::new(completion_snapshot(c, clear))),
            vim: vim.as_ref().map(vim_snapshot),
            command: command
                .as_ref()
                .map(|c| Box::new(command_snapshot(c, clear))),
            rooms: rooms.as_ref().map(|r| Box::new(rooms_snapshot(r))),
            emoji_picker: emoji_picker
                .as_ref()
                .map(|e| Box::new(emoji_snapshot(e, clear))),
            send_as: send_as.as_ref().map(|s| SendAsSnapshot {
                send: s.send.to_owned(),
                account: format!("acct:{account}"),
                text: shown(&s.text, clear),
            }),
            long_message: long_message.as_ref().map(long_message_snapshot),
            read_only: *read_only,
            put_out: put_out.as_ref().map(put_out_snapshot),
            paste: paste.as_deref().map(|text| shown(text, clear)),
            link: link.as_ref().map(|l| Box::new(link_ask(l, clear))),
            pinned: pinned.as_ref().map(|p| PinnedSnapshot {
                entries: p
                    .entries
                    .iter()
                    .map(|e| PinnedEntrySnapshot {
                        reference: format!("pin:{}", e.key),
                        from: e.sender.map(|s| format!("user:{s}")),
                        text: shown(&e.text, clear),
                    })
                    .collect(),
                selected: p.selected.map(|k| format!("pin:{k}")),
            }),
            report: report.as_ref().map(report_snapshot),
            poll: poll.map(|p| PollDraftSnapshot {
                question_chars: p.question_chars,
                answers: p.answers,
                undisclosed: p.undisclosed,
                max_selections: p.max_selections,
            }),
            attachment: attachment.as_ref().map(|a| Box::new(review_snapshot(a))),
            invite: invite.as_ref().map(|i| InviteDialogSnapshot {
                user_chars: i.chars,
                reason_chars: i.reason_chars,
                people: i.people.iter().map(|name| shown(name, clear)).collect(),
                selected: i.selected,
                sending: i.sending,
            }),
            failed_invites: failed_invites
                .iter()
                .map(|f| FailedInviteSnapshot {
                    reference: format!("invite:{}", f.invite),
                    sending: f.sending,
                })
                .collect(),
            offered_history: offered_history
                .iter()
                .map(|offer| OfferedHistorySnapshot {
                    reference: format!("offer:{}", offer.offer),
                    user: format!("user:{}", offer.user),
                    known_as: offer.known_as.map(str::to_owned),
                    phase: offer.phase.to_owned(),
                })
                .collect(),
            lacking_keys: lacking_keys.as_ref().map(|lacking| LackingKeysSnapshot {
                people: lacking.people.iter().map(|k| format!("user:{k}")).collect(),
                sharing: lacking.sharing,
            }),
            members: members.as_ref().map(|m| Box::new(convert_model(m, clear))),
            threads: threads.as_ref().map(|t| Box::new(convert_model(t, clear))),
        },
        ModelSnap::Settings {
            account,
            room,
            resetting,
            targets,
            format,
            notice,
            editing,
            draft_chars,
            choosing,
            search,
            total,
            message,
            text_edit,
            folded,
            rows,
        } => PanelModel::Settings {
            account: account.map(|a| format!("acct:{a}")),
            room: room.map(|k| format!("room:{k}")),
            resetting: *resetting,
            targets: targets
                .iter()
                .map(|(name, selected)| SettingsTargetSnapshot {
                    name: name.clone(),
                    selected: *selected,
                })
                .collect(),
            format: (*format).to_owned(),
            notice: notice.clone(),
            editing: *editing,
            draft_chars: *draft_chars,
            choosing: choosing.clone(),
            search: shown(search, clear),
            total: *total,
            message: message.as_ref().map(|(text, _)| text.clone()),
            error: message.as_ref().is_some_and(|(_, error)| *error),
            text_edit: text_edit.as_ref().map(|t| TextEditSnapshot {
                refused: t.refused,
                text: t.text.clone(),
                notes: t.notes,
            }),
            folded: folded.iter().map(|&area| area.to_owned()).collect(),
            rows: rows
                .iter()
                .map(|r| SettingRowSnapshot {
                    key: r.key.to_owned(),
                    title: r.title.to_owned(),
                    section: r.section.to_owned(),
                    widget: r.widget.to_owned(),
                    value: shown(&r.value, clear),
                    origin: r.origin.clone(),
                    here: r.here.as_deref().map(|v| shown(v, clear)),
                    set_in: r.set_in.clone(),
                    refusal: r.refusal.map(str::to_owned),
                    overridden_by: r.overridden_by.clone(),
                    limited_by: r.limited_by.clone(),
                    managed_by: r.managed_by.clone(),
                    also_set_in: r.also_set_in.clone(),
                    selected: r.selected,
                    experimental: r.experimental,
                    next_start: r.next_start,
                    inactive_here: r.inactive_here,
                })
                .collect(),
        },
        ModelSnap::SpaceBrowser {
            account,
            account_label,
            space,
            space_name,
            paging,
            waiting,
            entries,
            confirm,
            preview,
            leave,
            edit,
        } => PanelModel::SpaceBrowser {
            account: format!("acct:{account}"),
            account_label: shown(account_label, clear),
            space: format!("space:{space}"),
            space_name: shown(space_name, clear),
            paging: (*paging).to_owned(),
            waiting: *waiting,
            entries: entries
                .iter()
                .map(|e| SpaceEntrySnapshot {
                    reference: format!("room:{}", e.room),
                    entry: e.entry,
                    name: shown(&e.name, clear),
                    topic: e.topic.as_deref().map(|t| shown(t, clear)),
                    kind: if e.is_space { "space" } else { "room" }.to_owned(),
                    members: e.members,
                    join_rule: e.join_rule.to_owned(),
                    membership: e.membership.to_owned(),
                    suggested: e.suggested,
                    selected: e.selected,
                    joined_by: e.joined_by.iter().map(|n| format!("acct:{n}")).collect(),
                    depth: e.depth,
                    expanded: e.expanded,
                })
                .collect(),
            confirm: confirm.map(|r| format!("room:{r}")),
            edit: edit
                .as_ref()
                .map(|e| kyubi_automation_proto::SpaceEditSnapshot {
                    kind: e.kind.to_owned(),
                    loading: e.loading,
                    account: e.account.map(|n| format!("acct:{n}")),
                    offered: e.offered.iter().map(|n| format!("acct:{n}")).collect(),
                    picking: e.picking,
                    home: e.home,
                }),
            preview: preview
                .as_ref()
                .map(|p| kyubi_automation_proto::SpacePreviewSnapshot {
                    reference: format!("room:{}", p.room),
                    state: p.state.to_owned(),
                    name: p.name.as_deref().map(|n| shown(n, clear)),
                    topic: p.topic.as_deref().map(|t| shown(t, clear)),
                    kind: if p.is_space { "space" } else { "room" }.to_owned(),
                    members: p.members,
                    join_rule: p.join_rule.to_owned(),
                    membership: p.membership.to_owned(),
                    world_readable: p.world_readable,
                }),
            leave: leave
                .as_ref()
                .map(|l| kyubi_automation_proto::SpaceLeaveSnapshot {
                    loading: l.loading,
                    reason_chars: l.reason_chars,
                    rooms: l
                        .rooms
                        .iter()
                        .map(|r| kyubi_automation_proto::LeaveRoomSnapshot {
                            reference: format!("room:{}", r.room),
                            entry: r.entry,
                            name: shown(&r.name, clear),
                            kind: if r.is_space { "space" } else { "room" }.to_owned(),
                            target: r.target,
                            last_owner: r.last_owner,
                            chosen: r.chosen,
                            selected: r.selected,
                        })
                        .collect(),
                }),
        },
        ModelSnap::Thread {
            account,
            account_label,
            room,
            room_name,
            thread,
            root,
            rows,
            draft_chars,
            selected,
            reply_to,
            reply_bell,
            report,
            confirm,
            subscription,
            subscription_offered,
            mark,
            count,
            mentions,
            editing,
            deletion,
            unsent,
            identity,
            completion,
            vim,
            command,
            rooms,
            emoji_picker,
            send_as,
            long_message,
            read_only,
            put_out,
            paste,
            link,
            attachment,
        } => PanelModel::Thread {
            account: format!("acct:{account}"),
            account_label: shown(account_label, clear),
            room: format!("room:{room}"),
            room_name: shown(room_name, clear),
            thread: format!("thread:{thread}"),
            root_sender: root.as_ref().map(|(s, _)| shown(s, clear)),
            root_text: root.as_ref().map(|(_, t)| shown(t, clear)),
            rows: rows
                .iter()
                .map(|r| RowSnapshot {
                    reference: format!("msg:{}", r.key),
                    from: r.sender.map(|s| format!("user:{s}")),
                    time: r.time,
                    rich: r.rich.as_ref().map(rich),
                    own: r.own,
                    state: r.state.to_owned(),
                    failure: r.failure.map(str::to_owned),
                    text: r.text.as_deref().map(|t| shown(t, clear)),
                    undecryptable: r.undecryptable,
                    readers: r.readers,
                    pinned: r.pinned,
                    pool: r.pool.as_ref().map(|p| PoolRowSnapshot {
                        state: p.state.to_owned(),
                        by: p.by.map(|n| format!("acct:{n}")),
                        by_label: shown(&p.by_label, clear),
                        text: shown(&p.text, clear),
                    }),
                    thread: None,
                })
                .collect(),
            draft_chars: *draft_chars,
            selected: selected.map(|k| format!("msg:{k}")),
            reply_to: reply_to.map(|k| format!("msg:{k}")),
            reply_bell: reply_bell.map(str::to_owned),
            report: report.as_ref().map(report_snapshot),
            confirm: confirm.as_ref().map(|c| confirm_snapshot(c, clear)),
            subscription: (*subscription).to_owned(),
            subscription_offered: *subscription_offered,
            mark: (*mark).to_owned(),
            count: *count,
            mentions: *mentions,
            editing: editing.map(|k| format!("msg:{k}")),
            deletion: deletion.as_ref().map(|d| {
                Box::new(DeletionSnapshot {
                    row: d.row.map_or_else(String::new, |k| format!("msg:{k}")),
                    unsent: d.unsent,
                    text: shown(&d.text, clear),
                    reason_chars: d.reason_chars,
                })
            }),
            unsent: unsent.as_ref().map(|u| Box::new(unsent_snapshot(u))),
            identity: identity
                .as_ref()
                .map(|i| Box::new(identity_snapshot(i, clear))),
            completion: completion
                .as_ref()
                .map(|c| Box::new(completion_snapshot(c, clear))),
            vim: vim.as_ref().map(vim_snapshot),
            command: command
                .as_ref()
                .map(|c| Box::new(command_snapshot(c, clear))),
            rooms: rooms.as_ref().map(|r| Box::new(rooms_snapshot(r))),
            emoji_picker: emoji_picker
                .as_ref()
                .map(|e| Box::new(emoji_snapshot(e, clear))),
            link: link.as_ref().map(|l| Box::new(link_ask(l, clear))),
            send_as: send_as.as_ref().map(|s| SendAsSnapshot {
                send: s.send.to_owned(),
                account: format!("acct:{account}"),
                text: shown(&s.text, clear),
            }),
            long_message: long_message.as_ref().map(long_message_snapshot),
            read_only: *read_only,
            put_out: put_out.as_ref().map(put_out_snapshot),
            paste: paste.as_deref().map(|text| shown(text, clear)),
            attachment: attachment.as_ref().map(|a| Box::new(review_snapshot(a))),
        },
        ModelSnap::Members {
            account,
            account_label,
            room,
            room_name,
            state,
            membership,
            filter,
            members,
            selected,
            report,
            chat,
        } => PanelModel::Members {
            account: format!("acct:{account}"),
            account_label: shown(account_label, clear),
            room: format!("room:{room}"),
            room_name: shown(room_name, clear),
            state: (*state).to_owned(),
            membership: (*membership).to_owned(),
            filter: shown(filter, clear),
            members: members
                .iter()
                .map(|m| MemberSnapshot {
                    reference: format!("user:{}", m.user),
                    name: m.display_name.as_deref().map(|n| shown(n, clear)),
                    own: m.own,
                    membership: m.membership.to_owned(),
                    power: m.power,
                    role: m.role.to_owned(),
                    marked: m.marked,
                })
                .collect(),
            selected: selected.map(|k| format!("user:{k}")),
            report: report.as_ref().map(report_snapshot),
            chat: chat.as_ref().map(|c| ChatAskSnapshot {
                member: format!("user:{}", c.member),
                text: shown(&c.text, clear),
            }),
        },
        ModelSnap::Manage {
            account,
            account_label,
            room,
            room_name,
            state,
            space,
            lines,
            selected,
            changes,
            saving,
            questions,
            problems,
        } => PanelModel::Manage {
            account: format!("acct:{account}"),
            account_label: shown(account_label, clear),
            room: format!("room:{room}"),
            room_name: shown(room_name, clear),
            state: (*state).to_owned(),
            space: *space,
            lines: lines
                .iter()
                .map(|l| ManageLineSnapshot {
                    line: l.line.clone(),
                    value: l.value.clone(),
                    changed: l.changed,
                    locked: l.locked,
                })
                .collect(),
            selected: *selected,
            changes: *changes,
            saving: saving.map(str::to_owned),
            questions: questions.iter().map(|q| (*q).to_owned()).collect(),
            problems: *problems,
        },
        ModelSnap::SeveralRooms {
            account,
            account_label,
            side,
            rooms,
            read,
            lines,
            selected,
            settings,
            review,
            changes,
            to_make,
        } => PanelModel::SeveralRooms {
            account: format!("acct:{account}"),
            account_label: shown(account_label, clear),
            side: (*side).to_owned(),
            rooms: rooms.iter().map(|room| format!("room:{room}")).collect(),
            read: *read,
            lines: lines
                .iter()
                .map(|l| SeveralLineSnapshot {
                    line: l.line.clone(),
                    state: l.state.to_owned(),
                    chosen: l.chosen,
                    offers: l.offers,
                    edited: l.edited,
                    locked: l.locked,
                    warnings: l.warnings,
                })
                .collect(),
            selected: *selected,
            settings: *settings,
            review: review.map(str::to_owned),
            changes: changes
                .iter()
                .map(|c| SeveralChangeSnapshot {
                    room: format!("room:{}", c.room),
                    line: c.line.clone(),
                    on: c.on,
                    told: c.told.map(str::to_owned),
                })
                .collect(),
            to_make: *to_make,
        },
        ModelSnap::Search {
            account,
            account_label,
            scope,
            left_out,
            room,
            room_name,
            query,
            state,
            found,
            exact,
            looked,
            unreadable,
            here,
            asks_depth,
            older,
            results,
            selected,
        } => PanelModel::Search {
            account: format!("acct:{account}"),
            account_label: shown(account_label, clear),
            scope: (*scope).to_owned(),
            left_out: *left_out,
            room: room.map(|k| format!("room:{k}")),
            room_name: room_name.as_deref().map(|n| shown(n, clear)),
            query: shown(query, clear),
            state: (*state).to_owned(),
            found: *found,
            exact: *exact,
            looked: *looked,
            unreadable: *unreadable,
            here: here.clone(),
            asks_depth: asks_depth.map(str::to_owned),
            older: (*older).to_owned(),
            results: results
                .iter()
                .map(|f| FoundSnapshot {
                    reference: format!("found:{}", f.result),
                    accounts: f.accounts.iter().map(|a| format!("acct:{a}")).collect(),
                    opens_as: format!("acct:{}", f.opens_as),
                    room: format!("room:{}", f.room),
                    sender: f.sender.as_deref().map(|n| shown(n, clear)),
                    time: f.time,
                    has: f.has.map(str::to_owned),
                    text: shown(&f.text, clear),
                })
                .collect(),
            selected: selected.map(|k| format!("found:{k}")),
        },
        ModelSnap::RoomInfo {
            account,
            account_label,
            room,
            room_name,
            state,
            topic,
            has_address,
            joined,
            invited,
            encrypted,
            join_rule,
            history,
            role,
            version,
            key_backup,
        } => PanelModel::RoomInfo {
            account: format!("acct:{account}"),
            account_label: shown(account_label, clear),
            room: format!("room:{room}"),
            room_name: shown(room_name, clear),
            state: (*state).to_owned(),
            topic: topic.as_deref().map(|t| shown(t, clear)),
            has_address: *has_address,
            joined: *joined,
            invited: *invited,
            encrypted: *encrypted,
            join_rule: join_rule.map(str::to_owned),
            history: history.map(str::to_owned),
            role: role.map(str::to_owned),
            version: version.clone(),
            key_backup: key_backup.map(str::to_owned),
        },
        ModelSnap::Person {
            account,
            account_label,
            room,
            room_name,
            user,
            state,
            own,
            display_name,
            picture,
            banner,
            verified,
            membership,
            profile,
            profile_name,
            status,
            pronouns,
            bio,
            time,
            other_fields,
            fields_open,
            devices,
            blocked,
            block_button,
            devices_followed,
            devices_asked,
            names_through,
            rooms,
            spaces,
            rooms_asked,
            rooms_note,
            selected,
            device,
            block,
            chat,
            report,
        } => {
            let text = |text: &Option<String>| text.as_deref().map(|t| shown(t, clear));
            let accounts = |places: &[usize]| -> Vec<String> {
                places.iter().map(|n| format!("acct:{n}")).collect()
            };
            let shared = |rooms: &[PersonRoomSnap]| -> Vec<PersonRoomSnapshot> {
                rooms
                    .iter()
                    .map(|room| PersonRoomSnapshot {
                        reference: format!("shared:{}", room.room),
                        name: shown(&room.name, clear),
                        account: format!("acct:{}", room.account),
                        accounts: accounts(&room.accounts),
                        nick: text(&room.nick),
                        role: room.role.map(str::to_owned),
                        power: room.power,
                    })
                    .collect()
            };
            PanelModel::Person {
                account: format!("acct:{account}"),
                account_label: shown(account_label, clear),
                room: format!("room:{room}"),
                room_name: shown(room_name, clear),
                user: format!("user:{user}"),
                state: (*state).to_owned(),
                own: *own,
                name: text(display_name),
                picture: picture.map(str::to_owned),
                banner: banner.map(str::to_owned),
                verified: verified.map(str::to_owned),
                membership: membership.map(str::to_owned),
                profile: profile.map(str::to_owned),
                profile_name: text(profile_name),
                status: text(status),
                pronouns: text(pronouns),
                bio: text(bio),
                time: text(time),
                other_fields: *other_fields,
                fields_open: *fields_open,
                devices: devices
                    .iter()
                    .map(|device| PersonDeviceSnapshot {
                        reference: format!("device:{}", device.device),
                        name: text(&device.name),
                        trust: device.trust.to_owned(),
                        reads: device.reads.to_owned(),
                        this: device.this,
                        button: device.button.map(str::to_owned),
                        blocked_by: accounts(&device.blocked_by),
                        blocking: accounts(&device.blocking),
                        block_failed: device
                            .block_failed
                            .iter()
                            .map(|failed| BlockFailedSnapshot {
                                account: format!("acct:{}", failed.account),
                                why: failed.why.to_owned(),
                            })
                            .collect(),
                    })
                    .collect(),
                blocked: *blocked,
                block_button: block_button.map(str::to_owned),
                devices_followed: *devices_followed,
                devices_asked: devices_asked.map(str::to_owned),
                names_through: names_through.map(|n| format!("acct:{n}")),
                rooms: shared(rooms),
                spaces: shared(spaces),
                rooms_asked: rooms_asked.map(str::to_owned),
                rooms_note: text(rooms_note),
                selected: selected.map(|k| format!("shared:{k}")),
                device: device.map(|k| format!("device:{k}")),
                block: block.as_ref().map(|ask| BlockAskSnapshot {
                    device: ask.device.map(|k| format!("device:{k}")),
                    act: ask.act.to_owned(),
                    all: accounts(&ask.all),
                    others: accounts(&ask.others),
                    text: shown(&ask.text, clear),
                }),
                chat: chat.as_ref().map(|c| ChatAskSnapshot {
                    member: format!("user:{}", c.member),
                    text: shown(&c.text, clear),
                }),
                report: report.as_ref().map(report_snapshot),
            }
        }
        ModelSnap::Event {
            account,
            account_label,
            room,
            room_name,
            opened_from,
            preview,
            state,
            rows,
            target,
            selected,
            link,
        } => PanelModel::Event {
            preview: preview.as_ref().map(|p| {
                Box::new(RoomPreviewSnapshot {
                    says: p.says.to_owned(),
                    asking: p.asking.map(str::to_owned),
                    failed: p.failed.map(str::to_owned),
                    older: p.older,
                    way_in: p.way_in.map(str::to_owned),
                    joining: p.joining,
                    members: p.members,
                    topic_chars: p.topic_chars,
                })
            }),
            account: format!("acct:{account}"),
            account_label: shown(account_label, clear),
            room: format!("room:{room}"),
            room_name: shown(room_name, clear),
            opened_from: (*opened_from).to_owned(),
            state: (*state).to_owned(),
            rows: rows
                .iter()
                .map(|r| RowSnapshot {
                    reference: format!("msg:{}", r.key),
                    from: r.sender.map(|s| format!("user:{s}")),
                    time: r.time,
                    rich: r.rich.as_ref().map(rich),
                    own: r.own,
                    state: r.state.to_owned(),
                    failure: r.failure.map(str::to_owned),
                    text: r.text.as_deref().map(|t| shown(t, clear)),
                    undecryptable: r.undecryptable,
                    readers: r.readers,
                    pinned: r.pinned,
                    pool: r.pool.as_ref().map(|p| PoolRowSnapshot {
                        state: p.state.to_owned(),
                        by: p.by.map(|n| format!("acct:{n}")),
                        by_label: shown(&p.by_label, clear),
                        text: shown(&p.text, clear),
                    }),
                    thread: None,
                })
                .collect(),
            target: target.map(|k| format!("msg:{k}")),
            selected: selected.map(|k| format!("msg:{k}")),
            link: link.as_ref().map(|l| Box::new(link_ask(l, clear))),
        },
        ModelSnap::ThreadList {
            account,
            account_label,
            room,
            room_name,
            filter,
            paging,
            entries,
            selected,
            room_unread,
            room_count,
            room_mentions,
        } => PanelModel::ThreadList {
            account: format!("acct:{account}"),
            account_label: shown(account_label, clear),
            room: format!("room:{room}"),
            room_name: shown(room_name, clear),
            filter: (*filter).to_owned(),
            paging: (*paging).to_owned(),
            entries: entries
                .iter()
                .map(|e| ThreadEntrySnapshot {
                    reference: format!("thread:{}", e.thread),
                    root_sender: shown(&e.root_sender, clear),
                    root_text: shown(&e.root_text, clear),
                    replies: e.replies,
                    mark: e.mark.to_owned(),
                    count: e.count,
                    mentions: e.mentions,
                    subscription: e.subscription.to_owned(),
                    participated: e.participated,
                    mentioned: e.mentioned,
                    selected: e.selected,
                    open: e.open,
                })
                .collect(),
            selected: selected.map(|k| format!("thread:{k}")),
            room_unread: *room_unread,
            room_count: *room_count,
            room_mentions: *room_mentions,
        },
        ModelSnap::AccountManager(manager) => PanelModel::AccountManager {
            selected: manager.selected.map(|a| format!("acct:{a}")),
            rename: manager.rename.as_ref().map(|r| RenameSnapshot {
                account: format!("acct:{}", r.account),
                other_device: r.other_device,
                stage: r.stage.to_owned(),
                name_chars: r.name_chars,
                flagged: r.flagged.map(str::to_owned),
            }),
            removal: manager.removal.as_ref().map(|r| RemovalSnapshot {
                account: format!("acct:{}", r.account),
                kind: r.kind.to_owned(),
                stage: r.stage.to_owned(),
                step: r.step.map(str::to_owned),
            }),
            add: manager.add.as_ref().map(|a| AddAccountSnapshot {
                user_chars: a.user_chars,
                homeserver_chars: a.homeserver_chars,
                password: a.password,
                connection: a.connection.to_owned(),
                connections: a.connections.iter().map(|c| (*c).to_owned()).collect(),
                endpoint_chars: a.endpoint_chars,
                warnings: a.warnings.iter().map(|w| (*w).to_owned()).collect(),
                exit: a.exit,
                signed_in: a.signed_in.map(str::to_owned),
                sending: a.sending,
                stopping: a.stopping,
                page: a.page.map(str::to_owned),
                not_an_answer: a.not_an_answer,
                problem: a.problem.map(str::to_owned),
                left: a.left.map(str::to_owned),
            }),
            connection: manager.connection.as_ref().map(|c| ConnectionSnapshot {
                account: format!("acct:{}", c.account),
                now: c.now.to_owned(),
                connection: c.connection.to_owned(),
                connections: c.connections.iter().map(|c| (*c).to_owned()).collect(),
                endpoint_chars: c.endpoint_chars,
                warnings: c.warnings.iter().map(|w| (*w).to_owned()).collect(),
                exit: c.exit,
                problem: c.problem,
            }),
            devices: manager.devices.as_ref().map(|d| DevicesSnapshot {
                account: format!("acct:{}", d.account),
                state: d.state.to_owned(),
                devices: d
                    .devices
                    .iter()
                    .map(|device| DeviceSnapshot {
                        device: device.device,
                        this: device.this,
                        verified: device.verified,
                        trust: device.trust.map(str::to_owned),
                        selected: device.selected,
                    })
                    .collect(),
                by_page: d.by_page,
                addresses: d.addresses,
                page: d.page.map(str::to_owned),
            }),
            deed: manager.deed.as_ref().map(|d| DeedSnapshot {
                account: format!("acct:{}", d.account),
                kind: d.kind.to_owned(),
                devices: d.devices,
                stage: d.stage.to_owned(),
                erase: d.erase,
                warnings: d.warnings.iter().map(|w| (*w).to_owned()).collect(),
                page: d.page.map(str::to_owned),
            }),
            exits: manager.exits.as_ref().map(|e| ExitsSnapshot {
                lists: e.lists.as_ref().map(|lists| {
                    lists
                        .iter()
                        .map(|list| ExitListSnapshot {
                            list: list.list.to_owned(),
                            exits: list.exits,
                            up: list.up,
                            countries: list.countries,
                        })
                        .collect()
                }),
                busy: e.busy.map(str::to_owned),
                problem: e.problem.map(str::to_owned),
                may_fetch: e.may_fetch,
            }),
            exit: manager.exit,
            reconnecting: manager.reconnecting,
            left_stopped: manager.left_stopped,
            circuit: manager.circuit.as_ref().map(|c| CircuitSnapshot {
                says: c.says.to_owned(),
                circuits: c
                    .circuits
                    .iter()
                    .map(|stops| stops.iter().map(|stop| (*stop).to_owned()).collect())
                    .collect(),
                addresses: c.addresses,
            }),
        },
        ModelSnap::Features { rows } => PanelModel::Features {
            rows: rows
                .iter()
                .map(|r| FeatureRowSnapshot {
                    account: format!("acct:{}", r.account),
                    module: r.module.to_owned(),
                    active: r.active,
                    reason: r.reason.to_owned(),
                    services: r
                        .services
                        .iter()
                        .map(|(service, status)| ServiceStatusSnapshot {
                            service: (*service).to_owned(),
                            status: (*status).to_owned(),
                        })
                        .collect(),
                })
                .collect(),
        },
        ModelSnap::NewTab {
            filter,
            entries,
            selected,
        } => PanelModel::NewTab {
            filter: (!filter.is_empty()).then(|| shown(filter, clear)),
            entries: entries
                .iter()
                .map(|e| NewTabEntrySnapshot {
                    view: e.view.to_owned(),
                    account: e.account.map(|a| format!("acct:{a}")),
                    room: e.room.map(|r| format!("room:{r}")),
                    // A view's title is the app's own text; a room's name
                    // is the room's.
                    name: if e.room.is_some() {
                        shown(&e.name, clear)
                    } else {
                        e.name.clone()
                    },
                })
                .collect(),
            selected: *selected,
        },
        ModelSnap::Inbox(inbox) => PanelModel::Inbox {
            tab: inbox.tab.to_owned(),
            filter: inbox.filter.to_owned(),
            show_read: inbox.show_read,
            waiting: inbox.waiting,
            invites: inbox.invites,
            requests: inbox.requests,
            removals: inbox.removals,
            to_look: inbox.to_look,
            rows: inbox
                .rows
                .iter()
                .map(|row| InboxRowSnapshot {
                    kind: row.kind.to_owned(),
                    account: format!("acct:{}", row.account),
                    room: format!("room:{}", row.room),
                    message: row.message,
                    user: row.user,
                    name: shown(&row.name, clear),
                    text: row.text.as_ref().map(|text| shown(text, clear)),
                    unread: row.unread,
                    mention: row.mention,
                    everyone: row.everyone,
                    thread: row.thread,
                    read: row.read,
                })
                .collect(),
            selected: inbox.selected,
            asking: inbox.asking,
            leaving: inbox
                .leaving
                .as_deref()
                .map(|q| Box::new(leaving_snapshot(q))),
        },
        ModelSnap::Tasks(tasks) => PanelModel::Tasks {
            tasks: tasks
                .tasks
                .iter()
                .map(|task| TaskSnapshot {
                    task: task.id,
                    account: task.account.map(|n| format!("acct:{n}")),
                    kind: task.kind.to_owned(),
                    state: task.state.to_owned(),
                    put_off: task.put_off,
                    steps: task.steps,
                    done: task.done,
                    not_done: task.not_done,
                    unclear: task.unclear,
                    not_sent: task.not_sent,
                    open: task.open,
                    offers: task.offers.iter().map(|&offer| offer.to_owned()).collect(),
                })
                .collect(),
            selected: tasks.selected,
            active: tasks.active,
            missed: tasks.missed,
        },
        ModelSnap::ThemeEditor(editor) => PanelModel::ThemeEditor {
            theme: editor.theme.clone(),
            own: editor.own,
            tab: editor.tab.to_owned(),
            slider: editor.slider.to_owned(),
            open: editor.open.map(str::to_owned),
            pointing: editor.pointing,
            unsaved: editor.unsaved,
            rows: editor
                .rows
                .iter()
                .map(|row| ThemeRowSnapshot {
                    name: row.name.to_owned(),
                    title: row.title.clone(),
                    value: row.value.clone(),
                    changed: row.changed,
                    hard_to_read: row.hard_to_read,
                    selected: row.selected,
                })
                .collect(),
        },
        ModelSnap::NetworkMap(map) => PanelModel::NetworkMap {
            spaces: map.spaces,
            rooms: map.rooms,
            people: map.people,
            accounts: map.accounts,
            canonical_edges: map.canonical_edges,
            listed_edges: map.listed_edges,
            people_lines: map.people_lines,
            chosen: map.chosen,
            connections: map.connections,
            hidden: map.hidden,
            direct_chats: map.direct_chats.to_owned(),
            talk_lines: map.talk_lines,
            circles: map.circles,
            type_colours: map.type_colours,
            pictures: map.pictures,
            space_rooms: map.space_rooms,
            account_filter: map.account_filter.map(|a| format!("acct:{a}")),
            size_mode: map.size_mode.to_owned(),
            window: map.window.to_owned(),
            labels: map.labels.to_owned(),
            show_hierarchy: map.show_hierarchy,
            show_hulls: map.show_hulls,
            show_people: map.show_people,
            live_signals: map.live_signals,
            activity_partial: map.activity_partial,
            members_synced_rooms: map.members_synced_rooms,
            members_total_rooms: map.members_total_rooms,
            syncing_members: map.syncing_members,
            zoom_pct: map.zoom_pct,
            inspector_open: map.inspector_open,
            choosing_account: map
                .choosing_account
                .iter()
                .map(|a| format!("acct:{a}"))
                .collect(),
            selected: map
                .selected
                .as_ref()
                .map(|sel| SelectedNetworkNodeSnapshot {
                    kind: sel.kind.to_owned(),
                    id: sel.id,
                    label: shown(&sel.label, clear),
                    members: sel.members,
                    msgs_per_day_tenths: sel.msgs_per_day_tenths,
                    member_score: sel.member_score,
                    activity_score: sel.activity_score,
                    pinned: sel.pinned,
                    seen_by: sel.seen_by.iter().map(|a| format!("acct:{a}")).collect(),
                    canonical_parents: sel.canonical_parents,
                    listed_parents: sel.listed_parents,
                }),
        },
        ModelSnap::Privacy(privacy) => PanelModel::Privacy {
            severity: privacy.severity.to_owned(),
            account: privacy.account.map(|account| format!("acct:{account}")),
            shows_addresses: privacy.shows_addresses,
            shows_dismissed: privacy.shows_dismissed,
            dismissed: privacy.dismissed,
            high: privacy.high,
            accounts: privacy
                .accounts
                .iter()
                .map(|account| PrivacyAccountSnapshot {
                    account: format!("acct:{}", account.account),
                    route: account.route.to_owned(),
                    checked: account.checked.to_owned(),
                    selected: account.selected,
                })
                .collect(),
            findings: privacy
                .findings
                .iter()
                .map(|finding| PrivacyFindingSnapshot {
                    number: finding.number,
                    kind: finding.kind.to_owned(),
                    severity: finding.severity.to_lowercase(),
                    accounts: finding
                        .accounts
                        .iter()
                        .map(|account| format!("acct:{account}"))
                        .collect(),
                    title: shown(&finding.title, clear),
                    dismissed: finding.dismissed,
                    ways: finding.ways.iter().map(|way| (*way).to_owned()).collect(),
                })
                .collect(),
            selected: privacy.selected,
        },
        ModelSnap::Source {
            account,
            account_label,
            room,
            room_name,
            row,
            held,
            loaded,
            local_echo,
            edited,
            encrypted,
            shield,
            shield_code,
            redacted,
            real_text,
            my_accounts,
        } => PanelModel::Source {
            redacted: *redacted,
            real_text: *real_text,
            my_accounts: *my_accounts,
            account: format!("acct:{account}"),
            account_label: shown(account_label, clear),
            room: format!("room:{room}"),
            room_name: shown(room_name, clear),
            row: format!("msg:{row}"),
            held: *held,
            loaded: *loaded,
            local_echo: *local_echo,
            edited: *edited,
            encrypted: *encrypted,
            shield: (*shield).to_owned(),
            shield_code: shield_code.map(str::to_owned),
        },
        ModelSnap::Log {
            query,
            malformed,
            kept,
            dropped,
            rows,
            selected,
            range,
            chosen,
            marking,
            follow,
            detail,
            field,
            sort_column,
            descending,
            session_filter,
            editing_session_filter,
        } => PanelModel::Log {
            query: shown(query, clear),
            malformed: malformed
                .iter()
                .map(|(term, why)| format!("{}: {why}", term + 1))
                .collect(),
            kept: u64::try_from(*kept).unwrap_or(u64::MAX),
            dropped: *dropped,
            rows: rows
                .iter()
                .map(|r| LogRowSnapshot {
                    seq: r.seq,
                    level: r.level.to_owned(),
                    account: r.account.clone(),
                    target: r.target.clone(),
                    name: r.name.clone(),
                    fields: r.fields.clone(),
                    chosen: r.chosen,
                })
                .collect(),
            selected: *selected,
            range_start: range.map(|(first, _)| first),
            range_end: range.map(|(_, last)| last),
            chosen: u64::try_from(*chosen).unwrap_or(u64::MAX),
            marking: *marking,
            follow: *follow,
            detail: *detail,
            field: field.clone(),
            sort_column: (*sort_column).to_owned(),
            descending: *descending,
            session_filter: *session_filter,
            editing_session_filter: *editing_session_filter,
        },
        ModelSnap::Verification(v) => PanelModel::Verification {
            account: format!("acct:{}", v.account),
            account_label: shown(&v.account_label, clear),
            device: v.device.to_owned(),
            recovery: v.recovery.to_owned(),
            backup: v.backup.to_owned(),
            flows: v
                .flows
                .iter()
                .map(|f| FlowSnapshot {
                    reference: format!("flow:{}", f.flow),
                    step: f.step.to_owned(),
                    outgoing: f.outgoing,
                    own_user: f.own_user,
                    emoji: f
                        .emoji
                        .iter()
                        .map(|(symbol, description)| EmojiSnapshot {
                            symbol: symbol.clone(),
                            description: description.clone(),
                        })
                        .collect(),
                    actions: f.actions.iter().map(|a| (*a).to_owned()).collect(),
                })
                .collect(),
            selected: v.selected.map(|k| format!("flow:{k}")),
            recovery_key_shown: v.recovery_key_shown,
            recovery_entry_open: v.recovery_entry_open,
            key_file: v.key_file.map(str::to_owned),
            replaced: v.replaced,
            recovery_task: v.recovery_task.map(str::to_owned),
            clipboard: v.clipboard.map(str::to_owned),
            reset: Some(ResetSnapshot {
                question: v.reset.question.map(str::to_owned),
                safer: v.reset.safer.iter().map(|s| (*s).to_owned()).collect(),
                stage: v.reset.stage.to_owned(),
                said: v.reset.said.map(str::to_owned),
                approval: v.reset.approval,
                offers: v.reset.offers.iter().map(|s| (*s).to_owned()).collect(),
            }),
        },
    }
}

fn convert_node(node: &NodeSnap, clear: Option<&RevealPermit>) -> NodeSnapshot {
    match node {
        NodeSnap::Split {
            id,
            axis,
            weights,
            children,
        } => NodeSnapshot::Split {
            id: id.clone(),
            axis: (*axis).to_owned(),
            weights: weights.clone(),
            children: children.iter().map(|c| convert_node(c, clear)).collect(),
        },
        NodeSnap::TabGroup {
            id,
            panels,
            active,
            collapsed,
        } => NodeSnapshot::TabGroup {
            id: id.clone(),
            panels: panels
                .iter()
                .map(|p| PanelSnapshot {
                    id: p.id,
                    view: p.view.to_owned(),
                    label: if p.plain_label {
                        p.label.clone()
                    } else {
                        shown(&p.label, clear)
                    },
                    preview: p.preview,
                    unread: p.unread,
                    mentions: p.mentions,
                    model: p.model.as_ref().map(|m| convert_model(m, clear)),
                })
                .collect(),
            active: *active,
            collapsed: *collapsed,
        },
    }
}

#[cfg(all(test, unix))]
mod tests {
    use interprocess::local_socket::tokio::Stream;
    use interprocess::local_socket::tokio::prelude::*;
    use interprocess::local_socket::{GenericFilePath, ListenerOptions};

    /// The peer-credential check passes a client of the app's own user. A
    /// client of another user cannot be made without a second account, so
    /// the refusal itself is not tested here.
    #[test]
    fn a_client_of_the_same_user_passes_the_peer_check() {
        let dir =
            std::env::temp_dir().join(format!("kyubi-automation-peer-{}", std::process::id()));
        super::create_private_dir(&dir).expect("the directory should be creatable");
        let path = dir.join("peer.sock").display().to_string();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime should build");
        let same = runtime.block_on(async {
            let name = path
                .clone()
                .to_fs_name::<GenericFilePath>()
                .expect("a valid path");
            let listener = ListenerOptions::new()
                .name(name)
                .create_tokio()
                .expect("the listener should bind");
            let target = path.to_fs_name::<GenericFilePath>().expect("a valid path");
            let client = tokio::spawn(async move { Stream::connect(target).await });
            let accepted = listener
                .accept()
                .await
                .expect("the connection should arrive");
            let _client = client.await;
            super::same_user(&accepted, &dir)
        });
        let _gone = std::fs::remove_dir_all(&dir);
        assert!(same, "a client of the same user must pass");
    }
}

/// What `do` answers for the action it dispatched, through [`handle`] on a
/// workspace under GPUI's test platform.
#[cfg(test)]
mod screenshot_tests {
    use std::path::Path;

    use super::stays_in;

    /// B59: a screenshot is a file right in its directory, however its path
    /// is spelled.
    #[test]
    fn a_screenshot_stays_in_its_directory() {
        let dir = Path::new("root").join("automation").join("screenshots");
        let at = |rest: &str| dir.join(rest);
        assert!(stays_in(&at("a.png"), &dir));
        assert!(stays_in(&at("a..b.png"), &dir));
        assert!(stays_in(&at("./a.png"), &dir));
        for out in [
            "",
            ".",
            "..",
            "../a.png",
            "../../../a.png",
            "x/../../a.png",
            "x/a.png",
        ] {
            assert!(!stays_in(&at(out), &dir), "{out:?}");
        }
        assert!(!stays_in(Path::new("a.png"), &dir));
        assert!(!stays_in(
            &dir.with_file_name("screenshots2").join("a.png"),
            &dir
        ));
    }

    /// A link in the directory would carry the picture out of it.
    #[cfg(unix)]
    #[test]
    fn a_screenshot_is_not_written_through_a_link() {
        let name = format!("kyubi-screenshot-link-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).expect("a directory");
        let link = dir.join("a.png");
        std::os::unix::fs::symlink("elsewhere.png", &link).expect("a link");
        let stays = (stays_in(&link, &dir), stays_in(&dir.join("b.png"), &dir));
        std::fs::remove_dir_all(&dir).expect("the directory goes");
        assert_eq!(stays, (false, true));
    }
}

#[cfg(test)]
mod do_tests {
    use gpui::{Action, AnyWindowHandle, App, Entity, TestAppContext};
    use kyubi_automation_proto::{ErrorCode, Request, Response};
    use kyubi_core::action_answer::DoAnswer;
    use kyubi_core::dirs::RootSource;
    use kyubi_core::network::UrlParts;
    use kyubi_ui::Stage;
    use kyubi_ui::accounts::CopySource;
    use kyubi_ui::actions::FocusNext;

    use super::{RevealInputs, STATUS_WITHHELD, handle};

    gpui::actions!(
        do_tests,
        [
            /// Puts no text in the status line.
            Quiet,
            /// Is refused by a task it starts, not before it returns.
            RefusedLater,
            /// Moves the focus, and is then refused.
            MovesThenRefused,
            /// Has no handler anywhere.
            Unhandled,
        ]
    );

    /// The text of `timeline::CopySource` with nothing selected, which the
    /// actions above are refused with.
    const NO_SOURCE: &str = "Refused: no source to copy";

    /// Dispatches `action` along the focus path once the update that runs
    /// now lets go of the window.
    fn then(window: AnyWindowHandle, action: Box<dyn Action>, cx: &mut App) {
        cx.defer(move |cx| {
            window
                .update(cx, |_, window, cx| window.dispatch_action(action, cx))
                .expect("the window");
        });
    }

    /// A window of the default preset, with the test actions' handlers.
    #[expect(
        clippy::default_trait_access,
        reason = "the preset's type is of kyubi-settings, which this crate does not depend on"
    )]
    fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Stage>) {
        cx.update(|cx| {
            kyubi_ui::init(cx, kyubi_ui::notify::Delivery::Withheld, Default::default());
        });
        let opening =
            cx.update(|cx| kyubi_ui::open_main_window(cx, kyubi_ui::WindowPresence::Shown, None));
        let (window, stage) = cx
            .foreground_executor()
            .block_test(opening)
            .expect("a window");
        let window: AnyWindowHandle = window.into();
        cx.update(|cx| {
            cx.on_action(|_: &Quiet, _| {});
            cx.on_action(move |_: &RefusedLater, cx| {
                cx.spawn(async move |cx| {
                    cx.update(|cx| then(window, CopySource.boxed_clone(), cx));
                })
                .detach();
            });
            cx.on_action(move |_: &MovesThenRefused, cx| {
                then(window, FocusNext.boxed_clone(), cx);
                then(window, CopySource.boxed_clone(), cx);
            });
        });
        cx.run_until_parked();
        (window, stage)
    }

    /// The raw ID of a panel of the preset, as `do --panel` names it.
    fn drawn(cx: &TestAppContext, stage: &Entity<Stage>) -> u64 {
        (0..8)
            .find(|id| {
                stage.read_with(cx, |stage, cx| {
                    stage.workspace().read(cx).panel_focus_handle(*id).is_some()
                })
            })
            .expect("a drawn panel")
    }

    /// What the line would answer now, without a `do` that passes it.
    fn line(cx: &TestAppContext, stage: &Entity<Stage>) -> (DoAnswer, String) {
        let now = stage.read_with(cx, |stage, cx| stage.workspace().read(cx).action_answer());
        (now.answer, now.text)
    }

    /// Sends `do` with `action` and gives the endpoint's answer.
    fn dispatch(
        cx: &mut TestAppContext,
        window: AnyWindowHandle,
        stage: &Entity<Stage>,
        action: &str,
        panel: Option<u64>,
    ) -> Response {
        dispatch_in(cx, window, stage, action, panel, RootSource::Flag)
    }

    /// [`dispatch`] in a session whose root came from `root`: a fixture
    /// session for a flag, and none for the platform's directories.
    fn dispatch_in(
        cx: &mut TestAppContext,
        window: AnyWindowHandle,
        stage: &Entity<Stage>,
        action: &str,
        panel: Option<u64>,
        root: RootSource,
    ) -> Response {
        let request = Request::Do {
            action: action.to_owned(),
            args: serde_json::Value::Null,
            panel,
        };
        let stage = stage.clone();
        let mut app = cx.to_async();
        let task = cx.foreground_executor().spawn(async move {
            let reveal = RevealInputs {
                root,
                harness: vec![UrlParts {
                    scheme: "http".to_owned(),
                    host: "127.0.0.1".to_owned(),
                    port: Some(1),
                }],
            };
            let screenshots = std::path::Path::new("unused");
            handle(request, window, &stage, screenshots, &reveal, &mut app).await
        });
        cx.run_until_parked();
        // `settle` waits a millisecond for the tasks the action started.
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(5));
        cx.run_until_parked();
        cx.foreground_executor().block_test(task)
    }

    /// A refused action answers `Refused` with its text, each time it is
    /// refused; one that refuses nothing does not answer for the refusal
    /// still in the status line.
    #[gpui::test]
    fn do_answers_refused_only_for_its_own_action(cx: &mut TestAppContext) {
        let (window, stage) = open(cx);
        let drawn = drawn(cx, &stage);
        for panel in [None, None, Some(drawn), Some(drawn)] {
            let Response::Error { code, message } =
                dispatch(cx, window, &stage, "timeline::CopySource", panel)
            else {
                panic!("a source copied with nothing selected");
            };
            assert!(matches!(code, ErrorCode::Refused), "{message}");
            assert_eq!(message, NO_SOURCE);
        }
        for quiet in ["do_tests::Quiet", "palette::Open"] {
            let answer = dispatch(cx, window, &stage, quiet, None);
            assert!(
                matches!(answer, Response::Dispatched { .. }),
                "{quiet} is dispatched, whatever was refused before"
            );
            assert_eq!(
                line(cx, &stage),
                (DoAnswer::Dispatched, NO_SOURCE.to_owned()),
                "{quiet} leaves the text in the line, passed"
            );
        }
    }

    /// Bug B58: outside a fixture session a refusal keeps its code and not
    /// its text, which can name an account or a file.
    #[gpui::test]
    fn a_refusal_has_no_text_outside_a_fixture_session(cx: &mut TestAppContext) {
        let (window, workspace) = open(cx);
        for (root, text) in [
            (RootSource::PlatformDefaults, STATUS_WITHHELD),
            (RootSource::Flag, NO_SOURCE),
        ] {
            let action = "timeline::CopySource";
            let Response::Error { code, message } =
                dispatch_in(cx, window, &workspace, action, None, root)
            else {
                panic!("a source copied with nothing selected");
            };
            assert!(matches!(code, ErrorCode::Refused), "{message}");
            assert_eq!(message, text);
        }
    }

    /// A refusal a task brings lands while the endpoint waits for idle,
    /// after it read the answer: the `do` that started the task is
    /// dispatched, and so is the next one, which passes it. A read moved
    /// behind the wait would answer `Refused` for the first.
    #[gpui::test]
    fn a_result_that_lands_after_the_read_answers_no_do(cx: &mut TestAppContext) {
        let (window, stage) = open(cx);
        let answer = dispatch(cx, window, &stage, "do_tests::RefusedLater", None);
        assert!(matches!(answer, Response::Dispatched { .. }));
        assert_eq!(
            line(cx, &stage),
            (DoAnswer::Refused, NO_SOURCE.to_owned()),
            "the refusal landed before the reply, and no `do` has passed it"
        );
        let answer = dispatch(cx, window, &stage, "do_tests::Quiet", None);
        assert!(matches!(answer, Response::Dispatched { .. }));
    }

    /// An action that only an app-wide handler takes is dispatched along a
    /// drawn panel's path too: GPUI counts global handlers as available on
    /// every path (gpui 0.3.0), and the dispatch bubbles up to them.
    #[gpui::test]
    fn an_app_wide_action_aimed_at_a_panel_is_dispatched(cx: &mut TestAppContext) {
        let (window, stage) = open(cx);
        let panel = Some(drawn(cx, &stage));
        let answer = dispatch(cx, window, &stage, "do_tests::Quiet", panel);
        assert!(matches!(answer, Response::Dispatched { .. }));
    }

    /// A request refused after the mark: the panel is drawn and does not
    /// handle the action, so nothing is dispatched. The text that was in
    /// the line is passed as any later `do` would have passed it.
    #[gpui::test]
    fn a_request_refused_after_the_mark_passes_the_line(cx: &mut TestAppContext) {
        let (window, stage) = open(cx);
        cx.update(|cx| then(window, CopySource.boxed_clone(), cx));
        assert_eq!(
            line(cx, &stage),
            (DoAnswer::Refused, NO_SOURCE.to_owned()),
            "a refusal no `do` dispatched"
        );
        let panel = Some(drawn(cx, &stage));
        let Response::Error { code, message } =
            dispatch(cx, window, &stage, "do_tests::Unhandled", panel)
        else {
            panic!("an action without a handler was dispatched");
        };
        assert!(matches!(code, ErrorCode::NotAvailable), "{message}");
        assert_eq!(
            message,
            "neither the panel's dispatch path nor the app handles the action"
        );
        assert_eq!(
            line(cx, &stage),
            (DoAnswer::Dispatched, NO_SOURCE.to_owned())
        );
        // Without a panel the focused element's path is asked (HS19-5).
        let Response::Error { code, message } =
            dispatch(cx, window, &stage, "do_tests::Unhandled", None)
        else {
            panic!("an action without a handler was dispatched");
        };
        assert!(matches!(code, ErrorCode::NotAvailable), "{message}");
    }

    /// AG-11 as the endpoint has it today, which Q331 asks the owner about:
    /// an action that moved the focus and then left a refusal is
    /// dispatched. The refusal alone is what the line would answer.
    #[gpui::test]
    fn an_action_that_moved_the_revision_answers_dispatched(cx: &mut TestAppContext) {
        let (window, stage) = open(cx);
        let before = stage.read_with(cx, Stage::revision);
        let answer = dispatch(cx, window, &stage, "do_tests::MovesThenRefused", None);
        assert!(
            matches!(
                answer,
                Response::Dispatched {
                    revision_changed: true
                }
            ),
            "moved, and not answered as refused"
        );
        assert_ne!(stage.read_with(cx, Stage::revision), before);
        assert_eq!(
            line(cx, &stage),
            (DoAnswer::Refused, NO_SOURCE.to_owned()),
            "the text came after the move"
        );
    }
}

/// Input the endpoint sends copies nothing in a session on real accounts
/// (D156), and as ever in a fixture session.
#[cfg(test)]
mod copy_tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    use gpui::{AnyWindowHandle, App, KeyBinding, TestAppContext};
    use kyubi_automation_proto::{ErrorCode, Request, Response};
    use kyubi_core::dirs::RootSource;
    use kyubi_core::network::UrlParts;
    use kyubi_ui::clipboard::{self, Clipboard, ClipboardError, ClipboardGlobal, Copied};

    use super::{RevealInputs, STATUS_WITHHELD, handle};

    gpui::actions!(
        copy_tests,
        [
            /// Copies a text and keeps what the clipboard answered.
            CopyProbe,
            /// The longer of two bindings that begin alike.
            Longer,
        ]
    );

    const REAL: RevealInputs = RevealInputs {
        root: RootSource::PlatformDefaults,
        harness: Vec::new(),
    };

    fn fixture() -> RevealInputs {
        RevealInputs {
            root: RootSource::Flag,
            harness: vec![UrlParts {
                scheme: "https".to_owned(),
                host: "harness.test".to_owned(),
                port: None,
            }],
        }
    }

    /// A clipboard that takes every copy.
    struct Taking(RefCell<Vec<String>>);

    impl Clipboard for Taking {
        fn copy(&self, text: &str, _cx: &mut App) -> Result<Copied, ClipboardError> {
            self.0.borrow_mut().push(text.to_owned());
            Ok(Copied::Made)
        }
    }

    type Outcomes = Rc<RefCell<Vec<Result<Copied, ClipboardError>>>>;

    struct Probe {
        window: AnyWindowHandle,
        stage: gpui::Entity<kyubi_ui::Stage>,
        taken: Rc<Taking>,
        outcomes: Outcomes,
    }

    #[expect(
        clippy::default_trait_access,
        reason = "the preset's type is of kyubi-settings, which this crate does not depend on"
    )]
    fn open(cx: &mut TestAppContext) -> Probe {
        cx.update(|cx| {
            kyubi_ui::init(cx, kyubi_ui::notify::Delivery::Withheld, Default::default());
        });
        let opening =
            cx.update(|cx| kyubi_ui::open_main_window(cx, kyubi_ui::WindowPresence::Shown, None));
        let (window, stage) = cx
            .foreground_executor()
            .block_test(opening)
            .expect("a window");
        let taken = Rc::new(Taking(RefCell::default()));
        let outcomes = Outcomes::default();
        cx.update(|cx| {
            let installed: Rc<dyn Clipboard> = Rc::<Taking>::clone(&taken);
            cx.set_global(ClipboardGlobal(installed));
            let kept = Rc::clone(&outcomes);
            cx.on_action(move |_: &CopyProbe, cx| {
                let outcome = clipboard::copy("probe", None, cx);
                kept.borrow_mut().push(outcome);
            });
            // The list of pending keys holds a sequence only for a longer
            // binding that acts.
            cx.on_action(|_: &Longer, _| {});
            cx.bind_keys([
                KeyBinding::new("f9", CopyProbe, None),
                KeyBinding::new("f8", CopyProbe, None),
                KeyBinding::new("f8 f7", Longer, None),
                KeyBinding::new("f6 f7", Longer, None),
                KeyBinding::new("q", CopyProbe, None),
            ]);
        });
        cx.run_until_parked();
        Probe {
            window: window.into(),
            stage,
            taken,
            outcomes,
        }
    }

    fn send(
        cx: &mut TestAppContext,
        probe: &Probe,
        request: Request,
        reveal: RevealInputs,
    ) -> Response {
        let (window, stage) = (probe.window, probe.stage.clone());
        let mut app = cx.to_async();
        let task = cx.foreground_executor().spawn(async move {
            let screenshots = std::path::Path::new("unused");
            handle(request, window, &stage, screenshots, &reveal, &mut app).await
        });
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(5));
        cx.run_until_parked();
        cx.foreground_executor().block_test(task)
    }

    fn inputs() -> [Request; 3] {
        [
            Request::Do {
                action: "copy_tests::CopyProbe".to_owned(),
                args: serde_json::Value::Null,
                panel: None,
            },
            Request::Keys {
                keys: "f9".to_owned(),
            },
            Request::Type {
                text: "q".to_owned(),
            },
        ]
    }

    /// `do`, `keys` and `type` each run the action, whose copy is refused
    /// in a session on real accounts and made in a fixture session. The
    /// user's own copy right after the answer is made in both.
    #[gpui::test]
    fn input_copies_only_in_a_fixture_session(cx: &mut TestAppContext) {
        let probe = open(cx);
        for (real, outcome) in [
            (true, Err(ClipboardError::Withheld)),
            (false, Ok(Copied::Made)),
        ] {
            for request in inputs() {
                let reveal = if real { REAL } else { fixture() };
                let answer = send(cx, &probe, request, reveal);
                assert!(matches!(answer, Response::Dispatched { .. }));
                assert_eq!(probe.outcomes.borrow_mut().split_off(0), [outcome]);
                assert_eq!(probe.taken.0.borrow_mut().split_off(0).is_empty(), real);
                cx.update(|cx| {
                    assert_eq!(clipboard::copy("the user's", None, cx), Ok(Copied::Made));
                });
                probe.taken.0.borrow_mut().clear();
            }
        }
    }

    /// Keys that begin a longer binding are dropped with the request that
    /// sent them, whether or not they have a binding of their own: nothing
    /// is copied later, and the user's next copy is made at once. In a
    /// fixture session they wait as ever.
    #[gpui::test]
    fn keys_left_waiting_are_dropped(cx: &mut TestAppContext) {
        let probe = open(cx);
        let keys = |keys: &str| Request::Keys {
            keys: keys.to_owned(),
        };
        let wait = |cx: &mut TestAppContext| {
            for _ in 0..60 {
                cx.executor().advance_clock(Duration::from_millis(50));
                cx.run_until_parked();
            }
        };
        for prefix in ["f8", "f6"] {
            let focused = cx
                .update(|cx| probe.window.update(cx, |_, window, cx| window.focused(cx)))
                .expect("the window");
            let _answer = send(cx, &probe, keys(prefix), REAL);
            let (waiting, focus) = cx
                .update(|cx| {
                    probe.window.update(cx, |_, window, cx| {
                        (window.has_pending_keystrokes(), window.focused(cx))
                    })
                })
                .expect("the window");
            assert!(!waiting, "{prefix} waits for nothing");
            assert_eq!(focus, focused, "{prefix} left the focus where it was");
            cx.update(|cx| {
                assert_eq!(clipboard::copy("the user's", None, cx), Ok(Copied::Made));
            });
            wait(cx);
            assert!(probe.outcomes.borrow().is_empty(), "{prefix} copied later");
        }
        let _answer = send(cx, &probe, keys("f8"), fixture());
        // The list of pending keys opens and holds the sequence, until a key
        // that is not part of it lets the shorter binding act.
        wait(cx);
        assert!(probe.outcomes.borrow().is_empty(), "f8 waits");
        let _answer = send(cx, &probe, keys("escape"), fixture());
        cx.run_until_parked();
        assert_eq!(*probe.outcomes.borrow(), [Ok(Copied::Made)]);
    }

    /// The log's copy answers `do` with a refusal. The window's status line
    /// says why; the reply does not hold that text, as it holds no status
    /// text outside a fixture session (AG-8, bug B58).
    #[gpui::test]
    fn the_logs_copy_is_refused_and_the_window_says_why(cx: &mut TestAppContext) {
        let probe = open(cx);
        let act = |action: &str| Request::Do {
            action: action.to_owned(),
            args: serde_json::Value::Null,
            panel: None,
        };
        let opened = send(cx, &probe, act("workspace::OpenLog"), REAL);
        assert!(matches!(opened, Response::Dispatched { .. }));
        for copy in ["log::CopySelected", "log::CopySelectedRedacted"] {
            let Response::Error { code, message } = send(cx, &probe, act(copy), REAL) else {
                panic!("{copy} was not refused");
            };
            assert!(matches!(code, ErrorCode::Refused), "{message}");
            assert_eq!(message, STATUS_WITHHELD);
            let shown = probe.stage.read_with(cx, |stage, cx| {
                stage.workspace().read(cx).action_answer().text
            });
            assert_eq!(
                shown,
                "Log records not copied: automation may not copy from real accounts"
            );
        }
    }
}

/// The endpoint keeps answering after clients that leave early: one that
/// connects and closes without a word, one that sends a request and exits
/// before its answer (a `kyubi-ctl` call that timed out), and a burst of
/// short connections, as `kyubi-ctl wait text` makes one every 200 ms.
#[cfg(test)]
mod endpoint_tests {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::time::Duration;

    use interprocess::local_socket::prelude::*;
    use interprocess::local_socket::{GenericFilePath, GenericNamespaced, Stream};
    use kyubi_automation_proto::{PROTOCOL_VERSION, Reply, Request, Response};
    use tokio::sync::mpsc;

    fn connect(endpoint: &str) -> std::io::Result<Stream> {
        if let Some(ns) = endpoint.strip_prefix("ns:") {
            Stream::connect(ns.to_ns_name::<GenericNamespaced>()?)
        } else {
            let path = endpoint.strip_prefix("fs:").unwrap_or(endpoint);
            Stream::connect(path.to_fs_name::<GenericFilePath>()?)
        }
    }

    fn send(stream: &mut Stream, request: &Request) -> std::io::Result<()> {
        let mut line = serde_json::to_string(request).map_err(std::io::Error::other)?;
        line.push('\n');
        stream.write_all(line.as_bytes())
    }

    fn read(reader: &mut BufReader<Stream>) -> std::io::Result<Response> {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        serde_json::from_str(&line).map_err(std::io::Error::other)
    }

    fn hello(token: &str) -> Request {
        Request::Hello {
            token: token.to_owned(),
            protocol_version: PROTOCOL_VERSION,
        }
    }

    /// One complete call, as `kyubi-ctl` makes it: hello, then `idle`.
    fn call(endpoint: &str, token: &str) -> std::io::Result<Response> {
        let mut stream = connect(endpoint)?;
        send(&mut stream, &hello(token))?;
        let mut reader = BufReader::new(stream);
        let Response::Hello { .. } = read(&mut reader)? else {
            return Err(std::io::Error::other("no hello"));
        };
        send(reader.get_mut(), &Request::Idle)?;
        read(&mut reader)
    }

    #[test]
    fn clients_that_leave_early_leave_the_endpoint_answering() {
        let dir =
            std::env::temp_dir().join(format!("kyubi-automation-endpoint-{}", std::process::id()));
        super::create_private_dir(&dir).expect("the directory should be creatable");
        let raw = [7u8; 32];
        let token = super::hex(&raw);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("a runtime should build");
        let (endpoint, listener) = {
            let _guard = runtime.enter();
            super::listen(&dir, std::process::id(), &raw).expect("the endpoint should listen")
        };
        let (jobs_tx, mut jobs_rx) = mpsc::channel::<super::Job>(16);
        runtime.spawn(super::accept_loop(
            listener,
            token.clone(),
            jobs_tx,
            dir.clone(),
        ));
        // The app's side: every request is answered late, as a snapshot of
        // a busy window is.
        runtime.spawn(async move {
            while let Some((_, reply)) = jobs_rx.recv().await {
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    let _gone = reply.send(Reply {
                        at: None,
                        response: Response::Done,
                    });
                });
            }
        });

        // Connects and closes without a word.
        drop(connect(&endpoint).expect("the first client should connect"));
        // Sends a request and exits before the answer, like a call that
        // timed out.
        {
            let mut stream = connect(&endpoint).expect("the second client should connect");
            send(&mut stream, &hello(&token)).expect("hello should be sent");
            send(&mut stream, &Request::Idle).expect("the request should be sent");
        }
        // A burst of short connections, closed before any answer.
        for _ in 0..30 {
            if let Ok(mut stream) = connect(&endpoint) {
                let _sent = send(&mut stream, &hello(&token));
            }
        }
        // The abandoned answers arrive while nobody reads them.
        // The sleep is built inside the runtime: its timer needs the
        // runtime's context when it is created, not only when polled.
        runtime.block_on(async { tokio::time::sleep(Duration::from_millis(500)).await });

        for _ in 0..3 {
            let answer = call(&endpoint, &token);
            let shown = answer
                .as_ref()
                .map(|r| serde_json::to_string(r).unwrap_or_default())
                .map_err(ToString::to_string);
            assert!(
                matches!(answer, Ok(Response::Done)),
                "the endpoint should still answer: {shown:?}"
            );
        }
        drop(runtime);
        let _gone = std::fs::remove_dir_all(&dir);
    }
}

/// The shell's tests of the reveal decision and its wiring (AG-5 to AG-8):
/// tested here, verified in `kyubi-core`. The homeserver names are made up.
#[cfg(test)]
mod reveal {
    use kyubi_core::dirs::{Reveal, RootSource};
    use kyubi_core::network::UrlParts;
    use kyubi_ui::logs::{FieldValue, LogText};

    use super::{
        ModelSnap, PanelModel, RevealInputs, convert_model, outline_fields, permit, shown,
        text_in_clear,
    };

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    fn fixture() -> RevealInputs {
        RevealInputs {
            root: RootSource::Flag,
            harness: vec![harness()],
        }
    }

    /// The harness homeserver `https://harness.test`, as the core compares
    /// it.
    fn harness() -> UrlParts {
        UrlParts {
            scheme: "https".to_owned(),
            host: "harness.test".to_owned(),
            port: None,
        }
    }

    #[test]
    fn only_a_fixture_session_is_given_a_permit() {
        // Bug B64: however the homeserver was typed.
        let held = names(&["https://harness.test", "https://HARNESS.test:443/"]);
        assert!(permit(&fixture(), &held, Reveal::SnapshotText).is_some());
        assert!(permit(&fixture(), &[], Reveal::Pixels).is_some());
        // AG-6: one account outside the allowlist ends it.
        for other in ["https://elsewhere.test", "http://harness.test", "no URL"] {
            let mixed = names(&["https://harness.test", other]);
            assert!(permit(&fixture(), &mixed, Reveal::SnapshotText).is_none());
        }
        let no_allowlist = RevealInputs {
            root: RootSource::Flag,
            harness: Vec::new(),
        };
        assert!(permit(&no_allowlist, &[], Reveal::LogField).is_none());
        let own_directories = RevealInputs {
            root: RootSource::PlatformDefaults,
            harness: vec![harness()],
        };
        assert!(permit(&own_directories, &[], Reveal::OsTree).is_none());
    }

    #[test]
    fn text_is_shown_only_under_a_permit_for_text() {
        let text = permit(&fixture(), &[], Reveal::SnapshotText);
        let pixels = permit(&fixture(), &[], Reveal::Pixels);
        assert_eq!(shown("hello", text.as_ref()), "hello");
        assert_eq!(shown("hello", None), "(redacted, 5 chars)");
        // AG-8: a permit for one thing shows no other.
        assert_eq!(shown("hello", pixels.as_ref()), "(redacted, 5 chars)");
        assert!(text_in_clear(text.as_ref()));
        assert!(!text_in_clear(pixels.as_ref()));
    }

    /// D175: the latest message in a navigator's row is message content.
    #[test]
    fn a_search_a_topic_and_a_profile_are_shown_only_under_a_permit_for_text() {
        let search = ModelSnap::Search {
            account: 1,
            account_label: "first".to_owned(),
            scope: "room",
            left_out: 0,
            room: Some(1),
            room_name: Some("general".to_owned()),
            query: "green tea".to_owned(),
            state: "shown",
            found: 1,
            exact: true,
            looked: 1,
            unreadable: 0,
            here: None,
            asks_depth: None,
            older: "can",
            results: vec![kyubi_ui::snapshot::FoundSnap {
                result: 1,
                accounts: vec![1],
                opens_as: 1,
                room: 1,
                sender: Some("Hana".to_owned()),
                time: 0,
                has: None,
                text: "Green tea at noon".to_owned(),
            }],
            selected: None,
        };
        let info = ModelSnap::RoomInfo {
            account: 1,
            account_label: "first".to_owned(),
            room: 1,
            room_name: "general".to_owned(),
            state: "shown",
            topic: Some("Tea and trains".to_owned()),
            has_address: true,
            joined: 1,
            invited: 0,
            encrypted: None,
            join_rule: None,
            history: None,
            role: None,
            version: None,
            key_backup: None,
        };
        let some = |text: &str| Some(text.to_owned());
        let shared_room = |name: &str, nick| kyubi_ui::snapshot::PersonRoomSnap {
            room: 2,
            name: name.to_owned(),
            account: 1,
            accounts: vec![1],
            nick,
            role: Some("user"),
            power: Some(0),
        };
        let person = ModelSnap::Person {
            account: 1,
            account_label: "first".to_owned(),
            room: 1,
            room_name: "general".to_owned(),
            user: 1,
            state: "shown",
            own: false,
            display_name: some("Hana"),
            picture: None,
            banner: None,
            verified: None,
            membership: None,
            profile: Some("answered"),
            profile_name: some("Hana on tour"),
            status: some("Out for tea"),
            pronouns: some("they/them"),
            bio: some("Likes trains"),
            time: some("09:00"),
            other_fields: 0,
            fields_open: false,
            devices: vec![kyubi_ui::snapshot::PersonDeviceSnap {
                device: 1,
                name: some("Kitchen tablet"),
                trust: "signed",
                reads: "reads",
                this: false,
                button: Some("block"),
                blocked_by: Vec::new(),
                blocking: Vec::new(),
                block_failed: Vec::new(),
            }],
            blocked: Some(false),
            block_button: Some("block"),
            devices_followed: true,
            devices_asked: None,
            names_through: None,
            rooms: vec![shared_room("gardening", some("Hana of the garden"))],
            spaces: vec![shared_room("allotments", None)],
            rooms_asked: None,
            rooms_note: some("Asking for more rooms"),
            selected: None,
            device: Some(1),
            block: Some(kyubi_ui::snapshot::BlockAskSnap {
                device: Some(1),
                act: "block",
                all: vec![1],
                others: Vec::new(),
                text: "Block it for Hana?".to_owned(),
            }),
            chat: None,
            report: None,
        };
        let text = permit(&fixture(), &[], Reveal::SnapshotText);
        for (model, words) in [
            (search, &["green tea", "Green tea", "Hana", "general"][..]),
            (info, &["Tea and trains", "general"][..]),
            (
                person,
                &[
                    "Hana",
                    "Hana on tour",
                    "Out for tea",
                    "they/them",
                    "Likes trains",
                    "09:00",
                    "Kitchen tablet",
                    "Block it for Hana?",
                    "gardening",
                    "Hana of the garden",
                    "allotments",
                    "Asking for more rooms",
                    "general",
                ][..],
            ),
        ] {
            let written = |clear| {
                serde_json::to_string(&convert_model(&model, clear)).expect("a snapshot is JSON")
            };
            for word in words {
                assert!(written(text.as_ref()).contains(word), "{word}");
                assert!(!written(None).contains(word), "{word}");
            }
        }
    }

    #[test]
    fn a_question_about_a_block_is_shown_only_under_a_permit_for_text() {
        let identity = kyubi_ui::snapshot::IdentitySnap {
            change: "reset",
            people: 1,
            holds: false,
            blockable: 1,
            asks: Some("Block all devices of Hana?".to_owned()),
        };
        let text = permit(&fixture(), &[], Reveal::SnapshotText);
        let asks = |clear| {
            super::identity_snapshot(&identity, clear)
                .asks
                .expect("a question")
        };
        assert!(asks(text.as_ref()).contains("Hana"));
        assert!(!asks(None).contains("Hana"));
    }

    #[test]
    fn a_rooms_latest_message_is_shown_only_under_a_permit_for_text() {
        let model = ModelSnap::Navigator {
            account: Some(1),
            rail: Vec::new(),
            tabs: Vec::new(),
            filter: String::new(),
            sort: "recent",
            sort_own: false,
            rows: "preview",
            create: None,
            leaving: None,
            rooms: None,
            entries: vec![kyubi_ui::snapshot::EntrySnap {
                account: 1,
                room: 1,
                name: "general".to_owned(),
                depth: 0,
                space: false,
                open: false,
                selected: false,
                marked: false,
                unread: false,
                count: 0,
                mentions: 0,
                muted: false,
                level: Some("mentions"),
                sign: Some("mentions"),
                membership: "joined",
                latest: Some("hello".to_owned()),
            }],
            report: None,
        };
        let line = |clear| match convert_model(&model, clear) {
            PanelModel::Navigator { entries, .. } => {
                entries.first().and_then(|entry| entry.latest.clone())
            }
            _ => None,
        };
        let text = permit(&fixture(), &[], Reveal::SnapshotText);
        assert_eq!(line(text.as_ref()).as_deref(), Some("hello"));
        assert_eq!(line(None).as_deref(), Some("(redacted, 5 chars)"));
    }

    #[test]
    fn a_log_value_is_shown_only_under_a_permit_for_log_fields() {
        let fields = vec![("count".to_owned(), FieldValue::Uint(3))];
        let show = names(&["count"]);
        let log = permit(&fixture(), &[], Reveal::LogField);
        let text = permit(&fixture(), &[], Reveal::SnapshotText);
        let value = |clear| {
            outline_fields(&fields, &show, clear)
                .first()
                .and_then(|field| field.value.clone())
        };
        assert_eq!(value(log.as_ref()).as_deref(), Some("3"));
        assert_eq!(value(text.as_ref()), None);
        assert_eq!(value(None), None);
    }

    /// D155: a value the ring also keeps in the clear is shown redacted,
    /// under the permit too.
    #[test]
    fn a_log_value_is_shown_redacted_even_under_a_permit() {
        let kept = LogText::with_clear("<user::3f9a>", "@seeded:example.org".to_owned().into());
        let fields = vec![("user".to_owned(), FieldValue::Str(kept))];
        let log = permit(&fixture(), &[], Reveal::LogField);
        let shown = outline_fields(&fields, &names(&["user"]), log.as_ref());
        assert_eq!(
            shown.first().and_then(|field| field.value.as_deref()),
            Some("<user::3f9a>")
        );
    }
}
