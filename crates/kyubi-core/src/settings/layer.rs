// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Layers: what one file section contributes, the key that orders it, the
//! conditions of a condition block, and whether a layer may set a setting.
//!
//! `kyubi-settings` builds one [`Layer`] for each section it read: a scope's
//! plain values, or one of its condition blocks. It labels the layer with a
//! [`LayerKey`] and never with a trust or a position: the core orders the
//! layers by [`key_rank`] (SR-7) and derives their trust (SR-13).
use super::order::SafeOrder;
use super::value::{Value, ValueModel, same_members_of};
#[cfg(verus_only)]
use super::value::{entries_model, is_empty_set, lemma_list_view, same_members};
use crate::keys::System;
use vstd::prelude::*;

verus! {

/// The place of a scope in the precedence order, `default` lowest.
pub open spec fn scope_rank(scope: Scope) -> int {
    match scope {
        Scope::Default => 0,
        Scope::Application => 1,
        Scope::Profile => 2,
        Scope::Account => 3,
        Scope::Space => 4,
        Scope::Room => 5,
        Scope::Session => 6,
        Scope::Policy => 7,
    }
}

/// The scopes a file may set a value at, `application` to `room`: the scopes
/// a max scope ranks.
pub open spec fn file_scope(scope: Scope) -> bool {
    scope is Application || scope is Profile || scope is Account || scope is Space || scope is Room
}

/// SR-2. Whether `scope` is narrower than the max scope `max`: a file scope
/// that comes after `max` in the precedence order.
pub open spec fn narrower(scope: Scope, max: Scope) -> bool {
    file_scope(scope) && scope_rank(scope) > scope_rank(max)
}

/// The place of a source among the layers of one scope and chain position.
/// Within the `session` scope the command line comes before the UI's toggles,
/// and within `policy` the user's lock file, then the machine file, then the
/// derived policy values (SR-4).
pub open spec fn source_rank(source: Source) -> int {
    match source {
        Source::BuiltIn => 0,
        Source::File => 1,
        Source::Sync => 2,
        Source::CommandLine => 3,
        Source::Session => 4,
        Source::MachinePolicy => 5,
        Source::Derived => 6,
    }
}

/// Whether a scope is in a set of scopes.
pub open spec fn in_scopes(set: ScopeSet, scope: Scope) -> bool {
    match scope {
        Scope::Default => set.default,
        Scope::Application => set.application,
        Scope::Profile => set.profile,
        Scope::Account => set.account,
        Scope::Space => set.space,
        Scope::Room => set.room,
        Scope::Session => set.session,
        Scope::Policy => set.policy,
    }
}

/// SR-18. Whether a join rule makes a room public: every rule but `invite`,
/// `knock`, `restricted` and `knock_restricted`, an unknown rule included.
pub open spec fn is_public(rule: JoinRule) -> bool {
    !(rule is Invite || rule is Knock || rule is Restricted || rule is KnockRestricted)
}

/// SR-18. Whether every condition of a block holds for a context's facts
/// (configuration.md, *The initial set*). `[os=linux]`, `[os=macos]` and
/// `[os=windows]` hold on the system they name (D530).
pub open spec fn cond_holds(conditions: CondSet, facts: Facts) -> bool {
    &&& conditions.dm ==> facts.direct
    &&& conditions.encrypted ==> facts.encrypted
    &&& conditions.favourite ==> facts.favourite
    &&& conditions.invite ==> facts.membership is Invite
    &&& conditions.low_priority ==> facts.low_priority
    &&& conditions.linux ==> facts.os is Linux
    &&& conditions.macos ==> facts.os is MacOs
    &&& conditions.windows ==> facts.os is Windows
    &&& conditions.public ==> is_public(facts.join_rule)
    &&& conditions.thread ==> facts.thread
}

/// SR-18. `block_applies`: a layer of plain values always applies, and a
/// condition block applies when all its conditions hold.
pub open spec fn applies(key: LayerKey, facts: Facts) -> bool {
    match key.condition {
        None => true,
        Some(conditions) => cond_holds(conditions, facts),
    }
}

/// SR-14. Whether a block has a condition of a room or a panel: every
/// condition but the three of the operating system (D530).
///
/// The pattern names every condition and has no `..`, so a condition added to
/// [`CondSet`] does not verify until it is placed here. One left out would
/// count as no condition of a room, and `[new][os=linux]` could then set what
/// no room may.
pub open spec fn asks_room(conditions: CondSet) -> bool {
    let CondSet {
        dm,
        encrypted,
        favourite,
        invite,
        low_priority,
        linux: _,
        macos: _,
        windows: _,
        public,
        thread,
    } = conditions;
    dm || encrypted || favourite || invite || low_priority || public || thread
}

/// SR-14. Whether a block asks for the operating system alone: it has such a
/// condition, and none of a room or a panel (D530). A set without any
/// condition, which no file can write, does not.
pub open spec fn system_alone(conditions: CondSet) -> bool {
    (conditions.linux || conditions.macos || conditions.windows) && !asks_room(conditions)
}

/// SR-14. Whether a layer is a condition block that may hold only settings
/// whose max scope is `room`: every block but one that asks for the
/// operating system alone.
pub open spec fn room_block(condition: Option<CondSet>) -> bool {
    match condition {
        None => false,
        Some(conditions) => !system_alone(conditions),
    }
}

/// SR-18. Whether a block has two of the three conditions of the operating
/// system, so that it holds nowhere (D530).
pub open spec fn spec_never_holds(conditions: CondSet) -> bool {
    bit(conditions.linux) + bit(conditions.macos) + bit(conditions.windows) >= 2
}

/// SR-13, SR-18. Whether a block holds a condition another member of the room
/// can make hold: `[dm]`, `[encrypted]`, `[public]` or `[invite]`. The
/// operating system is none (D530). The pattern names every condition, as in
/// [`asks_room`]: one left out would count as trusted.
pub open spec fn cond_untrusted(conditions: CondSet) -> bool {
    let CondSet {
        dm,
        encrypted,
        favourite: _,
        invite,
        low_priority: _,
        linux: _,
        macos: _,
        windows: _,
        public,
        thread: _,
    } = conditions;
    dm || encrypted || public || invite
}

/// One when the flag is set.
pub open spec fn bit(flag: bool) -> int {
    if flag {
        1
    } else {
        0
    }
}

/// SR-7. The number of conditions in a block.
pub open spec fn cond_count(conditions: CondSet) -> int {
    bit(conditions.dm) + bit(conditions.encrypted) + bit(conditions.favourite) + bit(
        conditions.invite,
    ) + bit(conditions.low_priority) + bit(conditions.linux) + bit(conditions.macos) + bit(
        conditions.windows,
    ) + bit(conditions.public) + bit(conditions.thread)
}

/// SR-7. Whether block `a` comes before block `b` by their alphabetically
/// sorted lists of condition names, compared in turn. The names in
/// alphabetical order are `dm`, `encrypted`, `favourite`, `invite`,
/// `low_priority`, `os=linux`, `os=macos`, `os=windows`, `public`, `thread`.
/// Two sorted lists first differ at the
/// alphabetically first condition only one of the blocks has, and the block
/// that has it holds the lesser name there.
pub open spec fn names_before(a: CondSet, b: CondSet) -> bool {
    if a.dm != b.dm {
        a.dm
    } else if a.encrypted != b.encrypted {
        a.encrypted
    } else if a.favourite != b.favourite {
        a.favourite
    } else if a.invite != b.invite {
        a.invite
    } else if a.low_priority != b.low_priority {
        a.low_priority
    } else if a.linux != b.linux {
        a.linux
    } else if a.macos != b.macos {
        a.macos
    } else if a.windows != b.windows {
        a.windows
    } else if a.public != b.public {
        a.public
    } else if a.thread != b.thread {
        a.thread
    } else {
        false
    }
}

/// SR-7. Whether a block holds the condition at a position of the
/// alphabetical order of the names: 0 is `dm`, 1 `encrypted`, 2 `favourite`,
/// 3 `invite`, 4 `low_priority`, 5 `os=linux`, 6 `os=macos`, 7 `os=windows`,
/// 8 `public` and 9 `thread`.
pub open spec fn holds_at(conditions: CondSet, at: int) -> bool {
    if at == 0 {
        conditions.dm
    } else if at == 1 {
        conditions.encrypted
    } else if at == 2 {
        conditions.favourite
    } else if at == 3 {
        conditions.invite
    } else if at == 4 {
        conditions.low_priority
    } else if at == 5 {
        conditions.linux
    } else if at == 6 {
        conditions.macos
    } else if at == 7 {
        conditions.windows
    } else if at == 8 {
        conditions.public
    } else {
        at == 9 && conditions.thread
    }
}

/// SR-7. The alphabetically sorted list of a block's condition names from
/// the position `from` on, each name as its position in the alphabetical
/// order.
pub open spec fn sorted_names(conditions: CondSet, from: int) -> Seq<int>
    decreases 10 - from,
{
    if from >= 10 {
        Seq::empty()
    } else if holds_at(conditions, from) {
        seq![from] + sorted_names(conditions, from + 1)
    } else {
        sorted_names(conditions, from + 1)
    }
}

/// SR-7. Whether one list of names comes before another when the two are
/// compared in turn, element by element.
pub open spec fn list_before(a: Seq<int>, b: Seq<int>) -> bool
    decreases a.len(),
{
    if b.len() == 0 {
        false
    } else if a.len() == 0 {
        true
    } else if a[0] != b[0] {
        a[0] < b[0]
    } else {
        list_before(a.drop_first(), b.drop_first())
    }
}

/// [`names_before`], from the position `from` on.
pub open spec fn names_before_from(a: CondSet, b: CondSet, from: int) -> bool
    decreases 10 - from,
{
    if from >= 10 {
        false
    } else if holds_at(a, from) != holds_at(b, from) {
        holds_at(a, from)
    } else {
        names_before_from(a, b, from + 1)
    }
}

/// SR-7. A number that orders blocks of one size by [`names_before`]: the
/// block that has an earlier condition gets the lower number.
pub open spec fn cond_tail(conditions: CondSet) -> int {
    512 * bit(!conditions.dm) + 256 * bit(!conditions.encrypted) + 128 * bit(!conditions.favourite)
        + 64 * bit(!conditions.invite) + 32 * bit(!conditions.low_priority) + 16 * bit(
        !conditions.linux,
    ) + 8 * bit(!conditions.macos) + 4 * bit(!conditions.windows) + 2 * bit(!conditions.public)
        + bit(!conditions.thread)
}

/// SR-7. The place of a layer within its file section: plain values first,
/// then blocks by their number of conditions, then by their names.
pub open spec fn cond_rank(condition: Option<CondSet>) -> int {
    match condition {
        None => 0,
        Some(conditions) => 1 + 1024 * cond_count(conditions) + cond_tail(conditions),
    }
}

/// SR-7. The place of a layer in its scope's chain. The profile chain applies
/// from its root, position 0, to the window's profile. The space chain
/// applies outermost first, and a space layer's `depth` counts hops from the
/// context, so the greater depth comes first.
pub open spec fn depth_rank(key: LayerKey) -> int {
    if key.scope is Space {
        255 - key.depth
    } else {
        key.depth as int
    }
}

/// SR-7. The application order of layers: scope first, then the place in the
/// scope's chain, then the source, then plain values before blocks. A layer
/// with the lower rank applies first, so the higher rank has precedence.
///
/// The function is opaque: most proofs need only that it orders the layers,
/// and [`lemma_key_rank_is_injective`] and the SR-7 lemmas say how.
#[verifier::opaque]
pub open spec fn key_rank(key: LayerKey) -> int {
    ((scope_rank(key.scope) * 256 + depth_rank(key)) * 8 + source_rank(key.source)) * 16384
        + cond_rank(key.condition)
}

/// SR-21. The answer for a layer no rule refuses: any value where a
/// non-empty set counts, and only the empty set elsewhere.
pub open spec fn size_rule(meta: MetaModel, scope: Scope) -> Permit {
    if in_scopes(meta.nonempty_scopes, scope) {
        Permit::Any
    } else {
        Permit::EmptyOnly
    }
}

/// SR-14. `permits`: whether a layer may set a setting
/// (configuration.md, *Interface*). The rules, in the order they are tried:
///
/// 1. a condition block may hold only settings whose max scope is `room`,
///    in whichever scope the block is, unless it asks for the operating
///    system alone (D530), which the rules below then treat as plain
///    values;
/// 2. a layer of plain defaults and a policy layer are never refused;
/// 3. a setting stored on the homeserver has no value at a file scope;
/// 4. a file scope narrower than the max scope is refused;
/// 5. a session layer other than the command line needs the `session` flag;
/// 6. a `restricted` setting is refused from the session scope, from
///    settings sync and from the command line.
///
/// A layer no rule refuses may set any value at a scope in
/// `nonempty_scopes`, and only the empty set elsewhere (SR-21).
pub open spec fn spec_permits(meta: MetaModel, key: LayerKey) -> Permit {
    if room_block(key.condition) && !(meta.max_scope is Room) {
        Permit::Never(Ignored::BlockContent)
    } else if key.scope is Default || key.scope is Policy {
        size_rule(meta, key.scope)
    } else if file_scope(key.scope) && meta.on_homeserver {
        Permit::Never(Ignored::OnHomeserver)
    } else if narrower(key.scope, meta.max_scope) {
        Permit::Never(Ignored::MaxScope)
    } else if key.scope is Session && !(key.source is CommandLine) && !meta.session {
        Permit::Never(Ignored::SessionFlag)
    } else if meta.restricted && (key.scope is Session || key.source is Sync
        || key.source is Session || key.source is CommandLine) {
        Permit::Never(Ignored::Restricted)
    } else {
        size_rule(meta, key.scope)
    }
}

/// SR-14. `permitted`: the layer may set the setting to `v`. It holds when
/// [`spec_permits`] answers `Any`, or `EmptyOnly` and `v` is the empty set.
pub open spec fn permitted(meta: MetaModel, key: LayerKey, v: ValueModel) -> bool {
    match spec_permits(meta, key) {
        Permit::Any => true,
        Permit::EmptyOnly => is_empty_set(v),
        Permit::Never(_) => false,
    }
}

/// The model of a byte string that may be absent.
pub open spec fn bytes_model(bytes: Option<Vec<u8>>) -> Option<Seq<u8>> {
    match bytes {
        Some(v) => Some(v@),
        None => None,
    }
}

/// The models of a list of layers.
pub open spec fn layers_model(layers: Seq<Layer>) -> Seq<LayerModel> {
    Seq::new(layers.len(), |i: int| layers[i]@)
}

/// A scope, in increasing precedence (configuration.md, *Scopes*).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// The value when nothing else sets one. A setting's plain default is in
    /// its [`SettingMeta`]; layers of this scope are its conditional
    /// defaults.
    Default,
    /// User-wide values.
    Application,
    /// A profile of the profile chain.
    Profile,
    /// One account.
    Account,
    /// A space of the context's space chain.
    Space,
    /// One room.
    Room,
    /// Values that end with the process, and the command line.
    Session,
    /// Locked values.
    Policy,
}

