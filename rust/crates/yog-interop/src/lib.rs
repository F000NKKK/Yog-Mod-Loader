//! Proc-macros for mods' exports (`docs/design/bus.md`, stage 4).
//!
//! `#[yog_export]` on a fn makes it a bus service at `mod_id:name` (its
//! `ctor` registers it when the mod's library loads; `export_mod!`
//! provides it); on a struct or enum it derives the Yog Data schema the
//! calls carry it with. `import!` writes the calling side.

use proc_macro::TokenStream;
use quote::{format_ident, quote};
use syn::ext::IdentExt;

mod inject;
mod layout;
mod mirror;
mod nanite;

/// Expose a native function to Yog Script within the same mod. The compiler
/// reads the actual Rust signature and binds its pointer at the composition
/// root; this marker does not create an inter-mod service or wrapper.
#[proc_macro_attribute]
pub fn script_export(attr: TokenStream, item: TokenStream) -> TokenStream {
    let _owner = syn::parse_macro_input!(attr as syn::Ident);
    let function = syn::parse_macro_input!(item as syn::ItemFn);
    quote!(#function).into()
}

// ── #[yog_export] ─────────────────────────────────────────────────────────

/// The derives an exported type carries: its Yog Data schema, through
/// `yog_api`'s re-export (a mod depends on `yog_api` only).
fn schema_derive() -> proc_macro2::TokenStream {
    quote! {
        #[derive(::yog_api::yog_data::Schema)]
        #[data(crate = "::yog_api::yog_data")]
    }
}

/// An exported enum with data is tagged (`#[data(tag = "type")]`) unless
/// it names its own tag: the mod writes the enum, not its format.
fn enum_tag(e: &syn::ItemEnum) -> proc_macro2::TokenStream {
    use yog_ids::data_attr::{DATA, TAG};
    let has_data = e
        .variants
        .iter()
        .any(|v| !matches!(v.fields, syn::Fields::Unit));
    let tagged = e.attrs.iter().filter(|a| a.path().is_ident(DATA)).any(|a| {
        let mut tag = false;
        // Every `key = value` read past; the tag noted.
        let _ = a.parse_nested_meta(|m| {
            tag |= m.path.is_ident(TAG);
            if m.input.peek(syn::Token![=]) {
                m.value()?.parse::<syn::Expr>()?;
            }
            Ok(())
        });
        tag
    });
    if !has_data || tagged {
        return quote! {};
    }
    let tag = yog_ids::word::TYPE;
    let (data, tag_key) = (format_ident!("{DATA}"), format_ident!("{TAG}"));
    quote! { #[#data(#tag_key = #tag)] }
}

/// A leading mutable borrow of the loader's Registry is injected locally.
/// A by-value payload such as `PipeRegistry` is an ordinary wire argument.
fn is_registry_ty(ty: &syn::Type) -> bool {
    let syn::Type::Reference(reference) = ty else {
        return false;
    };
    if reference.mutability.is_none() {
        return false;
    }
    let syn::Type::Path(path) = &*reference.elem else {
        return false;
    };
    path.qself.is_none()
        && path
            .path
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "Registry" && segment.arguments.is_empty())
        && (path.path.segments.len() == 1
            || path
                .path
                .segments
                .first()
                .is_some_and(|segment| segment.ident == "yog_api"))
}

/// A function's call parameters (a leading `Registry` left out), each a
/// plain name — `__yog_argN` for a pattern that isn't one.
fn call_params(sig: &syn::Signature) -> (bool, Vec<(syn::Ident, syn::Type)>) {
    let mut typed: Vec<&syn::PatType> = sig
        .inputs
        .iter()
        .filter_map(|a| match a {
            syn::FnArg::Typed(pt) => Some(pt),
            syn::FnArg::Receiver(_) => None,
        })
        .collect();
    let registry = typed.first().is_some_and(|pt| is_registry_ty(&pt.ty));
    if registry {
        typed.remove(0);
    }
    let params = typed
        .iter()
        .enumerate()
        .map(|(i, pt)| {
            let name = match &*pt.pat {
                syn::Pat::Ident(p) => p.ident.clone(),
                _ => format_ident!("__yog_arg{}", i),
            };
            (name, (*pt.ty).clone())
        })
        .collect();
    (registry, params)
}

/// How a call's arguments cross the bus: a lone parameter as itself (so
/// a caller needs only its type — handlers, callbacks), several as a struct
/// of them by name (`__YogArgs_name`).
struct Args {
    /// The type carried.
    ty: proc_macro2::TokenStream,
    /// That struct's definition (nothing for a lone parameter).
    def: proc_macro2::TokenStream,
    /// The value carried, made of the parameters (in scope by name).
    pack: proc_macro2::TokenStream,
    /// The parameters again, out of the value carried (`a`).
    unpack: proc_macro2::TokenStream,
}

fn args_of(name: &syn::Ident, params: &[(syn::Ident, syn::Type)]) -> Args {
    if let [(param, ty)] = params {
        return Args {
            ty: quote! { #ty },
            def: quote! {},
            pack: quote! { &#param },
            unpack: quote! { a },
        };
    }
    let args = format_ident!("__YogArgs_{}", name);
    // Leading underscores mark source-only metadata in Yog Data maps.
    // Keep the private Rust symbol but give its schema a non-metadata name.
    let shape_name = format!("YogArgs::{}", name);
    let fields = params.iter().map(|(n, t)| quote! { #n: #t });
    let names: Vec<&syn::Ident> = params.iter().map(|(n, _)| n).collect();
    let derive = schema_derive();
    Args {
        ty: quote! { #args },
        def: quote! {
            #[doc(hidden)]
            // Named after the function (`__YogArgs_give_item`), which is snake case.
            #[allow(non_camel_case_types)]
            #derive
            #[data(rename = #shape_name)]
            struct #args { #(#fields),* }
        },
        pack: quote! { &#args { #(#names),* } },
        unpack: quote! { #(a.#names),* },
    }
}

fn output_type(sig: &syn::Signature) -> proc_macro2::TokenStream {
    match &sig.output {
        syn::ReturnType::Default => quote! { () },
        syn::ReturnType::Type(_, ty) => quote! { #ty },
    }
}

/// Marks a function, struct or enum for other mods: a function becomes the
/// service `mod_id:name`, a type gets the schema its values cross with.
/// A function's doc comment, its lines joined.
fn doc_of(attrs: &[syn::Attribute]) -> String {
    let lines: Vec<String> = attrs
        .iter()
        .filter(|a| a.path().is_ident("doc"))
        .filter_map(|a| match &a.meta {
            syn::Meta::NameValue(nv) => match &nv.value {
                syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(s),
                    ..
                }) => Some(s.value().trim().to_owned()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    lines.join(" ")
}

/// The interfaces an export says it implements: `implements = "a", implements = "b"`.
fn implements_of(attr: TokenStream) -> syn::Result<Vec<String>> {
    let mut out = Vec::new();
    let parser = syn::meta::parser(|meta| {
        if meta.path.is_ident("implements") {
            out.push(meta.value()?.parse::<syn::LitStr>()?.value());
            Ok(())
        } else {
            Err(meta.error("unknown `yog_export` argument (implements)"))
        }
    });
    syn::parse::Parser::parse(parser, attr)?;
    Ok(out)
}

#[proc_macro_attribute]
pub fn yog_export(attr: TokenStream, item: TokenStream) -> TokenStream {
    let implements = match implements_of(attr) {
        Ok(i) => i,
        Err(e) => return e.to_compile_error().into(),
    };
    let tokens = proc_macro2::TokenStream::from(item.clone());
    if let Ok(record) = syn::parse2::<syn::ItemStruct>(tokens.clone()) {
        let derive = schema_derive();
        let layout = layout::record(&record);
        return TokenStream::from(quote! { #derive #tokens #layout });
    }
    if let Ok(e) = syn::parse2::<syn::ItemEnum>(tokens.clone()) {
        let derive = schema_derive();
        let tag = enum_tag(&e);
        let layout = if e
            .variants
            .iter()
            .any(|v| !matches!(v.fields, syn::Fields::Unit))
        {
            layout::tagged_enum(&e)
        } else {
            layout::unit_enum(&e)
        };
        return TokenStream::from(quote! { #derive #tag #tokens #layout });
    }
    let func = syn::parse_macro_input!(item as syn::ItemFn);
    let name = &func.sig.ident;
    let name_str = name.to_string();
    let serve_name = format_ident!("__yog_serve_{}", name);
    let ctor_name = format_ident!("__yog_ctor_register_{}", name);
    let (registry, params) = call_params(&func.sig);
    let Args {
        ty: args,
        def: args_def,
        unpack,
        ..
    } = args_of(name, &params);
    let output = output_type(&func.sig);
    let doc = doc_of(&func.attrs);
    // The exporting mod's own `Registry`, from the API it captured at load.
    let (setup, registry_arg) = if registry {
        (
            quote! { let mut __yog_registry = unsafe { ::yog_api::Registry::__from_export(::yog_api::__current_api_ptr() as *const ::yog_api::YogApi) }; },
            quote! { &mut __yog_registry, },
        )
    } else {
        (quote! {}, quote! {})
    };
    TokenStream::from(quote! {
        #func

        #args_def

        #[doc(hidden)]
        unsafe extern "C" fn #serve_name(
            _ud: *mut ::std::os::raw::c_void,
            payload: ::yog_api::YogBytes,
            reply: *const ::yog_api::YogReply,
        ) -> ::yog_api::YogStatus {
            unsafe {
                ::yog_api::__yog_serve::<#args, #output>(payload, reply, |a| {
                    #setup
                    #name(#registry_arg #unpack)
                })
            }
        }

        // Runs when this mod's library loads, before `yog_mod_register`.
        #[::yog_api::ctor::ctor(unsafe, crate_path = ::yog_api::ctor)]
        #[doc(hidden)]
        fn #ctor_name() {
            ::yog_api::__yog_export_registry().lock().push(
                ::yog_api::YogExportEntry {
                    name: #name_str,
                    handler: #serve_name,
                    doc: #doc,
                    shapes: || (<#args as ::yog_api::yog_data::Schema>::shape(), <#output as ::yog_api::yog_data::Schema>::shape()),
                    implements: &[#(#implements),*],
                }
            );
        }
    })
}

// ── #[yog_mirror] ─────────────────────────────────────────────────────────

/// Makes a struct a mirror's row (see `mirror.rs`): `#[yog_mirror(space =
/// …, owner = "mod")]`, a field's fact named by `#[fact(…)]`.
#[proc_macro_attribute]
pub fn yog_mirror(attr: TokenStream, item: TokenStream) -> TokenStream {
    mirror::expand(attr.into(), item.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

// ── #[nanite] ─────────────────────────────────────────────────────────────

/// A Java class reached by a mod (see `nanite.rs`): on a unit struct
/// `#[nanite("net.minecraft…")]`, on its `impl` `#[nanite]` (body-less
/// `fn`s become calls; `#[field]`, `#[new]`).
#[proc_macro_attribute]
pub fn nanite(attr: TokenStream, item: TokenStream) -> TokenStream {
    let item = proc_macro2::TokenStream::from(item);
    let out = if attr.is_empty() {
        nanite::members(item)
    } else {
        nanite::class(attr.into(), item)
    };
    out.unwrap_or_else(syn::Error::into_compile_error).into()
}

/// The nanite macros (see `inject.rs`), each a kind with its defaults.
macro_rules! nanites {
    ($($(#[$doc:meta])* $name:ident => $kind:ident, $at:ident, $cancellable:literal;)*) => {$(
        $(#[$doc])*
        #[proc_macro_attribute]
        pub fn $name(attr: TokenStream, item: TokenStream) -> TokenStream {
            let kind = inject::Kind {
                kind: stringify!($kind),
                at: stringify!($at),
                cancellable: $cancellable,
            };
            inject::expand(&kind, attr.into(), item.into())
                .unwrap_or_else(syn::Error::into_compile_error)
                .into()
        }
    )*};
}

nanites! {
    /// `@Inject`: `#[inject(LivingEntity::HURT, at = HEAD, cancellable)]`.
    inject => INJECT, HEAD, false;
    /// `@ModifyReturnValue`: an inject at RETURN whose handler sets the value.
    modify_return => INJECT, RETURN, true;
    /// `@Overwrite`: an inject at HEAD whose handler always answers.
    overwrite => INJECT, HEAD, true;
    /// `@Redirect`: `#[redirect(M, target = "Lowner;name(desc)R")]`.
    redirect => REDIRECT, INVOKE, false;
    /// `@WrapOperation`: a redirect whose handler calls the original (`Hook::call_original`).
    wrap => REDIRECT, INVOKE, false;
    /// `@ModifyArg`: `#[modify_arg(M, target = "…", index = 1)]`.
    modify_arg => MODIFY_ARG, INVOKE, false;
    /// `@ModifyVariable`: `#[modify_variable(M, at = STORE, ty = "F", index = 3)]`.
    modify_variable => MODIFY_VARIABLE, STORE, false;
    /// `@ModifyConstant`: `#[modify_constant(M, constant = "float:0.5")]`.
    modify_constant => MODIFY_CONSTANT, HEAD, false;
    /// A method added to a class: `#[add_method(LivingEntity, name = "yogCharge", desc = "()I")]`
    /// (`target`: the interface whose method it is, for its run-time name).
    add_method => ADD_METHOD, HEAD, false;
}

// ── #[bench] ─────────────────────────────────────────────────────────────

/// Marks a function in a mod's `benches/*.rs` as a benchmark `yog bench`
/// runs: `fn name(b: &mut criterion::Bencher)` for one benchmark, or
/// `fn name(c: &mut criterion::Criterion)` to set up groups. yog generates
/// the file's `main`; this only makes the function reachable from it.
#[proc_macro_attribute]
pub fn bench(_attr: TokenStream, item: TokenStream) -> TokenStream {
    let mut f = syn::parse_macro_input!(item as syn::ItemFn);
    if matches!(f.vis, syn::Visibility::Inherited) {
        f.vis = syn::parse_quote!(pub(crate));
    }
    TokenStream::from(quote! { #f })
}

// ── import! macro ────────────────────────────────────────────────────────

/// Another mod's exports, callable here: `import! { from "mod_id" { pub fn
/// name(a: A) -> R; pub struct T { .. } } }` — each fn calls `mod_id:name`
/// on the bus and answers `Option<R>` (`None`: the mod isn't loaded, or it
/// failed); each type gets the schema its values cross with.
#[proc_macro]
pub fn import(input: TokenStream) -> TokenStream {
    let import_block = syn::parse_macro_input!(input as ImportBlock);
    let mod_name = &import_block.mod_name;
    let mod_ident = format_ident!("{}", mod_name.replace('-', "_"));
    let mut items = proc_macro2::TokenStream::new();
    let mut contracts = Vec::new();
    let mut result_contracts = Vec::new();
    let mut result_layouts = Vec::new();
    let mut request_layouts = Vec::new();
    for item in &import_block.items {
        match item {
            ImportItem::Func(func) => {
                let generated = generate_import_fn(func, mod_name);
                items.extend(generated.item);
                contracts.push(generated.contract);
                result_contracts.push(generated.result_contract);
                result_layouts.push(generated.result_layout);
                request_layouts.push(generated.request_layout);
            }
            ImportItem::Type(t) => {
                let derive = schema_derive();
                let layout = syn::parse2::<syn::ItemStruct>(t.clone())
                    .ok()
                    .map(|record| layout::record(&record));
                items.extend(quote! { #derive #t #layout });
            }
        }
    }
    TokenStream::from(quote! {
        pub mod #mod_ident {
            use super::*;
            #items

            /// The declared wire contracts, available without loading either mod.
            /// Documentation and implemented interfaces belong to the live provider.
            #[doc(hidden)]
            #[must_use]
            pub fn __yog_import_descriptors() -> ::std::vec::Vec<::yog_api::event::bus::Descriptor> {
                __yog_import_contracts().into_iter().map(|contract| contract.descriptor).collect()
            }

            /// The declared signatures with the ordered wire parameter names.
            /// A lone record argument is distinct from a list of record fields.
            #[doc(hidden)]
            #[must_use]
            pub fn __yog_import_contracts() -> ::std::vec::Vec<::yog_api::event::bus::ImportContract> {
                ::std::vec![#(#contracts),*]
            }

            /// The actual std Result payload shapes, from compiled Schema
            /// implementations. The ordinary import descriptors remain unchanged.
            #[doc(hidden)]
            #[must_use]
            pub fn __yog_import_result_contracts() -> ::std::vec::Vec<::yog_api::event::bus::ResultImportContract> {
                let contracts: ::std::vec::Vec<::std::option::Option<::yog_api::event::bus::ResultImportContract>> =
                    ::std::vec![#(#result_contracts),*];
                contracts.into_iter().flatten().collect()
            }

            /// Exact supported Rust result types, not inferred from wire ranges.
            #[doc(hidden)]
            #[must_use]
            pub fn __yog_import_result_layouts() -> ::std::vec::Vec<::yog_api::event::bus::ResultImportLayout> {
                let layouts: ::std::vec::Vec<::std::option::Option<::yog_api::event::bus::ResultImportLayout>> =
                    ::std::vec![#(#result_layouts),*];
                layouts.into_iter().flatten().collect()
            }

            /// Exact ordered Rust request types where all parameters are supported.
            #[doc(hidden)]
            #[must_use]
            pub fn __yog_import_request_layouts() -> ::std::vec::Vec<::yog_api::event::bus::ImportRequestLayout> {
                let layouts: ::std::vec::Vec<::std::option::Option<::yog_api::event::bus::ImportRequestLayout>> =
                    ::std::vec![#(#request_layouts),*];
                layouts.into_iter().flatten().collect()
            }

            /// Snapshot for the shared offline generator, with no live bus calls.
            #[doc(hidden)]
            #[must_use]
            pub fn __yog_import_metadata() -> ::yog_api::event::bus::ImportMetadata {
                ::yog_api::event::bus::ImportMetadata {
                    contracts: __yog_import_contracts(),
                    requests: __yog_import_request_layouts(),
                    result_contracts: __yog_import_result_contracts(),
                    result_layouts: __yog_import_result_layouts(),
                    object_interfaces: ::std::option::Option::None,
                    object_templates: ::std::option::Option::None,
                    object_results: ::std::option::Option::None,
                }
            }
        }
    })
}

/// An imported function: `pub fn name(args) -> Out;` (a body, if written, is ignored).
struct ImportFn {
    vis: syn::Visibility,
    sig: syn::Signature,
}

/// A caller and the offline contract derived from its exact signature.
struct ImportedFunction {
    item: proc_macro2::TokenStream,
    contract: proc_macro2::TokenStream,
    result_contract: proc_macro2::TokenStream,
    result_layout: proc_macro2::TokenStream,
    request_layout: proc_macro2::TokenStream,
}

fn generate_import_fn(func: &ImportFn, mod_name: &str) -> ImportedFunction {
    let name = &func.sig.ident;
    let name_str = name.to_string();
    let vis = &func.vis;
    let (_, params) = call_params(&func.sig);
    let Args {
        ty: args,
        def: args_def,
        pack,
        ..
    } = args_of(name, &params);
    let output = output_type(&func.sig);
    let names: Vec<&syn::Ident> = params.iter().map(|(n, _)| n).collect();
    let types: Vec<&syn::Type> = params.iter().map(|(_, t)| t).collect();
    let item = quote! {
        #args_def

        /// The other mod's answer; `None` when it isn't loaded or failed (see its log).
        #vis fn #name(#(#names: #types),*) -> ::std::option::Option<#output> {
            ::yog_api::call_export::<#args, #output>(#mod_name, #name_str, #pack)
        }
    };
    let parameter_names = names.iter().map(|name| name.unraw().to_string());
    let contract = quote! {
        ::yog_api::event::bus::ImportContract {
            parameters: ::std::vec![#(#parameter_names.to_owned()),*],
            descriptor: ::yog_api::event::bus::Descriptor {
                address: ::yog_api::export_address(#mod_name, #name_str),
                kind: ::yog_api::event::bus::AddressKind::Service,
                doc: ::std::string::String::new(),
                shape: <#args as ::yog_api::yog_data::Schema>::shape().describe(),
                reply: ::std::option::Option::Some(<#output as ::yog_api::yog_data::Schema>::shape().describe()),
                interfaces: ::std::vec::Vec::new(),
            },
        }
    };
    let result_contract = quote! {{
        use ::yog_api::event::bus::ResultContractDescription as _;
        ::yog_api::event::bus::ResultContractProbe::<#output>::default()
            .describe(|| ::yog_api::export_address(#mod_name, #name_str))
    }};
    let result_layout = quote! {{
        use ::yog_api::event::bus::ResultLayoutDescription as _;
        ::yog_api::event::bus::RustLayoutProbe::<#output>::default()
            .result_layout(|| ::yog_api::export_address(#mod_name, #name_str))
    }};
    let request_fields = params.iter().map(|(name, ty)| {
        let name = name.unraw().to_string();
        quote! {
            (#name, ::yog_api::event::bus::RustLayoutProbe::<#ty>::default().describe(&mut context))
        }
    });
    let request_layout = quote! {{
        #[allow(unused_imports)] use ::yog_api::event::bus::RustLayoutDescription as _;
        #[allow(unused_mut, unused_variables)]
        let mut context = ::yog_api::event::bus::LayoutContext::default();
        ::yog_api::event::bus::ImportRequestLayout::from_parameters(
            ::yog_api::export_address(#mod_name, #name_str),
            ::std::vec![#(#request_fields),*],
        )
    }};
    ImportedFunction {
        item,
        contract,
        result_contract,
        result_layout,
        request_layout,
    }
}

// ── Parse helpers ────────────────────────────────────────────────────────

struct ImportBlock {
    mod_name: String,
    items: Vec<ImportItem>,
}
enum ImportItem {
    Func(Box<ImportFn>),
    /// A struct or enum, as written.
    Type(proc_macro2::TokenStream),
}

impl syn::parse::Parse for ImportBlock {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let from_kw: syn::Ident = input.parse()?;
        if from_kw != "from" {
            return Err(syn::Error::new(from_kw.span(), "expected `from`"));
        }
        let lit: syn::LitStr = input.parse()?;
        let mod_name = lit.value();
        let content;
        syn::braced!(content in input);
        let mut items = Vec::new();
        while !content.is_empty() {
            let attrs = content.call(syn::Attribute::parse_outer)?;
            let vis: syn::Visibility = content.parse()?;
            if content.peek(syn::Token![fn]) {
                let sig: syn::Signature = content.parse()?;
                if content.peek(syn::token::Brace) {
                    let _body: syn::Block = content.parse()?;
                } else {
                    content.parse::<syn::Token![;]>()?;
                }
                items.push(ImportItem::Func(Box::new(ImportFn { vis, sig })));
            } else if content.peek(syn::Token![enum]) {
                let mut e: syn::ItemEnum = content.parse()?;
                e.attrs = attrs;
                e.vis = vis;
                items.push(ImportItem::Type(quote! { #e }));
            } else {
                let mut s: syn::ItemStruct = content.parse()?;
                s.attrs = attrs;
                s.vis = vis;
                items.push(ImportItem::Type(quote! { #s }));
                let _ = content.parse::<syn::Token![;]>();
            }
        }
        Ok(ImportBlock { mod_name, items })
    }
}

#[cfg(test)]
mod tests {
    use super::is_registry_ty;

    #[test]
    fn only_a_mutably_borrowed_loader_registry_is_injected() {
        for source in [
            "&mut Registry",
            "&mut yog_api::Registry",
            "&'a mut ::yog_api::prelude::Registry",
        ] {
            let ty = syn::parse_str(source).expect("type");
            assert!(is_registry_ty(&ty), "{source}");
        }
        for source in [
            "Registry",
            "PipeRegistry",
            "&Registry",
            "&mut PipeRegistry",
            "&mut model::Registry",
            "&mut Registry<u8>",
        ] {
            let ty = syn::parse_str(source).expect("type");
            assert!(!is_registry_ty(&ty), "{source}");
        }
    }
}
