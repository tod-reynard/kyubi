// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A message's source with stand-ins for what names somebody
//! ([D1120](../../../../docs/architecture.md#decision-records);
//! [features-and-mscs.md, The generic fallback and view source](../../../../docs/features-and-mscs.md#the-generic-fallback-and-view-source)).
//!
//! What stays is decided by the core (`kyubi_core::source_copy`, component
//! 188): how a field is treated under its parent, what is shown of a value,
//! and which pieces of a text may be copied. This module converts for it. It
//! reads the JSON, looks each field and each constant up in the lists of
//! known names below, collects the names to hide, and numbers the stand-ins
//! in the order they are first written.
//!
//! Without the real text nothing hangs on a name being found: a word that is
//! on no list gets a stand-in too, only a plainer one.

use std::collections::HashMap;
use std::fmt::Write as _;

use kyubi_core::ids::{EventId, MxcUri, RoomAlias, RoomId, ServerName, UserId};
use kyubi_core::source_copy::{Distance, Key, Shown, Treat, Value as Held, What};
use kyubi_core::source_copy::{distance, pieces, show_value, stays, text_stays, treat_field};
use serde_json::{Map, Value};

/// Texts of every message, kept wherever they stand.
const FIXED: &[&str] = &[
    "https://matrix.to/#/",
    "http://",
    "https://",
    "mailto:",
    "matrix:u/",
    "matrix:r/",
    "matrix:roomid/",
    "mxc://",
    "?via=",
    "&via=",
    "&amp;via=",
    "@room",
    "&amp;",
    "&lt;",
    "&gt;",
    "&quot;",
    "&apos;",
    "&#39;",
    "&#x27;",
    "&nbsp;",
    "%21",
    "%23",
    "%24",
    "%3A",
    "%40",
];

/// The tags and attributes Matrix lists for a formatted body, and the few
/// that clients send besides.
const MARKUP: &str = "\
    a alt b blockquote br caption class code color data-md \
    data-mx-bg-color data-mx-color data-mx-emoticon data-mx-maths \
    data-mx-pill data-mx-profile-fallback data-mx-spoiler del details div \
    em font h1 h2 h3 h4 h5 h6 height hr href i img li mx-reply ol p pre \
    rel s span src start strike strong style sub summary sup table target \
    tbody td th thead title tr u ul width";

/// The constants that are kept as they are: what the specification, its
/// proposals and well-known clients write as a type, a format or a choice.
const CONSTANTS: &str = "\
    m.call.answer m.call.candidates m.call.hangup m.call.invite \
    m.call.member m.call.negotiate m.call.reject m.call.select_answer \
    m.encrypted m.key.verification.accept m.key.verification.cancel \
    m.key.verification.done m.key.verification.key m.key.verification.mac \
    m.key.verification.ready m.key.verification.request \
    m.key.verification.start m.message m.poll.end m.poll.response \
    m.poll.start m.policy.rule.room m.policy.rule.server \
    m.policy.rule.user m.reaction m.room.aliases m.room.avatar \
    m.room.canonical_alias m.room.create m.room.encrypted \
    m.room.encryption m.room.guest_access m.room.history_visibility \
    m.room.join_rules m.room.member m.room.message m.room.name \
    m.room.pinned_events m.room.power_levels m.room.redaction \
    m.room.server_acl m.room.third_party_invite m.room.tombstone \
    m.room.topic m.rtc.member m.rtc.notification m.space.child \
    m.space.parent m.sticker org.matrix.msc3381.poll.end \
    org.matrix.msc3381.poll.response org.matrix.msc3381.poll.start \
    org.matrix.msc3401.call.member org.matrix.msc3672.beacon \
    org.matrix.msc3672.beacon_info m.audio m.emote m.file m.image \
    m.location m.notice m.server_notice m.text m.video m.annotation \
    m.reference m.replace m.thread org.matrix.custom.html \
    m.megolm.v1.aes-sha2 m.olm.v1.curve25519-aes-sha2 \
    org.matrix.msc3381.poll.disclosed org.matrix.msc3381.poll.undisclosed \
    m.disclosed m.undisclosed text/html text/plain text/markdown \
    application/json application/octet-stream application/pdf \
    application/zip audio/aac audio/flac audio/mp4 audio/mpeg audio/ogg \
    audio/wav image/apng image/avif image/gif image/heic image/jpeg \
    image/jxl image/png image/svg+xml image/webp video/mp4 video/quicktime \
    video/webm ban invite join knock leave public private restricted \
    knock_restricted shared invited joined world_readable can_join \
    forbidden m.space m.ban m.user_not_verified m.user_blocked v1 v2 1 2 3 \
    4 5 6 7 8 9 10 11 12";

/// The endings of a file's name that stay with its stand-in.
const ENDINGS: &str = "\
    aac apng avif bmp doc docx flac gif heic jpeg jpg json jxl m4a md mkv \
    mov mp3 mp4 ods odt ogg opus pdf png pptx svg toml txt wav webm webp \
    xlsx zip";

/// The fields a constant stands in.
const CONSTANT_FIELDS: &str = "\
    algorithm format guest_access history_visibility join_rule kind \
    membership mimetype msgtype recommendation rel_type room_version type \
    v";

/// The fields that hold text people write back.
const TEXT_FIELDS: &str = "\
    body m.text org.matrix.msc1767.text reason topic";

/// The fields that hold a number that names nobody. The width, the height,
/// the size and the length of a file are not among them.
const COUNT_FIELDS: &str = "\
    ban count events events_default highlight_count invite kick \
    max_selections notification_count notifications redact room \
    rotation_period_ms rotation_period_msgs state_default users \
    users_default";

/// The fields that hold a time.
const TIME_FIELDS: &str = "\
    created_ts expires_ts m.ts org.matrix.msc3488.ts origin_server_ts ts";

/// The fields of which nothing stays.
const REMOVED_FIELDS: &str = "\
    access_token blurhash ciphertext commitment device_id ephemeral_key \
    from_device geo_uri hashes iv key keys mac master_key membership_id \
    org.matrix.msc3488.location m.location self_signing_key sender_device \
    sender_key session_id session_key signatures thumbhash token \
    transaction_id txn_id uri user_signing_key waveform \
    xyz.amorgan.blurhash xyz.amorgan.thumbhash";

/// The fields that hold a place, which the texts beside them tell too.
const PLACES: &[&str] = &["geo_uri", "m.location", "org.matrix.msc3488.location"];

/// The other known fields: IDs, names, flags and what holds more fields.
const OTHER_FIELDS: &str = "\
    additional_creators age algorithms alias allow allow_ip_literals \
    alt_aliases answers auth_events auto_join avatar_url content creator \
    current_user_participated deny depth displayname duration entity \
    event_id file filename h id info is_animated is_direct is_falling_back \
    join_authorised_via_users_server latest_event m.audio m.caption \
    m.federate m.file m.image m.in_reply_to m.mentions m.new_content \
    m.poll m.poll.response m.poll.start m.reference m.relates_to \
    m.relations m.replace m.selections m.thread m.topic name order \
    org.matrix.msc1767.audio org.matrix.msc1767.file \
    org.matrix.msc1767.image org.matrix.msc3245.voice \
    org.matrix.msc3245.voice.v2 org.matrix.msc3381.poll.response \
    org.matrix.msc3381.poll.start org.matrix.msc4075.rtc.notification \
    page_url pinned predecessor prev_content prev_events prev_sender \
    question redacted_because redacts replaces_state replacement_room \
    room_id sender server shortcode size state_key suggested \
    thumbnail_file thumbnail_info thumbnail_url unsigned url user_id \
    user_ids via w";

