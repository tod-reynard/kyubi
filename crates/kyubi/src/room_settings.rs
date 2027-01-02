// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Serves the account actors' room-scope settings lookups
//! ([D54](../../../docs/architecture.md#decision-records)) on the GPUI main
//! thread, where the one settings store lives. Each lookup carries the
//! room's ID, condition facts and space graph, which the actor read; the
//! store and the core's resolver answer with values only, and the actor
//! reports them to `kyubi-ui` by `RoomKey`. The room ID stays between the
//! actor and this loop: `kyubi-ui` never holds one.
//!
//! The loop also passes an account's own room settings between its actor,
//! which keeps them sealed, and the store, which reads and edits their text
//! ([D146](../../../docs/architecture.md#decision-records)). Requests are
//! served in the order they come, so an account's settings are there before
//! its first lookup.
//!
//! Before it resolves a lookup, the loop ends a timed "do not disturb" that
//! the core's `dnd_holds` says no longer holds
//! (`kyubi_ui::workspace::end_dnd_if_over`, NT-17), so a notification's
//! settings are never read through a toggle whose minutes are over.

use gpui::{App, AsyncApp, BorrowAppContext as _};
use kyubi_matrix::account::room_settings::{
    RoomChange, RoomEdit, RoomEditKind, RoomLookup, RoomRefusal, RoomReportRequest, RoomRequest,
    RoomsGiven, RoomsLookup, RoomsOwn, SpaceSetting, SpacesEdit, SpacesLookup,
};
use kyubi_matrix::storage::rooms::RoomsRead;
use kyubi_settings::edit::EditOp;
use kyubi_settings::rooms::RoomsText;
use kyubi_settings::store::{Place, Settings};
use kyubi_settings::write::{Edit, Target, WriteError};
use kyubi_ui::settings::{RoomReports, SettingsGlobal};
use tokio::sync::mpsc;
use zeroize::Zeroizing;

/// Serves every request that arrives on `requests` against the window's
/// settings store, until the route closes. Before the store is installed a
/// lookup resolves nothing, and the rest goes unanswered.
pub(crate) fn serve(mut requests: mpsc::UnboundedReceiver<RoomRequest>, cx: &mut App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Some(request) = requests.recv().await {
            // A reply nobody waits for is dropped: the actor may have
            // stopped meanwhile.
            cx.update(|cx| match request {
                RoomRequest::Lookup(lookup) => {
                    let _none_left = kyubi_ui::workspace::end_dnd_if_over(cx);
                    let values = cx.try_global::<SettingsGlobal>().map_or_else(
                        || vec![None; lookup.keys.len()],
                        |settings| values(&settings.0, &lookup),
                    );
                    let _gone = lookup.reply.send(values);
                }
                RoomRequest::Given(given) if cx.has_global::<SettingsGlobal>() => {
                    cx.update_global::<SettingsGlobal, _>(|settings, _| {
                        take(&mut settings.0, given);
                    });
                }
                RoomRequest::Edit(edit) => {
                    if let Some(settings) = cx.try_global::<SettingsGlobal>() {
                        let text = edited(&settings.0, &edit);
                        let _gone = edit.reply.send(text);
                    }
                }
                RoomRequest::EditSpaces(edit) => {
                    if let Some(settings) = cx.try_global::<SettingsGlobal>() {
                        let text = edited_spaces(&settings.0, &edit);
                        let _gone = edit.reply.send(text);
                    }
                }
                RoomRequest::Spaces(lookup) => {
                    if let Some(settings) = cx.try_global::<SettingsGlobal>() {
                        let values = in_spaces(&settings.0, &lookup);
                        let _gone = lookup.reply.send(values);
                    }
                }
                RoomRequest::Rooms(lookup) => {
                    if let Some(settings) = cx.try_global::<SettingsGlobal>() {
                        let values = in_rooms(&settings.0, &lookup);
                        let _gone = lookup.reply.send(values);
                    }
                }
                RoomRequest::Report(request) => report(&request, cx).map_or((), |()| {
                    let _gone = request.reported.send(());
                }),
                RoomRequest::Given(_) => {}
            });
        }
    })
    .detach();
}

/// What a lookup resolves to.
fn values(settings: &Settings, lookup: &RoomLookup) -> Vec<Option<serde_json::Value>> {
    match &lookup.room_id {
        Some(space) if lookup.as_space => settings.space_values(
            &lookup.account,
            space.as_str(),
            lookup.facts,
            &lookup.graph,
            &lookup.keys,
        ),
        Some(room) => settings.room_values(
            &lookup.account,
            room.as_str(),
            lookup.facts,
            &lookup.graph,
            &lookup.keys,
        ),
        None => settings.account_values(&lookup.account, &lookup.keys),
    }
}

