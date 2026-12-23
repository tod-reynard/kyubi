// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The broadcast module's declaration: active wherever its flag is on, one
//! action with a key, a palette entry and a command, and what `/broadcast`
//! and the action's arguments ask of the view host.

use kyubi_core::egress::NetworkPolicy;
use kyubi_feature_api::FeatureModule as _;
use kyubi_feature_api::command_line;
use kyubi_feature_api::registry::{CoreDefaults, ModuleEntry, Modules};
use kyubi_feature_broadcast::{BROADCAST_FLAG, Broadcast, ID, Open};
use kyubi_matrix::account::facts::ServerFactsData;

fn modules() -> Modules {
    Modules::freeze([&Broadcast as &'static dyn kyubi_feature_api::FeatureModule])
}

/// The action `/broadcast <rest>` dispatches, or why it is refused.
fn typed(rest: &str) -> Result<Open, String> {
    let command = Broadcast
        .composer_commands()
        .first()
        .expect("the module's command");
    assert!(command.keeps_draft, "cancelling keeps what was written");
    // As the composer reads a draft whose name ends behind `/broadcast`.
    let given = command_line::read(&command.spec, &rest.into(), 0).map_err(|wrong| wrong.text)?;
    let action = (command.parse)(&given).map_err(|refused| refused.0.to_owned())?;
    Ok(action
        .as_any()
        .downcast_ref::<Open>()
        .expect("broadcast::Open")
        .clone())
}

#[test]
fn the_module_is_active_exactly_where_its_flag_is_on() {
    let modules = modules();
    for policy in [
        NetworkPolicy::Tor,
        NetworkPolicy::TorExternal,
        NetworkPolicy::Proxy,
        NetworkPolicy::Direct,
    ] {
        for flag in [false, true] {
            let facts = ServerFactsData {
                versions: vec![(1, 1)],
                flags: Vec::new(),
                capabilities: Vec::new(),
                policy,
            };
            let answers = modules.resolve(&mut |_: &ModuleEntry| flag, &facts, None);
            let (id, resolution) = answers.first().expect("one module");
            assert_eq!(*id, ID);
            assert_eq!(resolution.active, flag);
        }
    }
    assert_eq!(BROADCAST_FLAG.metas[0].key, "features.broadcast");
}

#[test]
fn the_declaration_passes_the_startup_checks() {
    let modules = modules();
    modules.check_declarations().expect("the gate and the flag");
    modules
        .check(&CoreDefaults::default(), true)
        .expect("no clash with itself");
    let [binding] = Broadcast.keybindings() else {
        panic!("one binding");
    };
    assert_eq!(binding.action, "broadcast::Open");
}

#[test]
fn the_command_reads_its_flags_and_keeps_the_message_as_written() {
    let plain = typed("Hello\nall --group").expect("a message");
    assert_eq!(plain.text.as_deref(), Some("Hello\nall --group"));
    assert!(plain.request().to.is_none(), "the picker opens");

    let flagged = typed("--group --open Hello").expect("a message");
    assert_eq!(flagged.text.as_deref(), Some("Hello"));
    let to = flagged.request().to.expect("the open panels");
    assert!(to.group && to.open && !to.shown);

    let dashes = typed("-- --group is a flag").expect("a message");
    assert_eq!(dashes.text.as_deref(), Some("--group is a flag"));
    assert!(dashes.request().to.is_none());

    // A letter does for each flag, and part of a name for the name.
    let short = typed("-go --sh Hello").expect("a message");
    let to = short.request().to.expect("the open panels");
    assert!(to.group && to.open && to.shown);
}

#[test]
fn a_command_with_no_message_or_an_unknown_flag_is_refused() {
    for rest in ["", "   ", "--group", "--group  ", "--"] {
        let why = typed(rest).expect_err("nothing to send");
        assert_eq!(why, "write <message> behind it", "{rest:?}");
    }
    let why = typed("--all Hello").expect_err("an unknown flag");
    assert!(why.contains("--shown"), "{why}");
}

/// The action's own form, as `kyubi-ctl do` writes it; its `Debug` names no
/// text.
#[test]
fn the_action_takes_its_arguments_and_prints_no_text() {
    let open: Open =
        serde_json::from_str(r#"{"text":"secret","shown":true}"#).expect("the arguments");
    assert!(open.request().to.is_some_and(|to| to.shown && !to.group));
    let draft: Open = serde_json::from_str("{}").expect("no arguments");
    assert_eq!(draft.request().text, None);
    assert!(!format!("{open:?} {:?}", open.request()).contains("secret"));
}