/// A merge kind (configuration.md, *The four merge kinds*).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MergeKind {
    /// The highest layer that defines the key wins.
    Replace,
    /// Maps merge entry by entry, recursively.
    DeepMerge,
    /// The result is the union of every layer's set.
    Union,
    /// A later layer may only move the value toward the safe end.
    TightenOnly,
}

/// Where a layer's values come from. Two layers of one scope, chain position
/// and condition differ in their source.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Compiled into the binary: conditional defaults and built-in profiles.
    BuiltIn,
    /// A file the user owns. At the `policy` scope, the user's lock file.
    File,
    /// Settings sync.
    Sync,
    /// The command line: `--set` and `--log-filter` (SR-22).
    CommandLine,
    /// A toggle made in the running application.
    Session,
    /// The machine policy file.
    MachinePolicy,
    /// The derived policy values (SR-15).
    Derived,
}

/// The conditions of a condition block, one flag for each condition of the
/// initial set. `"[encrypted][dm]"` and `"[dm][encrypted]"` are the same set.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CondSet {
    /// `[dm]`.
    pub dm: bool,
    /// `[encrypted]`.
    pub encrypted: bool,
    /// `[favourite]`.
    pub favourite: bool,
    /// `[invite]`.
    pub invite: bool,
    /// `[low_priority]`.
    pub low_priority: bool,
    /// `[os=linux]`.
    pub linux: bool,
    /// `[os=macos]`.
    pub macos: bool,
    /// `[os=windows]`.
    pub windows: bool,
    /// `[public]`.
    pub public: bool,
    /// `[thread]`.
    pub thread: bool,
}

