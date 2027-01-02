// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi-core::send` from the shell
//! ([verification.md](../../../docs/verification.md#property-tests-in-the-shell)):
//! every focus state and every send command over a small universe, against
//! references written here from the prose of ui-and-keyboard.md's focus
//! rules and accounts-and-crypto.md's "Never sending from the wrong
//! account", independently of the specs. SA-1 to SA-6 and SA-9 to SA-12,
//! D61's thread, and SA-15, which send waits behind a confirmation.

use kyubi_core::key_pool::AcctId;
use kyubi_core::layout::AcctRef;
use kyubi_core::send::{
    ConfirmRead, ConfirmSend, FocusFacts, PanelContext, PrivacyRead, ReceiptGoes, ReceiptKind,
    ReceiptRead, ReceiptSetting, ReceiptWatch, Refusal, SendAnswer, SendContext, SendFacts,
    SendSession, TypingEnd, TypingStop, hold_send, receipt_check, receipt_goes, receipt_permit,
    send_check, typing_end, typing_step,
};
use kyubi_core::wrong_account::{ActAnswer, ActRefusal};

const BOOLS: [bool; 2] = [false, true];
const KINDS: [ReceiptKind; 2] = [ReceiptKind::Read, ReceiptKind::Typing];

/// The `acct-id` of the layout's account `account`.
fn acct_of(account: AcctRef) -> AcctId {
    AcctId::new(u128::from(account.raw()) + 0xa0)
}

/// Two accounts, two rooms, and the main timeline or one of two threads.
fn contexts() -> Vec<PanelContext> {
    let mut all = Vec::new();
    for account in [1, 2] {
        for room in [10, 11] {
            for thread in [None, Some(5), Some(6)] {
                all.push(PanelContext {
                    account: AcctRef::new(account),
                    acct: acct_of(AcctRef::new(account)),
                    room,
                    thread,
                });
            }
        }
    }
    all
}

/// Every focus state over [`contexts`]: no panel of one account and room,
/// or one of them, with each combination of the four flags.
fn focus_states() -> Vec<FocusFacts> {
    let mut panels: Vec<Option<PanelContext>> = vec![None];
    panels.extend(contexts().into_iter().map(Some));
    let mut all = Vec::new();
    for panel in panels {
        for composer_focused in BOOLS {
            for draft_nonempty in BOOLS {
                for at_tail in BOOLS {
                    for window_active in BOOLS {
                        for covered in BOOLS {
                            all.push(FocusFacts {
                                panel,
                                composer_focused,
                                draft_nonempty,
                                at_tail,
                                window_active,
                                covered,
                            });
                        }
                    }
                }
            }
        }
    }
    all
}

/// The focus rules, read from ui-and-keyboard.md: "Read receipts and typing
/// notices go only from the focused panel's account. A typing notice is
/// sent only while that panel's composer has focus and a non-empty draft. A
/// read receipt is sent only when the focused panel's timeline is at its
/// tail and the window is active." D61 adds the thread on screen.
fn focus_rules_allow(focus: FocusFacts, asked: PanelContext, kind: ReceiptKind) -> bool {
    let Some(focused) = focus.panel else {
        return false;
    };
    if focused.account != asked.account || focused.room != asked.room {
        return false;
    }
    if focused.thread != asked.thread {
        return false;
    }
    match kind {
        ReceiptKind::Typing => focus.composer_focused && focus.draft_nonempty,
        ReceiptKind::Read => focus.at_tail && focus.window_active && !focus.covered,
    }
}

#[test]
fn sa1_sa2_a_permit_exactly_under_the_focus_rules() {
    let mut issued = 0_u32;
    for focus in focus_states() {
        for asked in contexts() {
            for kind in KINDS {
                let permit = receipt_permit(focus, asked, kind);
                assert_eq!(
                    permit.is_some(),
                    focus_rules_allow(focus, asked, kind),
                    "{focus:?} {asked:?} {kind:?}"
                );
                if let Some(permit) = permit {
                    issued += 1;
                    assert_eq!(permit.account(), asked.account);
                    let own = receipt_check(permit, asked.acct).expect("its own account");
                    assert_eq!(own.room(), asked.room);
                    assert_eq!(own.thread(), asked.thread);
                    assert_eq!(own.kind(), kind);
                }
            }
        }
    }
    // Each of the 12 panels gets a typing permit under 8 of the 32 flag
    // combinations and a read permit under 4: the test is not vacuous.
    assert_eq!(issued, 12 * (8 + 4));
}

