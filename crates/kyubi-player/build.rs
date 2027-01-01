// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Links the FFmpeg that `scripts/ffmpeg.py` built, from the directory in
//! `KYUBI_FFMPEG`. Without it the program builds all the same and plays
//! nothing, so that checking the workspace takes no FFmpeg;
//! `scripts/release_build.py` builds none without.

use std::path::PathBuf;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(ffmpeg)");
    println!("cargo::rerun-if-env-changed=KYUBI_FFMPEG");
    println!("cargo::rerun-if-changed=c");
    let Some(ffmpeg) = std::env::var_os("KYUBI_FFMPEG").filter(|dir| !dir.is_empty()) else {
        return;
    };
    let ffmpeg = PathBuf::from(ffmpeg);
    // Built anew, it is linked anew.
    println!(
        "cargo::rerun-if-changed={}",
        ffmpeg.join("recipe").display()
    );
    println!("cargo::rustc-cfg=ffmpeg");
    cc::Build::new()
        .file("c/player.c")
        .file("c/still.c")
        .include(ffmpeg.join("include"))
        .std("c17")
        .flag_if_supported("-fstack-protector-strong")
        .warnings(true)
        .compile("kyubi_player_c");
    println!(
        "cargo::rustc-link-search=native={}",
        ffmpeg.join("lib").display()
    );
    let windows = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows");
    let (zlib, system): (_, &[&str]) = if windows {
        ("zlib", &["bcrypt", "user32", "ole32", "advapi32"])
    } else {
        ("z", &["m"])
    };
    // Each before those it calls.
    for library in [
        "avformat",
        "avcodec",
        "swscale",
        "swresample",
        "avutil",
        "dav1d",
        zlib,
    ] {
        println!("cargo::rustc-link-lib=static={library}");
    }
    // The libraries name the C runtime that a package links in; a build that
    // takes the system's must not have both.
    let runtime = std::env::var("CARGO_CFG_TARGET_FEATURE").unwrap_or_default();
    if windows && !runtime.split(',').any(|feature| feature == "crt-static") {
        println!("cargo::rustc-link-arg=/NODEFAULTLIB:libcmt");
    }
    for library in system {
        println!("cargo::rustc-link-lib={library}");
    }
}
