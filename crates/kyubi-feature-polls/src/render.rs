// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The renderer of poll rows: the unstable start the SDK shows as a poll
//! (`ContentKind::Poll`) and the stable start it keeps as `Other`
//! (`m.poll.start`). It draws a [`PollView`] with the widget kit; every
//! count and every offer on it is the core's answer (D15). Each button is a
//! named action (D25): `polls::Vote` with the row and the answer's ID, which
//! toggles that answer, and `polls::End` with the row. The row's accessible
//! label is [`label`], the view's own.

use gpui::{
    App, FontWeight, IntoElement as _, ParentElement as _, SharedString, Styled as _, Window, div,
    rems,
};
use kyubi_feature_api::dispatch::PARSE_NOTE;
use kyubi_feature_api::render::{RenderCx, Rendered};
use kyubi_feature_api::widgets::{ButtonAction, Choice, WidgetKit};
use kyubi_matrix::account::rows::{RowContent, TimelineRow};

use crate::convert::PollView;

/// The part IDs of the vote buttons, one per answer a poll can have
/// (`kyubi_core::poll::MAX_ANSWERS`): the kit takes static IDs, and an
/// answer is named by its position, never its ID or text.
const VOTE_IDS: [&str; 20] = [
    "vote_0", "vote_1", "vote_2", "vote_3", "vote_4", "vote_5", "vote_6", "vote_7", "vote_8",
    "vote_9", "vote_10", "vote_11", "vote_12", "vote_13", "vote_14", "vote_15", "vote_16",
    "vote_17", "vote_18", "vote_19",
];

/// The JSON arguments of a `polls::Vote` button.
fn vote_args(row: &TimelineRow, answer: &str) -> String {
    serde_json::json!({ "row": row.key.0, "answer": answer }).to_string()
}

/// The line under the answers: whether it ended, whether the results wait
/// for the end, how many voted, and whether responses may be missing.
pub fn status_line(view: &PollView) -> String {
    let mut parts: Vec<String> = Vec::new();
    if view.closed {
        parts.push("Poll ended".to_owned());
    } else if !view.visible {
        parts.push("Results show when the poll ends".to_owned());
    }
    if let Some(voters) = view.voters {
        parts.push(if voters == 1 {
            "1 vote".to_owned()
        } else {
            format!("{voters} votes")
        });
    }
    if !view.complete {
        parts.push("some responses may be missing".to_owned());
    }
    parts.join(" · ")
}

/// The text beside an answer: its count where results show, and a mark
/// where the account's own vote counts for it.
pub fn answer_line(text: &str, votes: Option<usize>, mine: bool) -> String {
    let mut line = text.to_owned();
    if let Some(votes) = votes {
        line = format!("{line} · {votes}");
    }
    if mine {
        line.push_str(" · your vote");
    }
    line
}

/// What a vote button says: a vote is toggled, so an answer the account's
/// vote counts for offers to take it back.
pub fn vote_label(text: &str, mine: bool) -> String {
    if mine {
        format!("Take back your vote for {text}")
    } else {
        format!("Vote for {text}")
    }
}

/// An answer's share of the voters in whole percent, where both are shown
/// and anyone voted. With several choices a voter the shares add up to more
/// than the whole.
pub fn share(votes: Option<usize>, voters: Option<usize>) -> Option<u8> {
    let (votes, voters) = (votes?, voters?);
    let percent = votes.checked_mul(100)?.checked_div(voters)?;
    Some(u8::try_from(percent).unwrap_or(100).min(100))
}

/// Draws a view.
pub fn draw(row: &TimelineRow, view: &PollView, kit: &dyn WidgetKit) -> gpui::AnyElement {
    let answers = view.answers.iter().zip(VOTE_IDS).map(|(answer, id)| {
        let share = share(answer.votes, view.voters);
        let line = answer_line(&answer.text, answer.votes, answer.mine);
        kit.choice(Choice {
            id,
            text: SharedString::from(answer.text.clone()),
            label: SharedString::from(if view.closed {
                line
            } else {
                format!("{line}. {}", vote_label(&answer.text, answer.mine))
            }),
            detail: answer.votes.map(|votes| {
                SharedString::from(match share {
                    Some(share) => format!("{share}% ({votes})"),
                    None => votes.to_string(),
                })
            }),
            share,
            chosen: answer.mine,
            several: view.several,
            action: (!view.closed).then(|| ButtonAction {
                action: "polls::Vote",
                args: Some(vote_args(row, &answer.id)),
            }),
        })
    });
    let mut body = div()
        .flex()
        .flex_col()
        .gap(rems(7. / 16.))
        .child(kit.sender_line(SharedString::from(row.sender_name.clone())))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(view.question.clone()),
        )
        .children(answers);
    let mut foot = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(rems(8. / 16.))
        .child(div().text_sm().opacity(0.75).child(status_line(view)));
    if view.may_end {
        foot = foot.child(kit.button(
            "end",
            SharedString::from("End poll"),
            ButtonAction {
                action: "polls::End",
                args: Some(serde_json::json!({ "row": row.key.0 }).to_string()),
            },
        ));
    }
    body = body.child(foot);
    kit.message_bubble(body.into_any_element())
}

/// Whether a row is an edit of a stable start that the SDK keeps as a row
/// of its own: an `Other` row whose content replaces another event.
pub fn is_unapplied_edit(row: &TimelineRow) -> bool {
    matches!(row.content, RowContent::OtherMessageLike { .. })
        && row.fallback.as_deref().is_some_and(|f| f.replaces)
}

/// The accessible label of a poll's row, after its sender: the view's
/// (`PollView::label`), or what the row shows while it is sent. `None`
/// for a row whose JSON holds no poll, which keeps the generic label.
pub fn label(row: &TimelineRow, json: Option<&str>) -> Option<String> {
    if is_unapplied_edit(row) {
        return None;
    }
    match json {
        None => Some("sending a poll".to_owned()),
        Some(json) => PollView::of_row(row, json).map(|view| view.label()),
    }
}

/// The renderer registered for both start types.
pub fn render(cx: &RenderCx<'_>, _window: &mut Window, _app: &mut App) -> Rendered {
    let row = cx.row;
    // An edit of a stable start reaches the timeline as its own `Other`
    // row; the SDK does not apply it, and the row is hidden (Limits of the
    // module path). An edited unstable poll is one `Poll` row whose latest
    // JSON is the edit, and it is drawn from that.
    if is_unapplied_edit(row) {
        return Rendered::Hidden;
    }
    let Some(json) = cx.json else {
        // A local echo: the SDK holds no JSON until the server echoes it.
        let body = div()
            .flex()
            .flex_col()
            .child(
                cx.widgets
                    .sender_line(SharedString::from(row.sender_name.clone())),
            )
            .child(div().child("Sending a poll…"))
            .into_any_element();
        return Rendered::Element(cx.widgets.message_bubble(body));
    };
    match PollView::of_row(row, json) {
        Some(view) => Rendered::Element(draw(row, &view, cx.widgets)),
        None => Rendered::Fallback {
            note: Some(PARSE_NOTE),
        },
    }
}