/// A room's join rule, as far as `[public]` reads it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum JoinRule {
    /// `public`.
    Public,
    /// `invite`.
    Invite,
    /// `knock`.
    Knock,
    /// `restricted`.
    Restricted,
    /// `knock_restricted`.
    KnockRestricted,
    /// Any other rule, and a room whose rule is unknown.
    Other,
}

/// The account's membership in the context's room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Membership {
    /// `join`.
    Join,
    /// `invite`.
    Invite,
    /// Any other membership, and a context without a room.
    Other,
}

/// The facts of a context that the conditions read
/// (configuration.md, *The initial set*).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Facts {
    /// The room is a direct chat for this account.
    pub direct: bool,
    /// The room has `m.room.encryption` state.
    pub encrypted: bool,
    /// The room's join rule.
    pub join_rule: JoinRule,
    /// This account's membership in the room.
    pub membership: Membership,
    /// The room has the `m.lowpriority` tag.
    pub low_priority: bool,
    /// The room has the `m.favourite` tag.
    pub favourite: bool,
    /// The lookup is for a thread panel.
    pub thread: bool,
    /// The system kyubi runs on, FreeBSD as Linux. It is the same in every
    /// lookup, with a room or without one (D530).
    pub os: System,
}

/// What identifies a layer in a stack and orders it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LayerKey {
    /// The scope.
    pub scope: Scope,
    /// The place in the scope's chain. For a `profile` layer, the profile's
    /// position in the profile chain, root first. For a `space` layer, the
    /// number of the space's entry in the context's space chain, nearest
    /// first. Other scopes use 0, and a stack refuses another depth there
    /// (SR-25).
    pub depth: u8,
    /// `None` for a section's plain values, and the conditions of a block.
    pub condition: Option<CondSet>,
    /// Where the values come from.
    pub source: Source,
}

/// A set of scopes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ScopeSet {
    /// `default`.
    pub default: bool,
    /// `application`.
    pub application: bool,
    /// `profile`.
    pub profile: bool,
    /// `account`.
    pub account: bool,
    /// `space`.
    pub space: bool,
    /// `room`.
    pub room: bool,
    /// `session`.
    pub session: bool,
    /// `policy`.
    pub policy: bool,
}

/// What the resolver reads of a setting's metadata
/// (configuration.md, *Setting metadata*).
pub struct SettingMeta {
    /// The narrowest scope that may set it, `application` to `room`.
    pub max_scope: Scope,
    /// The merge kind.
    pub merge: MergeKind,
    /// The safety order, which makes the setting security-ordered.
    pub order: Option<SafeOrder>,
    /// It may be set at the session scope from the UI.
    pub session: bool,
    /// It is accepted only from local files and policy.
    pub restricted: bool,
    /// Its value lives on the homeserver, so it has no file layers.
    pub on_homeserver: bool,
    /// The scopes at which a non-empty set counts.
    pub nonempty_scopes: ScopeSet,
    /// The plain default, the value the fold starts from.
    pub default: Value,
}

/// The model of a [`SettingMeta`].
pub ghost struct MetaModel {
    /// The narrowest scope that may set it.
    pub max_scope: Scope,
    /// The merge kind.
    pub merge: MergeKind,
    /// The safety order.
    pub order: Option<SafeOrder>,
    /// It may be set at the session scope from the UI.
    pub session: bool,
    /// It is accepted only from local files and policy.
    pub restricted: bool,
    /// Its value lives on the homeserver.
    pub on_homeserver: bool,
    /// The scopes at which a non-empty set counts.
    pub nonempty_scopes: ScopeSet,
    /// The plain default.
    pub default: ValueModel,
}

impl View for SettingMeta {
    type V = MetaModel;

    open spec fn view(&self) -> MetaModel {
        MetaModel {
            max_scope: self.max_scope,
            merge: self.merge,
            order: self.order,
            session: self.session,
            restricted: self.restricted,
            on_homeserver: self.on_homeserver,
            nonempty_scopes: self.nonempty_scopes,
            default: self.default@,
        }
    }
}

/// SR-8, SR-17. Whether a setting's values are sets: its safety order is
/// `subset` or `superset`, or its merge kind is `union`. The registry gives
/// these a set type (configuration.md, *Setting metadata*); a `replace` list
/// without such an order is one value, whose order counts.
pub open spec fn set_valued(meta: MetaModel) -> bool {
    meta.order == Some(SafeOrder::Subset) || meta.order == Some(SafeOrder::Superset)
        || meta.merge is Union
}

/// SR-8, SR-17. Whether two values of a setting are the same value: equal,
/// or, for a setting whose values are sets, two lists with the same members,
/// in any order and with any repeats (S-11).
pub open spec fn same_value(meta: MetaModel, a: ValueModel, b: ValueModel) -> bool {
    a == b || (set_valued(meta) && match (a, b) {
        (ValueModel::List(x), ValueModel::List(y)) => same_members(x, y),
        _ => false,
    })
}

