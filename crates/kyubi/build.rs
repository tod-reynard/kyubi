// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Embeds the application icon and the program's name and version in the
//! Windows executable. `resources/kyubi.rc`
//! names `resources/kyubi.ico` as icon resource 1, which Windows shows for the
//! file and which gpui loads for the window and the taskbar
//! (`gpui_platform_windows` 0.3.0, `platform.rs`, `load_icon`). The icon is made
//! from the brand mark by `scripts/make-icons.py`. On other targets
//! `embed-resource` compiles nothing.

/// Fails the build on Windows when no resource compiler is found or the
/// resource does not compile, as gpui's own manifest does.
fn main() -> Result<(), String> {
    println!("cargo:rerun-if-changed=resources/kyubi.rc");
    println!("cargo:rerun-if-changed=resources/kyubi.ico");
    let version = [
        concat!("KYUBI_MAJOR=", env!("CARGO_PKG_VERSION_MAJOR")),
        concat!("KYUBI_MINOR=", env!("CARGO_PKG_VERSION_MINOR")),
        concat!("KYUBI_PATCH=", env!("CARGO_PKG_VERSION_PATCH")),
    ];
    embed_resource::compile_for("resources/kyubi.rc", ["kyubi"], version)
        .manifest_required()
        .map_err(|e| format!("the Windows icon resource did not compile: {e}"))
}