#[test]
fn sa1_a_panel_without_one_account_gets_no_permit() {
    for focus in focus_states().into_iter().filter(|f| f.panel.is_none()) {
        for asked in contexts() {
            for kind in KINDS {
                assert!(receipt_permit(focus, asked, kind).is_none());
            }
        }
    }
}

#[test]
fn sa3_at_most_one_account_holds_a_permit() {
    for focus in focus_states() {
        let mut holders = Vec::new();
        for asked in contexts() {
            for kind in KINDS {
                if receipt_permit(focus, asked, kind).is_some() && !holders.contains(&asked) {
                    holders.push(asked);
                }
            }
        }
        assert!(holders.len() <= 1, "{focus:?} permits {holders:?}");
    }
}

#[test]
fn d61_a_read_receipt_names_the_thread_on_screen() {
    let account = AcctRef::new(1);
    let reading = |thread| FocusFacts {
        panel: Some(PanelContext {
            account,
            acct: acct_of(account),
            room: 10,
            thread,
        }),
        composer_focused: false,
        draft_nonempty: false,
        at_tail: true,
        window_active: true,
        covered: false,
    };
    let ask = |focus, thread| {
        let permit = receipt_permit(
            focus,
            PanelContext {
                account,
                acct: acct_of(account),
                room: 10,
                thread,
            },
            ReceiptKind::Read,
        )?;
        receipt_check(permit, acct_of(account))
    };
    // A focused thread panel: its own thread, and neither the main timeline
    // nor another thread.
    let permit = ask(reading(Some(5)), Some(5)).expect("the thread on screen");
    assert_eq!(permit.thread(), Some(5));
    assert!(ask(reading(Some(5)), None).is_none());
    assert!(ask(reading(Some(5)), Some(6)).is_none());
    // A focused room timeline: the main timeline, and no thread.
    let permit = ask(reading(None), None).expect("the main timeline");
    assert_eq!(permit.thread(), None);
    assert!(ask(reading(None), Some(5)).is_none());
}

/// What the send-as check answers, without its permit.
#[derive(Debug, PartialEq, Eq)]
enum Expected {
    Permit(SendContext),
    NeedsConfirmation,
    Refused(Refusal),
}

/// "Never sending from the wrong account", read from accounts-and-crypto.md:
/// a refusal "when the `acct-id` is not the actor's own or the room is not
/// joined" (rule 1); "the send-as check refuses a relation whose target
/// event belongs to another context" (rule 2); and `writing.composer.confirm_send`
/// "requires a confirmation that names the account" (rule 4).
fn send_rules(
    cmd: SendFacts,
    actor: AcctId,
    joined: bool,
    confirm: ConfirmSend,
    confirmed_this_session: bool,
) -> Expected {
    if cmd.account != actor {
        return Expected::Refused(Refusal::NotOwnAccount);
    }
    if !joined {
        return Expected::Refused(Refusal::NotJoined);
    }
    if let Some(target) = cmd.relation
        && (target.account != cmd.account || target.room != cmd.room)
    {
        return Expected::Refused(Refusal::CrossContext);
    }
    let asks = match confirm {
        ConfirmSend::Never => false,
        ConfirmSend::FirstInSession => !confirmed_this_session,
        ConfirmSend::Always => true,
    };
    if asks && cmd.confirmed_for != Some(cmd.account) {
        return Expected::NeedsConfirmation;
    }
    Expected::Permit(SendContext {
        account: cmd.account,
        room: cmd.room,
    })
}