/// Why a layer's value for a setting is ignored (SR-14).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ignored {
    /// The layer's scope is narrower than the setting's max scope.
    MaxScope,
    /// The layer is a condition block that does not ask for the operating
    /// system alone, and the setting's max scope is not `room`.
    BlockContent,
    /// The setting's value lives on the homeserver.
    OnHomeserver,
    /// The layer is a session layer and the setting lacks the `session`
    /// flag.
    SessionFlag,
    /// The setting is `restricted` and the layer comes from the session
    /// scope, settings sync or the command line.
    Restricted,
    /// The value is a non-empty set at a scope outside the setting's
    /// `nonempty_scopes`: the diagnostic `nonempty-scope`.
    NonEmptyScope,
}

/// Whether a layer may set a setting (configuration.md, *Interface*).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Permit {
    /// The layer may set any valid value.
    Any,
    /// Only the empty set: the layer is outside the setting's
    /// `nonempty_scopes`. The schema's `maxItems: 0`.
    EmptyOnly,
    /// The layer may not set it, with the reason.
    Never(Ignored),
}

/// One file section's values.
pub struct Layer {
    /// The scope, chain position, conditions and source.
    pub key: LayerKey,
    /// The room ID, as UTF-8 bytes, of the room or space whose table the
    /// layer was read from. Every `space` and `room` layer has one, and
    /// [`LayerStack::new`](super::LayerStack::new) checks it against the
    /// context's space chain. Other scopes leave it `None`.
    pub table: Option<Vec<u8>>,
    /// The table's reserved key `settings_parent`: the room ID of the space
    /// the user pinned as this table's parent for settings. It is read from
    /// the plain layer of a file.
    pub settings_parent: Option<Vec<u8>>,
    /// The values, by setting key. A key appears once.
    pub entries: Vec<(String, Value)>,
}

/// The model of a [`Layer`].
pub ghost struct LayerModel {
    /// The scope, chain position, conditions and source.
    pub key: LayerKey,
    /// The room ID of the layer's room or space table.
    pub table: Option<Seq<u8>>,
    /// The pinned parent.
    pub settings_parent: Option<Seq<u8>>,
    /// The values, by setting key.
    pub entries: Seq<(Seq<char>, ValueModel)>,
}

impl View for Layer {
    type V = LayerModel;

    open spec fn view(&self) -> LayerModel {
        LayerModel {
            key: self.key,
            table: bytes_model(self.table),
            settings_parent: bytes_model(self.settings_parent),
            entries: entries_model(self.entries@),
        }
    }
}

/// The rank of a scope.
fn scope_rank_of(scope: Scope) -> (rank: u32)
    ensures
        rank == scope_rank(scope),
{
    match scope {
        Scope::Default => 0,
        Scope::Application => 1,
        Scope::Profile => 2,
        Scope::Account => 3,
        Scope::Space => 4,
        Scope::Room => 5,
        Scope::Session => 6,
        Scope::Policy => 7,
    }
}

/// The rank of a source.
fn source_rank_of(source: Source) -> (rank: u32)
    ensures
        rank == source_rank(source),
{
    match source {
        Source::BuiltIn => 0,
        Source::File => 1,
        Source::Sync => 2,
        Source::CommandLine => 3,
        Source::Session => 4,
        Source::MachinePolicy => 5,
        Source::Derived => 6,
    }
}

/// One when the flag is set.
#[expect(
    clippy::bool_to_int_with_if,
    reason = "`vstd` gives `u32::from(bool)` no specification"
)]
fn bit_of(flag: bool) -> (r: u32)
    ensures
        r == bit(flag),
{
    if flag {
        1
    } else {
        0
    }
}

/// The number of a block's conditions.
fn cond_count_of(c: CondSet) -> (count: u32)
    ensures
        count == cond_count(c),
        count <= 10,
{
    bit_of(c.dm) + bit_of(c.encrypted) + bit_of(c.favourite) + bit_of(c.invite) + bit_of(
        c.low_priority,
    ) + bit_of(c.linux) + bit_of(c.macos) + bit_of(c.windows) + bit_of(c.public) + bit_of(c.thread)
}

/// The number that orders blocks of one size.
fn cond_tail_of(c: CondSet) -> (tail: u32)
    ensures
        tail == cond_tail(c),
        tail <= 1023,
{
    512 * bit_of(!c.dm) + 256 * bit_of(!c.encrypted) + 128 * bit_of(!c.favourite) + 64 * bit_of(
        !c.invite,
    ) + 32 * bit_of(!c.low_priority) + 16 * bit_of(!c.linux) + 8 * bit_of(!c.macos) + 4 * bit_of(
        !c.windows,
    ) + 2 * bit_of(!c.public) + bit_of(!c.thread)
}

/// The rank of a layer within its file section.
fn cond_rank_of(condition: Option<CondSet>) -> (rank: u32)
    ensures
        rank == cond_rank(condition),
        rank <= 10241,
{
    hide(cond_count);
    hide(cond_tail);
    proof {
        lemma_cond_rank_bounds(condition);
    }
    match condition {
        None => 0,
        Some(c) => 1 + 1024 * cond_count_of(c) + cond_tail_of(c),
    }
}

/// SR-7. The application order of a layer: the lower rank applies first.
pub(crate) fn key_rank_of(key: &LayerKey) -> (rank: u32)
    ensures
        rank == key_rank(*key),
{
    proof {
        reveal(key_rank);
    }
    let depth: u32 = if matches!(key.scope, Scope::Space) {
        255 - u32::from(key.depth)
    } else {
        u32::from(key.depth)
    };
    ((scope_rank_of(key.scope) * 256 + depth) * 8 + source_rank_of(key.source)) * 16384
        + cond_rank_of(key.condition)
}

/// Whether a scope is in a set of scopes.
fn scope_in(set: ScopeSet, scope: Scope) -> (found: bool)
    ensures
        found == in_scopes(set, scope),
{
    match scope {
        Scope::Default => set.default,
        Scope::Application => set.application,
        Scope::Profile => set.profile,
        Scope::Account => set.account,
        Scope::Space => set.space,
        Scope::Room => set.room,
        Scope::Session => set.session,
        Scope::Policy => set.policy,
    }
}

