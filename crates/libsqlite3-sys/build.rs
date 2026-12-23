// SPDX-FileCopyrightText: 2014 The rusqlite developers
// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: MIT

//! Compiles SQLite with page encryption: the SQLite3 Multiple Ciphers
//! amalgamation of the `sqlite3mc-src` crate in place of upstream's
//! `sqlite3.c`, with upstream's own compile options and those listed below
//! as kyubi's. Adapted from `libsqlite3-sys` 0.39.1's `build.rs`; README.md
//! says what changed.

use std::env;
use std::path::Path;

/// Upstream's options for its bundled SQLite, unchanged.
const UPSTREAM: &[&str] = &[
    "-DSQLITE_CORE",
    "-DSQLITE_DEFAULT_FOREIGN_KEYS=1",
    "-DSQLITE_ENABLE_API_ARMOR",
    "-DSQLITE_ENABLE_COLUMN_METADATA",
    "-DSQLITE_ENABLE_DBSTAT_VTAB",
    "-DSQLITE_ENABLE_FTS3",
    "-DSQLITE_ENABLE_FTS3_PARENTHESIS",
    "-DSQLITE_ENABLE_FTS5",
    "-DSQLITE_ENABLE_JSON1",
    "-DSQLITE_ENABLE_LOAD_EXTENSION=1",
    "-DSQLITE_ENABLE_RTREE",
    "-DSQLITE_ENABLE_STAT4",
    "-DSQLITE_SOUNDEX",
    "-DSQLITE_THREADSAFE=1",
    "-DSQLITE_USE_URI",
    "-DHAVE_USLEEP=1",
    "-DHAVE_ISNAN",
    "-D_POSIX_THREAD_SAFE_FUNCTIONS",
];

/// Kyubi's options (D630): one cipher, nothing temporary on the disk, and
/// deleted content overwritten.
///
/// AES-128 stays in, unused: the amalgamation holds what all ciphers share
/// inside that cipher's part.
const KYUBI: &[&str] = &[
    "-DHAVE_CIPHER_AES_256_CBC=0",
    "-DHAVE_CIPHER_SQLCIPHER=0",
    "-DHAVE_CIPHER_RC4=0",
    "-DHAVE_CIPHER_ASCON128=0",
    "-DHAVE_CIPHER_AEGIS=0",
    "-DHAVE_CIPHER_AES256GCM=0",
    "-DSQLITE_TEMP_STORE=3",
    "-DSQLITE_SECURE_DELETE",
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=sqlite3/bindgen_bundled_version.rs");
    assert!(
        env::var_os("CARGO_FEATURE_BUNDLED").is_some(),
        "kyubi's libsqlite3-sys links no system SQLite, which would write its files unencrypted"
    );

    let out_dir = env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    std::fs::copy(
        "sqlite3/bindgen_bundled_version.rs",
        Path::new(&out_dir).join("bindgen.rs"),
    )
    .expect("could not copy the bindings");

    let include = sqlite3mc_src::source_dir();
    println!("cargo:include={}", include.display());
    println!("cargo:lib_dir={out_dir}");

    let mut cfg = cc::Build::new();
    cfg.file(include.join(sqlite3mc_src::SOURCE_FILE))
        .warnings(false);
    for flag in UPSTREAM.iter().chain(KYUBI) {
        cfg.flag(flag);
    }
    if env::var("CARGO_CFG_TARGET_FEATURE")
        .is_ok_and(|v| v.split(',').any(|feature| feature == "crt-static"))
        && env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|v| v == "msvc")
    {
        cfg.static_crt(true);
    }
    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        cfg.flag("-DHAVE_LOCALTIME_R");
    }
    if env::var_os("CARGO_FEATURE_UNLOCK_NOTIFY").is_some() {
        cfg.flag("-DSQLITE_ENABLE_UNLOCK_NOTIFY");
    }
    cfg.compile("sqlite3");
}