/// Whether `word` is one of the words of `list`.
fn listed(list: &str, word: &str) -> bool {
    list.split_ascii_whitespace().any(|known| known == word)
}

/// What is known of a field called `key` of `map`, the object `parent`
/// names, and of the treatment it gives its values.
fn known(parent: Option<&str>, map: &Map<String, Value>, key: &str) -> Option<Treat> {
    if key == "formatted_body" || listed(TEXT_FIELDS, key) {
        // The texts beside a location are the client's: they hold the
        // place, and often the time.
        let is_place = map.get("msgtype").and_then(Value::as_str) == Some("m.location")
            || PLACES.iter().any(|field| map.contains_key(*field));
        if is_place {
            return Some(Treat::Removed);
        }
        // A text whose object says what it is written in.
        let is_plain = map
            .get("mimetype")
            .is_none_or(|kind| kind.as_str() == Some("text/plain"));
        if !is_plain {
            return Some(Treat::Html);
        }
    }
    // A reaction is a text. Elsewhere a `key` is one of encryption.
    if key == "key" && parent == Some("m.relates_to") {
        return Some(Treat::Text);
    }
    if key == "formatted_body" {
        return Some(Treat::Html);
    }
    // The levels to send an event are listed by the event's type.
    if parent == Some("events") && listed(CONSTANTS, key) {
        return Some(Treat::Count);
    }
    [
        (CONSTANT_FIELDS, Treat::Constant),
        (TEXT_FIELDS, Treat::Text),
        (COUNT_FIELDS, Treat::Count),
        (TIME_FIELDS, Treat::Time),
        (REMOVED_FIELDS, Treat::Removed),
        (OTHER_FIELDS, Treat::Other),
    ]
    .into_iter()
    .find_map(|(fields, treat)| listed(fields, key).then_some(treat))
}

/// Whether a text is a whole Matrix identifier.
fn is_id(text: &str) -> bool {
    UserId::parse(text).is_ok()
        || RoomAlias::parse(text).is_ok()
        || RoomId::parse(text).is_ok()
        || EventId::parse(text).is_ok()
}

/// What a stand-in stands for. Each has numbers of its own.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    User,
    Server,
    Room,
    Alias,
    Event,
    Media,
    File(&'static str),
    Name,
    Field,
    Constant,
    Word,
}

impl Kind {
    /// The stand-in of number `n`.
    fn label(self, n: usize) -> String {
        match self {
            Self::User => format!("user{n}"),
            // A name that can never be a real server's (RFC 2606).
            Self::Server => format!("server{n}.example"),
            Self::Room => format!("room{n}"),
            Self::Alias => format!("alias{n}"),
            Self::Event => format!("event{n}"),
            Self::Media => format!("media{n}"),
            Self::File("") => format!("file{n}"),
            Self::File(ending) => format!("file{n}.{ending}"),
            Self::Name => format!("name{n}"),
            Self::Field => format!("field{n}"),
            Self::Constant => format!("custom{n}"),
            Self::Word => format!("word{n}"),
        }
    }

    /// The kind that counts together with this one.
    fn counted(self) -> Self {
        match self {
            Self::File(_) => Self::File(""),
            kind => kind,
        }
    }
}

/// A name to hide.
struct Name {
    kind: Kind,
    /// The name without regard to case, by which it is numbered.
    of: String,
    /// What stands around it in this spelling, and is written around its
    /// stand-in.
    around: (&'static str, &'static str),
}

/// The people and accounts the panel knows of, besides what the source
/// holds.
#[derive(Default, PartialEq, Eq)]
pub(super) struct Known {
    /// The user ID of the account the message is shown as.
    pub(super) seen_by: Option<String>,
    /// The user IDs of the other accounts of the window's profile.
    pub(super) others: Vec<String>,
    /// The names those other accounts go by.
    pub(super) others_names: Vec<String>,
    /// The names of people in the room and of the room.
    pub(super) names: Vec<String>,
}

/// What the user chose for a redacted source; each view starts without
/// either.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Choices {
    /// Whether the text people wrote stays.
    pub(super) real_text: bool,
    /// Whether the copy says which other people in it are the user's own
    /// accounts.
    pub(super) my_accounts: bool,
}

/// A redacted source.
pub(super) struct Redacted {
    /// What stands over the events in the panel and in the copy.
    pub(super) intro: String,
    /// The events, each as the source it was made from stood in the call;
    /// `None` for one that is not JSON, of which nothing is shown.
    pub(super) events: Vec<Option<Value>>,
}

/// The accounts of `known.others` that `sources` name.
pub(super) fn others_named<'a>(sources: &[&str], known: &'a Known) -> Vec<&'a str> {
    let mut lister = Lister::default();
    for source in sources {
        if let Ok(value) = serde_json::from_str::<Value>(source) {
            lister.value(None, Treat::Other, &value);
        }
    }
    known
        .others
        .iter()
        .map(String::as_str)
        .filter(|id| {
            Some(*id) != known.seen_by.as_deref() && lister.users.contains(&id.to_lowercase())
        })
        .collect()
}

/// The redacted form of `sources`, the JSON of a message's events.
pub(super) fn redacted(sources: &[&str], known: &Known, choices: Choices) -> Redacted {
    let parsed: Vec<Option<Value>> = sources
        .iter()
        .map(|source| serde_json::from_str(source).ok())
        .collect();
    // The names of the user's other accounts are looked for only where the
    // text stays: elsewhere a stand-in of its own kind would say that a
    // word means something to the user.
    let mut lister = Lister::of(&parsed, known, choices.real_text);
    let real_text = text_stays(choices.real_text, !lister.left_out);
    if choices.real_text && !real_text {
        lister = Lister::of(&parsed, known, false);
    }
    let base = parsed
        .iter()
        .flatten()
        .find_map(|event| event.get("origin_server_ts")?.as_u64());
    let mut writer = Writer::new(lister, real_text, base);
    let events: Vec<Option<Value>> = parsed
        .iter()
        .map(|event| Some(writer.value(None, Treat::Other, event.as_ref()?)))
        .collect();

    let mut intro = if real_text {
        "The source of a message. Its text is real; names, IDs, servers and files have \
         stand-ins, each the same one throughout."
            .to_owned()
    } else {
        "The source of a message. Names, IDs, servers, files and words have stand-ins, \
         each the same one throughout."
            .to_owned()
    };
    if choices.real_text && !real_text {
        intro.push_str("\nIts text is not kept: it holds more names than are looked for.");
    }
    if let Some(id) = &known.seen_by {
        intro.push_str("\nSeen as ");
        intro.push_str(&writer.text(Treat::Other, false, id));
        intro.push('.');
    }
    if choices.my_accounts {
        for id in others_named(sources, known) {
            intro.push_str("\nThe same person also has ");
            intro.push_str(&writer.text(Treat::Other, false, id));
            intro.push('.');
        }
    }
    Redacted { intro, events }
}

/// The localpart and the server of an ID whose colon is at `colon`.
fn split(id: &str, colon: usize) -> (&str, &str) {
    (
        id.get(1..colon).unwrap_or_default(),
        id.get(colon + 1..).unwrap_or_default(),
    )
}

/// A server name without its port.
fn host(server: &str) -> &str {
    match server.rsplit_once(':') {
        Some((host, port)) if !host.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => host,
        _ => server,
    }
}