/// SR-18. Decides whether a condition block's conditions all hold for a
/// context's facts, each as configuration.md's table of the initial set
/// defines it. `[public]` holds exactly when the join rule is not `invite`,
/// `knock`, `restricted` or `knock_restricted`, an unknown rule included.
/// `[os=linux]`, `[os=macos]` and `[os=windows]` each hold on their own
/// system and on no other (D530).
pub fn block_applies(conditions: CondSet, facts: Facts) -> (holds: bool)
    ensures
        holds == cond_holds(conditions, facts),
        // The system, in literal terms.
        conditions.linux && !(facts.os is Linux) ==> !holds,
        conditions.macos && !(facts.os is MacOs) ==> !holds,
        conditions.windows && !(facts.os is Windows) ==> !holds,
        system_alone(conditions) ==> (holds <==> (conditions.linux ==> facts.os is Linux) && (
        conditions.macos ==> facts.os is MacOs) && (conditions.windows ==> facts.os is Windows)),
{
    let public =
        !matches!(
        facts.join_rule,
        JoinRule::Invite | JoinRule::Knock | JoinRule::Restricted | JoinRule::KnockRestricted
    );
    (!conditions.dm || facts.direct) && (!conditions.encrypted || facts.encrypted) && (
    !conditions.favourite || facts.favourite) && (!conditions.invite
        || matches!(
        facts.membership,
        Membership::Invite
    )) && (
    !conditions.low_priority || facts.low_priority) && (!conditions.public || public) && (
    !conditions.thread || facts.thread) && (!conditions.linux || matches!(facts.os, System::Linux))
        && (!conditions.macos || matches!(facts.os, System::MacOs)) && (!conditions.windows
        || matches!(facts.os, System::Windows))
}

/// SR-18. Decides whether a block holds in no context at all, because it
/// has two conditions of the operating system, such as `[os=linux]` and
/// `[os=macos]` (D530). The shell reports such a block. Every other block
/// holds in some context.
pub fn block_never_holds(conditions: CondSet) -> (never: bool)
    ensures
        never == spec_never_holds(conditions),
        never <==> forall|facts: Facts| !#[trigger] cond_holds(conditions, facts),
{
    let never =
        matches!(
        (conditions.linux, conditions.macos, conditions.windows),
        (true, true, _) | (true, _, true) | (_, true, true)
    );
    proof {
        if !never {
            // A context in which every condition but the system's holds.
            let facts = Facts {
                direct: true,
                encrypted: true,
                join_rule: JoinRule::Public,
                membership: Membership::Invite,
                low_priority: true,
                favourite: true,
                thread: true,
                os: if conditions.linux {
                    System::Linux
                } else if conditions.macos {
                    System::MacOs
                } else {
                    System::Windows
                },
            };
            assert(cond_holds(conditions, facts));
        }
    }
    never
}

/// SR-18. Whether a layer applies in a context: plain values always, and a
/// condition block when [`block_applies`].
pub(crate) fn layer_applies(key: &LayerKey, facts: Facts) -> (holds: bool)
    ensures
        holds == applies(*key, facts),
{
    match key.condition {
        None => true,
        Some(conditions) => block_applies(conditions, facts),
    }
}

/// SR-13, SR-18. Whether a block holds a condition another member of the room
/// can make hold.
pub(crate) fn block_untrusted(conditions: CondSet) -> (untrusted: bool)
    ensures
        untrusted == cond_untrusted(conditions),
{
    conditions.dm || conditions.encrypted || conditions.public || conditions.invite
}

/// SR-14. Decides whether a layer may set a setting. The fold, the
/// diagnostics and the schemas all call this one function: `Never` carries
/// the reason a value is ignored, and `EmptyOnly` is the diagnostic
/// `nonempty-scope` and the schema's `maxItems: 0`.
///
/// SR-22: a command-line layer, of scope `session` and source `CommandLine`,
/// is refused only for a `restricted` setting, whatever the `session` flag
/// says. A block that asks for the operating system alone may set what the
/// plain values in its place may; every other block holds only settings whose
/// max scope is `room`, one without any condition included (D530). SR-21: a
/// layer outside `nonempty_scopes`, a policy layer included,
/// gets `EmptyOnly`.
pub fn permits(meta: &SettingMeta, layer: &LayerKey) -> (permit: Permit)
    ensures
        permit == spec_permits(meta@, *layer),
        // SR-14. The rule for blocks, in literal terms.
        permit == Permit::Never(Ignored::BlockContent) <==> !(meta.max_scope is Room) && (
        layer.condition matches Some(c) && (c.dm || c.encrypted || c.favourite || c.invite
            || c.low_priority || c.public || c.thread || !(c.linux || c.macos || c.windows))),
{
    let file_scope =
        matches!(
        layer.scope,
        Scope::Application | Scope::Profile | Scope::Account | Scope::Space | Scope::Room
    );
    let command_line = matches!(layer.source, Source::CommandLine);
    let session_scope = matches!(layer.scope, Scope::Session);
    let by_size = if scope_in(meta.nonempty_scopes, layer.scope) {
        Permit::Any
    } else {
        Permit::EmptyOnly
    };
    let room_only = match layer.condition {
        None => false,
        Some(c) => c.dm || c.encrypted || c.favourite || c.invite || c.low_priority || c.public
            || c.thread || !(c.linux || c.macos || c.windows),
    };
    if room_only && !matches!(meta.max_scope, Scope::Room) {
        Permit::Never(Ignored::BlockContent)
    } else if matches!(layer.scope, Scope::Default | Scope::Policy) {
        by_size
    } else if file_scope && meta.on_homeserver {
        Permit::Never(Ignored::OnHomeserver)
    } else if file_scope && scope_rank_of(layer.scope) > scope_rank_of(meta.max_scope) {
        Permit::Never(Ignored::MaxScope)
    } else if session_scope && !command_line && !meta.session {
        Permit::Never(Ignored::SessionFlag)
    } else if meta.restricted && (session_scope || command_line
        || matches!(
        layer.source,
        Source::Sync | Source::Session
    )) {
        Permit::Never(Ignored::Restricted)
    } else {
        by_size
    }
}

/// SR-8, SR-17. Whether two values of a setting are the same value: equal,
/// or, for a setting whose values are sets, two lists with the same members.
pub(crate) fn same_value_of(meta: &SettingMeta, a: &Value, b: &Value) -> (same: bool)
    ensures
        same == same_value(meta@, a@, b@),
{
    if a.same(b) {
        return true;
    }
    let subset = matches!(meta.order, Some(SafeOrder::Subset));
    let superset = matches!(meta.order, Some(SafeOrder::Superset));
    let sets = subset || superset || matches!(meta.merge, MergeKind::Union);
    match (a, b) {
        (Value::List(x), Value::List(y)) => {
            proof {
                lemma_list_view(*x);
                lemma_list_view(*y);
            }
            sets && same_members_of(x, y)
        },
        _ => false,
    }
}

impl Layer {
    /// A copy of the layer.
    #[must_use]
    #[expect(
        clippy::manual_map,
        reason = "Verus has no specification here for `Option::map` with a closure"
    )]
    pub fn duplicate(&self) -> (copy: Layer)
        ensures
            copy@ == self@,
    {
        let table = match &self.table {
            Some(id) => Some(super::seqs::bytes_copy(id.as_slice())),
            None => None,
        };
        let settings_parent = match &self.settings_parent {
            Some(id) => Some(super::seqs::bytes_copy(id.as_slice())),
            None => None,
        };
        Layer {
            key: self.key,
            table,
            settings_parent,
            entries: super::value::entries_copy(&self.entries),
        }
    }
}

/// A number has one writing as a multiple of `base` plus a remainder below
/// `base`.
proof fn lemma_radix(base: int, a: int, c: int, b: int, d: int)
    requires
        base > 0,
        0 <= c < base,
        0 <= d < base,
        a * base + c == b * base + d,
    ensures
        a == b,
        c == d,
{
    vstd::arithmetic::div_mod::lemma_fundamental_div_mod_converse(a * base + c, base, a, c);
    vstd::arithmetic::div_mod::lemma_fundamental_div_mod_converse(a * base + c, base, b, d);
}