fn answered(answer: &SendAnswer) -> Expected {
    match answer {
        SendAnswer::Permit(permit) => Expected::Permit(SendContext {
            account: permit.account(),
            room: permit.room(),
        }),
        SendAnswer::NeedsConfirmation => Expected::NeedsConfirmation,
        SendAnswer::Refused(refusal) => Expected::Refused(*refusal),
    }
}

/// Every command over two accounts and two rooms: with no relation or a
/// target event in each of the four contexts, and with no confirmation or
/// one that names either account.
fn commands() -> Vec<SendFacts> {
    let accounts = [AcctId::new(0xa), AcctId::new(0xb)];
    let rooms = [1, 2];
    let mut relations: Vec<Option<SendContext>> = vec![None];
    let mut confirmations: Vec<Option<AcctId>> = vec![None];
    for account in accounts {
        confirmations.push(Some(account));
        for room in rooms {
            relations.push(Some(SendContext { account, room }));
        }
    }
    let mut all = Vec::new();
    for account in accounts {
        for room in rooms {
            for relation in &relations {
                for confirmed_for in &confirmations {
                    all.push(SendFacts {
                        account,
                        room,
                        relation: *relation,
                        confirmed_for: *confirmed_for,
                    });
                }
            }
        }
    }
    all
}

#[test]
fn sa4_sa5_sa6_the_send_as_check_follows_the_layered_rules() {
    let modes = [
        ConfirmSend::Never,
        ConfirmSend::FirstInSession,
        ConfirmSend::Always,
    ];
    let mut permits = 0_u32;
    let mut confirmations = 0_u32;
    for cmd in commands() {
        for actor in [AcctId::new(0xa), AcctId::new(0xb)] {
            for joined in BOOLS {
                for confirm in modes {
                    for confirmed in BOOLS {
                        let answer = send_check(cmd, actor, joined, confirm, confirmed);
                        let got = answered(&answer);
                        assert_eq!(
                            got,
                            send_rules(cmd, actor, joined, confirm, confirmed),
                            "{cmd:?} {actor:?} {joined} {confirm:?} {confirmed}"
                        );
                        match got {
                            Expected::Permit(context) => {
                                permits += 1;
                                assert_eq!(context.account, actor);
                            }
                            Expected::NeedsConfirmation => confirmations += 1,
                            Expected::Refused(_) => {}
                        }
                    }
                }
            }
        }
    }
    assert!(permits > 0 && confirmations > 0);
}

/// A session that has confirmed a send, or has not: the only way to the
/// first is a permitted command that carried its confirmation.
fn session(confirmed: bool) -> SendSession {
    let mut session = SendSession::unconfirmed();
    if confirmed {
        let own = AcctId::new(0xc);
        let cmd = SendFacts {
            account: own,
            room: 9,
            relation: None,
            confirmed_for: Some(own),
        };
        let answer = session.check(cmd, own, true, ConfirmRead::Value(ConfirmSend::Always));
        assert!(matches!(answer, SendAnswer::Permit(_)));
    }
    assert_eq!(session.confirmed(), confirmed);
    session
}

