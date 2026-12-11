//! The Rust source of a crate, as the checks read it.
//!
//! A check reads every `.rs` file under the `src/` directory of a crate.
//! It does not follow `mod` declarations, so it reads no file that a `#[path]` attribute moves out of `src/`,
//! and it reads neither `build.rs` nor `tests/`, `benches/` and `examples/`.
//!
//! The checks read what is written, and not what a macro expands to:
//! a type or a function that a macro writes stays unseen.
//! Code under `#[cfg(test)]` or `#[test]` is test code, and the checks pass over it.
//! Code that a cargo feature adds is told by its `#[cfg(feature = "…")]`: see [`needs_a_feature`].

use std::io;
use std::path::{Path, PathBuf};

use syn::punctuated::Punctuated;
use syn::{Attribute, Expr, ExprLit, Item, Lit, Meta, Token};

use crate::workspace::Member;

/// The directory of a crate that holds its source.
const SRC: &str = "src";

/// One source file, parsed.
pub struct SourceFile {
    /// Its path, relative to the workspace root: `crates/komrade_review/src/part.rs`.
    pub path: PathBuf,
    /// The module it holds, as a path from the crate root: `logic`, `cluster` for `src/logic/cluster.rs`.
    /// The crate root itself is the empty path.
    pub module: Vec<String>,
    pub syntax: syn::File,
}

impl SourceFile {
    /// Parses the text of the file at `in_src`, a path relative to the `src/` directory of the crate in `crate_dir`.
    pub fn parse(crate_dir: &Path, in_src: &Path, text: &str) -> Result<Self, SourceError> {
        let path = crate_dir.join(SRC).join(in_src);
        match syn::parse_file(text) {
            Ok(syntax) => Ok(SourceFile {
                module: module_of(in_src),
                path,
                syntax,
            }),
            Err(error) => Err(SourceError::NotRust {
                path,
                line: error.span().start().line,
                reason: error.to_string(),
            }),
        }
    }

    /// Whether the whole file is test code: it starts with `#![cfg(test)]`.
    pub fn is_test(&self) -> bool {
        is_test(&self.syntax.attrs)
    }

    /// Every item outside test code, with the items of the modules that the file writes out in braces.
    /// An item inside a function body is not among them.
    pub fn items(&self) -> Vec<&Item> {
        let mut items = Vec::new();
        if !self.is_test() {
            collect(&self.syntax.items, &mut items);
        }
        items
    }
}

fn collect<'a>(from: &'a [Item], into: &mut Vec<&'a Item>) {
    for item in from {
        if is_test(attributes(item)) {
            continue;
        }
        into.push(item);
        if let Item::Mod(module) = item
            && let Some((_, inner)) = &module.content
        {
            collect(inner, into);
        }
    }
}

/// The module that a file holds: `src/logic/cluster.rs` and `src/logic/cluster/mod.rs` both hold `logic::cluster`.
fn module_of(in_src: &Path) -> Vec<String> {
    let mut module: Vec<String> = in_src
        .with_extension("")
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect();
    let is_root = module.len() == 1 && matches!(module[0].as_str(), "lib" | "main");
    if is_root || module.last().is_some_and(|last| last == "mod") {
        module.pop();
    }
    module
}

/// Every source file of a crate, in the order of their paths.
pub fn of(root: &Path, member: &Member) -> Result<Vec<SourceFile>, SourceError> {
    texts_below(root, &member.dir.join(SRC))?
        .iter()
        .map(|(path, text)| {
            let in_src = path.strip_prefix(member.dir.join(SRC)).unwrap_or(path);
            SourceFile::parse(&member.dir, in_src, text)
        })
        .collect()
}

/// Every `.rs` file of a crate with its text, in the order of their paths:
/// its source, and its `build.rs`, `tests/`, `benches/` and `examples/` too.
/// Each path is relative to the workspace root.
pub fn texts_of(root: &Path, member: &Member) -> Result<Vec<(PathBuf, String)>, SourceError> {
    texts_below(root, &member.dir)
}

/// Every `.rs` file below a directory with its text, in the order of their paths.
/// The directory and the paths are relative to the workspace root. A directory that does not exist holds no file.
fn texts_below(root: &Path, dir: &Path) -> Result<Vec<(PathBuf, String)>, SourceError> {
    let unreadable = |path: PathBuf| {
        move |error: io::Error| SourceError::Unreadable {
            path,
            reason: error.to_string(),
        }
    };
    let mut found = Vec::new();
    if root.join(dir).is_dir() {
        find(root, dir, &mut found).map_err(unreadable(dir.to_path_buf()))?;
    }
    found.sort();
    found
        .into_iter()
        .map(|path| {
            let text =
                std::fs::read_to_string(root.join(&path)).map_err(unreadable(path.clone()))?;
            Ok((path, text))
        })
        .collect()
}

