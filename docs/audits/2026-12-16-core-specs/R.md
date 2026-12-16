# Audit R: components 6 (log redactor) and 4 (identifier and URI parsers)

Checkout b8a11795. Nothing was built or run: every value below was
evaluated by hand on the spec functions.

## Covered

- `redact/pattern.rs`: `KnownServers::new`, `count`, `name`, `Kind`;
  every public spec function and the LR-8 and LR-9 lemma statements. The
  private matchers were read as contracts only.
- `redact/scan.rs`: `find`, `Found::{span_count, kind, text}`, the LR-1
  and LR-8 lemma statements.
- `redact/render.rs`: `apply`, `Tag::{new, as_bytes}`, the LR-2, LR-3,
  LR-5, LR-6 and LR-9 lemma statements.
- `redact/residue.rs`: the three public lemma statements.
- `ids.rs`: `parse` and the accessors of `ServerName`, `UserId`,
  `RoomAlias`, `RoomId`, `EventId`, `MxcUri`; the ID-10 lemma
  statements; the ID-4 to ID-8 lemmas by their doc comments.
- `ids/percent.rs`: `pct_decode`, `to_encode`, `to_encode_byte`.
- `ids/uri.rs`: `parse`, `parse_matrix_to`, `parse_link`, `kind`, `id`,
  `event`, `action`, `via`, `deprecated`, `format`, `format_matrix_to`,
  `of_user`, `of_alias`, `of_room`, `of_event`; the ID-9, ID-11, ID-12,
  ID-13 and ID-15 lemma statements.
- `fmt.rs`: the impls for the types of `ids` and `redact`.
- Callers: `kyubi/src/logs.rs`; `kyubi-matrix`'s `account.rs`,
  `account/{manager,links,members,crypto}.rs`; `kyubi-ui`'s
  `link_opener.rs` and `invites.rs`. The calls in `key_pool.rs`,
  `room_settings.rs`, `rich_text.rs` and `kyubi-settings` were only
  located.

Not covered: no public function was left out. Proof bodies were not
read.

## Findings

### R-1. WRONG: an encoded alias with `&` or `'` is redacted only in part

- `is_segment_byte`, `redact/pattern.rs:25`, through `encoded_ok`
  (`:32`) and `free_ok` (`:204`).
- Design, D33 (architecture.md): the redactor replaces "the
  percent-encoded forms of each, as request paths carry them".
- Input: `/_matrix/client/v3/directory/room/%23rock&roll:example.org`.
  - Spec: `&` is no segment byte, so the longest match at `%` is
    `%23rock`. The output is `.../room/<alias::TAG>&roll:example.org`.
  - Design: the whole alias is one span.
  - `%23it's:example.org` likewise leaves `'s:example.org`.
- The path carries these bytes as they are. ruma-common 0.21.0 builds
  paths with `PATH_PERCENT_ENCODE_SET` (`percent_encode.rs`,
  `api/path_builder.rs:70`), which encodes `#` and neither `&` nor `'`,
  and an alias localpart may hold both. kyubi's own `is_to_plain`
  (`ids/percent.rs:89`) records the same set.
- It can reach a record: matrix-sdk 0.20.0 logs
  `"Error while sending request: {e:?}"` at `error`
  (`http_client/mod.rs:237`), and the `Debug` of a reqwest error prints
  the URL. The default filter keeps that level.
- LR-4 does not catch it: it leaves out encoded forms, and the rest has
  no sigil.
- Only `%23` matters for ruma's paths. It writes `@`, `!` and `$` raw,
  and the raw grammars take those IDs whole.
- Wrong body: none (the contract fixes the result).
- Confidence: high.
- Known: no.

### R-2. WRONG: a span that ends inside a secret or an ID leaves its rest

- `next_match` and `scan`, `redact/scan.rs:73` and `:87`; `is_residue`,
  `redact/render.rs:184`.
- Design, D33: "`kyubi-core`'s redactor finds and replaces: [...]
  `Authorization` header values and `access_token=` values";
  privacy-and-security.md: "an identifier appears as its tag, never in
  clear".
- Input A: `#3:Authorization: Bearer syt_secret`.
  - Spec: at `#` the longest alias is `#3:Authorization` (localpart `3`,
    server name `Authorization`). The scan goes on after it and finds
    nothing. The output is `<alias::TAG>: Bearer syt_secret`.
- Input B: `!`, 200 times `a`, `&access_token=`, a 100-byte token.
  - Spec: the opaque span is the first 255 bytes, which hold the key and
    40 bytes of the token. The other 60 bytes are copied.
- Input C: `@a:mxc://example.org/AbCd`. The user ID is `@a:mxc`, and
  `://example.org/AbCd` stays.
- Why the proof passes: LR-2 covers the matches the scan took, not a
  match that began inside one of them. LR-4 asks whether the rest is
  itself an identifier, and half a token is not.
- Likelihood: A and C need a sigil and `:` directly before the secret or
  ID. B needs 255 bytes without a space, such as a long URL after a raw
  `!`. matrix-sdk strips the query from its own `uri` field, but the URL
  in a reqwest error keeps it.
