//! Generate exact type layout metadata for concrete, named exported records.
//!
//! The storage type is resolved by Rust's actual trait selection, never by
//! token spelling or the bounds of a Schema integer shape.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Fields, FieldsNamed, ItemStruct, Meta, Token, ext::IdentExt, punctuated::Punctuated};

/// If a record has an unsupported layout mechanism, keep the original
/// schema derive and decline extra metadata rather than altering the ABI.
pub(crate) fn record(item: &ItemStruct) -> TokenStream {
    if !item.generics.params.is_empty() || conditional(&item.attrs) {
        return TokenStream::new();
    }
    let Fields::Named(fields) = &item.fields else {
        return TokenStream::new();
    };
    let Some(metadata) = named_fields(fields) else {
        return TokenStream::new();
    };
    let ty = &item.ident;
    quote! {
        impl ::yog_api::event::bus::ExactRustLayout for #ty {
            fn layout(context: &mut ::yog_api::event::bus::LayoutContext)
                -> ::std::option::Option<::yog_api::event::bus::RustLayout>
            {
                use ::yog_api::event::bus::RustLayoutDescription as _;
                context.record::<Self>(|context| ::std::vec![#(#metadata),*])
            }
        }
    }
}

fn named_fields(fields: &FieldsNamed) -> Option<Vec<TokenStream>> {
    let mut metadata = Vec::new();
    for field in &fields.named {
        if conditional(&field.attrs) {
            return None;
        }
        let mut skip = false;
        let mut codec = false;
        for attr in field.attrs.iter().filter(|a| a.path().is_ident("data")) {
            let Ok(entries) = attr.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            else {
                return None;
            };
            for entry in entries {
                skip |= entry.path().is_ident("skip");
                codec |= entry.path().is_ident("with");
            }
        }
        if skip {
            continue;
        }
        // An arbitrary custom codec need not represent the Rust type in
        // the usual way; do not infer an exact representable layout.
        if codec {
            return None;
        }
        let name = field.ident.as_ref().map(|name| name.unraw().to_string())?;
        let ty = &field.ty;
        metadata.push(quote! {
            (#name, ::yog_api::event::bus::RustLayoutProbe::<#ty>::default().describe(context))
        });
    }
    Some(metadata)
}

/// Nonempty unit enums are exact names, not unchecked integer discriminants.
/// Tagged/payload enums and conditional/custom variants remain unverified.
pub(crate) fn unit_enum(item: &syn::ItemEnum) -> TokenStream {
    if !item.generics.params.is_empty() || conditional(&item.attrs) || item.variants.is_empty() {
        return TokenStream::new();
    }
    let mut names = Vec::new();
    for variant in &item.variants {
        if !matches!(variant.fields, Fields::Unit) || conditional(&variant.attrs) {
            return TokenStream::new();
        }
        for attr in variant.attrs.iter().filter(|a| a.path().is_ident("data")) {
            let Ok(entries) = attr.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            else {
                return TokenStream::new();
            };
            if entries.iter().any(|entry| !entry.path().is_ident("rename")) {
                return TokenStream::new();
            }
        }
        names.push(variant.ident.unraw().to_string());
    }
    let ty = &item.ident;
    quote! {
        impl ::yog_api::event::bus::ExactRustLayout for #ty {
            fn layout(context: &mut ::yog_api::event::bus::LayoutContext)
                -> ::std::option::Option<::yog_api::event::bus::RustLayout>
            {
                context.unit_enum::<Self>(&[#(#names),*])
            }
        }
    }
}

fn conditional(attrs: &[syn::Attribute]) -> bool {
    attrs
        .iter()
        .any(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
}

/// Cases with actual payloads retain the source form, including a wrapped
/// record versus a named field list, without guessing wire encoding.
pub(crate) fn tagged_enum(item: &syn::ItemEnum) -> TokenStream {
    if !item.generics.params.is_empty() || conditional(&item.attrs) || item.variants.is_empty() {
        return TokenStream::new();
    }
    let Some(variants) = item
        .variants
        .iter()
        .map(tagged_variant)
        .collect::<Option<Vec<_>>>()
    else {
        return TokenStream::new();
    };
    let ty = &item.ident;
    quote! {
        impl ::yog_api::event::bus::ExactRustLayout for #ty {
            fn layout(context: &mut ::yog_api::event::bus::LayoutContext)
                -> ::std::option::Option<::yog_api::event::bus::RustLayout>
            {
                use ::yog_api::event::bus::RustLayoutDescription as _;
                context.tagged_enum::<Self>(|context| ::std::vec![#(#variants),*])
            }
        }
    }
}

fn tagged_variant(variant: &syn::Variant) -> Option<TokenStream> {
    if conditional(&variant.attrs) {
        return None;
    }
    for attr in variant.attrs.iter().filter(|a| a.path().is_ident("data")) {
        let entries = attr
            .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            .ok()?;
        if entries.iter().any(|entry| !entry.path().is_ident("rename")) {
            return None;
        }
    }
    let name = variant.ident.unraw().to_string();
    let payload = quote!(::yog_api::event::bus::VariantPayload);
    let value = match &variant.fields {
        Fields::Unit => quote!(#payload::Unit),
        Fields::Named(fields) => {
            let metadata = named_fields(fields)?;
            quote!(#payload::Named(::std::vec![#(#metadata),*]))
        }
        Fields::Unnamed(fields) if fields.unnamed.len() == 1 => {
            let field = &fields.unnamed[0];
            if conditional(&field.attrs)
                || field.attrs.iter().any(|attr| attr.path().is_ident("data"))
            {
                return None;
            }
            let ty = &field.ty;
            quote!(#payload::Wrapped(
                ::yog_api::event::bus::RustLayoutProbe::<#ty>::default().describe(context)
                    .map(|layout| ::yog_api::event::bus::RustTupleElement {
                        layout,
                        shape: <#ty as ::yog_api::yog_data::Schema>::shape().describe(),
                    })
            ))
        }
        Fields::Unnamed(_) => return None,
    };
    Some(quote!((#name, #value)))
}