/// Adds the `.rs` files below `root/at` to `found`, each as a path relative to `root`.
fn find(root: &Path, at: &Path, found: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in std::fs::read_dir(root.join(at))? {
        let entry = entry?;
        let below = at.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            find(root, &below, found)?;
        } else if below.extension().is_some_and(|extension| extension == "rs") {
            found.push(below);
        }
    }
    Ok(())
}

/// Whether attributes mark test code: `#[cfg(test)]` or `#[test]`.
pub fn is_test(attributes: &[Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        let path = attribute.path();
        path.is_ident("test")
            || path.is_ident("cfg")
                && attribute
                    .parse_args::<syn::Ident>()
                    .is_ok_and(|condition| condition == "test")
    })
}

/// Whether attributes say that code is built only with one of `features`: `#[cfg(feature = "ui")]`, also as one
/// condition among the ones that `all(…)` asks for. Code under `any(…)` or `not(…)` is built without the feature too.
pub fn needs_a_feature(attributes: &[Attribute], features: &[String]) -> bool {
    attributes.iter().any(|attribute| {
        attribute.path().is_ident("cfg")
            && attribute
                .parse_args::<Meta>()
                .is_ok_and(|condition| asks_for_a_feature(&condition, features))
    })
}

fn asks_for_a_feature(condition: &Meta, features: &[String]) -> bool {
    match condition {
        Meta::NameValue(pair) if pair.path.is_ident("feature") => match &pair.value {
            Expr::Lit(ExprLit {
                lit: Lit::Str(feature),
                ..
            }) => features.contains(&feature.value()),
            _ => false,
        },
        Meta::List(list) if list.path.is_ident("all") => list
            .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            .is_ok_and(|conditions| {
                conditions
                    .iter()
                    .any(|condition| asks_for_a_feature(condition, features))
            }),
        _ => false,
    }
}

/// The modules that a crate builds only with one of `features`: each `mod` at the top of a file whose attributes
/// say so, as a path from the crate root. The files of such a module, and of the modules below it, are its code.
pub fn modules_behind(files: &[SourceFile], features: &[String]) -> Vec<Vec<String>> {
    let mut modules = Vec::new();
    for file in files {
        for item in &file.syntax.items {
            if let Item::Mod(module) = item
                && needs_a_feature(&module.attrs, features)
            {
                let mut path = file.module.clone();
                path.push(module.ident.to_string());
                modules.push(path);
            }
        }
    }
    modules
}

/// The attributes of an item.
pub fn attributes(item: &Item) -> &[Attribute] {
    match item {
        Item::Const(item) => &item.attrs,
        Item::Enum(item) => &item.attrs,
        Item::ExternCrate(item) => &item.attrs,
        Item::Fn(item) => &item.attrs,
        Item::ForeignMod(item) => &item.attrs,
        Item::Impl(item) => &item.attrs,
        Item::Macro(item) => &item.attrs,
        Item::Mod(item) => &item.attrs,
        Item::Static(item) => &item.attrs,
        Item::Struct(item) => &item.attrs,
        Item::Trait(item) => &item.attrs,
        Item::TraitAlias(item) => &item.attrs,
        Item::Type(item) => &item.attrs,
        Item::Union(item) => &item.attrs,
        Item::Use(item) => &item.attrs,
        // What syn does not know as an item has no attributes that it can tell.
        _ => &[],
    }
}

/// Why the source of a crate could not be read.
#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    #[error("{} cannot be read: {reason}", .path.display())]
    Unreadable { path: PathBuf, reason: String },
    /// The file does not parse as Rust. `line` is where the parser stopped.
    #[error("{}:{line}: the checks cannot read this as Rust: {reason}", .path.display())]
    NotRust {
        path: PathBuf,
        line: usize,
        reason: String,
    },
}

#[cfg(test)]
impl SourceFile {
    /// The file `src/<in_src>` of the crate in `crates/<krate>`, for the tests of the checks.
    pub fn of_crate(krate: &str, in_src: &str, text: &str) -> SourceFile {
        SourceFile::parse(&Path::new("crates").join(krate), Path::new(in_src), text).unwrap()
    }