/// What a setting is in each of an account's spaces.
fn in_spaces(settings: &Settings, lookup: &SpacesLookup) -> Vec<SpaceSetting> {
    let spaces: Vec<_> = lookup
        .spaces
        .iter()
        .map(|(id, facts)| (id.as_str(), *facts))
        .collect();
    settings
        .in_spaces(&lookup.account, &spaces, &lookup.graph, &lookup.key)
        .into_iter()
        .zip(&spaces)
        .map(|((own, applies), (space, _))| SpaceSetting {
            own,
            applies,
            beside: settings.beside_in_space(&lookup.account, space, &lookup.key),
        })
        .collect()
}

/// What a setting is in each of an account's rooms.
fn in_rooms(settings: &Settings, lookup: &RoomsLookup) -> Vec<Option<RoomsOwn>> {
    let rooms: Vec<_> = lookup
        .rooms
        .iter()
        .map(|(id, facts)| (id.as_str(), *facts))
        .collect();
    settings
        .in_rooms(&lookup.account, &rooms, &lookup.graph, &lookup.key)
        .into_iter()
        .map(|found| {
            found.map(|found| RoomsOwn {
                value: found.value,
                own: found.own,
                locked: found.locked,
                certain: found.certain,
            })
        })
        .collect()
}

/// Gives the store an account's room settings. The one error, a schema
/// missing from the build, leaves them not taken, which the actor is told by
/// the dropped answer. Old tables of rooms in the account's own settings are
/// handed to the actor with the rest (D621); ones that cannot be moved apply
/// from where they are.
fn take(settings: &mut Settings, given: RoomsGiven) {
    let rooms = match given.rooms {
        RoomsRead::Missing => RoomsText::Missing,
        RoomsRead::Text(text) => RoomsText::Text(text.to_string()),
        RoomsRead::Unread => RoomsText::Unread,
    };
    if settings.set_rooms(&given.account, rooms).is_ok() {
        let more = settings.fold_rooms(&given.account).ok().flatten();
        let _gone = given.taken.send(more.map(Zeroizing::new));
    }
}

/// The account's room settings with a change made to them, or why it is
/// refused.
fn edited(settings: &Settings, edit: &RoomEdit) -> Result<Zeroizing<String>, RoomRefusal> {
    let account = edit.account.clone();
    let id = edit.room_id.to_string();
    let target = if edit.space {
        Target::Space { account, space: id }
    } else {
        Target::Room { account, room: id }
    };
    let text = match &edit.kind {
        RoomEditKind::Clear => settings.clear_room(&edit.account, &target),
        RoomEditKind::Text(typed) => {
            let base = typed.base.as_ref().map(|base| base.as_str());
            settings.accept_room_text(&edit.account, &target, &typed.typed, base)
        }
        RoomEditKind::Change(changes) => {
            let edits: Vec<Edit> = changes.iter().map(|c| of(&target, c)).collect();
            settings.edit_rooms(&edit.account, &edits)
        }
    };
    text.map(Zeroizing::new).map_err(refusal)
}

/// The account's room settings with changes made in several spaces, or why
/// they are refused.
fn edited_spaces(settings: &Settings, edit: &SpacesEdit) -> Result<Zeroizing<String>, RoomRefusal> {
    let mut edits = Vec::new();
    for (space, changes) in &edit.changes {
        let target = Target::Space {
            account: edit.account.clone(),
            space: space.to_string(),
        };
        edits.extend(changes.iter().map(|change| of(&target, change)));
    }
    settings
        .edit_rooms(&edit.account, &edits)
        .map(Zeroizing::new)
        .map_err(refusal)
}

/// Why the store refused a change, as the actor is told.
fn refusal(refused: WriteError) -> RoomRefusal {
    match refused {
        WriteError::Conflict => RoomRefusal::Changed,
        refused => RoomRefusal::Because(refused.to_string()),
    }
}

/// A change of one setting of a room or a space, as the store takes it.
fn of(target: &Target, change: &RoomChange) -> Edit {
    Edit {
        target: target.clone(),
        condition: None,
        key: change.key.clone(),
        op: match &change.value {
            Some(value) => EditOp::Set(value.clone()),
            None => EditOp::Remove,
        },
    }
}

