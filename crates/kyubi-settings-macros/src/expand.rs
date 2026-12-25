// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Code generation for the two derives.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::spanned::Spanned;
use syn::{Data, DeriveInput, Fields};

use crate::attrs::{self, FieldAttrs, Safe};

fn scope_variant(name: &str) -> TokenStream {
    match name {
        "default" => quote!(Default),
        "application" => quote!(Application),
        "profile" => quote!(Profile),
        "account" => quote!(Account),
        "space" => quote!(Space),
        "room" => quote!(Room),
        "session" => quote!(Session),
        _ => quote!(Policy),
    }
}

fn kebab_variant(name: &str) -> TokenStream {
    let ident = name
        .split('-')
        .map(|part| {
            let mut chars = part.chars();
            chars
                .next()
                .map_or_default(|c| c.to_ascii_uppercase().to_string() + chars.as_str())
        })
        .collect::<String>();
    let ident = format_ident!("{}", ident);
    quote!(#ident)
}

fn safe_tokens(safe: Option<&Safe>, variants_fn: &syn::Ident) -> TokenStream {
    let ks = quote!(::kyubi_settings);
    match safe {
        None => quote!(::core::option::Option::None),
        Some(Safe::Bool(b)) => {
            quote!(::core::option::Option::Some(#ks::SafeOrderDecl::Bool { safe: #b }))
        }
        Some(Safe::Lower) => quote!(::core::option::Option::Some(#ks::SafeOrderDecl::Lower)),
        Some(Safe::Higher) => quote!(::core::option::Option::Some(#ks::SafeOrderDecl::Higher)),
        Some(Safe::Subset) => quote!(::core::option::Option::Some(#ks::SafeOrderDecl::Subset)),
        Some(Safe::Superset) => quote!(::core::option::Option::Some(#ks::SafeOrderDecl::Superset)),
        Some(Safe::Variants) => {
            quote!(::core::option::Option::Some(#ks::SafeOrderDecl::Variants(#variants_fn)))
        }
    }
}

struct FieldOut {
    meta: TokenStream,
    fns: TokenStream,
    twin_field: TokenStream,
    from_values: TokenStream,
}

fn field(
    group: &str,
    struct_ident: &syn::Ident,
    index: usize,
    f: &syn::Field,
) -> syn::Result<FieldOut> {
    let ks = quote!(::kyubi_settings);
    let private = quote!(::kyubi_settings::__private);
    let ident = f
        .ident
        .as_ref()
        .ok_or_else(|| syn::Error::new(f.span(), "setting groups have named fields"))?;
    let name = ident.to_string();
    let name = name.strip_prefix("r#").unwrap_or(&name).to_owned();
    if !attrs::is_snake_segment(&name) {
        return Err(syn::Error::new(
            ident.span(),
            "a field name is lowercase snake_case",
        ));
    }
    let a: FieldAttrs = attrs::field_attrs(&f.attrs, ident.span())?;
    let key = format!("{group}.{name}");
    let (title, description) = attrs::title_and_description(&attrs::doc_lines(&f.attrs));
    if description.is_empty() {
        return Err(syn::Error::new(
            ident.span(),
            "a setting needs a doc comment: it is the setting's description",
        ));
    }
    let title = title.unwrap_or_else(|| attrs::humanise(&name));
    let ty = &f.ty;
    let vis = &f.vis;

    let default_fn = format_ident!("__default_{}", name);
    let schema_fn = format_ident!("__schema_{}", name);
    let check_fn = format_ident!("__check_{}", name);
    let variants_fn = format_ident!("__variants_{}", name);

    let max_scope = scope_variant(&a.max_scope);
    let merge = kebab_variant(&a.merge);
    let effect = kebab_variant(&a.effect);
    let sync = kebab_variant(&a.sync);
    let storage = kebab_variant(&a.storage);
    let safe = safe_tokens(a.safe.as_ref(), &variants_fn);
    let session = a.session;
    let restricted = a.restricted;
    let unlisted = a.unlisted;
    let identifies = match a.identifies {
        None => quote!(::core::option::Option::None),
        Some(declared) => quote!(::core::option::Option::Some(#declared)),
    };
    let nonempty = match &a.nonempty_scopes {
        None => quote!(::core::option::Option::None),
        Some(scopes) => {
            let scopes = scopes.iter().map(|s| scope_variant(s));
            quote!(::core::option::Option::Some(&[#(#ks::Scope::#scopes),*]))
        }
    };
    let tags = a.tags.iter().map(|t| kebab_variant(t));
    let keywords = &a.keywords;
    let order = a
        .order
        .unwrap_or_else(|| u32::try_from(index).unwrap_or(u32::MAX));
    let deprecated = match attrs::deprecated_note(&f.attrs)? {
        None => quote!(::core::option::Option::None),
        Some(note) => {
            let renamed = a.renamed_to.as_ref().map_or_else(
                || quote!(::core::option::Option::None),
                |r| quote!(::core::option::Option::Some(#r)),
            );
            quote!(::core::option::Option::Some(#ks::Deprecation { message: #note, renamed_to: #renamed }))
        }
    };
    if a.renamed_to.is_some() && attrs::deprecated_note(&f.attrs)?.is_none() {
        return Err(syn::Error::new(
            ident.span(),
            "renamed_to needs #[deprecated(note = \"...\")] on the field",
        ));
    }

    let variants = if matches!(a.safe, Some(Safe::Variants)) {
        quote! {
            fn #variants_fn() -> ::core::result::Result<
                ::std::vec::Vec<#private::serde_json::Value>,
                #private::serde_json::Error,
            > {
                <#ty as #ks::SafeOrder>::SAFEST_FIRST
                    .iter()
                    .map(#private::serde_json::to_value)
                    .collect()
            }
        }
    } else {
        quote!()
    };

    let fns = quote! {
        fn #default_fn() -> ::core::result::Result<#private::serde_json::Value, #private::serde_json::Error> {
            let defaults = <#struct_ident as ::core::default::Default>::default();
            #private::serde_json::to_value(&defaults.#ident)
        }
        fn #schema_fn(generator: &mut #private::schemars::SchemaGenerator) -> #private::schemars::Schema {
            generator.subschema_for::<#ty>()
        }
        fn #check_fn(value: #private::serde_json::Value) -> ::core::result::Result<(), #ks::ValueError> {
            #private::check_value::<#ty>(value)
        }
        #variants
    };

    let meta = quote! {
        #ks::SettingMeta {
            key: #key,
            title: #title,
            description: #description,
            max_scope: #ks::Scope::#max_scope,
            merge: #ks::MergeKind::#merge,
            safe_order: #safe,
            effect: #ks::Effect::#effect,
            session: #session,
            restricted: #restricted,
            identifies: #identifies,
            unlisted: #unlisted,
            nonempty_scopes: #nonempty,
            sync: #ks::SyncMode::#sync,
            storage: #ks::Storage::#storage,
            tags: &[#(#ks::Tag::#tags),*],
            order: #order,
            keywords: &[#(#keywords),*],
            deprecated: #deprecated,
            default_value: #default_fn,
            schema: #schema_fn,
            check: #check_fn,
        }
    };

    let twin_field = quote! { #vis #ident: ::core::option::Option<#ty>, };
    let from_values = quote! {
        if let ::core::option::Option::Some(value) = get(#key) {
            out.#ident = #private::from_value::<#ty>(#key, value)?;
        }
    };
    Ok(FieldOut {
        meta,
        fns,
        twin_field,
        from_values,
    })
}

pub(crate) fn setting(input: &DeriveInput) -> syn::Result<TokenStream> {
    let ks = quote!(::kyubi_settings);
    let private = quote!(::kyubi_settings::__private);
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new(
            input.generics.span(),
            "a setting group has no generic parameters",
        ));
    }
    let Data::Struct(data) = &input.data else {
        return Err(syn::Error::new(
            input.ident.span(),
            "derive(Setting) applies to a struct",
        ));
    };
    let Fields::Named(named) = &data.fields else {
        return Err(syn::Error::new(
            input.ident.span(),
            "a setting group has named fields",
        ));
    };
    let group_attrs = attrs::group_attrs(&input.attrs, input.ident.span())?;
    let group = group_attrs.group.value();
    let ident = &input.ident;
    let vis = &input.vis;
    let twin = format_ident!("{}Content", ident);

    let mut metas = Vec::new();
    let mut fns = Vec::new();
    let mut twin_fields = Vec::new();
    let mut from_values = Vec::new();
    for (index, f) in named.named.iter().enumerate() {
        let out = field(&group, ident, index, f)?;
        metas.push(out.meta);
        fns.push(out.fns);
        twin_fields.push(out.twin_field);
        from_values.push(out.from_values);
    }

    let (title, description) = attrs::title_and_description(&attrs::doc_lines(&input.attrs));
    let last = group.rsplit('.').next().unwrap_or(&group);
    let title = title.unwrap_or_else(|| attrs::humanise(last));
    let order = group_attrs.order.unwrap_or(0);
    let feature = group_attrs.feature.as_ref().map_or_else(
        || quote!(::core::option::Option::None),
        |f| quote!(::core::option::Option::Some(#f)),
    );
    let twin_doc = format!(
        "What one layer sets of [`{ident}`]: every field optional (generated by `derive(Setting)`)."
    );
    let serde_crate = "::kyubi_settings::__private::serde";
    let schemars_crate = "::kyubi_settings::__private::schemars";

    Ok(quote! {
        #[doc = #twin_doc]
        #[derive(::core::fmt::Debug, ::core::clone::Clone, ::core::default::Default,
                 #private::serde::Deserialize, #private::schemars::JsonSchema)]
        #[serde(crate = #serde_crate)]
        #[schemars(crate = #schemars_crate)]
        #vis struct #twin {
            #(#twin_fields)*
        }

        const _: () = {
            #(#fns)*

            static GROUP: #ks::SettingGroup = #ks::SettingGroup {
                prefix: #group,
                title: #title,
                description: #description,
                order: #order,
                feature: #feature,
                metas: &[#(#metas),*],
            };

            #private::inventory::submit! { #ks::GroupRef(&GROUP) }

            impl #ks::Setting for #ident {
                type Content = #twin;
                const GROUP: &'static #ks::SettingGroup = &GROUP;

                fn from_values(
                    get: &mut dyn ::core::ops::FnMut(&'static str) -> ::core::option::Option<#private::serde_json::Value>,
                ) -> ::core::result::Result<Self, #ks::ValueError> {
                    let mut out = <Self as ::core::default::Default>::default();
                    #(#from_values)*
                    ::core::result::Result::Ok(out)
                }
            }
        };
    })
}

pub(crate) fn safe_order(input: &DeriveInput) -> syn::Result<TokenStream> {
    let Data::Enum(data) = &input.data else {
        return Err(syn::Error::new(
            input.ident.span(),
            "derive(SafeOrder) applies to an enum",
        ));
    };
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new(
            input.generics.span(),
            "a safety order has no generic parameters",
        ));
    }
    if data.variants.len() < 2 {
        return Err(syn::Error::new(
            input.ident.span(),
            "a safety order has at least two variants",
        ));
    }
    let mut variants = Vec::new();
    for v in &data.variants {
        if !matches!(v.fields, Fields::Unit) {
            return Err(syn::Error::new(
                v.span(),
                "a safety order lists unit variants only",
            ));
        }
        variants.push(&v.ident);
    }
    let ident = &input.ident;
    Ok(quote! {
        impl ::kyubi_settings::SafeOrder for #ident {
            const SAFEST_FIRST: &'static [Self] = &[#(Self::#variants),*];
        }
    })
}
