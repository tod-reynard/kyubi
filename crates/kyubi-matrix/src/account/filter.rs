// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The timeline filter an account's timelines are built with
//! ([features-and-mscs.md, Timeline filter composition](../../../../docs/features-and-mscs.md#timeline-filter-composition)).
//!
//! The filter has three terms. Term 1 is matrix-sdk-ui's
//! `default_event_filter`, a library call made here. Terms 2 and 3, the
//! active modules' claims and the generic fallback with its deny list, are
//! `kyubi_core::timeline::admits` over a [`ClaimSet`] (D15, EF-1 to EF-9).
//! This module converts each event into the core's [`EventFacts`] and ors
//! the two answers, in that order.
//!
//! The actor never sees a module. `kyubi-ui` computes the claim set of a
//! timeline's (account, room) from the modules' event types and the
//! resolved gates, and sends it in `Command::OpenTimeline` as a
//! [`TimelineClaims`]. The actor builds the closure around it here, since
//! only this crate sees the SDK's event types.

use std::sync::Arc;

use kyubi_core::registry::EventKind;
use kyubi_core::timeline::{ClaimSet, EventFacts, admits, claim_set};
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::room_version_rules::RoomVersionRules;
use matrix_sdk_ui::timeline::default_event_filter;

/// The claim set a timeline is built with. Two values are the same claim
/// set exactly when they share it: `kyubi-ui` makes a new one when a gate
/// change alters the modules active for the room, and the actor rebuilds
/// an open timeline when it is sent a new one.
#[derive(Clone)]
pub struct TimelineClaims(Arc<ClaimSet>);

impl TimelineClaims {
    /// The claim set `claims`.
    pub fn new(claims: ClaimSet) -> Self {
        Self(Arc::new(claims))
    }

    /// The claim set with no module: terms 2 and 3 admit what the generic
    /// fallback draws, and deny the protocol table.
    pub fn none() -> Self {
        Self::new(claim_set(&[], &[]))
    }

    /// Whether two values are the same claim set.
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// The claim set.
    pub fn claims(&self) -> &ClaimSet {
        &self.0
    }
}

impl std::fmt::Debug for TimelineClaims {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TimelineClaims")
    }
}

/// The facts of an event that terms 2 and 3 read: its kind and its type
/// string, as ruma reports them.
pub fn event_facts(event: &AnySyncTimelineEvent) -> EventFacts {
    EventFacts {
        kind: match event {
            AnySyncTimelineEvent::MessageLike(_) => EventKind::MessageLike,
            AnySyncTimelineEvent::State(_) => EventKind::State,
        },
        event_type: event.event_type().to_string(),
    }
}

/// Whether a timeline built with `claims` admits `event`: term 1, else
/// terms 2 and 3 as the core decides them.
pub fn admitted(event: &AnySyncTimelineEvent, rules: &RoomVersionRules, claims: &ClaimSet) -> bool {
    default_event_filter(event, rules) || admits(&event_facts(event), claims)
}

/// The filter closure for `TimelineBuilder::event_filter`.
pub fn compose(
    claims: TimelineClaims,
) -> impl Fn(&AnySyncTimelineEvent, &RoomVersionRules) -> bool + Send + Sync + 'static {
    move |event, rules| admitted(event, rules, claims.claims())
}
