//! The check that what a store saves is marked `#[ddd::aggregate]`, and that every mark is true.
//!
//! The mark keeps a root closed, and sees the type that it is on alone. This check reads the rest:
//!
//! - What the `save` of a trait `…Store` takes is marked, and so is each of [`KEPT_IN_PARTS`].
//! - Nobody writes `impl AggregateRoot` by hand: it says of a type that it is closed, and nothing looked.
//! - A marked root derives neither `Default` nor `Deserialize`: each makes one past its constructor.
//!   A `Default` that is written out is a constructor, and passes.
//!
//! [`LET_OFF`] holds the roots that are not marked yet, and only shrinks. [`OVER_SEVERAL_ROOTS`] is saved, and no root.
//!
//! What the check does not catch:
//!
//! - A new root that no `save` takes itself, until somebody adds it to [`KEPT_IN_PARTS`]. `MailBook` is one, and open.
//! - Two types of one name, of which one is marked: it goes by the last name of a path.
//! - An `impl` by hand of the trait under another name, in the body of a function, in a macro or in a test-support crate.
//! - A `Deserialize` that is written out, and a derive that a `#[cfg_attr(…)]` adds.

use std::collections::BTreeSet;
use std::fmt;

use syn::{Attribute, FnArg, Ident, Item, ItemTrait, TraitItem};

use crate::error_types::last_name;
use crate::source::{self, SourceError, SourceFile};
use crate::workspace::Workspace;

/// The roots that a store saves and that are not marked yet. No name joins this list.
const LET_OFF: [&str; 6] = [
    // All that an enum holds is public.
    "KeptQuestion",
    // Its fields are `pub`.
    "KnownContent",
    // Its fields are `pub`, and two `bool`s, and a constructor takes none: it needs words for them first.
    "PollingChoice",
    // Its fields are `pub`.
    "Session",
    // Its field has no name.
    "TokenKey",
    // Its fields are `pub`.
    "Workspace",
];

/// The roots that a store keeps in parts, because they grow. No `save` takes one, so only this list asks for their mark.
const KEPT_IN_PARTS: [&str; 3] = ["Journal", "Mailbox", "Safehouse"];

/// What one request writes over several roots, all of it or nothing. It is what a store is asked, and no root.
const OVER_SEVERAL_ROOTS: [&str; 1] = ["MailChanges"];

/// The last name of the mark, `#[ddd::aggregate]`, and of the trait whose `impl` it writes.
const MARK: &str = "aggregate";
const TRAIT: &str = "AggregateRoot";

/// The derives that make a value past the constructor of its type.
const MAKERS: [&str; 2] = ["Default", "Deserialize"];

/// Every root that a store saves without the mark, and every mark that is not true.
pub fn violations(workspace: &Workspace) -> Result<Vec<RootViolation>, SourceError> {
    let mut files = Vec::new();
    for member in workspace.members.iter().filter(|it| !it.test_support) {
        files.extend(source::of(&workspace.root, member)?);
    }
    let not_marked = [LET_OFF.as_slice(), &OVER_SEVERAL_ROOTS].concat();
    Ok(in_files(&files, &not_marked, &KEPT_IN_PARTS))
}