- Wrong body: none (the contract fixes the result).
- Confidence: high on the values, medium on how often it happens.
- Known: no.

### R-3. WRONG: an `Authorization` header is missed as Rust prints one

- `auth_key_at`, `auth_value_at`, `redact/pattern.rs:98` and `:125`.
- Design, D33: "`Authorization` header values"; privacy-and-security.md:
  "the values of `Authorization` headers".
- Input A: `{"authorization": "Bearer syt_secret"}`, the `Debug` of an
  `http::HeaderMap`. The byte after the name is `"`, not `:`, so nothing
  matches and the token is copied.
- Input B: `Authorization:`, a tab, `Bearer syt_secret`. Only spaces may
  stand before the value, so nothing matches. HTTP allows a tab there.
- ruma does not mark the header as sensitive
  (`ruma-common/src/api/auth_scheme.rs:244`), so its `Debug` shows the
  token.
- verification.md records "JSON or `Debug` spellings are not matched" as
  a reading. D33 names the header's value and no spelling.
- Likelihood: I found no pinned crate that logs the header map. h2
  leaves the fields out of its frame `Debug`. This is the missing second
  line of defence, not a leak I could show.
- Wrong body: none.
- Confidence: high on the values, medium that the owner wants it
  covered.
- Known: no (Q25 and D33 chose the category, not the spelling).

### R-4. WRONG, shell: nothing warns about a non-compliant user ID

- `UserId::compliant`, `ids.rs:1112`. It has no caller in any shell
  crate.
- Design, verification.md ID-6: "The UI warns before creating anything
  addressed to a non-compliant ID".
- Input: `@Alice:example.org` (outside the strict grammar, so
  `compliant()` is false; see R-9) typed in the invite dialog, or a link
  to that user.
  - The shell: `Invitee::parse`
    (`kyubi-matrix/src/account/crypto.rs:208`) keeps only whether the
    text parses, and `send_invite` (`kyubi-ui/src/workspace/invites.rs`)
    sends the invite. `start_chat` (`account/links.rs`) and the members
    view create the chat without reading the flag.
  - Design: a warning first.
- The contract itself is right.
- Wrong body: none (shell).
- Confidence: high.
- Known: no.

### R-5. DOUBT: a known server name beside `.`, `%2F` or `\n` stays

- `left_ok`, `right_ok`, `redact/pattern.rs:234` and `:241`;
  `known_name_at`, `redact/render.rs:172`.
- Design, D33: a name matches "only where neither the byte before it nor
  the byte after it is a hostname byte (`A-Z`, `a-z`, `0-9`, `-`, `.`)".
  Its reason: "the owner wanted homeserver names out of logs".
- With `hs.example.org` known, each of these is copied unchanged:
  - `could not reach hs.example.org.` (`.` follows);
  - `redirectUrl=https%3A%2F%2Fhs.example.org%2F` (the `F` of `%2F`
    stands before it);
  - a `Debug` string that holds `\nhs.example.org` (the `n` of the
    escape stands before it);
  - `matrix.hs.example.org` (a subdomain).
- The spec does what D33 says. The rule misses its reason for text that
  ends a sentence or is escaped. The owner may not have seen these
  cases.
- Wrong body: none.
- Confidence: high on the values. The choice is the owner's.
- Known: no.

### R-6. DOUBT: a `matrix.to` link with one bad part goes to the browser

- `read_item` (`ids/uri.rs:272`) and `to_event` (`:444`), through
  `parse_link` (`:1749`).
- Design, privacy-and-security.md: "`matrix:` URIs and
  `https://matrix.to/#/…` links are parsed locally [...] and opened in
  the app", "so kyubi never fetches it". LA-1 in verification.md: "A
  `matrix.to` link the parser rejects is an ordinary `https` link".
- Inputs, both refused:
  - `https://matrix.to/#/!r:example.org/$e?via=a.example&via=` (an empty
    `via`);
  - `https://matrix.to/#/!r:example.org/$ab/cd` (a raw `/` in the event
    ID).
- Then `LinkFacts.matrix` is false, and a `direct` or `proxy` account is
  offered the browser. After the confirmation the browser loads
  matrix.to, whose page can read the room and event ID in the fragment.
- The Matrix appendices v1.19 say of links that are not fully encoded:
  "Clients should try to interpret these cases to the best of their
  ability."
- Two questions: should a bad `via` be dropped instead of refusing the
  link, and may a refused `matrix.to` link reach the browser at all?
- Wrong body: none.
- Confidence: high on the behaviour, medium that it should change.
- Known: in part. The TODO.md item "Review what the M6 F5a run wrote"
  asks the owner to confirm that a path with anything extra is refused.
  Neither the bad `via` nor the browser is named there.

### R-7. DOUBT: one ID gets different tags, so lines do not correlate

- `opaque_span_ok`, `redact/pattern.rs:50`; `Found::text`,
  `redact/scan.rs:308`, which the shell hashes.