/// Of two blocks, the one that has the lesser name where their sorted lists
/// first differ has the lower tail number.
proof fn lemma_names_before_lowers_the_tail(a: CondSet, b: CondSet)
    requires
        names_before(a, b),
    ensures
        cond_tail(a) < cond_tail(b),
{
}

/// Two condition sets with the same tail number are the same set.
proof fn lemma_cond_tail_is_injective(x: CondSet, y: CondSet)
    requires
        cond_tail(x) == cond_tail(y),
    ensures
        x == y,
{
    hide(cond_tail);
    if x != y {
        if names_before(x, y) {
            lemma_names_before_lowers_the_tail(x, y);
        } else {
            lemma_names_before_lowers_the_tail(y, x);
        }
    }
}

/// The bounds of a layer's rank within its file section.
proof fn lemma_cond_rank_bounds(condition: Option<CondSet>)
    ensures
        0 <= cond_rank(condition) <= 10241,
        condition matches Some(c) ==> 0 <= cond_tail(c) <= 1023 && 0 <= cond_count(c) <= 10,
        condition is Some ==> cond_rank(condition) >= 1,
{
}

/// Two layers with the same rank within a file section have the same
/// conditions.
proof fn lemma_cond_rank_is_injective(x: Option<CondSet>, y: Option<CondSet>)
    requires
        cond_rank(x) == cond_rank(y),
    ensures
        x == y,
{
    lemma_cond_rank_bounds(x);
    lemma_cond_rank_bounds(y);
    if x is Some && y is Some {
        let a = x->0;
        let b = y->0;
        lemma_radix(1024, cond_count(a), cond_tail(a), cond_count(b), cond_tail(b));
        lemma_cond_tail_is_injective(a, b);
    }
}

/// Two layer keys with the same rank are the same key: the rank orders the
/// layers of a stack without ties.
pub proof fn lemma_key_rank_is_injective(a: LayerKey, b: LayerKey)
    requires
        key_rank(a) == key_rank(b),
    ensures
        a == b,
{
    reveal(key_rank);
    lemma_cond_rank_bounds(a.condition);
    lemma_cond_rank_bounds(b.condition);
    let high_a = (scope_rank(a.scope) * 256 + depth_rank(a)) * 8 + source_rank(a.source);
    let high_b = (scope_rank(b.scope) * 256 + depth_rank(b)) * 8 + source_rank(b.source);
    lemma_radix(16384, high_a, cond_rank(a.condition), high_b, cond_rank(b.condition));
    lemma_cond_rank_is_injective(a.condition, b.condition);
    let mid_a = scope_rank(a.scope) * 256 + depth_rank(a);
    let mid_b = scope_rank(b.scope) * 256 + depth_rank(b);
    lemma_radix(8, mid_a, source_rank(a.source), mid_b, source_rank(b.source));
    lemma_radix(256, scope_rank(a.scope), depth_rank(a), scope_rank(b.scope), depth_rank(b));
    assert(a.scope == b.scope);
    assert(a.source == b.source);
    assert(a.depth == b.depth);
}

/// SR-7. Layers apply scope-major: a layer of a scope has a lower rank than
/// every layer of a higher-precedence scope.
pub proof fn lemma_sr7_scope_major(a: LayerKey, b: LayerKey)
    requires
        scope_rank(a.scope) < scope_rank(b.scope),
    ensures
        key_rank(a) < key_rank(b),
{
    reveal(key_rank);
    assert(0 <= cond_rank(a.condition) <= 10241);
    assert(0 <= cond_rank(b.condition) <= 10241);
}

/// SR-7. Within a scope the chain decides next: the profile chain applies
/// from its root to the window's profile, and the space chain outermost
/// first, so the space nearest the room applies last.
pub proof fn lemma_sr7_chains_apply_in_order(a: LayerKey, b: LayerKey)
    requires
        a.scope == b.scope,
    ensures
        !(a.scope is Space) && a.depth < b.depth ==> key_rank(a) < key_rank(b),
        a.scope is Space && a.depth > b.depth ==> key_rank(a) < key_rank(b),
{
    reveal(key_rank);
    assert(0 <= cond_rank(a.condition) <= 10241);
    assert(0 <= cond_rank(b.condition) <= 10241);
}

/// SR-7, SR-4. Within one scope and chain position the sources apply in the
/// order of [`source_rank`]: a built-in profile before the user's file of the
/// same name, the command line before the UI's session toggles, and the
/// user's lock file, then the machine policy file, then the derived policy
/// values.
pub proof fn lemma_sr7_sources_apply_in_order(a: LayerKey, b: LayerKey)
    requires
        a.scope == b.scope,
        a.depth == b.depth,
        source_rank(a.source) < source_rank(b.source),
    ensures
        key_rank(a) < key_rank(b),
{
    reveal(key_rank);
    assert(0 <= cond_rank(a.condition) <= 10241);
    assert(0 <= cond_rank(b.condition) <= 10241);
}

/// SR-7. Within one file section plain values apply first, then blocks by
/// their number of conditions, fewest first, with ties broken by the
/// alphabetically sorted list of condition names.
pub proof fn lemma_sr7_plain_then_blocks_fewest_first(a: LayerKey, b: LayerKey)
    requires
        a.scope == b.scope,
        a.depth == b.depth,
        a.source == b.source,
    ensures
        a.condition is None && b.condition is Some ==> key_rank(a) < key_rank(b),
        a.condition is Some && b.condition is Some && cond_count(a.condition->0) < cond_count(
            b.condition->0,
        ) ==> key_rank(a) < key_rank(b),
        a.condition is Some && b.condition is Some && cond_count(a.condition->0) == cond_count(
            b.condition->0,
        ) && names_before(a.condition->0, b.condition->0) ==> key_rank(a) < key_rank(b),
{
    hide(cond_count);
    hide(cond_tail);
    reveal(key_rank);
    lemma_cond_rank_bounds(a.condition);
    lemma_cond_rank_bounds(b.condition);
    if a.condition is Some && b.condition is Some && names_before(a.condition->0, b.condition->0) {
        lemma_names_before_lowers_the_tail(a.condition->0, b.condition->0);
    }
}

/// SR-18. Each condition holds as configuration.md's table defines it: a
/// block of one condition applies exactly when that condition's fact holds.
pub proof fn lemma_sr18_conditions_follow_the_table(facts: Facts)
    ensures
        ({
            let none = CondSet {
                dm: false,
                encrypted: false,
                favourite: false,
                invite: false,
                low_priority: false,
                linux: false,
                macos: false,
                windows: false,
                public: false,
                thread: false,
            };
            &&& cond_holds(none, facts)
            &&& cond_holds(CondSet { dm: true, ..none }, facts) <==> facts.direct
            &&& cond_holds(CondSet { encrypted: true, ..none }, facts) <==> facts.encrypted
            &&& cond_holds(CondSet { favourite: true, ..none }, facts) <==> facts.favourite
            &&& cond_holds(CondSet { invite: true, ..none }, facts) <==> facts.membership is Invite
            &&& cond_holds(CondSet { low_priority: true, ..none }, facts) <==> facts.low_priority
            &&& cond_holds(CondSet { public: true, ..none }, facts) <==> !(facts.join_rule is Invite
                || facts.join_rule is Knock || facts.join_rule is Restricted
                || facts.join_rule is KnockRestricted)
            &&& cond_holds(CondSet { thread: true, ..none }, facts) <==> facts.thread
            &&& cond_holds(CondSet { linux: true, ..none }, facts) <==> facts.os == System::Linux
            &&& cond_holds(CondSet { macos: true, ..none }, facts) <==> facts.os == System::MacOs
            &&& cond_holds(CondSet { windows: true, ..none }, facts) <==> facts.os
                == System::Windows
        }),
{
}