/// The violations in the source of every crate. What `not_marked` names is saved without the mark, and what `in_parts`
/// names has the mark and is not saved.
fn in_files(files: &[SourceFile], not_marked: &[&str], in_parts: &[&str]) -> Vec<RootViolation> {
    let mut marked = BTreeSet::new();
    let mut saved = Vec::new();
    let mut violations = Vec::new();
    for file in files {
        let at = |name: &Ident| format!("{}:{}", file.path.display(), name.span().start().line);
        for item in file.items() {
            match item {
                Item::Struct(root) if is_marked(&root.attrs) => {
                    let name = root.ident.to_string();
                    for derive in makers(&root.attrs) {
                        violations.push(RootViolation::MadePastItsConstructor {
                            at: at(&root.ident),
                            name: name.clone(),
                            derive,
                        });
                    }
                    marked.insert(name);
                }
                Item::Impl(by_hand) => {
                    let of = by_hand.trait_.as_ref();
                    let of = of.and_then(|(path, _)| path.segments.last());
                    if let Some(of) = of.filter(|of| of.ident == TRAIT) {
                        violations.push(RootViolation::ByHand {
                            at: at(&of.ident),
                            name: last_name(&by_hand.self_ty).unwrap_or_default(),
                        });
                    }
                }
                Item::Trait(store) if store.ident.to_string().ends_with("Store") => {
                    saved.extend(saves(store).map(|(save, name)| (at(save), name)));
                }
                _ => {}
            }
        }
    }
    let is_open = |name: &str| !marked.contains(name) && saved.iter().any(|(_, it)| it == name);
    for name in not_marked.iter().filter(|name| !is_open(name)) {
        let name = (*name).to_owned();
        violations.push(RootViolation::NoLongerLetOff { name });
    }
    for name in in_parts.iter().filter(|name| !marked.contains(**name)) {
        let name = (*name).to_owned();
        violations.push(RootViolation::KeptInPartsWithoutTheMark { name });
    }
    for (at, name) in saved {
        if !marked.contains(&name) && !not_marked.contains(&name.as_str()) {
            violations.push(RootViolation::NotMarked { at, name });
        }
    }
    violations
}

fn is_marked(attributes: &[Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        let last = attribute.path().segments.last();
        last.is_some_and(|last| last.ident == MARK)
    })
}

/// Those of [`MAKERS`] that a type derives.
fn makers(attributes: &[Attribute]) -> Vec<&'static str> {
    let mut found = Vec::new();
    for attribute in attributes.iter().filter(|it| it.path().is_ident("derive")) {
        // A derive that does not parse is one the compiler rejects too.
        let _ = attribute.parse_nested_meta(|derived| {
            let last = derived.path.segments.last();
            found.extend(
                MAKERS
                    .into_iter()
                    .filter(|maker| last.is_some_and(|last| last.ident == maker)),
            );
            Ok(())
        });
    }
    found
}

/// What the `save` of a store takes, each with the name of that method, which says the line.
fn saves(store: &ItemTrait) -> impl Iterator<Item = (&Ident, String)> {
    let methods = store.items.iter().filter_map(|item| match item {
        TraitItem::Fn(method) if method.sig.ident == "save" => Some(&method.sig),
        _ => None,
    });
    methods.flat_map(|save| {
        save.inputs.iter().filter_map(|input| match input {
            FnArg::Typed(root) => Some((&save.ident, last_name(&root.ty).unwrap_or_default())),
            FnArg::Receiver(_) => None,
        })
    })
}

/// A root without the mark, or a mark that is not true.
#[derive(Debug, PartialEq)]
pub enum RootViolation {
    /// A store saves it.
    NotMarked {
        at: String,
        name: String,
    },
    ByHand {
        at: String,
        name: String,
    },
    MadePastItsConstructor {
        at: String,
        name: String,
        derive: &'static str,
    },
    KeptInPartsWithoutTheMark {
        name: String,
    },
    /// It is marked now, or no store saves it.
    NoLongerLetOff {
        name: String,
    },
}

