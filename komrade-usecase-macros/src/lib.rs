//! `#[command]` / `#[query]` attribute macros.
//!
//! `#[command]` reads the annotated async function's signature — the first
//! parameter is the context (`&impl UseCaseContext`), the rest become fields
//! of a generated command struct — and its `-> Result<Ok, Err>` return type,
//! then emits a `<PascalName>Command` struct plus a `Command` impl whose
//! `handle` delegates to the original function. The trait's associated-type
//! bounds force adherence: a command whose `Ok` is not an `Event` fails to
//! compile.
//!
//! `#[query]` still derives a zero-field PascalCase marker type and a `Query`
//! impl from the function name and return type.

use proc_macro::TokenStream;
use quote::{format_ident, quote};
use syn::{
    FnArg, GenericArgument, Ident, ItemFn, Pat, PathArguments, ReturnType, Type, parse_macro_input,
};

/// Mark an async function as a command (returns `Result<Event, Err>`); the
/// first parameter must be the usecase context.
#[proc_macro_attribute]
pub fn command(_attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_command(parse_macro_input!(item as ItemFn))
}

/// Mark an async function as a query (returns `Result<Data, Error>`).
#[proc_macro_attribute]
pub fn query(_attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_query(parse_macro_input!(item as ItemFn))
}

fn expand_command(func: ItemFn) -> TokenStream {
    let (ok_ty, err_ty) = match result_types(&func.sig.output) {
        Ok(pair) => pair,
        Err(err) => return err.to_compile_error().into(),
    };
    let fields = match command_fields(&func.sig) {
        Ok(fields) => fields,
        Err(err) => return err.to_compile_error().into(),
    };

    let fn_name = &func.sig.ident;
    let struct_name = format_ident!("{}Command", pascal_case(&fn_name.to_string()));

    let field_idents: Vec<&Ident> = fields.iter().map(|(ident, _)| ident).collect();
    let field_types: Vec<&Type> = fields.iter().map(|(_, ty)| ty).collect();

    let struct_def = quote! {
        pub struct #struct_name {
            #(pub #field_idents: #field_types),*
        }
    };

    let trait_impl = quote! {
        impl ::komrade_usecase::Command for #struct_name {
            type Ok = #ok_ty;
            type Err = #err_ty;

            #[allow(clippy::manual_async_fn)]
            fn handle<__Cx: ::komrade_usecase::UseCaseContext>(
                self,
                __cx: &__Cx,
            ) -> impl ::core::future::Future<Output = ::core::result::Result<#ok_ty, #err_ty>> + ::core::marker::Send {
                #fn_name(__cx, #(self.#field_idents),*)
            }
        }
    };

    quote! {
        #func

        #struct_def

        #trait_impl
    }
    .into()
}

fn expand_query(func: ItemFn) -> TokenStream {
    let (ok_ty, err_ty) = match result_types(&func.sig.output) {
        Ok(pair) => pair,
        Err(err) => return err.to_compile_error().into(),
    };
    let name = func.sig.ident.to_string();
    let marker = format_ident!("{}", pascal_case(&name));
    let trait_impl = quote! {
        impl ::komrade_usecase::Query for #marker {
            type Ok = #ok_ty;
            type Err = #err_ty;
            const NAME: &'static str = #name;
        }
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

/// Extract the command struct's fields (name, type) from every parameter
/// after the first (the context). Assumes simple `ident: Type` params.
fn command_fields(sig: &syn::Signature) -> syn::Result<Vec<(Ident, Type)>> {
    sig.inputs
        .iter()
        .skip(1)
        .map(|arg| match arg {
            FnArg::Typed(pat_type) => match pat_type.pat.as_ref() {
                Pat::Ident(pat_ident) => Ok((pat_ident.ident.clone(), (*pat_type.ty).clone())),
                other => Err(syn::Error::new_spanned(
                    other,
                    "#[command] parameters must be simple `ident: Type` bindings",
                )),
            },
            FnArg::Receiver(recv) => Err(syn::Error::new_spanned(
                recv,
                "#[command] functions must not take `self`",
            )),
        })
        .collect()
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