- Design, privacy-and-security.md: "Lines stay correlatable within one
  run and not across runs."

- The event `$abc` in four shapes the SDK writes:

  | Value | Span that is hashed |
  |---|---|
  | `$abc` | `$abc` |
  | `"$abc"` | `$abc"` |
  | `["$abc", "$d"]` | `$abc",` and `$d"]` |
  | `/rooms/!r:example.org/event/$abc` | `!r:example.org/event/$abc`, kind `room` |

  Each gives another tag, and the last shows no event at all. A room ID
  with a domain is affected too: the opaque form is longer whenever a
  visible byte follows it.

- D78 fixes where the span ends, so the spec follows its record. The
  cost to correlation is written nowhere. LR-9 says `$HOME/bin` is one
  span, and Q266 asks the owner about readability, not about tags.

- Wrong body: none.

- Confidence: high on the values.

- Known: in part, Q266 reading (2), without this consequence.

### R-8. DOUBT: a media ID in a request path stays in clear

- `free_ok`, `Kind::Mxc`, `redact/pattern.rs:204`.
- Design, D33: "`mxc://` URIs; the percent-encoded forms of each, as
  request paths carry them". privacy-and-security.md lists only `%40`,
  `%21`, `%23` and `%24`.
- Input: `/_matrix/client/v1/media/download/example.org/AbCdEf`. It
  names the same media as `mxc://example.org/AbCdEf`, which is a span.
  Nothing matches here, unless `example.org` is a known name, and the
  media ID is copied even then.
- A request path carries an `mxc` URI as these two segments and never as
  `mxc%3A`, so "as request paths carry them" has no covered form for it.
  The reading "`mxc` has no encoded form" settles it without asking.
- It reaches a record the way R-1 does.
- Wrong body: none.
- Confidence: high on the value, medium on the intent.
- Known: no.

### R-9. DOUBT: `compliant` is narrower than the Matrix word

- `user_id_compliant`, `ids.rs:198`.
- Design, verification.md ID-6: the flag "is true exactly when the input
  meets the strict grammar", and the UI warns about a "non-compliant
  ID".
- Matrix appendices v1.19: "User IDs with localparts containing
  characters outside the range U+0021 to U+007E, or with an empty
  localpart, are considered non-compliant."
- Input: `@Alice:example.org`. `compliant()` is false, so the UI would
  warn. By the specification the ID is historical and not non-compliant.
- It matters once R-4 is built: every old account with a capital letter
  would get the warning.
- Wrong body: none.
- Confidence: high on the text, low on the weight.
- Known: no.

## Files with no finding

- `fmt.rs`, for these types: `Debug` of the identifier types writes a
  length, of `MatrixUri` kinds and lengths, of `KnownServers` and
  `Found` a count. `Tag` prints its hex, which is a keyed hash. No
  `Display` prints text.
- `redact/residue.rs`: the statements say what LR-2 to LR-4 claim.
- `ids/percent.rs`: `is_to_plain` is ruma's set plus `%`, as ID-13 says.

## Considered and dropped

- `apply` or `find` as a constant or an always-refusing body: their
  `ensures` fix the whole output. So do all the parsers'
  (`Ok <==> grammar`, and `answers` for links).
- `IdError` may name any defect the text has, not the first: the design
  says so.
- A value over 16 KiB that ends in a long run of hostname bytes is cut
  back to `<truncated>` alone: D36 orders the move back.
- A cut inside a multi-byte character: the shell's lossy conversion
  writes U+FFFD, which no grammar treats specially.
- An ID of more than 255 bytes stays in clear past the limit: it is no
  Matrix ID.
- Localparts with spaces widen a span (`@ noon, see: x`): Q266 asks.
- A name without a `.` (`localhost`), and servers kyubi does not know,
  stay in clear: D33.
- `refresh_token`, device IDs, IP addresses, filenames: no D33 category.
  matrix-sdk's `debug` record "sending an attachment" holds `filename`.
  The design is silent; the default filter drops the record. For the
  owner.
- Numbers pass unredacted: privacy-and-security.md says so, while
  verification.md 6 says the redactor gets every value "whatever its
  recorded type". The two documents should agree.
- verification.md 6 says the layer names the host "before it redacts the
  record's values"; `logs.rs` does so only when it reaches the field
  `homeserver_url`. The SDK's record has no other field that holds the
  host.
- The shell passes hosts without a port and keeps IPv6 brackets, as LR-8
  needs (`Url::host_str`, ruma's `ServerName::host`).
- Case of `access_token`: D33 writes it in lower case.
- IPv4 text over 255 read as a DNS name, and `[1:2]` accepted as IPv6:
  the Matrix grammar allows the first; the second is listed under "Not
  proved".
- The authority and fragment of a `matrix:` URI are dropped, and `join`
  is kept with an event: the specification gives neither another
  meaning, and TODO.md asks the owner.
- `matrix:` scheme in any case, draft types `user`, `room`, `event`,
  group links refused: they match the appendices.