impl fmt::Display for RootViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RootViolation::NotMarked { at, name } => write!(
                f,
                "{at}: a store saves `{name}`, which is not marked; a store saves a root, so mark it `#[ddd::aggregate]`"
            ),
            RootViolation::ByHand { at, name } => write!(
                f,
                "{at}: `impl {TRAIT} for {name}` is written by hand; mark `{name}` with `#[ddd::aggregate]`, \
                 which also looks whether it is closed"
            ),
            RootViolation::MadePastItsConstructor { at, name, derive } => write!(
                f,
                "{at}: the root `{name}` derives `{derive}`, which makes one past its constructor; write a constructor"
            ),
            RootViolation::KeptInPartsWithoutTheMark { name } => write!(
                f,
                "`{name}` is a root that a store keeps in parts, and no type of that name is marked `#[ddd::aggregate]`"
            ),
            RootViolation::NoLongerLetOff { name } => write!(
                f,
                "`{name}` is let off, and is marked now or saved by no store; take it off the list in \
                 `xtask/src/marked_roots.rs`"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the check says of one file.
    fn lines(text: &str, not_marked: &[&str]) -> Vec<String> {
        let file = SourceFile::of_crate("komrade_shop", "lib.rs", text);
        in_files(&[file], not_marked, &[])
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    const STORE: &str = "pub trait BasketStore {
        fn save(&self, basket: &Basket) -> Result<(), BasketStoreError>;
        fn remove(&self, id: &BasketId) -> Result<(), BasketStoreError>;
    }";

    #[test]
    fn a_marked_root_that_a_store_saves_passes() {
        let text = format!("#[ddd::aggregate] #[derive(Debug, Clone)] struct Basket {{}} {STORE}");

        assert_eq!(lines(&text, &[]), [""; 0]);
    }

    #[test]
    fn a_root_that_a_store_saves_without_the_mark_fails_where_it_is_saved() {
        let text = format!("struct Basket {{}}\n{STORE}");

        assert_eq!(
            lines(&text, &[]),
            [
                "crates/komrade_shop/src/lib.rs:3: a store saves `Basket`, which is not marked; \
              a store saves a root, so mark it `#[ddd::aggregate]`"
            ]
        );
        assert_eq!(lines(&text, &["Basket"]), [""; 0]);
    }

    #[test]
    fn a_root_is_marked_in_another_file_than_its_store() {
        let store = SourceFile::of_crate("komrade_shop", "contracts.rs", STORE);
        let root = "#[ddd::aggregate] struct Basket {}";
        let root = SourceFile::of_crate("komrade_shop", "basket.rs", root);

        assert_eq!(in_files(&[store, root], &[], &[]), []);
    }

    #[test]
    fn a_store_that_saves_several_at_once_fails() {
        let text = "#[ddd::aggregate] struct Basket {}
                    trait BasketStore { fn save(&self, baskets: Vec<Basket>); }";

        assert_eq!(
            lines(text, &[]),
            [
                "crates/komrade_shop/src/lib.rs:2: a store saves `Vec`, which is not marked; \
              a store saves a root, so mark it `#[ddd::aggregate]`"
            ]
        );
    }

    #[test]
    fn a_root_that_is_kept_in_parts_fails_without_the_mark() {
        let said = |text| {
            let file = SourceFile::of_crate("komrade_shop", "lib.rs", text);
            in_files(&[file], &[], &["Basket"])
        };

        assert_eq!(said("#[ddd::aggregate] struct Basket {}"), []);
        let name = "Basket".to_owned();
        assert_eq!(
            said("struct Basket {}"),
            [RootViolation::KeptInPartsWithoutTheMark { name }]
        );
    }

    #[test]
    fn a_name_that_is_let_off_and_needs_it_no_more_fails() {
        let gone = [
            "`Basket` is let off, and is marked now or saved by no store; take it off the list in \
              `xtask/src/marked_roots.rs`",
        ];

        let marked = format!("#[ddd::aggregate] struct Basket {{}} {STORE}");
        assert_eq!(lines(&marked, &["Basket"]), gone);
        assert_eq!(lines("struct Basket {}", &["Basket"]), gone);
    }

    #[test]
    fn an_impl_by_hand_fails() {
        assert_eq!(
            lines("impl ddd::AggregateRoot for Basket {}", &[]),
            [
                "crates/komrade_shop/src/lib.rs:1: `impl AggregateRoot for Basket` is written by hand; \
              mark `Basket` with `#[ddd::aggregate]`, which also looks whether it is closed"
            ]
        );
    }

    #[test]
    fn a_marked_root_that_derives_a_way_past_its_constructor_fails() {
        let text = "#[ddd::aggregate]
                    #[derive(Debug, Default, serde::Deserialize)]
                    struct Basket {}";

        let said = |derive| {
            format!(
                "crates/komrade_shop/src/lib.rs:3: the root `Basket` derives `{derive}`, \
                 which makes one past its constructor; write a constructor"
            )
        };
        assert_eq!(lines(text, &[]), [said("Default"), said("Deserialize")]);
    }

    #[test]
    fn a_default_that_is_written_out_and_a_derive_without_the_mark_pass() {
        let text = "#[ddd::aggregate] struct Basket {}
                    impl Default for Basket { fn default() -> Self { Basket {} } }
                    #[derive(Default)] struct Total {}";

        assert_eq!(lines(text, &[]), [""; 0]);
    }
}