/// The server's name, with its port, that `text` starts with. It ends where
/// no such name goes on, so a mark of any script may follow.
fn server_at(text: &str) -> &str {
    let run = |from: usize, of: fn(&u8) -> bool| {
        from + text
            .bytes()
            .skip(from)
            .take(LONGEST_ID)
            .take_while(of)
            .count()
    };
    let end = if text.starts_with('[') {
        text.bytes()
            .take(LONGEST_ID)
            .position(|b| b == b']')
            .map_or(0, |at| at + 1)
    } else {
        run(0, |b| b.is_ascii_alphanumeric() || b".-".contains(b))
    };
    let name = text
        .get(..end)
        .unwrap_or_default()
        .trim_end_matches(['.', '-']);
    let colon = name.len();
    if name.is_empty() || text.as_bytes().get(colon) != Some(&b':') {
        return name;
    }
    let port = run(colon + 1, u8::is_ascii_digit);
    if port == colon + 1 {
        name
    } else {
        text.get(..port).unwrap_or(name)
    }
}

/// The start of `text` that an ID without a server can be: letters, digits,
/// `-` and `_`, and with `slashes` also `/` and `+`, as the third version of
/// rooms has them.
fn opaque_at(text: &str, slashes: bool) -> &str {
    let end = text
        .bytes()
        .take(LONGEST_ID)
        .take_while(|b| {
            b.is_ascii_alphanumeric() || b"-_".contains(b) || (slashes && b"/+".contains(b))
        })
        .count();
    text.get(..end).unwrap_or_default()
}