/// Gives the settings editor the report of a room's settings, which names no
/// room. Without a store, or when the store cannot build it, there is none
/// and the actor hears so by the dropped answer.
fn report(request: &RoomReportRequest, cx: &mut App) -> Option<()> {
    let settings = &cx.try_global::<SettingsGlobal>()?.0;
    let (id, facts, graph) = (request.room_id.as_str(), request.facts, &request.graph);
    let place = if request.space {
        Place::Space { id, facts, graph }
    } else {
        Place::Room { id, facts, graph }
    };
    let report = settings.report_room(&request.account, place).ok()?;
    cx.default_global::<RoomReports>()
        .put(&request.account, request.room, report);
    Some(())
}

#[cfg(test)]
mod tests {
    use kyubi_core::egress::NetworkPolicy;
    use kyubi_core::network::EnvFindings;
    use kyubi_core::settings::{Facts, JoinRule, Membership, SpaceGraph, System};
    use kyubi_matrix::account::room_settings::TypedText;
    use kyubi_matrix::account::rows::RoomKey;
    use kyubi_settings::schema::FileFormat;
    use kyubi_settings::store::{AccountInfo, Options};
    use serde_json::{Value, json};
    use tokio::sync::oneshot;

    use super::*;

    const ACCT: &str = "acct-00000000-0000-4000-8000-0000000000e1";
    const KEY: &str = "privacy.activity.typing_notices";

    /// A store over a new directory, which knows the account.
    fn store(name: &str) -> (Settings, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("kyubi-{name}-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the config directory");
        store_in(dir)
    }

    /// A store over what is in `dir`, which knows the account.
    fn store_in(dir: std::path::PathBuf) -> (Settings, std::path::PathBuf) {
        let mut settings = Settings::load(Options {
            config: dir.clone(),
            machine_policy: None,
            env: EnvFindings {
                whonix_workstation_file: false,
                whonix_marker_file: false,
                tails_version_file: false,
                tor_socks_vars: false,
            },
            new_file_format: FileFormat::Jsonc,
        })
        .expect("the store loads")
        .with_memory_accounts();
        settings.set_account(
            ACCT,
            AccountInfo {
                profile: "default".to_owned(),
                network: NetworkPolicy::Direct,
            },
        );
        (settings, dir)
    }

    fn facts() -> Facts {
        Facts {
            os: System::Linux,
            direct: false,
            encrypted: true,
            join_rule: JoinRule::Invite,
            membership: Membership::Join,
            low_priority: false,
            favourite: false,
            thread: false,
        }
    }

    fn give(settings: &mut Settings, rooms: RoomsRead) {
        let (taken, mut answer) = oneshot::channel();
        take(
            settings,
            RoomsGiven {
                account: ACCT.to_owned(),
                rooms,
                taken,
            },
        );
        answer.try_recv().expect("the store took them");
    }

    /// A change of [`KEY`] in the first room.
    fn to(value: Option<Value>) -> RoomEdit {
        let (reply, _answer) = oneshot::channel();
        RoomEdit {
            account: ACCT.to_owned(),
            room_id: "!one:example.org".try_into().expect("a room ID"),
            space: false,
            kind: RoomEditKind::Change(vec![RoomChange {
                key: KEY.to_owned(),
                value,
            }]),
            reply,
        }
    }

    fn look(settings: &Settings, room: &str) -> Option<Value> {
        let (reply, _answer) = oneshot::channel();
        let lookup = RoomLookup {
            account: ACCT.to_owned(),
            room_id: Some(room.try_into().expect("a room ID")),
            as_space: false,
            facts: facts(),
            graph: SpaceGraph { rooms: Vec::new() },
            keys: vec![KEY.to_owned()],
            reply,
        };
        values(settings, &lookup).remove(0)
    }

