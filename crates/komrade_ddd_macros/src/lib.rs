//! What writes the marks of `komrade_ddd`, which says what each of them means.
//!
//! A crate of macros can hold nothing else, so the traits are there and not here.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Error, Fields, Visibility};

/// Marks an aggregate root: see `ddd::aggregate`.
#[proc_macro_attribute]
pub fn aggregate(
    arguments: proc_macro::TokenStream,
    item: proc_macro::TokenStream,
) -> proc_macro::TokenStream {
    marked(&arguments.into(), &item.into()).into()
}

/// The item as it was, with its `impl AggregateRoot`, or with why it is no root.
///
/// The item stays when it is refused, so that the compiler says that one thing, and not that the type is missing too.
fn marked(arguments: &TokenStream, item: &TokenStream) -> TokenStream {
    let written = root(arguments, item).unwrap_or_else(Error::into_compile_error);
    quote! { #item #written }
}

fn root(arguments: &TokenStream, item: &TokenStream) -> Result<TokenStream, Error> {
    if !arguments.is_empty() {
        return Err(Error::new_spanned(
            arguments,
            "`#[ddd::aggregate]` takes nothing",
        ));
    }
    let root: DeriveInput = syn::parse2(item.clone())?;
    let name = &root.ident;
    let fields = match &root.data {
        Data::Struct(data) => &data.fields,
        Data::Enum(_) => {
            return Err(Error::new_spanned(
                name,
                format!(
                    "a root is a struct, because all that an enum holds is public: \
                     keep `{name}` in a private field of one"
                ),
            ));
        }
        Data::Union(_) => return Err(Error::new_spanned(name, "a root is a struct")),
    };
    if fields.is_empty() {
        return Err(Error::new_spanned(
            name,
            format!("a root keeps something, and `{name}` has no field"),
        ));
    }
    let Fields::Named(fields) = fields else {
        return Err(Error::new_spanned(
            name,
            format!("a root names its fields: write `struct {name} {{ … }}`"),
        ));
    };
    let open = fields.named.iter().filter_map(|field| {
        let (Visibility::Public(public), Some(field)) = (&field.vis, &field.ident) else {
            return None;
        };
        Some(Error::new_spanned(
            quote! { #public #field },
            format!(
                "a root is closed: make `{field}` private, and give `{name}` a method for what others need of it"
            ),
        ))
    });
    // Every open field at once, so that nobody closes them one build at a time.
    if let Some(refusal) = open.reduce(|mut all, one| {
        all.combine(one);
        all
    }) {
        return Err(refusal);
    }
    let (generics, of, bounds) = root.generics.split_for_impl();
    Ok(quote! { impl #generics ::ddd::AggregateRoot for #name #of #bounds {} })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the mark adds to an item, as the compiler reads it.
    fn added(item: TokenStream) -> String {
        let marked = marked(&TokenStream::new(), &item).to_string();
        let added = marked.strip_prefix(&item.to_string());
        added.unwrap().trim().to_owned()
    }

    fn refusal(message: &str) -> String {
        quote! { ::core::compile_error! { #message } }.to_string()
    }

    #[test]
    fn a_closed_struct_becomes_a_root_and_stays_as_it_was() {
        assert_eq!(
            added(
                quote! { pub struct Basket { items: Vec<String>, pub(crate) a: u8, pub(super) b: u8 } }
            ),
            quote! { impl ::ddd::AggregateRoot for Basket {} }.to_string()
        );
    }

    #[test]
    fn a_root_with_parameters_keeps_its_bounds() {
        assert_eq!(
            added(quote! { struct Basket<'a, T: Clone> where T: Send { items: &'a [T] } }),
            quote! { impl<'a, T: Clone> ::ddd::AggregateRoot for Basket<'a, T> where T: Send {} }
                .to_string()
        );
    }

    #[test]
    fn every_public_field_is_refused_by_its_name() {
        let said = |field: &str| {
            refusal(&format!(
                "a root is closed: make `{field}` private, and give `Basket` a method for what others need of it"
            ))
        };

        assert_eq!(
            added(
                quote! { struct Basket { pub items: Vec<String>, owner: u8, pub changed: bool } }
            ),
            format!("{} {}", said("items"), said("changed"))
        );
    }

    #[test]
    fn what_is_no_struct_with_named_fields_is_refused() {
        assert_eq!(
            added(quote! { struct Basket(Vec<String>); }),
            refusal("a root names its fields: write `struct Basket { … }`")
        );
        assert_eq!(
            added(quote! { enum Basket { Empty } }),
            refusal(
                "a root is a struct, because all that an enum holds is public: \
                 keep `Basket` in a private field of one"
            )
        );
        assert_eq!(
            added(quote! { union Basket { a: u8 } }),
            refusal("a root is a struct")
        );
    }

    #[test]
    fn a_struct_without_a_field_is_refused_in_each_form() {
        let empty = refusal("a root keeps something, and `Basket` has no field");

        assert_eq!(added(quote! { struct Basket; }), empty);
        assert_eq!(added(quote! { struct Basket(); }), empty);
        assert_eq!(added(quote! { struct Basket {} }), empty);
    }

    #[test]
    fn an_argument_is_refused() {
        let item = quote! { struct Basket { items: u8 } };

        let marked = marked(&quote! { closed }, &item).to_string();

        assert!(marked.ends_with(&refusal("`#[ddd::aggregate]` takes nothing")));
    }
}
