//! `#[command]` / `#[query]` attribute macros.
//!
//! Each reads the annotated function's `-> Result<Ok, Err>` return type, derives
//! a PascalCase marker type from the function name, and emits a `Command` (resp.
//! `Query`) impl. The trait's associated-type bounds force adherence: a command
//! whose `Ok` is not an `Event` fails to compile.

use proc_macro::TokenStream;
use quote::{format_ident, quote};
use syn::{GenericArgument, ItemFn, PathArguments, ReturnType, Type, parse_macro_input};

/// Mark an async function as a command (returns `Result<Event, FailureEvent>`).
#[proc_macro_attribute]
pub fn command(_attr: TokenStream, item: TokenStream) -> TokenStream {
    expand(parse_macro_input!(item as ItemFn), Kind::Command)
}

/// Mark an async function as a query (returns `Result<Data, Error>`).
#[proc_macro_attribute]
pub fn query(_attr: TokenStream, item: TokenStream) -> TokenStream {
    expand(parse_macro_input!(item as ItemFn), Kind::Query)
}

enum Kind {
    Command,
    Query,
}

fn expand(func: ItemFn, kind: Kind) -> TokenStream {
    let (ok_ty, err_ty) = match result_types(&func.sig.output) {
        Ok(pair) => pair,
        Err(err) => return err.to_compile_error().into(),
    };
    let name = func.sig.ident.to_string();
    let marker = format_ident!("{}", pascal_case(&name));
    let trait_impl = match kind {
        Kind::Command => quote! {
            impl ::komrade_usecase::Command for #marker {
                type Ok = #ok_ty;
                type Err = #err_ty;
                const NAME: &'static str = #name;
            }
        },
        Kind::Query => quote! {
            impl ::komrade_usecase::Query for #marker {
                type Ok = #ok_ty;
                type Err = #err_ty;
                const NAME: &'static str = #name;
            }
        },
    };
    quote! {
        #func

        #[doc(hidden)]
        #[derive(Debug)]
        pub struct #marker;

        #trait_impl
    }
    .into()
}

/// Pull `(Ok, Err)` out of a `-> Result<Ok, Err>` return type.
fn result_types(output: &ReturnType) -> syn::Result<(Type, Type)> {
    let msg = "usecase must return Result<Ok, Err>";
    let ReturnType::Type(_, ty) = output else {
        return Err(syn::Error::new_spanned(output, msg));
    };
    let Type::Path(path) = ty.as_ref() else {
        return Err(syn::Error::new_spanned(ty, msg));
    };
    let segment = path
        .path
        .segments
        .last()
        .ok_or_else(|| syn::Error::new_spanned(ty, msg))?;
    if segment.ident != "Result" {
        return Err(syn::Error::new_spanned(ty, msg));
    }
    let PathArguments::AngleBracketed(args) = &segment.arguments else {
        return Err(syn::Error::new_spanned(ty, msg));
    };
    let types: Vec<Type> = args
        .args
        .iter()
        .filter_map(|arg| match arg {
            GenericArgument::Type(t) => Some(t.clone()),
            _ => None,
        })
        .collect();
    match <[Type; 2]>::try_from(types) {
        Ok([ok, err]) => Ok((ok, err)),
        Err(_) => Err(syn::Error::new_spanned(ty, msg)),
    }
}

/// `create_issue` -> `CreateIssue`.
fn pascal_case(snake: &str) -> String {
    snake
        .split('_')
        .filter(|s| !s.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
                None => String::new(),
            }
        })
        .collect()
}