    /// The answer for an account's spaces is in the order they were asked
    /// for, each with its own value and the one that applies.
    #[test]
    fn each_space_is_answered_in_its_place() {
        const SORT: &str = "interface.navigator.sort";
        let (mut settings, dir) = store("serve-spaces");
        give(&mut settings, RoomsRead::Missing);
        let mut own = to(None);
        own.space = true;
        own.kind = RoomEditKind::Change(vec![RoomChange {
            key: SORT.to_owned(),
            value: Some(json!("name")),
        }]);
        let text = edited(&settings, &own).expect("allowed");
        give(&mut settings, RoomsRead::Text(text));
        let (reply, _answer) = oneshot::channel();
        let lookup = SpacesLookup {
            account: ACCT.to_owned(),
            spaces: ["!two:example.org", "!one:example.org"]
                .map(|id| (id.try_into().expect("a room ID"), facts()))
                .to_vec(),
            graph: SpaceGraph { rooms: Vec::new() },
            key: SORT.to_owned(),
            reply,
        };
        let found = in_spaces(&settings, &lookup);
        let shape: Vec<_> = found.into_iter().map(|f| (f.own, f.applies)).collect();
        assert_eq!(
            shape,
            [(None, None), (Some(json!("name")), Some(json!("name"))),]
        );
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// What a space's table holds beside a plain value is told too: a value
    /// under a condition, and a part that could not be read.
    #[test]
    fn a_space_tells_what_else_its_table_holds() {
        const KEEP_OUT: &str = "writing.several_rooms.keep_out";
        let one = |table: &str| format!(r#"{{ "spaces": {{ "!one:example.org": {table} }} }}"#);
        for (text, own, beside) in [
            (one("{}"), None, vec![]),
            (
                one(r#"{ "writing.several_rooms.keep_out": true }"#),
                Some(true),
                vec![],
            ),
            (
                one(r#"{ "writing.several_rooms.keep_out": "yes" }"#),
                None,
                vec![None],
            ),
            (one("7"), None, vec![None]),
            (r#"{ "spaces": 7 }"#.to_owned(), None, vec![None]),
            (
                one(r#"{ "[encrypted]": { "writing.several_rooms.keep_out": true } }"#),
                None,
                vec![Some(json!(true))],
            ),
            (
                one(r#"{ "[encrypted]": { "writing.several_rooms.keep_out": 7 } }"#),
                None,
                vec![None],
            ),
        ] {
            let (mut settings, dir) = store("serve-beside");
            give(&mut settings, RoomsRead::Text(text.clone().into()));
            let (reply, _answer) = oneshot::channel();
            let lookup = SpacesLookup {
                account: ACCT.to_owned(),
                spaces: vec![("!one:example.org".try_into().expect("a room ID"), facts())],
                graph: SpaceGraph { rooms: Vec::new() },
                key: KEEP_OUT.to_owned(),
                reply,
            };
            let found = in_spaces(&settings, &lookup).remove(0);
            assert_eq!(found.beside, beside, "{text}");
            if beside.is_empty() {
                assert_eq!(found.own, own.map(|own| json!(own)), "{text}");
            }
            let _removed = std::fs::remove_dir_all(&dir);
        }
    }

    /// A change is made to the text the store holds and applies to its room
    /// once the actor gives it back; a lost file refuses it.
    #[test]
    fn a_change_applies_once_it_is_given_back() {
        let (mut settings, dir) = store("serve-rooms");
        edited(&settings, &to(Some(json!(true)))).expect_err("not given");
        give(&mut settings, RoomsRead::Missing);
        let without = look(&settings, "!one:example.org");
        assert_eq!(without, Some(json!(false)), "the default");

        let text = edited(&settings, &to(Some(json!(true)))).expect("allowed");
        assert_eq!(look(&settings, "!one:example.org"), without);
        give(&mut settings, RoomsRead::Text(text));
        assert_eq!(look(&settings, "!one:example.org"), Some(json!(true)));
        assert_eq!(look(&settings, "!two:example.org"), without);

        let text = edited(&settings, &to(None)).expect("allowed");
        give(&mut settings, RoomsRead::Text(text));
        assert_eq!(look(&settings, "!one:example.org"), without);

        let refused =
            edited(&settings, &to(Some(json!("!one:example.org")))).expect_err("no boolean");
        let RoomRefusal::Because(refused) = refused else {
            panic!("nothing was changed meanwhile");
        };
        assert!(
            !refused.contains("example.org"),
            "names no value: {refused}"
        );
        // A typed text replaces the one it started from, and no other.
        let typed = |typed: &str, base: &str| RoomEdit {
            kind: RoomEditKind::Text(TypedText {
                typed: Zeroizing::new(typed.to_owned()),
                base: Some(Zeroizing::new(base.to_owned())),
            }),
            ..to(None)
        };
        let target = Target::Room {
            account: to(None).account,
            room: to(None).room_id.to_string(),
        };
        let base = settings.draft(&target).expect("a draft").text;
        edited(&settings, &typed("{}", &base)).expect("unchanged");
        let changed = edited(&settings, &typed("{}", "{ /* older */ }"));
        assert_eq!(changed, Err(RoomRefusal::Changed));
        give(&mut settings, RoomsRead::Unread);
        edited(&settings, &to(Some(json!(true)))).expect_err("lost");
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// Old tables of rooms in the account's own settings are handed over to
    /// be sealed, and go once that is done. A typed text takes the place of
    /// a room's settings, and one with a mistake is refused.
    #[test]
    fn old_tables_and_typed_texts_are_taken() {
        let (settings, dir) = store("serve-texts");
        drop(settings);
        let folder = dir.join("accounts").join(ACCT);
        std::fs::create_dir_all(&folder).expect("the old directory");
        let old = format!(r#"{{ "rooms": {{ "!one:example.org": {{ "{KEY}": true }} }} }}"#);
        std::fs::write(folder.join("settings.jsonc"), old).expect("the old file");
        let (mut settings, dir) = store_in(dir);
        let more = |settings: &mut Settings, rooms| {
            let (taken, mut answer) = oneshot::channel();
            let account = ACCT.to_owned();
            let given = RoomsGiven {
                account,
                rooms,
                taken,
            };
            take(settings, given);
            answer.try_recv().expect("the store took them")
        };
        let text = more(&mut settings, RoomsRead::Missing).expect("a text to seal");
        assert_eq!(look(&settings, "!one:example.org"), Some(json!(true)));
        assert!(more(&mut settings, RoomsRead::Text(text)).is_none());
        assert_eq!(look(&settings, "!one:example.org"), Some(json!(true)));

        let typed = |typed: &str| RoomEdit {
            kind: RoomEditKind::Text(TypedText {
                typed: Zeroizing::new(typed.to_owned()),
                base: None,
            }),
            ..to(None)
        };
        let text = edited(&settings, &typed("{ /* mine */ }")).expect("taken");
        assert!(text.contains("mine"));
        more(&mut settings, RoomsRead::Text(text));
        assert_eq!(look(&settings, "!one:example.org"), Some(json!(false)));
        edited(&settings, &typed("{")).expect_err("a mistake");
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// A room and a space of one ID are reported and reset apart: the report
    /// goes to the asker's room key, and a reset takes away what that one
    /// sets and nothing of the other.
    #[gpui::test]
    fn a_report_and_a_reset_are_of_the_one_asked_for(cx: &mut gpui::TestAppContext) {
        let (mut settings, dir) = store("report-rooms");
        let one = |space, kind| RoomEdit {
            space,
            kind,
            ..to(Some(json!(true)))
        };
        let set = || {
            RoomEditKind::Change(vec![RoomChange {
                key: KEY.to_owned(),
                value: Some(json!(true)),
            }])
        };
        give(&mut settings, RoomsRead::Missing);
        for space in [false, true] {
            let text = edited(&settings, &one(space, set())).expect("allowed");
            give(&mut settings, RoomsRead::Text(text));
        }
        let own = |settings: Settings, cx: &mut gpui::TestAppContext| {
            cx.update(|cx| {
                cx.set_global(SettingsGlobal(settings));
                let own = [false, true].map(|space| {
                    let (reported, _answer) = oneshot::channel();
                    let request = RoomReportRequest {
                        account: ACCT.to_owned(),
                        room: RoomKey(u64::from(space)),
                        room_id: "!one:example.org".try_into().expect("a room ID"),
                        space,
                        facts: facts(),
                        graph: SpaceGraph { rooms: Vec::new() },
                        reported,
                    };
                    report(&request, cx).expect("a report");
                    let made = cx.global::<RoomReports>().get(ACCT, request.room);
                    let made = made.expect("under its key");
                    assert_eq!(made.space, space);
                    made.settings[KEY].own.clone()
                });
                (own, cx.remove_global::<SettingsGlobal>().0)
            })
        };
        let (both, mut settings) = own(settings, cx);
        assert_eq!(both, [Some(json!(true)), Some(json!(true))]);
        let text = edited(&settings, &one(true, RoomEditKind::Clear)).expect("cleared");
        give(&mut settings, RoomsRead::Text(text));
        let (left, mut settings) = own(settings, cx);
        assert_eq!(left, [Some(json!(true)), None]);
        let text = edited(&settings, &one(false, RoomEditKind::Clear)).expect("cleared");
        give(&mut settings, RoomsRead::Text(text));
        assert_eq!(own(settings, cx).0, [None, None]);
        let _removed = std::fs::remove_dir_all(&dir);
    }
}
