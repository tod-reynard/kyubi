// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The renderer in GPUI's test dispatcher, with a fake widget kit that
//! records the buttons it is asked for: an open poll offers a vote per
//! answer and, to its creator, an end; a closed one offers neither; an
//! edited unstable poll is drawn from its edit; a stable start's edit row
//! is hidden; JSON that holds no poll goes to the fallback with its note;
//! and a local echo is drawn as one being sent. The row's accessible label
//! is the view's, and a vote the account holds offers to take it back.

use std::cell::RefCell;
use std::sync::Arc;

use gpui::{AnyElement, IntoElement as _, SharedString, div};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::gate::Resolution;
use kyubi_feature_api::dispatch::PARSE_NOTE;
use kyubi_feature_api::registry::{ModuleEntry, Modules};
use kyubi_feature_api::render::{RenderCx, Rendered};
use kyubi_feature_api::widgets::{ButtonAction, Choice, WidgetKit};
use kyubi_feature_polls::Polls;
use kyubi_feature_polls::render::{label, render, vote_label};
use kyubi_matrix::account::facts::ServerFactsData;
use kyubi_matrix::account::polls::{EndFacts, PollRelations};
use kyubi_matrix::account::rows::{
    ContentKind, FallbackText, RowContent, RowKey, RowSource, SendState, Shield, TimelineRow,
    UserKey,
};
use serde_json::json;

const CREATOR: u64 = 1;

/// A kit that draws empty elements and records each button's part ID and
/// action.
#[derive(Default)]
struct Kit {
    buttons: RefCell<Vec<(&'static str, ButtonAction)>>,
}

impl WidgetKit for Kit {
    fn message_bubble(&self, body: AnyElement) -> AnyElement {
        body
    }

    fn sender_line(&self, _sender: SharedString) -> AnyElement {
        div().into_any_element()
    }

    fn reaction_row(&self, _reactions: &[(SharedString, usize)]) -> AnyElement {
        div().into_any_element()
    }

    fn media_thumbnail(&self, _bytes: Arc<[u8]>, _label: SharedString) -> AnyElement {
        div().into_any_element()
    }

    fn button(&self, id: &'static str, _label: SharedString, action: ButtonAction) -> AnyElement {
        self.buttons.borrow_mut().push((id, action));
        div().into_any_element()
    }

