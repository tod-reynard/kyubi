# Review of the keyring crates (2026-12-23)

Kyubi's own reading of the four crates between it and the operating
system's keyring, as `TODO.md` asked for before a public release. They
hold the store keys, the state key and the sessions
([D14](../architecture.md#decision-records)). Read: the published source
of the versions in `Cargo.lock` as cargo unpacked it, without the tests
and examples, and `crates/kyubi-matrix/src/storage/secrets.rs`, which
calls them. Read by Claude Opus 5.6, not by a person.

| Crate | Version | Upstream commit it names | `unsafe` | Used on |
|---|---|---|---|---|
| `keyring-core` | 1.1.0 | `7cc9023d4241` | none | all |
| `windows-native-keyring-store` | 1.1.0 | `65bf68219cab` | 21 lines | Windows |
| `zbus-secret-service-keyring-store` | 1.0.1 | `a97612aa64dd` | none | Linux, BSD |
| `apple-native-keyring-store` | 1.0.3 | `6d3364e94c26` | none | macOS |

The upstream commits were not compared with the published files.

## Result

Nothing found that keeps kyubi from using them. None has a build script,
opens a file or a socket of its own, starts a process or reads the
environment. A secret goes to the platform's call and back and into no
log.

## What was looked at

- **Logs.** `keyring-core` logs each operation at debug level with the
  entry's service and user. Kyubi's are `kyubi` and an `acct-id` or
  `app/state-key` (D23). No line holds a secret.
- **Errors.** `BadEncoding` and `BadDataFormat` carry the secret's
  bytes, and their `Debug` form prints them. Only `get_password` makes
  the first and none of the four makes the second. Kyubi calls
  `get_secret`, so neither can reach it. *To keep:* never call
  `get_password`.
- **Windows.** Each `unsafe` line is a call of `CredReadW`,
  `CredWriteW`, `CredDeleteW`, `CredEnumerateW`, `CredFree` or
  `GetLastError`, or reads the structure one of them returned, by the
  length it states, with a null or empty value handled. The buffer is
  freed once, after its secret is overwritten. Values over 2,560 bytes
  are refused before the call, which kyubi answers with its sealed file.
  The default persistence roams; kyubi passes `Local` for each entry.
- **Linux.** The connection asks the Secret Service for an encrypted
  session (`dh-ietf1024-sha256-aes128-cbc-pkcs7`, the only one the
  specification has) and never for a plain one. An entry is found by its
  two attributes in every collection, and two matches are an error, not
  a guess. The secret's type is `application/octet-stream`.
- **macOS.** Calls through `security-framework`, in the login keychain.
  No package is made for macOS yet.
- **Memory.** Kyubi wraps what it reads in `Zeroizing`. The copies that
  `secret-service`, zbus and `security-framework` make on the way are
  not overwritten. That is within what
  [privacy-and-security.md](../privacy-and-security.md#store-encryption-and-the-keyring)
  claims: a process of the same user can read the open keyring anyway.

## KDE's wallet

- **Binary secrets work.** The crate's documentation says that KDE's
  wallet takes UTF-8 only and asks for base64. KDE's source says
  otherwise for the type this crate sends: in Frameworks 6.0 and on
  `master`
  ([kwalletfreedesktopitem.cpp](https://raw.githubusercontent.com/KDE/kwallet/master/src/runtime/ksecretd/kwalletfreedesktopitem.cpp))
  only a type that starts with `text/` is stored as text, and any other
  as a stream of bytes. Not tried on a KDE desktop.
- **A fault in KDE's key exchange**, fixed on 2026-03-20
  ([bug 514194](https://bugs.kde.org/show_bug.cgi?id=514194)): for some
  random keys its `ksecretd` derived another session key than the
  client, and the secret could not be read. The report is about
  libsecret. That it hits this crate too is inferred: its exchange pads
  and signs as libsecret's does. Kyubi would then report a keyring that
  fails, and a new start would draw new keys. `TODO.md` has the trial.

## Left

`cargo vet certify` for each of the four needs the committed store that
`TODO.md`'s "Commit a cargo-vet store for both workspaces" asks for.