/// SA-11, SA-12: with a value read the session's check is the send-as
/// check for that value; an actor without settings goes by `never`; a read
/// that failed permits nothing and asks nothing, keeping the check's own
/// refusal where there is one. The session counts as confirmed afterwards
/// exactly when it did before or a confirmed command was permitted.
#[test]
fn sa11_sa12_the_session_reads_the_setting_and_notes_a_confirmation() {
    let reads = [
        ConfirmRead::Value(ConfirmSend::Never),
        ConfirmRead::Value(ConfirmSend::FirstInSession),
        ConfirmRead::Value(ConfirmSend::Always),
        ConfirmRead::Failed,
        ConfirmRead::Absent,
    ];
    let mut unread = 0_u32;
    let mut noted = 0_u32;
    for cmd in commands() {
        for actor in [AcctId::new(0xa), AcctId::new(0xb)] {
            for joined in BOOLS {
                for read in reads {
                    for confirmed in BOOLS {
                        let mut session = session(confirmed);
                        let answer = session.check(cmd, actor, joined, read);
                        let without = send_rules(cmd, actor, joined, ConfirmSend::Never, confirmed);
                        let want = match read {
                            ConfirmRead::Value(confirm) => {
                                send_rules(cmd, actor, joined, confirm, confirmed)
                            }
                            ConfirmRead::Absent => without,
                            ConfirmRead::Failed => match without {
                                Expected::Refused(refusal) => Expected::Refused(refusal),
                                _ => Expected::Refused(Refusal::SettingUnread),
                            },
                        };
                        assert_eq!(answered(&answer), want, "{cmd:?} {read:?}");
                        if want == Expected::Refused(Refusal::SettingUnread) {
                            unread += 1;
                        }
                        let permitted = matches!(answer, SendAnswer::Permit(_));
                        let carried = cmd.confirmed_for == Some(cmd.account);
                        assert_eq!(session.confirmed(), confirmed || (permitted && carried));
                        if !confirmed && session.confirmed() {
                            noted += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(unread > 0 && noted > 0);
}

/// SA-6, SA-12: under `first-in-session` the session is asked until a
/// confirmed command is permitted, and not again; a command that is
/// refused, or that names another account in its confirmation, does not
/// count.
#[test]
fn sa12_first_in_session_asks_until_a_confirmed_send_is_permitted() {
    let own = AcctId::new(0xa);
    let first = ConfirmRead::Value(ConfirmSend::FirstInSession);
    let cmd = |confirmed_for| SendFacts {
        account: own,
        room: 1,
        relation: None,
        confirmed_for,
    };
    let mut session = SendSession::unconfirmed();
    assert!(matches!(
        session.check(cmd(None), own, true, first),
        SendAnswer::NeedsConfirmation
    ));
    // A confirmation for another account, and a confirmed command that is
    // refused because the room is not joined.
    assert!(matches!(
        session.check(cmd(Some(AcctId::new(0xb))), own, true, first),
        SendAnswer::NeedsConfirmation
    ));
    assert!(matches!(
        session.check(cmd(Some(own)), own, false, first),
        SendAnswer::Refused(Refusal::NotJoined)
    ));
    // And one whose setting could not be read.
    assert!(matches!(
        session.check(cmd(Some(own)), own, true, ConfirmRead::Failed),
        SendAnswer::Refused(Refusal::SettingUnread)
    ));
    assert!(!session.confirmed());
    assert!(matches!(
        session.check(cmd(Some(own)), own, true, first),
        SendAnswer::Permit(_)
    ));
    assert!(session.confirmed());
    assert!(matches!(
        session.check(cmd(None), own, true, first),
        SendAnswer::Permit(_)
    ));
    // `always` still asks.
    assert!(matches!(
        session.check(
            cmd(None),
            own,
            true,
            ConfirmRead::Value(ConfirmSend::Always)
        ),
        SendAnswer::NeedsConfirmation
    ));
}

/// Every outcome of reading `privacy.activity.read_receipts`. The match has no
/// wildcard, so a new one is missed by the compiler and not by the test.
fn receipt_reads() -> Vec<ReceiptRead> {
    let all = [
        ReceiptRead::Value(ReceiptSetting::None),
        ReceiptRead::Value(ReceiptSetting::Private),
        ReceiptRead::Value(ReceiptSetting::Public),
        ReceiptRead::Failed,
        ReceiptRead::Absent,
    ];
    for read in &all {
        match read {
            ReceiptRead::Value(
                ReceiptSetting::None | ReceiptSetting::Private | ReceiptSetting::Public,
            )
            | ReceiptRead::Failed
            | ReceiptRead::Absent => {}
        }
    }
    all.to_vec()
}

/// Every answer of the read-only gate.
fn act_answers() -> Vec<ActAnswer> {
    let all = [
        ActAnswer::Allowed,
        ActAnswer::Private,
        ActAnswer::Withheld,
        ActAnswer::Refused(ActRefusal::ReadOnly),
        ActAnswer::Refused(ActRefusal::Unread),
    ];
    for answer in &all {
        match answer {
            ActAnswer::Allowed
            | ActAnswer::Private
            | ActAnswer::Withheld
            | ActAnswer::Refused(ActRefusal::ReadOnly | ActRefusal::Unread) => {}
        }
    }
    all.to_vec()
}

/// SA-9, from the text of D522: `none` covers every receipt, what cannot be
/// read counts as `none`, and a read-only room turns a public receipt into a
/// private one and leaves `none` as it is. A gate that holds the receipt
/// back lets none through.
#[test]
fn sa9_a_receipt_goes_no_further_than_the_setting_and_the_gate_let_it() {
    for read in receipt_reads() {
        for answer in act_answers() {
            let setting = match read {
                ReceiptRead::Value(ReceiptSetting::Private) => "private",
                ReceiptRead::Value(ReceiptSetting::Public) => "public",
                _ => "none",
            };
            let expected = match (setting, answer) {
                ("public", ActAnswer::Allowed) => ReceiptGoes::Public,
                ("public", ActAnswer::Private)
                | ("private", ActAnswer::Allowed | ActAnswer::Private) => ReceiptGoes::Private,
                _ => ReceiptGoes::Nowhere,
            };
            assert_eq!(receipt_goes(read, answer), expected, "{setting}");
        }
    }
}

/// SA-10: a typing notice is turned on only when the setting was read as
/// `true`; a notice that is on is
/// ended unless it is turned on again in the same room; and nothing is
/// turned on under a permit for a read receipt.
#[test]
fn sa10_an_unread_typing_setting_takes_its_safe_end() {
    let reads = [
        PrivacyRead::Value(true),
        PrivacyRead::Value(false),
        PrivacyRead::Failed,
        PrivacyRead::Absent,
    ];
    let panel = PanelContext {
        account: AcctRef::new(1),
        acct: acct_of(AcctRef::new(1)),
        room: 10,
        thread: None,
    };
    let focus = FocusFacts {
        panel: Some(panel),
        composer_focused: true,
        draft_nonempty: true,
        at_tail: true,
        window_active: true,
        covered: false,
    };
    for kind in KINDS {
        for read in reads {
            for on in [None, Some(10), Some(11)] {
                let permit = receipt_permit(focus, panel, kind).expect("a permit");
                let permit = receipt_check(permit, panel.acct).expect("its own account");
                let step = typing_step(on, &permit, read);
                let start = kind == ReceiptKind::Typing && read == PrivacyRead::Value(true);
                let stop = match on {
                    None => false,
                    Some(room) => !(start && room == 10),
                };
                assert_eq!(
                    (step.start, step.stop),
                    (start, stop),
                    "{kind:?} {read:?} {on:?}"
                );
            }
        }
    }
}

/// The typing notice the watch ends for `panel`, whose draft was typed in
/// and then emptied.
fn stop_for(panel: PanelContext) -> TypingStop {
    let typing = |draft_nonempty| FocusFacts {
        panel: Some(panel),
        composer_focused: true,
        draft_nonempty,
        at_tail: false,
        window_active: true,
        covered: false,
    };
    let mut watch = ReceiptWatch::idle();
    assert!(watch.step(typing(true), None, true).typing.is_some());
    watch
        .step(typing(false), None, true)
        .stop_typing
        .expect("the notice ends")
}

/// SA-16, SA-17, from D11: receipts and typing notices "go only from the
/// focused panel's account", so an actor acts for its own alone. A permit is spent by the account whose `acct-id` it names and by
/// no other, whatever the layout calls the account; and the end of a typing
/// notice ends one only in the account it names, and only when one is on.
#[test]
fn sa16_sa17_an_actor_takes_only_what_names_its_account() {
    let actors = [acct_of(AcctRef::new(1)), acct_of(AcctRef::new(2))];
    for focus in focus_states() {
        let Some(panel) = focus.panel else { continue };
        for kind in KINDS {
            for actor in actors {
                if let Some(permit) = receipt_permit(focus, panel, kind) {
                    let taken = receipt_check(permit, actor).is_some();
                    assert_eq!(taken, actor == panel.acct, "{focus:?} {kind:?}");
                }
            }
        }
    }
    for panel in contexts() {
        for actor in actors {
            for on in [None, Some(10), Some(11)] {
                let end = typing_end(on, stop_for(panel), actor);
                let want = if actor != panel.acct {
                    TypingEnd::NotOwnAccount
                } else if on.is_some() {
                    TypingEnd::End
                } else {
                    TypingEnd::NoneOn
                };
                assert!(end == want, "{on:?}");
            }
        }
    }
    // The layout's name for an account does not stand in for its `acct-id`:
    // a context that pairs one with the other's is another context.
    let ours = contexts()[0];
    let mixed = PanelContext {
        acct: actors[1],
        ..ours
    };
    let focus = FocusFacts {
        panel: Some(ours),
        composer_focused: true,
        draft_nonempty: true,
        at_tail: true,
        window_active: true,
        covered: false,
    };
    for kind in KINDS {
        assert!(receipt_permit(focus, mixed, kind).is_none());
    }
}

#[test]
fn sa5_a_relation_to_another_context_is_refused() {
    let own = AcctId::new(0xa);
    let other = AcctId::new(0xb);
    for target in [
        SendContext {
            account: other,
            room: 1,
        },
        SendContext {
            account: own,
            room: 2,
        },
    ] {
        let cmd = SendFacts {
            account: own,
            room: 1,
            relation: Some(target),
            confirmed_for: Some(own),
        };
        let answer = send_check(cmd, own, true, ConfirmSend::Never, true);
        assert!(matches!(answer, SendAnswer::Refused(Refusal::CrossContext)));
    }
}

/// SA-15 (D70): one send waits a panel, and a send that arrives never
/// takes its place. While one waits, the send that arrives is refused and
/// handed back, and the one that waited stays; with none waiting the send
/// that arrives waits and nothing is refused. Over a run of sends with
/// none answered, the first one waits throughout and every later one was
/// refused, in the order it arrived. Once the waiting send is answered,
/// the next send that has to wait is held.
#[test]
fn sa15_a_send_that_arrives_while_one_waits_is_refused() {
    let first = hold_send(None, "a reply");
    assert_eq!(first.waits, "a reply");
    assert_eq!(first.refused, None);
    let second = hold_send(Some(first.waits), "a poll vote");
    assert_eq!(second.waits, "a reply");
    assert_eq!(second.refused, Some("a poll vote"));
    let mut waiting: Option<u32> = None;
    let mut refused: Vec<u32> = Vec::new();
    for arriving in 1..=5 {
        let held = hold_send(waiting, arriving);
        refused.extend(held.refused);
        // The send that waited before the call still waits after it.
        if let Some(before) = waiting {
            assert_eq!(held.waits, before);
        }
        waiting = Some(held.waits);
    }
    assert_eq!(waiting, Some(1));
    assert_eq!(refused, [2, 3, 4, 5]);
    // The user answered the confirmation, so nothing waits any more.
    let after = hold_send(None, 6_u32);
    assert_eq!(after.waits, 6);
    assert_eq!(after.refused, None);
}

#[test]
fn sa6_a_confirmation_for_another_account_does_not_count() {
    let own = AcctId::new(0xa);
    let cmd = |confirmed_for| SendFacts {
        account: own,
        room: 1,
        relation: None,
        confirmed_for,
    };
    let other = Some(AcctId::new(0xb));
    assert!(matches!(
        send_check(cmd(other), own, true, ConfirmSend::Always, true),
        SendAnswer::NeedsConfirmation
    ));
    assert!(matches!(
        send_check(cmd(Some(own)), own, true, ConfirmSend::Always, true),
        SendAnswer::Permit(_)
    ));
    // `first-in-session` asks once: before the session's first confirmation.
    assert!(matches!(
        send_check(cmd(None), own, true, ConfirmSend::FirstInSession, false),
        SendAnswer::NeedsConfirmation
    ));
    assert!(matches!(
        send_check(cmd(None), own, true, ConfirmSend::FirstInSession, true),
        SendAnswer::Permit(_)
    ));
}