/// SR-18. Exactly one of `[os=linux]`, `[os=macos]` and `[os=windows]`
/// holds, in every context. A block that asks for the operating system alone
/// reads nothing else: it answers alike in two contexts of one system,
/// whatever their rooms and panels are.
pub proof fn lemma_sr18_the_system_is_one_and_the_same(
    conditions: CondSet,
    linux: CondSet,
    macos: CondSet,
    windows: CondSet,
    a: Facts,
    b: Facts,
)
    requires
        !asks_room(linux) && linux.linux && !linux.macos && !linux.windows,
        !asks_room(macos) && !macos.linux && macos.macos && !macos.windows,
        !asks_room(windows) && !windows.linux && !windows.macos && windows.windows,
        a.os == b.os,
    ensures
        bit(cond_holds(linux, a)) + bit(cond_holds(macos, a)) + bit(cond_holds(windows, a)) == 1,
        system_alone(conditions) ==> cond_holds(conditions, a) == cond_holds(conditions, b),
{
}

/// SR-18. A combined block applies exactly when each of its conditions
/// would apply alone.
pub proof fn lemma_sr18_combined_block_needs_every_condition(a: CondSet, b: CondSet, facts: Facts)
    ensures
        cond_holds(
            CondSet {
                dm: a.dm || b.dm,
                encrypted: a.encrypted || b.encrypted,
                favourite: a.favourite || b.favourite,
                invite: a.invite || b.invite,
                low_priority: a.low_priority || b.low_priority,
                linux: a.linux || b.linux,
                macos: a.macos || b.macos,
                windows: a.windows || b.windows,
                public: a.public || b.public,
                thread: a.thread || b.thread,
            },
            facts,
        ) <==> cond_holds(a, facts) && cond_holds(b, facts),
{
}

/// SR-18. `[public]` holds for an unknown join rule and for `public`, and
/// for none of the four private rules.
pub proof fn lemma_sr18_public_reads_the_join_rule()
    ensures
        is_public(JoinRule::Public),
        is_public(JoinRule::Other),
        !is_public(JoinRule::Invite),
        !is_public(JoinRule::Knock),
        !is_public(JoinRule::Restricted),
        !is_public(JoinRule::KnockRestricted),
{
}

/// SR-14. Each reason is given exactly when its rule is the first to refuse.
pub proof fn lemma_sr14_reasons(meta: MetaModel, key: LayerKey)
    ensures
        ({
            let block = room_block(key.condition) && !(meta.max_scope is Room);
            let exempt = key.scope is Default || key.scope is Policy;
            let homeserver = file_scope(key.scope) && meta.on_homeserver;
            let narrow = narrower(key.scope, meta.max_scope);
            let flag = key.scope is Session && !(key.source is CommandLine) && !meta.session;
            let restricted = meta.restricted && (key.scope is Session || key.source is Sync
                || key.source is Session || key.source is CommandLine);
            let p = spec_permits(meta, key);
            &&& p == Permit::Never(Ignored::BlockContent) <==> block
            &&& p == Permit::Never(Ignored::OnHomeserver) <==> !block && !exempt && homeserver
            &&& p == Permit::Never(Ignored::MaxScope) <==> !block && !exempt && !homeserver
                && narrow
            &&& p == Permit::Never(Ignored::SessionFlag) <==> !block && !exempt && !homeserver
                && !narrow && flag
            &&& p == Permit::Never(Ignored::Restricted) <==> !block && !exempt && !homeserver
                && !narrow && !flag && restricted
            &&& p != Permit::Never(Ignored::NonEmptyScope)
            &&& p == Permit::Any <==> !(p is Never) && in_scopes(meta.nonempty_scopes, key.scope)
            &&& p == Permit::EmptyOnly <==> !(p is Never) && !in_scopes(
                meta.nonempty_scopes,
                key.scope,
            )
        }),
{
}

/// SR-14, D530. A block that asks for the operating system alone may set
/// exactly what the plain values in its place may. A block that also has a
/// condition of a room or a panel, and one without any condition, may set
/// what those may only of a setting whose max scope is `room`, and nothing
/// else.
pub proof fn lemma_sr14_a_block_against_plain_values(meta: MetaModel, key: LayerKey, c: CondSet)
    ensures
        ({
            let block = LayerKey { condition: Some(c), ..key };
            let plain = LayerKey { condition: None, ..key };
            &&& (c.linux || c.macos || c.windows) && !c.dm && !c.encrypted && !c.favourite
                && !c.invite && !c.low_priority && !c.public && !c.thread ==> spec_permits(
                meta,
                block,
            ) == spec_permits(meta, plain)
            &&& c.dm || c.encrypted || c.favourite || c.invite || c.low_priority || c.public
                || c.thread || (!c.linux && !c.macos && !c.windows) ==> spec_permits(meta, block)
                == if meta.max_scope is Room {
                spec_permits(meta, plain)
            } else {
                Permit::Never(Ignored::BlockContent)
            }
        }),
{
}

/// SR-14. A layer of plain defaults and a policy layer of plain values are
/// never refused.
pub proof fn lemma_sr14_defaults_and_policy_are_never_refused(meta: MetaModel, key: LayerKey)
    requires
        key.scope is Default || key.scope is Policy,
        key.condition is None,
    ensures
        !(spec_permits(meta, key) is Never),
{
}

/// SR-22. A command-line layer is a plain layer of scope `session` and
/// source `CommandLine`. It may set every setting that is not `restricted`,
/// whatever the `session` flag says, and no `restricted` one.
pub proof fn lemma_sr22_command_line_is_refused_only_when_restricted(meta: MetaModel, depth: u8)
    ensures
        ({
            let key = LayerKey {
                scope: Scope::Session,
                depth,
                condition: None,
                source: Source::CommandLine,
            };
            &&& spec_permits(meta, key) is Never <==> meta.restricted
            &&& meta.restricted ==> spec_permits(meta, key) == Permit::Never(Ignored::Restricted)
        }),
{
}

/// SR-22. A command-line layer outranks every layer of a file scope and of
/// the default scope, and no policy layer.
pub proof fn lemma_sr22_command_line_outranks_files_and_not_policy(
    command_line: LayerKey,
    other: LayerKey,
)
    requires
        command_line.scope is Session,
    ensures
        other.scope is Default || file_scope(other.scope) ==> key_rank(other) < key_rank(
            command_line,
        ),
        other.scope is Policy ==> key_rank(command_line) < key_rank(other),
{
    if other.scope is Default || file_scope(other.scope) {
        lemma_sr7_scope_major(other, command_line);
    }
    if other.scope is Policy {
        lemma_sr7_scope_major(command_line, other);
    }
}

