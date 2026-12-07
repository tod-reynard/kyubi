// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Attachment processing: decoding, orientation, metadata stripping,
//! re-encoding, thumbnails and blurhash
//! ([privacy-and-security.md](../../docs/privacy-and-security.md#metadata-in-content)).
//!
//! The crate is empty until its milestone ([milestones.md](../../docs/milestones.md)).
//! The `use ... as _` lines link its planned dependencies, so the whole graph
//! builds, lints and passes `cargo deny` from the first workspace commit.

#![forbid(unsafe_code)]

use blurhash as _;
use exif as _;
use image as _;
use img_parts as _;
use kyubi_core as _;
use lofty as _;
use lopdf as _;
use moxcms as _;
use nom_exif as _;
use thiserror as _;
use tracing as _;
use zip as _;