    /// The file `src/error.rs` of the crate in `crates/<krate>`, where the tests of the error checks write.
    pub fn of_crate_error(krate: &str, text: &str) -> SourceFile {
        SourceFile::of_crate(krate, "error.rs", text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_has_a_path_from_the_workspace_root() {
        assert_eq!(
            SourceFile::of_crate("komrade_review", "logic/cluster.rs", "").path,
            PathBuf::from("crates/komrade_review/src/logic/cluster.rs")
        );
    }

    #[test]
    fn a_file_holds_the_module_that_its_path_spells() {
        assert_eq!(
            SourceFile::of_crate("komrade_review", "lib.rs", "").module,
            [""; 0]
        );
        assert_eq!(
            SourceFile::of_crate("komrade_review", "main.rs", "").module,
            [""; 0]
        );
        assert_eq!(
            SourceFile::of_crate("komrade_review", "logic.rs", "").module,
            ["logic"]
        );
        assert_eq!(
            SourceFile::of_crate("komrade_review", "logic/mod.rs", "").module,
            ["logic"]
        );
        assert_eq!(
            SourceFile::of_crate("komrade_review", "logic/cluster.rs", "").module,
            ["logic", "cluster"]
        );
        assert_eq!(
            SourceFile::of_crate("komrade_review", "logic/lib.rs", "").module,
            ["logic", "lib"]
        );
    }

    #[test]
    fn the_items_of_a_file_leave_test_code_out() {
        let file = SourceFile::of_crate(
            "komrade_review",
            "lib.rs",
            "struct Kept;
             mod inner { struct Nested; }
             #[cfg(test)] mod tests { struct Skipped; }
             #[test] fn skipped() {}",
        );

        let names: Vec<String> = file
            .items()
            .into_iter()
            .filter_map(|item| match item {
                Item::Struct(item) => Some(item.ident.to_string()),
                Item::Mod(item) => Some(item.ident.to_string()),
                Item::Fn(item) => Some(item.sig.ident.to_string()),
                _ => None,
            })
            .collect();
        assert_eq!(names, ["Kept", "inner", "Nested"]);
    }

    #[test]
    fn a_file_that_is_test_code_as_a_whole_has_no_items() {
        assert!(
            SourceFile::of_crate(
                "komrade_review",
                "fixtures.rs",
                "#![cfg(test)]\nstruct Skipped;"
            )
            .items()
            .is_empty()
        );
    }

    #[test]
    fn code_is_behind_a_feature_when_its_cfg_asks_for_it_alone_or_among_all() {
        let ui = ["ui".to_owned()];
        let behind = |text: &str| {
            let file = SourceFile::of_crate("komrade_review", "lib.rs", text);
            needs_a_feature(attributes(&file.syntax.items[0]), &ui)
        };

        assert!(behind("#[cfg(feature = \"ui\")] mod ui;"));
        assert!(behind(
            "#[cfg(all(feature = \"ui\", target_os = \"macos\"))] mod ui;"
        ));
        assert!(!behind("#[cfg(feature = \"serde\")] mod wire;"));
        assert!(!behind(
            "#[cfg(any(feature = \"ui\", test))] mod sometimes;"
        ));
        assert!(!behind("#[cfg(not(feature = \"ui\"))] mod plain;"));
        assert!(!behind("mod state;"));
    }

    #[test]
    fn a_module_behind_a_feature_is_named_from_the_crate_root() {
        let ui = ["ui".to_owned()];
        let files = [
            SourceFile::of_crate(
                "komrade_review",
                "lib.rs",
                "mod state; #[cfg(feature = \"ui\")] pub mod ui;",
            ),
            SourceFile::of_crate(
                "komrade_review",
                "state.rs",
                "#[cfg(feature = \"ui\")] mod drawn { }",
            ),
        ];

        assert_eq!(
            modules_behind(&files, &ui),
            [
                vec!["ui".to_owned()],
                vec!["state".to_owned(), "drawn".to_owned()]
            ]
        );
    }

    #[test]
    fn text_that_is_not_rust_fails_with_its_line() {
        let error = SourceFile::parse(
            Path::new("crates/komrade_review"),
            Path::new("lib.rs"),
            "struct A;\nstruct;",
        )
        .err()
        .unwrap();

        assert_eq!(
            error.to_string(),
            "crates/komrade_review/src/lib.rs:2: the checks cannot read this as Rust: expected identifier"
        );
    }
}
