// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `#[derive(Setting)]` and `#[derive(SafeOrder)]` for `kyubi-settings`
//! ([configuration.md, The derive and the registry](../../docs/configuration.md#the-derive-and-the-registry)).
//!
//! The expansion depends only on the input tokens and does no I/O. Errors are
//! reported with `syn::Error::into_compile_error`, never a panic.

#![forbid(unsafe_code)]

mod attrs;
mod expand;

use proc_macro::TokenStream;

/// Derives a setting group: the content twin, one `SettingMeta` per field, the
/// `Setting` impl and the group's registration.
///
/// ```ignore
/// /// # Read receipts
/// #[derive(Setting)]
/// #[setting(group = "privacy.receipts", order = 30)]
/// pub struct Receipts {
///     /// Send public read receipts.
///     #[setting(max_scope = "room", safe = false, tags = ["privacy"])]
///     pub public: bool,
/// }
/// ```
///
/// The struct must implement `Default`; its values are the settings'
/// defaults. Field types implement `serde::Serialize`,
/// `serde::Deserialize` and `schemars::JsonSchema`.
#[proc_macro_derive(Setting, attributes(setting))]
pub fn derive_setting(input: TokenStream) -> TokenStream {
    let input = syn::parse_macro_input!(input as syn::DeriveInput);
    expand::setting(&input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Derives `SafeOrder` for an enum of unit variants listed from the safest
/// to the least safe
/// ([configuration.md, Safety orders](../../docs/configuration.md#safety-orders)).
#[proc_macro_derive(SafeOrder)]
pub fn derive_safe_order(input: TokenStream) -> TokenStream {
    let input = syn::parse_macro_input!(input as syn::DeriveInput);
    expand::safe_order(&input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