/// The texts and the fields' names of `value`, one to a line, their ASCII
/// letters small.
fn all_texts(value: &Value, out: &mut String) {
    let mut add = |text: &str| {
        out.extend(text.chars().map(|c| c.to_ascii_lowercase()));
        out.push('\n');
    };
    match value {
        Value::String(text) => add(text),
        Value::Array(items) => {
            for item in items {
                all_texts(item, out);
            }
        }
        Value::Object(map) => {
            for (name, value) in map {
                all_texts(&Value::String(name.clone()), out);
                all_texts(value, out);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// Collects the names to hide, in the order they are found: a name found as
/// one thing stays that thing.
#[derive(Default)]
struct Lister {
    /// The texts the names are hidden in ([`all_texts`]). A name that is
    /// not in them needs no entry.
    texts: String,
    /// Whether a name in the texts has no entry.
    left_out: bool,
    entries: Vec<Vec<u8>>,
    names: Vec<Name>,
    at: HashMap<Vec<u8>, usize>,
    /// The users the sources name, without regard to case.
    users: std::collections::HashSet<String>,
}

/// The longest identifier, in bytes.
const LONGEST_ID: usize = 255;
/// The length of an ID that is a hash: 32 bytes in base 64.
const HASH: usize = 43;
/// The longest name that is looked for, in bytes: a display name of 256
/// characters.
const LONGEST_NAME: usize = 1024;
/// The length from which letters behind `!` or `$` are an ID and no word:
/// `!important` and `$20` are none.
const MOST_WORDS: usize = 15;
/// How many spellings are looked for. The people of a busy room fit.
const MOST_NAMES: usize = 2_000;

impl Lister {
    /// The names to hide in `events`: those the events hold, those of the
    /// room and of the account the message is seen as, and with `others`
    /// those of the user's other accounts.
    fn of(events: &[Option<Value>], known: &Known, others: bool) -> Self {
        let mut lister = Self::default();
        for value in events.iter().flatten() {
            all_texts(value, &mut lister.texts);
        }
        // The copy names it.
        if let Some(id) = &known.seen_by {
            lister.texts.push_str(&id.to_ascii_lowercase());
        }
        for value in events.iter().flatten() {
            lister.value(None, Treat::Other, value);
        }
        if let Some(id) = &known.seen_by {
            lister.id(id);
        }
        for name in &known.names {
            lister.person(name);
        }
        if others {
            for id in &known.others {
                if let Ok(user) = UserId::parse(id) {
                    let (localpart, server) = split(user.as_str(), user.colon());
                    lister.add(Kind::Name, localpart);
                    lister.add(Kind::Server, host(server));
                }
            }
            for name in &known.others_names {
                lister.person(name);
            }
        }
        lister
    }

    /// Adds `name`, in each spelling a text may hold it in.
    fn add(&mut self, kind: Kind, name: &str) {
        let name = name.trim();
        // A name of marks alone would take the marks of every text.
        if !name.contains(|c: char| c.is_alphanumeric() || !c.is_ascii()) {
            return;
        }
        let of = name.to_lowercase();
        // The core compares ASCII letters without case, and no others.
        let mut spellings = vec![
            name.to_owned(),
            of.clone(),
            name.to_uppercase(),
            escaped(name),
            // Some clients escape in a link only what would end a step.
            name.replace('/', "%2F"),
        ];
        spellings.extend(in_html(name));
        spellings.retain(|spelling| self.texts.contains(&spelling.to_ascii_lowercase()));
        // `_` belongs to a word, as it does for push rules, so emphasis
        // in Markdown makes a word of its own.
        let marks: &[(&str, &str)] = match kind {
            Kind::User | Kind::Name => &[("", ""), ("_", "_"), ("__", "__"), ("_", ""), ("", "_")],
            _ => &[("", "")],
        };
        for spelling in &spellings {
            for (before, behind) in marks.iter().copied() {
                let entry = format!("{before}{spelling}{behind}").into_bytes();
                let folded = entry.to_ascii_lowercase();
                if self.at.contains_key(&folded) {
                    continue;
                }
                if self.entries.len() >= MOST_NAMES || spelling.len() > LONGEST_NAME {
                    self.left_out = true;
                    return;
                }
                self.at.insert(folded, self.entries.len());
                self.entries.push(entry);
                self.names.push(Name {
                    kind,
                    of: of.clone(),
                    around: (before, behind),
                });
            }
        }
    }

    /// Adds the parts of `text` if it is a whole identifier or media address.
    fn id(&mut self, text: &str) -> bool {
        if let Ok(user) = UserId::parse(text) {
            let (localpart, server) = split(text, user.colon());
            self.users.insert(text.to_lowercase());
            self.add(Kind::User, localpart);
            self.add(Kind::Server, host(server));
        } else if let Ok(alias) = RoomAlias::parse(text) {
            let (localpart, server) = split(text, alias.colon());
            self.add(Kind::Alias, localpart);
            self.add(Kind::Server, host(server));
        } else if let Ok(room) = RoomId::parse(text) {
            let (opaque, server) = split(text, room.colon().unwrap_or(text.len()));
            self.add(Kind::Room, opaque);
            self.add(Kind::Server, host(server));
        } else if EventId::parse(text).is_ok() {
            // Those of the first room versions end with a server.
            let (opaque, server) = split(text, text.rfind(':').unwrap_or(text.len()));
            self.add(Kind::Event, opaque);
            self.add(Kind::Server, host(server));
        } else if let Ok(media) = MxcUri::parse(text) {
            let server = text.get("mxc://".len()..media.slash()).unwrap_or_default();
            self.add(Kind::Server, host(server));
            self.add(
                Kind::Media,
                text.get(media.slash() + 1..).unwrap_or_default(),
            );
        } else {
            return false;
        }
        true
    }

    /// Adds `text` if it is a server's name, or names all servers under one.
    fn server(&mut self, text: &str) -> bool {
        let name = text.strip_prefix("*.").unwrap_or(text);
        let is_one = ServerName::parse(name).is_ok();
        if is_one {
            self.add(Kind::Server, host(name));
        }
        is_one
    }

    /// Adds the identifiers a text holds, whatever stands around them.
    fn within(&mut self, text: &str) {
        for token in text.split_whitespace() {
            let whole = unescaped(token);
            for (at, _) in whole.match_indices(['@', '#', '!', '$']) {
                self.identifier(whole.get(at..).unwrap_or_default());
            }
            // The rest is found without regard to case, as names are.
            let whole = whole.to_ascii_lowercase();
            for link in whole.split("matrix:").skip(1) {
                self.matrix_link(link);
            }
            for media in whole.split("mxc://").skip(1) {
                self.media(media);
            }
            for route in whole.split("via=").skip(1) {
                let _found = self.server(server_at(route));
            }
            if let Some((before, behind)) = whole.split_once("/_matrix/") {
                self.add(
                    Kind::Server,
                    host(server_at(before.rsplit('/').next().unwrap_or_default())),
                );
                for step in ["/download/", "/thumbnail/"] {
                    for media in behind.split(step).skip(1) {
                        self.media(media);
                    }
                }
            }
        }
    }

    /// Adds the server and the ID that a media address goes on with.
    fn media(&mut self, address: &str) {
        let server = server_at(address);
        if let Some(id) = address
            .get(server.len()..)
            .and_then(|rest| rest.strip_prefix('/'))
            && self.server(server)
        {
            self.add(Kind::Media, opaque_at(id, false));
        }
    }

    /// Adds the IDs of a `matrix:` link, whose kinds stand before them in
    /// place of their first signs.
    fn matrix_link(&mut self, link: &str) {
        let steps: Vec<&str> = link.split(['/', '?']).collect();
        for step in steps.windows(2) {
            let [kind, id] = step else { continue };
            let sign = match *kind {
                "u" | "user" => '@',
                "r" | "room" => '#',
                "roomid" => '!',
                "e" | "event" => '$',
                _ => continue,
            };
            self.identifier(&format!("{sign}{id}"));
        }
    }

    /// Adds the identifier that `text`, which starts with the sign of one,
    /// may start with.
    fn identifier(&mut self, text: &str) {
        let rest = text.get(1..).unwrap_or_default();
        let ends = |c: char| c.is_whitespace() || "<>\"'()[]{}|\\,;?&".contains(c);
        let colon = rest
            .char_indices()
            .take_while(|(at, c)| *at < LONGEST_ID && !ends(*c))
            .find(|(_, c)| *c == ':');
        // `!` and `$` stand before many a word that is no ID.
        let doubtful = text.starts_with(['!', '$']);
        if let Some((colon, _)) = colon {
            let server = server_at(rest.get(colon + 1..).unwrap_or_default());
            let own = rest.get(..colon).unwrap_or_default();
            // The `#/` of a link, with an ID behind it.
            let is_link = own.starts_with('/')
                || ["/@", "/#", "/!", "/$"]
                    .iter()
                    .any(|step| own.contains(step));
            let is_server = !server.is_empty()
                && (!doubtful || colon >= MOST_WORDS || server.contains(['.', '[', ':']));
            if !is_link
                && is_server
                && self.id(text.get(..colon + 2 + server.len()).unwrap_or_default())
            {
                return;
            }
        }
        if !doubtful {
            return;
        }
        let kind = if text.starts_with('!') {
            Kind::Room
        } else {
            Kind::Event
        };
        let id = opaque_at(rest, false);
        if id.len() >= MOST_WORDS {
            // A `_` behind a hash can be emphasis, or the text's own.
            self.add(kind, id.get(..HASH).unwrap_or(id));
            self.add(kind, id);
        }
        let id = opaque_at(rest, true);
        if let Some(id) = id.get(..HASH) {
            self.add(kind, id);
        }
    }

    /// Adds the name somebody goes by. Where that is their ID, also without
    /// its `@`, it stays two names: which of them two people share is what
    /// a stand-in for the whole would hide.
    fn person(&mut self, name: &str) {
        let name = name.trim();
        let id = format!("@{}", name.strip_prefix('@').unwrap_or(name));
        if name.contains(char::is_whitespace) || !self.id(&id) {
            self.add(Kind::Name, name);
        }
    }

    /// Adds the names the links to people of an HTML text show.
    fn shown_names(&mut self, html: &str) {
        for link in html.split("https://matrix.to/#/").skip(1) {
            if !link.starts_with(['@']) && !link.starts_with("%40") {
                continue;
            }
            let shown = link
                .split_once('>')
                .and_then(|(_, rest)| rest.split_once('<'))
                .map(|(shown, _)| shown.trim());
            if let Some(shown) = shown {
                let shown = shown.strip_prefix('@').unwrap_or(shown);
                self.person(shown);
                self.person(&out_of_html(shown));
            }
        }
    }

    /// Adds the name of a file, whose ending its stand-in keeps if it is a
    /// common one.
    fn file(&mut self, name: &str) {
        let ending = name
            .rsplit_once('.')
            .map(|(_, ending)| ending.to_ascii_lowercase());
        let ending = ending
            .and_then(|e| ENDINGS.split_ascii_whitespace().find(|known| *known == e))
            .unwrap_or_default();
        self.add(Kind::File(ending), name);
    }

    /// Adds the names of the value of `key`, which is treated as `treat`.
    fn value(&mut self, key: Option<&str>, treat: Treat, value: &Value) {
        match value {
            Value::String(text) => {
                let whole = !matches!(treat, Treat::Text | Treat::Html | Treat::Removed);
                match (treat, key) {
                    (Treat::Removed, _) => {}
                    (_, Some("filename")) => self.file(text),
                    (_, Some("displayname")) => self.person(text),
                    (_, Some("via" | "server" | "allow" | "deny" | "entity"))
                        if self.server(text) => {}
                    _ if whole && self.id(text) => {}
                    _ => {
                        if treat == Treat::Html {
                            self.shown_names(text);
                        }
                        self.within(text);
                    }
                }
            }
            Value::Array(items) => {
                for item in items {
                    self.value(key, treat, item);
                }
            }
            Value::Object(map) => {
                // A file's message without `filename` has its name as body.
                let named = ["m.audio", "m.file", "m.image", "m.video"]
                    .iter()
                    .any(|kind| map.get("msgtype").and_then(Value::as_str) == Some(kind))
                    && !map.contains_key("filename");
                if named && let Some(body) = map.get("body").and_then(Value::as_str) {
                    self.file(body);
                }
                for (name, value) in map {
                    let _found = self.id(name);
                    let treat = treat_field(treat, looked_up(key, map, name));
                    self.value(Some(name), treat, value);
                }
            }
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
    }
}

/// How HTML may write an apostrophe and a quotation mark.
const APOSTROPHES: &[&str] = &["'", "&#39;", "&#x27;", "&apos;", "&#039;"];
const QUOTES: &[&str] = &["\"", "&quot;", "&#34;", "&#x22;"];

/// The spellings HTML may have for `name`.
fn in_html(name: &str) -> Vec<String> {
    let name = name
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    APOSTROPHES
        .iter()
        .flat_map(|apostrophe| QUOTES.iter().map(move |quote| (apostrophe, quote)))
        .map(|(apostrophe, quote)| name.replace('\'', apostrophe).replace('"', quote))
        .collect()
}

/// The text HTML writes as `html`, without the rarer names of signs.
fn out_of_html(html: &str) -> String {
    let mut text = html.replace("&lt;", "<").replace("&gt;", ">");
    for (sign, spellings) in [("'", APOSTROPHES), ("\"", QUOTES)] {
        for spelling in spellings {
            text = text.replace(spelling, sign);
        }
    }
    text.replace("&nbsp;", " ").replace("&amp;", "&")
}

/// `text` with every byte escaped that an address may not hold as it is.
fn escaped(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push('%');
            for digit in [byte >> 4, byte & 15] {
                out.extend(char::from_digit(digit.into(), 16).map(|d| d.to_ascii_uppercase()));
            }
        }
    }
    out
}

/// `text` with the escapes of an address undone, where that gives a text.
fn unescaped(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(byte) = bytes.get(at) {
        let escape = text
            .get(at + 1..at + 3)
            .filter(|_| *byte == b'%')
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        out.push(escape.unwrap_or(*byte));
        at += if escape.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

/// What the lists say of a field's name.
fn looked_up(parent: Option<&str>, map: &Map<String, Value>, key: &str) -> Key {
    match known(parent, map, key) {
        Some(treat) => Key::Known(treat),
        None if is_id(key) => Key::Id,
        None => Key::Unlisted,
    }
}

/// Writes the stand-ins.
struct Writer {
    entries: Vec<Vec<u8>>,
    names: Vec<Name>,
    fixed: Vec<Vec<u8>>,
    markup: Vec<Vec<u8>>,
    real_text: bool,
    /// The time the others are told from.
    base: Option<u64>,
    /// How many of each kind have a number.
    count: HashMap<Kind, usize>,
    given: HashMap<(Kind, String), String>,
}

impl Writer {
    fn new(lister: Lister, real_text: bool, base: Option<u64>) -> Self {
        // Somebody may be called `room`: their name goes before the mention.
        let is_room = lister.names.iter().any(|name| name.of == "room");
        Self {
            entries: lister.entries,
            names: lister.names,
            fixed: FIXED
                .iter()
                .filter(|text| !(is_room && **text == "@room"))
                .map(|text| text.as_bytes().to_vec())
                .collect(),
            markup: MARKUP
                .split_ascii_whitespace()
                .map(|name| name.as_bytes().to_vec())
                .collect(),
            real_text,
            base,
            count: HashMap::new(),
            given: HashMap::new(),
        }
    }

    /// The stand-in of `of`: the one it has, or the next.
    fn stand_in(&mut self, kind: Kind, of: &str) -> String {
        let key = (kind.counted(), of.to_owned());
        if let Some(label) = self.given.get(&key) {
            return label.clone();
        }
        let n = self.count.entry(kind.counted()).or_default();
        *n += 1;
        let label = kind.label(*n);
        self.given.insert(key, label.clone());
        label
    }

    /// `text` as the core cuts it, with a stand-in for each piece that does
    /// not stay.
    fn text(&mut self, treat: Treat, html: bool, text: &str) -> String {
        let cut = pieces(
            text.as_bytes(),
            html,
            &self.fixed,
            &self.entries,
            &self.markup,
        );
        let mut out = String::with_capacity(text.len());
        for piece in cut {
            // Every end of a piece is a character's, since all the lists are
            // UTF-8 (RC-9).
            let part = text.get(piece.start..piece.end).unwrap_or_default();
            if stays(piece.what, treat, self.real_text) {
                out.push_str(part);
                continue;
            }
            let name = match piece.what {
                What::Name { index } => self
                    .names
                    .get(index)
                    .map(|name| (name.kind, name.of.clone(), name.around)),
                _ => None,
            };
            let (kind, of, (before, behind)) =
                name.unwrap_or_else(|| (Kind::Word, part.to_lowercase(), ("", "")));
            out.push_str(before);
            out.push_str(&self.stand_in(kind, &of));
            out.push_str(behind);
        }
        out
    }

    /// A time as told from the event's own.
    fn elapsed(&self, time: Option<u64>) -> String {
        let (Some(base), Some(time)) = (self.base, time) else {
            return "[number]".to_owned();
        };
        match distance(base, time) {
            Distance::Same => "[time]".to_owned(),
            Distance::After { seconds } => format!("[time + {seconds} s]"),
            Distance::Before { seconds } => format!("[time - {seconds} s]"),
            Distance::LongAfter => "[time, more than a year later]".to_owned(),
            Distance::LongBefore => "[time, more than a year earlier]".to_owned(),
        }
    }

    /// What is shown of the value of `key`, which is treated as `treat`.
    fn value(&mut self, key: Option<&str>, treat: Treat, value: &Value) -> Value {
        let held = match value {
            Value::Null => Held::Null,
            Value::Bool(_) => Held::Bool,
            Value::Number(_) => Held::Number,
            Value::String(text) if text.is_empty() => Held::EmptyString,
            Value::String(text) => Held::String {
                known: listed(CONSTANTS, text),
            },
            Value::Array(_) | Value::Object(_) => Held::Container,
        };
        match (show_value(treat, held), value) {
            (Shown::AsIs, value) => value.clone(),
            (Shown::Elapsed, value) => self.elapsed(value.as_u64()).into(),
            (Shown::StandIn, Value::String(text)) => self.stand_in(Kind::Constant, text).into(),
            (Shown::Pieces { html }, Value::String(text)) => self.text(treat, html, text).into(),
            (Shown::Inside, Value::Array(items)) => items
                .iter()
                .map(|item| self.value(key, treat, item))
                .collect(),
            (Shown::Inside, Value::Object(map)) => self.object(key, treat, map),
            (Shown::Kind, Value::String(_)) => "[string]".into(),
            (Shown::Kind, Value::Number(_)) => "[number]".into(),
            (Shown::Kind, Value::Bool(_)) => "[boolean]".into(),
            // `Removed`, and what the core never answers for such a value.
            _ => "[removed]".into(),
        }
    }

    /// The object of `key`, each field under its own treatment.
    fn object(&mut self, key: Option<&str>, treat: Treat, map: &Map<String, Value>) -> Value {
        let mut out = Map::new();
        let mut alike: HashMap<String, usize> = HashMap::new();
        for (name, value) in map {
            let field = looked_up(key, map, name);
            let mut shown = match field {
                Key::Known(_) => name.clone(),
                Key::Id => self.text(Treat::Other, false, name),
                Key::Unlisted => self.stand_in(Kind::Field, name),
            };
            // Two IDs that differ in case alone have one stand-in.
            let nth = alike.entry(shown.clone()).or_default();
            *nth += 1;
            if *nth > 1 {
                let _ok = write!(shown, " ({nth})");
            }
            let value = self.value(Some(name), treat_field(treat, field), value);
            out.insert(shown, value);
        }
        Value::Object(out)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Choices, Known, others_named, redacted};

    /// The reply behind D1120, with invented people: Cleo answers one of
    /// two accounts that share a localpart, from a client that writes the
    /// old fallback and no `m.mentions`. Its fields are in the order of the
    /// alphabet, so that the stand-ins have the same numbers whether or not
    /// `serde_json` keeps the order (a feature other crates turn on).
    fn reply() -> String {
        json!({
            "content": {
                "body": "> <@ann:first.example.org> how's that\n\nnever mind, Ann Lee",
                "format": "org.matrix.custom.html",
                "formatted_body": "<mx-reply><blockquote>\
                    <a href=\"https://matrix.to/#/!pKzWnRtYvBxQsDfGhJ:first.example.org/$Hs7Yq2Vb9Xc4Kd1Lm6Pn3Rt8Zw5Fg0Jj-uEaIoSiTyB?via=first.example.org\">In reply to</a> \
                    <a href=\"https://matrix.to/#/@ann:first.example.org\">Ann Lee</a><br>how's that\
                    </blockquote></mx-reply>never mind, Ann Lee",
                "m.relates_to": {
                    "m.in_reply_to": {"event_id": "$Hs7Yq2Vb9Xc4Kd1Lm6Pn3Rt8Zw5Fg0Jj-uEaIoSiTyB"}
                },
                "msgtype": "m.text",
                "org.example.private.app": {"body": "deep", "n": 7, "on": true}
            },
            "event_id": "$qm3Ej8Zk1Wv0Ty5Rb7Nc2Xs9Lp4Hd6Gf_uKaIoMeQ-A",
            "origin_server_ts": 1_700_000_000_000_u64,
            "room_id": "!pKzWnRtYvBxQsDfGhJ:first.example.org",
            "sender": "@cleo:third.example.net",
            "type": "m.room.message",
            "unsigned": {"age": 1234, "transaction_id": "m123.4"}
        })
        .to_string()
    }

    const REAL: Choices = Choices {
        real_text: true,
        my_accounts: false,
    };

    /// The account the message was seen as, and the one it answers.
    fn accounts() -> Known {
        Known {
            seen_by: Some("@ann:second.example.org".to_owned()),
            others: vec![
                "@ann:first.example.org".to_owned(),
                "@quiet:fourth.example.org".to_owned(),
            ],
            others_names: vec!["Quiet Fox".to_owned()],
            names: vec!["Cleo".to_owned()],
        }
    }

    fn of(source: &str, known: &Known, choices: Choices) -> (String, Value) {
        let mut made = redacted(&[source], known, choices);
        (made.intro, made.events.pop().flatten().unwrap_or_default())
    }

    /// What was needed to see why that reply counted as a mention is there:
    /// the fallback with the localpart both accounts share, the two servers,
    /// the shape of the HTML, and that nothing says `m.mentions`.
    #[test]
    fn a_reply_to_the_other_account_keeps_what_explains_it() {
        let (intro, event) = of(&reply(), &accounts(), Choices::default());
        assert_eq!(
            event,
            json!({
                "type": "m.room.message",
                "sender": "@user2:server2.example",
                "event_id": "$event2",
                "room_id": "!room1:server1.example",
                "origin_server_ts": "[time]",
                "content": {
                    "msgtype": "m.text",
                    "body": "> <@user1:server1.example> word1'word2 word3\n\nword4 word5, name1",
                    "format": "org.matrix.custom.html",
                    "formatted_body": "<mx-reply><blockquote>\
                        <a href=\"https://matrix.to/#/!room1:server1.example/$event1?via=server1.example\">word6 word7 word8</a> \
                        <a href=\"https://matrix.to/#/@user1:server1.example\">name1</a><br>word1'word2 word3\
                        </blockquote></mx-reply>word4 word5, name1",
                    "m.relates_to": {"m.in_reply_to": {"event_id": "$event1"}},
                    "field1": {"body": "[string]", "field2": "[number]", "field3": "[boolean]"}
                },
                "unsigned": {"age": "[number]", "transaction_id": "[removed]"}
            })
        );
        assert_eq!(
            intro.lines().last(),
            Some("Seen as @user1:server3.example.")
        );
    }

    /// The copy says of another account in the message that it is the
    /// user's only when it is asked to, and never of one that is not in it.
    #[test]
    fn the_other_account_is_the_user_s_only_when_asked() {
        let known = accounts();
        assert_eq!(
            others_named(&[&reply()], &known),
            ["@ann:first.example.org"]
        );
        let choices = Choices {
            my_accounts: true,
            ..Choices::default()
        };
        let (intro, _) = of(&reply(), &known, choices);
        assert_eq!(
            intro.lines().last(),
            Some("The same person also has @user1:server1.example.")
        );
        let plain = r#"{"type":"m.room.message","content":{"body":"ann:first"}}"#;
        assert_eq!(others_named(&[plain], &known), Vec::<&str>::new());
    }

    /// With the real text the words stay, and the names, IDs and servers in
    /// them don't, whatever way they are written.
    #[test]
    fn the_real_text_keeps_words_and_no_names() {
        let (_, event) = of(&reply(), &accounts(), REAL);
        assert_eq!(
            event["content"]["body"],
            "> <@user1:server1.example> how's that\n\nnever mind, name1"
        );
        let text = event.to_string();
        for secret in [
            "ann", "cleo", "first", "third", "deep", "Hs7Y", "pKzW", "private",
        ] {
            assert!(
                !text.to_lowercase().contains(&secret.to_lowercase()),
                "{secret} in {text}"
            );
        }
        for (body, shown) in [
            (
                "hi ANN, _ann_ and __Ann Lee__!",
                "hi user1, _user1_ and __name1__!",
            ),
            ("“Ann Lee” 「cleo」", "“name1” 「name2」"),
            ("annie costs $20 !important", "annie costs $20 !important"),
            (
                "see https://matrix.to/#/%23den%3Afirst.example.org.",
                "see https://matrix.to/#/%23alias1%3Aserver1.example.",
            ),
            (
                "mail bob@first.example.org @room",
                "mail bob@server1.example @room",
            ),
        ] {
            let source = json!({"type": "m.room.message", "content": {
                "msgtype": "m.text", "body": body, "m.mentions": {"user_ids": []}}});
            let mut known = accounts();
            known.names.push("Ann Lee".to_owned());
            let (_, event) = of(&source.to_string(), &known, REAL);
            assert_eq!(
                renumbered(event["content"]["body"].as_str().unwrap_or_default()),
                renumbered(shown),
                "{body}"
            );
        }
    }

    /// `text` with the numbers of its stand-ins left out, for texts whose
    /// numbers depend on what else is numbered.
    fn renumbered(text: &str) -> String {
        ["user", "name", "server", "alias"]
            .iter()
            .fold(text.to_owned(), |text, kind| {
                (1..5).fold(text, |t, n| t.replace(&format!("{kind}{n}"), kind))
            })
    }

    /// Keys, hashes, sessions and devices leave nothing, a file's name and
    /// address have stand-ins, and its size, length and measures don't show.
    #[test]
    fn what_never_stays() {
        let source = json!({
            "type": "m.room.message",
            "content": {
                "msgtype": "m.image", "body": "Trip to Oslo.PNG",
                "info": {"w": 1170, "h": 2532, "size": 81234, "mimetype": "image/png",
                    "xyz.amorgan.blurhash": "LKO2?U%2Tw=w"},
                "file": {"v": "v2", "url": "mxc://first.example.org/SbKmZqTr",
                    "key": {"k": "c2VjcmV0", "alg": "A256CTR"}, "iv": "aXY",
                    "hashes": {"sha256": "aGFzaA"}}
            },
            "signatures": {"first.example.org": {"ed25519:LAPTOP": "c2ln"}}
        });
        let sent = json!({"type": "m.room.encrypted", "origin_server_ts": 5000, "content": {
            "algorithm": "m.megolm.v1.aes-sha2", "ciphertext": "AwgA", "device_id": "LAPTOP",
            "session_id": "c2Vzc2lvbg", "sender_key": "a2V5"}});
        let choices = Choices {
            real_text: true,
            my_accounts: true,
        };
        let made = redacted(
            &[&source.to_string(), &sent.to_string()],
            &Known::default(),
            choices,
        );
        assert_eq!(
            made.events,
            [
                Some(json!({
                    "type": "m.room.message",
                    "content": {
                        "msgtype": "m.image", "body": "file1.png",
                        "info": {"w": "[number]", "h": "[number]", "size": "[number]",
                            "mimetype": "image/png", "xyz.amorgan.blurhash": "[removed]"},
                        "file": {"v": "v2", "url": "mxc://server1.example/media1",
                            "key": "[removed]", "iv": "[removed]", "hashes": "[removed]"}
                    },
                    "signatures": "[removed]"
                })),
                Some(
                    json!({"type": "m.room.encrypted", "origin_server_ts": "[time]", "content": {
                    "algorithm": "m.megolm.v1.aes-sha2", "ciphertext": "[removed]",
                    "device_id": "[removed]", "session_id": "[removed]",
                    "sender_key": "[removed]"}})
                ),
            ]
        );
    }

    /// Keys that are IDs have the stand-ins of their IDs, levels stay, and
    /// times are told from the event's own.
    #[test]
    fn levels_and_times() {
        let source = json!({
            "type": "m.room.power_levels", "origin_server_ts": 100_000, "state_key": "",
            "content": {"users": {"@ann:first.example.org": 100, "@bo:first.example.org": 50},
                "events": {"m.room.name": 50, "org.example.own": 20}, "ban": 50},
            "unsigned": {"m.relations": {"m.thread": {"count": 3,
                "latest_event": {"origin_server_ts": 135_400}}}}
        });
        let (_, event) = of(&source.to_string(), &Known::default(), Choices::default());
        assert_eq!(
            event,
            json!({
                "type": "m.room.power_levels", "origin_server_ts": "[time]", "state_key": "",
                "content": {"users": {"@user1:server1.example": 100, "@user2:server1.example": 50},
                    "events": {"m.room.name": 50, "field1": "[number]"}, "ban": 50},
                "unsigned": {"m.relations": {"m.thread": {"count": 3,
                    "latest_event": {"origin_server_ts": "[time + 35 s]"}}}}
            })
        );
    }

    /// Without the real text, no word of a source stays that is on no list,
    /// whatever the source is: for random texts in every place of an event.
    #[test]
    fn no_word_stays_that_is_on_no_list() {
        // Each word is told by its beginning, which no list and no stand-in
        // has.
        let parts = [
            "qzann",
            "@qzann:qzone.example",
            "<",
            ">",
            "</",
            "\"",
            "'",
            "=",
            "&",
            "&lt;",
            " ",
            "\n",
            "https://matrix.to/#/",
            "%40",
            "qzé",
            "日本qz",
            "_",
            "a",
            "href",
            "$qz",
            "!qz",
            "mxc://qzone.example/qzm",
            "#",
            ":",
            "/",
            "@room",
            "\\",
            "\u{1b}",
        ];
        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        for _ in 0..2_000 {
            let mut text = || random_text(&mut seed, 12, &parts);
            let source = json!({
                "type": text(), "sender": text(), "state_key": text(), &text(): text(),
                "content": {"msgtype": "m.text", "body": text(), "formatted_body": text(),
                    "url": text(), "displayname": text(), "m.relates_to": {"key": text()},
                    "users": {&text(): 5}, &text(): {"body": text()}}
            });
            let (_, event) = of(&source.to_string(), &accounts(), Choices::default());
            assert!(!event.to_string().contains("qz"), "{source}\n{event}");
        }
    }
    /// The body of a message that says `body`, redacted.
    fn body(body: &str, known: &Known, choices: Choices) -> String {
        let source = json!({"type": "m.room.message",
            "content": {"msgtype": "m.text", "body": body}});
        let (_, event) = of(&source.to_string(), known, choices);
        event["content"]["body"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }

    /// A word that names another account of the user's has the stand-in of
    /// any word, unless the text stays: there it is hidden.
    #[test]
    fn another_account_is_not_implied() {
        let known = accounts();
        for (named, other) in [
            ("a quiet one", "a loud one"),
            ("a Quiet Fox ran", "a Red Hare ran"),
            ("i like fourth.example.org", "i like ninth.example.org"),
        ] {
            let shown = body(named, &known, Choices::default());
            assert_eq!(shown, body(other, &known, Choices::default()), "{named}");
        }
        assert_eq!(
            body("Quiet Fox, quiet, on fourth.example.org", &known, REAL),
            "name1, name2, on server1.example"
        );
    }

    /// With the real text, no identifier stays, whatever stands around it
    /// and however it is written.
    #[test]
    fn no_identifier_stays_in_the_real_text() {
        for (text, shown) in [
            (
                "ask @zoe:fifth.example.com’s",
                "ask @user1:server1.example’s",
            ),
            (
                "聞@zoe:fifth.example.com、嗎",
                "聞@user1:server1.example、嗎",
            ),
            ("@zoe:fifth.example.com…", "@user1:server1.example…"),
            (
                "cc:@zoe:fifth.example.com ok",
                "cc:@user1:server1.example ok",
            ),
            (
                "@zoe:fifth.example.com:8448.",
                "@user1:server1.example:8448.",
            ),
            (
                "matrix:u/zoe:fifth.example.com?action=chat",
                "matrix:u/user1:server1.example?action=chat",
            ),
            ("!a:fifth.example.com", "!room1:server1.example"),
            (
                "mxc://fifth.example.com/SbKmZqTr!",
                "mxc://server1.example/media1!",
            ),
            (
                "#den:fifth.example.com, wow!see: $20 !important",
                "#alias1:server1.example, wow!see: $20 !important",
            ),
            (
                "https://hs.fifth.example.com/_matrix/media/v3/download/fifth.example.com/SbKmZqTr",
                "https://server1.example/_matrix/media/v3/download/server2.example/media1",
            ),
            ("nothing: @ all", "nothing: @ all"),
        ] {
            assert_eq!(body(text, &Known::default(), REAL), shown, "{text}");
        }
        let hash = "Hs7Yq2Vb9Xc4Kd1Lm6Pn3Rt8Zw5Fg0Jj-uEaIoSiTyB";
        for text in [
            format!(
                "matrix:roomid/abcdefghijklmnopqr:fifth.example.com/e/{hash}?via=sixth.example"
            ),
            format!("_${hash}_ and ${hash}"),
            format!("https://matrix.to/#/!{hash}/${hash}?via=fifth.example.com"),
            "https://matrix.to/#/!abcdefghijklmnopqr:fifth.example.com/\
             $Hs7Yq2Vb9Xc4K%2F1Lm6Pn3Rt8Zw5Fg0Jj+uEaIoSiTyB"
                .to_owned(),
        ] {
            let shown = body(&text, &Known::default(), REAL);
            for part in ["Hs7Y", "Rt8Z", "SiTy", "abcd", "fifth", "sixth"] {
                assert!(!shown.contains(part), "{text}\n{shown}");
            }
        }
    }

    /// A name is found in each spelling HTML has for its marks.
    #[test]
    fn names_with_quotes_are_found_in_html() {
        let known = Known {
            names: vec!["Sean O'Brien".to_owned(), "Zoe \"Zed\" Lee".to_owned()],
            ..Known::default()
        };
        let html = "Sean O&#39;Brien, Sean O&#x27;Brien, Sean O&apos;Brien, Sean O'Brien, \
            Zoe &quot;Zed&quot; Lee, Zoe &#34;Zed&#34; Lee";
        let source = json!({"type": "m.room.message", "content": {"formatted_body": html}});
        let (_, event) = of(&source.to_string(), &known, REAL);
        assert_eq!(
            event["content"]["formatted_body"],
            "name1, name1, name1, name1, name2, name2"
        );
    }

    /// A person shown by their ID, as replies show who has no other name,
    /// keeps the two parts of it apart.
    #[test]
    fn an_id_as_a_name_stays_two_names() {
        let link = "<a href=\"https://matrix.to/#/@ann:first.example.org\">";
        let source = json!({"type": "m.room.message", "content": {
            "body": "> <@ann:first.example.org> hi",
            "formatted_body": format!("{link}@ann:first.example.org</a> {link}ann:first.example.org</a>")}});
        let known = Known {
            names: vec!["@ann:first.example.org".to_owned()],
            ..accounts()
        };
        let (_, event) = of(&source.to_string(), &known, REAL);
        let link = "<a href=\"https://matrix.to/#/@user1:server1.example\">";
        assert_eq!(
            event["content"],
            json!({"body": "> <@user1:server1.example> hi",
                "formatted_body":
                    format!("{link}@user1:server1.example</a> {link}user1:server1.example</a>")})
        );
    }

    /// Somebody called `room` is no mention of everybody.
    #[test]
    fn somebody_is_called_room() {
        let shown = body("hi @room:fifth.example.com", &Known::default(), REAL);
        assert_eq!(shown, "hi @user1:server1.example");
        let shown = body("hi @room", &Known::default(), Choices::default());
        assert_eq!(shown, "word1 @room");
    }

    /// A text that holds more names than are looked for does not stay, and
    /// the copy says so. Names it does not hold don't count.
    #[test]
    fn too_many_names_take_the_text_away() {
        let mut known = accounts();
        known.names = (0..3_000).map(|n| format!("Person {n}")).collect();
        assert_eq!(
            body("a word of Person 2999", &known, REAL),
            "a word of name1"
        );
        let list: String = (0..2_100)
            .flat_map(|n| {
                [
                    "@p".to_owned(),
                    n.to_string(),
                    ":fifth.example.com ".to_owned(),
                ]
            })
            .collect();
        let source = json!({"type": "m.room.message",
            "content": {"msgtype": "m.text", "body": format!("quiet loud quiet {list}")}});
        let (intro, event) = of(&source.to_string(), &known, REAL);
        assert!(intro.contains("Its text is not kept"), "{intro}");
        assert!(!intro.contains("Its text is real"), "{intro}");
        let shown = event["content"]["body"].as_str().unwrap_or_default();
        assert!(
            shown.starts_with("word1 word2 word1 @user1:"),
            "{shown:.80}"
        );
    }

    /// The texts beside a location hold the place and the time.
    #[test]
    fn a_location_s_texts_are_removed() {
        let text = "Location geo:51.5,0.12;u=35 at 2026-12-01T10:11:12.000Z";
        let source = json!({"type": "m.room.message", "content": {
            "msgtype": "m.location", "geo_uri": "geo:51.5,0.12;u=35", "body": text,
            "org.matrix.msc1767.text": text,
            "m.new_content": {"body": text, "geo_uri": "geo:51.5,0.12"}}});
        let (_, event) = of(&source.to_string(), &Known::default(), REAL);
        assert_eq!(
            event["content"],
            json!({"msgtype": "m.location", "geo_uri": "[removed]", "body": "[removed]",
                "org.matrix.msc1767.text": "[removed]",
                "m.new_content": {"body": "[removed]", "geo_uri": "[removed]"}})
        );
    }

    /// A text whose object says it is HTML is read as HTML.
    #[test]
    fn a_topic_in_html_keeps_no_attribute() {
        let html = r#"<a href="https://files.example/plan" title="Oslo trip">see</a>"#;
        let source = json!({"type": "m.room.topic", "content": {"m.topic": {"m.text": [
            {"mimetype": "text/html", "body": html}, {"body": "see"}]}}});
        let (_, event) = of(&source.to_string(), &Known::default(), REAL);
        let shown = event.to_string();
        assert!(shown.contains("see</a>"), "{shown}");
        for secret in ["files", "plan", "Oslo", "trip"] {
            assert!(!shown.contains(secret), "{shown}");
        }
    }

    /// A time far from the event's own says nothing of when that was.
    #[test]
    fn far_times_have_no_number() {
        let source = json!({"type": "m.room.message", "origin_server_ts": 1_700_000_000_123_u64,
            "content": {"m.ts": 0, "created_ts": 1_700_000_000, "expires_ts": -5,
                "org.matrix.msc3488.ts": 1_700_000_061_000_u64}});
        let (_, event) = of(&source.to_string(), &Known::default(), REAL);
        assert_eq!(
            event["content"],
            json!({"m.ts": "[time, more than a year earlier]",
                "created_ts": "[time, more than a year earlier]", "expires_ts": "[number]",
                "org.matrix.msc3488.ts": "[time + 60 s]"})
        );
    }

    /// IDs that differ in case alone keep keys of their own, and a long list
    /// of them stays short.
    #[test]
    fn keys_that_look_alike_are_counted() {
        let users: serde_json::Map<String, Value> = (0..2_000_u32)
            .map(|n| {
                let name: String = "abcdefghijkl"
                    .chars()
                    .enumerate()
                    .map(|(at, c)| {
                        if (n >> at) & 1 == 1 {
                            c.to_ascii_uppercase()
                        } else {
                            c
                        }
                    })
                    .collect();
                (format!("@{name}:fifth.example.com"), 5.into())
            })
            .collect();
        let source = json!({"type": "m.room.power_levels", "content": {"users": users}});
        let (_, event) = of(&source.to_string(), &Known::default(), Choices::default());
        let shown = event["content"]["users"]
            .as_object()
            .cloned()
            .unwrap_or_default();
        assert_eq!(shown.len(), 2_000);
        assert!(shown.contains_key("@user1:server1.example (2)"));
        assert!(event.to_string().len() < 100_000);
    }

    /// Random texts put together from `parts`, the same in each run.
    fn random_text(seed: &mut u64, most: usize, parts: &[&str]) -> String {
        let mut next = |n: usize| {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            usize::try_from(*seed % n as u64).unwrap_or_default()
        };
        (0..next(most)).map(|_| parts[next(parts.len())]).collect()
    }

    /// With the real text, no ID, server or name of a source stays in a
    /// text, whatever stands around it: for random texts, plain and HTML.
    #[test]
    fn no_name_stays_in_random_real_texts() {
        // Each name is told by its beginning. An ID ends where a mark or a
        // space does, so one always stands between two.
        let names = [
            "@qzann:qzone.example",
            "@qzbo:qzone.example:8448",
            "#qzden:qztwo.example",
            "!qzKzWnRtYvBxQsDfGh:qztwo.example",
            "$qzYq2Vb9Xc4Kd1Lm6Pn3Rt8Zw5Fg0Jj-uEaIoSiTyB",
            "https://matrix.to/#/%40qzann%3Aqzone.example",
            "https://matrix.to/#/@qzcleo:qzone.example",
            "matrix:u/qzdan:qzthree.example",
            "mxc://qzone.example/qzSbKmZqTr",
            "Qzed O'Brien",
            "Qzed O&#39;Brien",
        ];
        let around = [
            " ", "\n", "、", "’s ", "…", "<b>", "</b>", "(", ")", ", ", " so ", "\"", "*", "**",
        ];
        let known = Known {
            names: vec!["Qzed O'Brien".to_owned()],
            ..Known::default()
        };
        let parts: Vec<String> = names
            .iter()
            .flat_map(|name| {
                around
                    .iter()
                    .map(move |mark| [*mark, *name, *mark].concat())
            })
            .collect();
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        for _ in 0..2_000 {
            let mut text = || random_text(&mut seed, 6, &parts);
            let source = json!({"type": "m.room.message", "content": {"msgtype": "m.text",
                "body": text(), "formatted_body": text(), "reason": text()}});
            let (_, event) = of(&source.to_string(), &known, REAL);
            assert!(
                !event.to_string().to_lowercase().contains("qz"),
                "{source}\n{event}"
            );
        }
    }
}