    fn choice(&self, choice: Choice) -> AnyElement {
        if let Some(action) = choice.action {
            self.buttons.borrow_mut().push((choice.id, action));
        }
        div().into_any_element()
    }
}

fn resolution() -> Resolution {
    let modules = Modules::freeze([&Polls as &'static dyn kyubi_feature_api::FeatureModule]);
    let facts = ServerFactsData {
        versions: Vec::new(),
        flags: Vec::new(),
        capabilities: Vec::new(),
        policy: NetworkPolicy::Direct,
    };
    modules
        .resolve(&mut |_m: &ModuleEntry| true, &facts, None)
        .first()
        .expect("one module")
        .1
}

fn start_content() -> serde_json::Value {
    json!({
        "org.matrix.msc3381.poll.start": {
            "question": { "org.matrix.msc1767.text": "Lunch?" },
            "kind": "org.matrix.msc3381.poll.disclosed",
            "max_selections": 1,
            "answers": [
                { "id": "a", "org.matrix.msc1767.text": "Pizza" },
                { "id": "b", "org.matrix.msc1767.text": "Soup" },
            ],
        },
    })
}

/// A row with `json` as its latest JSON, of `content`.
fn row(content: RowContent, json: Option<&str>, poll: Option<PollRelations>) -> TimelineRow {
    TimelineRow {
        time: None,
        key: RowKey(4),
        sender: Some(UserKey(CREATOR)),
        sender_name: "Carol".to_owned(),
        sender_id: Some("@carol:example.org".to_owned()),
        own: true,
        send_state: SendState::Remote,
        content,
        pool: None,
        source: json.map(|j| {
            Arc::new(RowSource {
                original: Some(Arc::from(j)),
                latest_edit: None,
                encrypted: false,
                shield: Shield::None,
                shared: None,
                html: None,
                caption_html: None,
                addressed: None,
                image: None,
                file: None,
                utd: None,
                replaces: kyubi_matrix::account::edits::Replaces::Nothing,
                unsent: None,
                emoji: Arc::default(),
            })
        }),
        pooled_html: None,
        fallback: json.map(|j| Arc::new(FallbackText::from_json(j))),
        poll: poll.map(Arc::new),
        thread: None,
        pinned: false,
        face: kyubi_matrix::account::avatars::Face::default(),
        mention: false,
        everyone: false,
        edited: false,
        reply: None,
        reactions: Vec::new(),
        readers: Vec::new(),
    }
}

fn typed() -> RowContent {
    RowContent::Typed {
        kind: ContentKind::Poll,
    }
}

fn own_relations(ends: Vec<EndFacts>) -> PollRelations {
    PollRelations {
        responses: Vec::new(),
        ends,
        own: Some(UserKey(CREATOR)),
        own_can_redact: false,
        complete: true,
    }
}

/// Renders a row and returns what the renderer answered, with the buttons
/// the kit was asked for.
fn draw(
    cx: &mut gpui::TestAppContext,
    row: &TimelineRow,
) -> (Rendered, Vec<(&'static str, ButtonAction)>) {
    let kit = Kit::default();
    let window = cx.add_empty_window();
    let rendered = window.update(|window, app| {
        let render_cx = RenderCx {
            row,
            json: row.json(),
            resolution: resolution(),
            widgets: &kit,
        };
        render(&render_cx, window, app)
    });
    (rendered, kit.buttons.into_inner())
}

#[gpui::test]
fn an_open_poll_offers_votes_and_its_creator_an_end(cx: &mut gpui::TestAppContext) {
    let json =
        json!({ "type": "org.matrix.msc3381.poll.start", "content": start_content() }).to_string();
    let (rendered, buttons) = draw(cx, &row(typed(), Some(&json), Some(own_relations(vec![]))));
    assert!(matches!(rendered, Rendered::Element(_)));
    let ids: Vec<_> = buttons.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, ["vote_0", "vote_1", "end"]);
    assert_eq!(buttons[1].1.action, "polls::Vote");
    let args: serde_json::Value =
        serde_json::from_str(buttons[1].1.args.as_deref().expect("args")).expect("json");
    assert_eq!(args, json!({ "row": 4, "answer": "b" }));
    assert_eq!(buttons[2].1.action, "polls::End");
}

#[gpui::test]
fn a_closed_poll_offers_nothing(cx: &mut gpui::TestAppContext) {
    let json =
        json!({ "type": "org.matrix.msc3381.poll.start", "content": start_content() }).to_string();
    let ended = own_relations(vec![EndFacts {
        sender: UserKey(CREATOR),
        ts: 5,
        can_redact: false,
    }]);
    let (rendered, buttons) = draw(cx, &row(typed(), Some(&json), Some(ended)));
    assert!(matches!(rendered, Rendered::Element(_)));
    assert!(buttons.is_empty(), "no vote and no end on a closed poll");
}

/// The SDK applies an edit of an unstable poll to its one row, whose latest
/// JSON is then the edit: it is drawn, not hidden.
#[gpui::test]
fn an_edited_unstable_poll_is_drawn(cx: &mut gpui::TestAppContext) {
    let edit = json!({
        "type": "org.matrix.msc3381.poll.start",
        "content": {
            "m.new_content": start_content(),
            "m.relates_to": { "rel_type": "m.replace", "event_id": "$poll:hs.test" },
        },
    })
    .to_string();
    let (rendered, buttons) = draw(cx, &row(typed(), Some(&edit), None));
    assert!(matches!(rendered, Rendered::Element(_)));
    assert_eq!(
        buttons.len(),
        2,
        "two votes, and no end without an own user"
    );
}

/// An edit of a stable start is a row of its own that the SDK does not
/// apply: it is hidden.
#[gpui::test]
fn a_stable_edit_row_is_hidden(cx: &mut gpui::TestAppContext) {
    let edit = json!({
        "type": "m.poll.start",
        "content": {
            "m.new_content": {},
            "m.relates_to": { "rel_type": "m.replace", "event_id": "$poll:hs.test" },
        },
    })
    .to_string();
    let other = RowContent::OtherMessageLike {
        event_type: "m.poll.start".to_owned(),
    };
    let (rendered, _) = draw(cx, &row(other, Some(&edit), None));
    assert!(matches!(rendered, Rendered::Hidden));
}

#[gpui::test]
fn json_without_a_poll_goes_to_the_fallback(cx: &mut gpui::TestAppContext) {
    let json = json!({ "type": "m.poll.start", "content": { "body": "hi" } }).to_string();
    let other = RowContent::OtherMessageLike {
        event_type: "m.poll.start".to_owned(),
    };
    let (rendered, _) = draw(cx, &row(other, Some(&json), None));
    assert!(matches!(
        rendered,
        Rendered::Fallback {
            note: Some(PARSE_NOTE)
        }
    ));
}

#[gpui::test]
fn a_local_echo_is_drawn_as_sending(cx: &mut gpui::TestAppContext) {
    let (rendered, buttons) = draw(cx, &row(typed(), None, None));
    assert!(matches!(rendered, Rendered::Element(_)));
    assert!(buttons.is_empty(), "a poll being sent offers nothing");
}

/// The row's label is the poll's own: what it asks, whether it is open,
/// how many voted and whether the account did; a local echo is one being
/// sent; JSON without a poll keeps the generic label.
#[test]
fn the_row_label_is_the_polls() {
    let json =
        json!({ "type": "org.matrix.msc3381.poll.start", "content": start_content() }).to_string();
    let voted = PollRelations {
        responses: vec![kyubi_matrix::account::polls::ResponseFacts {
            sender: UserKey(CREATOR),
            ts: 3,
            answers: vec!["b".to_owned()],
        }],
        ..own_relations(vec![])
    };
    assert_eq!(
        label(
            &row(typed(), Some(&json), Some(own_relations(vec![]))),
            Some(&json)
        )
        .as_deref(),
        Some("poll, open: Lunch?, 0 voted")
    );
    assert_eq!(
        label(&row(typed(), Some(&json), Some(voted)), Some(&json)).as_deref(),
        Some("poll, open: Lunch?, 1 voted, you voted")
    );
    assert_eq!(
        label(&row(typed(), None, None), None).as_deref(),
        Some("sending a poll")
    );
    let empty = json!({ "type": "m.poll.start", "content": {} }).to_string();
    assert_eq!(label(&row(typed(), Some(&empty), None), Some(&empty)), None);
    assert_eq!(vote_label("Soup", false), "Vote for Soup");
    assert_eq!(vote_label("Soup", true), "Take back your vote for Soup");
}