/// SR-7, D530, in values. The names of the operating systems stand between
/// `low_priority` and `public`, in the order Linux, macOS, Windows. So of
/// two blocks of one condition in one place, `[os=linux]` applies after
/// `[low_priority]` and before `[public]`, which wins; `[os=windows]`
/// applies before `[dm][os=windows]`, which has one condition more; and
/// `[dm][thread]` applies before `[encrypted][os=linux]`, as `dm` comes
/// before `encrypted`.
pub proof fn lemma_sr7_systems_in_the_order_of_names(place: LayerKey, none: CondSet)
    requires
        !asks_room(none) && !none.linux && !none.macos && !none.windows,
    ensures
        ({
            let at = |c: CondSet| key_rank(LayerKey { condition: Some(c), ..place });
            &&& key_rank(LayerKey { condition: None, ..place }) < at(
                CondSet { linux: true, ..none },
            )
            &&& at(CondSet { low_priority: true, ..none }) < at(CondSet { linux: true, ..none })
            &&& at(CondSet { linux: true, ..none }) < at(CondSet { macos: true, ..none })
            &&& at(CondSet { macos: true, ..none }) < at(CondSet { windows: true, ..none })
            &&& at(CondSet { windows: true, ..none }) < at(CondSet { public: true, ..none })
            &&& at(CondSet { thread: true, ..none }) < at(
                CondSet { dm: true, windows: true, ..none },
            )
            &&& at(CondSet { windows: true, ..none }) < at(
                CondSet { dm: true, windows: true, ..none },
            )
            &&& at(CondSet { dm: true, thread: true, ..none }) < at(
                CondSet { encrypted: true, linux: true, ..none },
            )
        }),
{
    reveal(key_rank);
}

/// The sorted names from a position on start at that position or later.
proof fn lemma_sorted_names_start_late(conditions: CondSet, from: int)
    requires
        0 <= from,
    ensures
        sorted_names(conditions, from).len() > 0 ==> sorted_names(conditions, from)[0] >= from,
    decreases 10 - from,
{
    if from < 10 && !holds_at(conditions, from) {
        lemma_sorted_names_start_late(conditions, from + 1);
    }
}

/// From any position on, two blocks with as many names left compare by
/// their sorted name lists as [`names_before_from`] says.
proof fn lemma_names_compare_from(a: CondSet, b: CondSet, from: int)
    requires
        0 <= from,
        sorted_names(a, from).len() == sorted_names(b, from).len(),
    ensures
        list_before(sorted_names(a, from), sorted_names(b, from)) == names_before_from(a, b, from),
    decreases 10 - from,
{
    if from < 10 {
        let la = sorted_names(a, from);
        let lb = sorted_names(b, from);
        let ta = sorted_names(a, from + 1);
        let tb = sorted_names(b, from + 1);
        lemma_sorted_names_start_late(a, from + 1);
        lemma_sorted_names_start_late(b, from + 1);
        if holds_at(a, from) && holds_at(b, from) {
            assert(la.drop_first() =~= ta);
            assert(lb.drop_first() =~= tb);
            lemma_names_compare_from(a, b, from + 1);
        } else if holds_at(a, from) {
            assert(la[0] == from);
            assert(lb == tb);
        } else if holds_at(b, from) {
            assert(lb[0] == from);
            assert(la == ta);
        } else {
            lemma_names_compare_from(a, b, from + 1);
        }
    }
}

/// The number of a block's conditions is the length of its sorted name list.
proof fn lemma_count_is_the_list_length(conditions: CondSet)
    ensures
        cond_count(conditions) == sorted_names(conditions, 0).len(),
{
    let c = conditions;
    assert(sorted_names(c, 10).len() == 0);
    assert(sorted_names(c, 9).len() == bit(c.thread) + sorted_names(c, 10).len());
    assert(sorted_names(c, 8).len() == bit(c.public) + sorted_names(c, 9).len());
    assert(sorted_names(c, 7).len() == bit(c.windows) + sorted_names(c, 8).len());
    assert(sorted_names(c, 6).len() == bit(c.macos) + sorted_names(c, 7).len());
    assert(sorted_names(c, 5).len() == bit(c.linux) + sorted_names(c, 6).len());
    assert(sorted_names(c, 4).len() == bit(c.low_priority) + sorted_names(c, 5).len());
    assert(sorted_names(c, 3).len() == bit(c.invite) + sorted_names(c, 4).len());
    assert(sorted_names(c, 2).len() == bit(c.favourite) + sorted_names(c, 3).len());
    assert(sorted_names(c, 1).len() == bit(c.encrypted) + sorted_names(c, 2).len());
    assert(sorted_names(c, 0).len() == bit(c.dm) + sorted_names(c, 1).len());
}

/// [`names_before`] is [`names_before_from`] the first position.
proof fn lemma_names_before_from_the_start(a: CondSet, b: CondSet)
    ensures
        names_before(a, b) == names_before_from(a, b, 0),
{
    assert(names_before_from(a, b, 9) == if a.thread != b.thread {
        a.thread
    } else {
        names_before_from(a, b, 10)
    });
    assert(names_before_from(a, b, 8) == if a.public != b.public {
        a.public
    } else {
        names_before_from(a, b, 9)
    });
    assert(names_before_from(a, b, 7) == if a.windows != b.windows {
        a.windows
    } else {
        names_before_from(a, b, 8)
    });
    assert(names_before_from(a, b, 6) == if a.macos != b.macos {
        a.macos
    } else {
        names_before_from(a, b, 7)
    });
    assert(names_before_from(a, b, 5) == if a.linux != b.linux {
        a.linux
    } else {
        names_before_from(a, b, 6)
    });
    assert(names_before_from(a, b, 4) == if a.low_priority != b.low_priority {
        a.low_priority
    } else {
        names_before_from(a, b, 5)
    });
    assert(names_before_from(a, b, 3) == if a.invite != b.invite {
        a.invite
    } else {
        names_before_from(a, b, 4)
    });
    assert(names_before_from(a, b, 2) == if a.favourite != b.favourite {
        a.favourite
    } else {
        names_before_from(a, b, 3)
    });
    assert(names_before_from(a, b, 1) == if a.encrypted != b.encrypted {
        a.encrypted
    } else {
        names_before_from(a, b, 2)
    });
}

/// SR-7. The tie between two blocks of the same number of conditions is
/// broken by the alphabetically sorted lists of their condition names,
/// compared in turn: [`names_before`] is that comparison. The number of
/// conditions is the length of the list.
pub proof fn lemma_sr7_ties_break_by_the_sorted_name_lists(a: CondSet, b: CondSet)
    ensures
        cond_count(a) == sorted_names(a, 0).len(),
        cond_count(a) == cond_count(b) ==> names_before(a, b) == list_before(
            sorted_names(a, 0),
            sorted_names(b, 0),
        ),
{
    lemma_count_is_the_list_length(a);
    lemma_count_is_the_list_length(b);
    lemma_names_before_from_the_start(a, b);
    if cond_count(a) == cond_count(b) {
        lemma_names_compare_from(a, b, 0);
    }
}

} // verus!
