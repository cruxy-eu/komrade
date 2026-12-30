//! The check that a core has one owner and one way in, as `sans-io.md` says under "A core is a state machine".
//!
//! A core is a type of a domain crate with a `pub fn handle(&mut self, …)`, and so is each of [`OTHER_WAYS_IN`].
//!
//! - One way in: no other `pub` method of a core takes `&mut self`.
//!   A method that takes `self` passes: it sets a core up, before anything is asked of it.
//! - One owner: the `_server` of its feature. No other crate that ships names a core, so none makes or holds one.
//!
//! [`OTHER_WAYS_IN`] and [`OTHER_OWNERS`] hold what is older than this check. No name joins them, and one that needs it
//! no more fails, so that it is taken off.
//!
//! What the check does not catch:
//!
//! - A new core without a `handle`: nothing tells it from a value that changes itself.
//! - A core that changes through a field that is `pub`, a trait, a cell, or a function that takes it as `&mut`.
//! - A core under another name: a type alias, a `pub use` of a crate that is let off, or a field of a type that is not
//!   named with it.
//! - A server that holds two of one core.
//! - What a macro writes. Test code passes, and so does a test-support crate.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use syn::visit::{self, Visit};
use syn::{
    FnArg, ImplItem, ImplItemFn, Item, ItemUse, Path, ReceiverKind, Type, UseTree, Visibility,
};

use crate::error_types::last_name;
use crate::source::{self, SourceError, SourceFile};
use crate::workspace::{Member, Workspace};

/// The one way into a core.
const WAY_IN: &str = "handle";

/// The cores that change through other methods than [`WAY_IN`].
const OTHER_WAYS_IN: [&str; 2] = [
    // The list that review shows, which hears the events of review.
    "InboxProjection",
    // The pane layouts of the workspaces.
    "Layouts",
];

/// The crates that name a core and are not its server, each with that core.
///
/// Both leave once `komrade_sessions_server` owns the core of the sessions.
const OTHER_OWNERS: [(&str, &str); 2] = [
    // It is handed the core that `komrade_machine` made, and reads it.
    ("komrade_daemon", "Sessions"),
    // It makes one for each call.
    ("komrade_machine", "Sessions"),
];

/// Every other way into a core, everybody else who names one, and what is let off and needs it no more.
pub fn violations(workspace: &Workspace) -> Result<Vec<OwnerViolation>, SourceError> {
    let mut crates = Vec::new();
    let ships = |it: &&Member| !it.test_support && !it.is_tooling();
    for member in workspace.members.iter().filter(ships) {
        crates.push((member, source::of(&workspace.root, member)?));
    }
    Ok(in_crates(&crates, &OTHER_WAYS_IN, &OTHER_OWNERS))
}

fn in_crates(
    crates: &[(&Member, Vec<SourceFile>)],
    other_ways: &[&str],
    other_owners: &[(&str, &str)],
) -> Vec<OwnerViolation> {
    let mut violations = Vec::new();
    // The cores of each domain crate, with the server that owns them.
    let mut cores = BTreeMap::new();
    let mut need_other_ways = BTreeSet::new();
    for (member, files) in crates {
        let Some(domain) = &member.domain else {
            continue;
        };
        let ways = ways_in(files);
        let is_core = |core: &str| {
            let has_handle = ways.iter().any(|it| it.core == core && it.name == WAY_IN);
            has_handle || other_ways.contains(&core)
        };
        let others = ways.iter().filter(|it| it.name != WAY_IN);
        for way in others.filter(|it| is_core(&it.core)) {
            need_other_ways.insert(way.core.clone());
            if !other_ways.contains(&way.core.as_str()) {
                violations.push(OwnerViolation::OtherWayIn(way.clone()));
            }
        }
        let of_crate: BTreeSet<String> = ways.iter().map(|it| it.core.clone()).collect();
        let of_crate: BTreeSet<_> = of_crate.into_iter().filter(|it| is_core(it)).collect();
        let owner = format!("komrade_{domain}_server");
        cores.insert(member.name.as_str(), (owner, of_crate));
    }
    let mut need_other_owners = BTreeSet::new();
    for (member, files) in crates {
        for (of, (owner, of_crate)) in &cores {
            let is_its = member.name == *of || member.name == *owner;
            if is_its || !member.dependencies.contains(*of) {
                continue;
            }
            for (at, core) in files.iter().flat_map(|file| named(file, of, of_crate)) {
                let name = member.name.clone();
                if !other_owners.contains(&(name.as_str(), core.as_str())) {
                    let owner = owner.clone();
                    violations.push(OwnerViolation::NamedByAnother { at, core, owner });
                } else {
                    need_other_owners.insert((name, core));
                }
            }
        }
    }
    let gone = other_ways
        .iter()
        .filter(|it| !need_other_ways.contains(**it));
    violations.extend(gone.map(|core| OwnerViolation::OneWayInNow {
        core: (*core).to_owned(),
    }));
    for (name, core) in other_owners {
        let (name, core) = ((*name).to_owned(), (*core).to_owned());
        if !need_other_owners.contains(&(name.clone(), core.clone())) {
            violations.push(OwnerViolation::NoLongerNamed { name, core });
        }
    }
    violations
}

/// A `pub` method that changes what it is called on.
#[derive(Debug, Clone, PartialEq)]
pub struct WayIn {
    at: String,
    core: String,
    name: String,
}

fn ways_in(files: &[SourceFile]) -> Vec<WayIn> {
    let mut ways = Vec::new();
    for file in files {
        for item in file.items() {
            let Item::Impl(block) = item else { continue };
            let (None, Some(core)) = (&block.trait_, last_name(&block.self_ty)) else {
                continue;
            };
            for item in &block.items {
                if let ImplItem::Fn(method) = item
                    && !source::is_test(&method.attrs)
                    && matches!(method.vis, Visibility::Public(_))
                    && let Some(FnArg::Receiver(receiver)) = method.sig.inputs.first()
                    && changes(&receiver.kind)
                {
                    ways.push(WayIn {
                        at: at(file, method.sig.ident.span()),
                        core: core.clone(),
                        name: method.sig.ident.to_string(),
                    });
                }
            }
        }
    }
    ways
}

/// `&mut self`, also as `self: &mut Self`.
fn changes(receiver: &ReceiverKind) -> bool {
    match receiver {
        ReceiverKind::Reference(_, _, mutability) => mutability.is_some(),
        ReceiverKind::Typed(_, ty) => {
            matches!(&**ty, Type::Reference(it) if it.mutability.is_some())
        }
        _ => false,
    }
}

fn at(file: &SourceFile, span: proc_macro2::Span) -> String {
    format!("{}:{}", file.path.display(), span.start().line)
}

/// Where the code of a file that ships names one of the `cores` of the crate `of`, each with that core.
fn named(file: &SourceFile, of: &str, cores: &BTreeSet<String>) -> Vec<(String, String)> {
    if file.is_test() {
        return Vec::new();
    }
    let mut names = Names {
        file,
        cores,
        of: BTreeSet::from([of.to_owned()]),
        found: Vec::new(),
    };
    // A `use` that gives the crate another name may stand below the code that goes by it.
    for item in file.items() {
        if let Item::Use(item) = item {
            names.renames(&item.tree);
        }
    }
    names.visit_file(&file.syntax);
    names.found
}

struct Names<'a> {
    file: &'a SourceFile,
    cores: &'a BTreeSet<String>,
    /// The names of the crate that holds the cores: its own, and those that a `use` gives it.
    of: BTreeSet<String>,
    found: Vec<(String, String)>,
}

impl Names<'_> {
    /// `use komrade_session as core` and `use komrade_session::{self as core}`.
    fn renames(&mut self, tree: &UseTree) {
        let renamed = match tree {
            UseTree::Rename(it) if self.of.contains(&it.ident.to_string()) => vec![it],
            UseTree::Path(path) if self.of.contains(&path.ident.to_string()) => {
                let trees: Vec<_> = match &*path.tree {
                    UseTree::Group(group) => group.items.iter().collect(),
                    tree => vec![tree],
                };
                let renames = trees.into_iter().filter_map(|tree| match tree {
                    UseTree::Rename(it) if it.ident == "self" => Some(it),
                    _ => None,
                });
                renames.collect()
            }
            _ => Vec::new(),
        };
        let names = renamed.iter().map(|it| it.rename.to_string());
        self.of.extend(names);
    }

    fn note(&mut self, name: &syn::Ident) {
        let core = name.to_string();
        if self.cores.contains(&core) {
            self.found.push((at(self.file, name.span()), core));
        }
    }

    /// Reads a `use`, of which `is_of` says whether the path so far is in the crate that holds the cores.
    fn brings_in(&mut self, tree: &UseTree, is_of: bool) {
        match tree {
            UseTree::Path(path) => {
                let is_of = is_of || self.of.contains(&path.ident.to_string());
                self.brings_in(&path.tree, is_of);
            }
            UseTree::Group(group) => {
                for tree in &group.items {
                    self.brings_in(tree, is_of);
                }
            }
            UseTree::Name(it) if is_of => self.note(&it.ident),
            UseTree::Rename(it) if is_of => self.note(&it.ident),
            // It brings in every core, and no later line would say so.
            UseTree::Glob(it) if is_of => {
                let at = at(self.file, it.star_token.spans[0]);
                let all = self.cores.iter().map(|core| (at.clone(), core.clone()));
                self.found.extend(all);
            }
            UseTree::Name(_) | UseTree::Rename(_) | UseTree::Glob(_) => {}
        }
    }
}

impl<'ast> Visit<'ast> for Names<'_> {
    fn visit_item(&mut self, item: &'ast Item) {
        if !source::is_test(source::attributes(item)) {
            visit::visit_item(self, item);
        }
    }

    fn visit_impl_item_fn(&mut self, method: &'ast ImplItemFn) {
        if !source::is_test(&method.attrs) {
            visit::visit_impl_item_fn(self, method);
        }
    }

    fn visit_item_use(&mut self, item: &'ast ItemUse) {
        self.brings_in(&item.tree, false);
    }

    fn visit_path(&mut self, path: &'ast Path) {
        let mut segments = path.segments.iter();
        if segments
            .next()
            .is_some_and(|first| self.of.contains(&first.ident.to_string()))
        {
            segments.for_each(|segment| self.note(&segment.ident));
        }
        visit::visit_path(self, path);
    }
}

/// A core with another way in or another owner, or a name that is let off and needs it no more.
#[derive(Debug, PartialEq)]
pub enum OwnerViolation {
    OtherWayIn(WayIn),
    NamedByAnother {
        at: String,
        core: String,
        owner: String,
    },
    OneWayInNow {
        core: String,
    },
    NoLongerNamed {
        name: String,
        core: String,
    },
}

impl fmt::Display for OwnerViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OwnerViolation::OtherWayIn(WayIn { at, core, name }) => write!(
                f,
                "{at}: `{name}` changes the core `{core}` beside `{WAY_IN}`; make it an input, or no longer `pub`"
            ),
            OwnerViolation::NamedByAnother { at, core, owner } => write!(
                f,
                "{at}: names the core `{core}`, which `{owner}` owns alone; ask that server for what you need"
            ),
            OwnerViolation::OneWayInNow { core } => write!(
                f,
                "the core `{core}` is let off, and nothing changes it beside `{WAY_IN}`; take it off the list in \
                 `xtask/src/core_owner.rs`"
            ),
            OwnerViolation::NoLongerNamed { name, core } => write!(
                f,
                "`{name}` is let off, and does not name the core `{core}`; take it off the list in \
                 `xtask/src/core_owner.rs`"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CORE: &str = "pub struct Shop; impl Shop {
        pub fn new() -> Self { Shop }
        pub fn with_tills(mut self) -> Self { self }
        pub fn handle(&mut self, input: Input) -> Vec<Output> { self.sell() }
        pub fn total(&self) -> Total { Total }
        fn sell(&mut self) -> Vec<Output> { Vec::new() }
        #[cfg(test)] pub fn emptied(&mut self) {}
    } impl Total { pub fn add(&mut self, other: Total) {} }";

    /// What the check says of the core `core` and of the crate `name` beside it, whose source is `text`.
    fn said(
        core: &str,
        (name, text): (&str, &str),
        ways: &[&str],
        owners: &[(&str, &str)],
    ) -> Vec<String> {
        let mut shop = Member::alone("komrade_shop");
        shop.domain = Some("shop".to_owned());
        let mut other = Member::alone(name);
        other.dependencies.insert("komrade_shop".to_owned());
        let crates = [
            (
                &shop,
                vec![SourceFile::of_crate("komrade_shop", "lib.rs", core)],
            ),
            (&other, vec![SourceFile::of_crate(name, "lib.rs", text)]),
        ];
        let violations = in_crates(&crates, ways, owners);
        violations.iter().map(ToString::to_string).collect()
    }

    const NOBODY: (&str, &str) = ("komrade_till", "");

    #[test]
    fn a_core_that_its_server_alone_makes_and_that_handle_alone_changes_passes() {
        let server = "use komrade_shop::Shop; fn start() { Shop::new().handle(Input) }";

        assert_eq!(
            said(CORE, ("komrade_shop_server", server), &[], &[]),
            [""; 0]
        );
    }

    #[test]
    fn another_public_method_that_changes_a_core_fails() {
        for receiver in ["&mut self", "self: &mut Self"] {
            let core = format!("{CORE}\nimpl Shop {{ pub fn close({receiver}) {{}} }}");

            assert_eq!(
                said(&core, NOBODY, &[], &[]),
                [
                    "crates/komrade_shop/src/lib.rs:9: `close` changes the core `Shop` beside `handle`; \
                  make it an input, or no longer `pub`"
                ]
            );
            assert_eq!(said(&core, NOBODY, &["Shop"], &[]), [""; 0]);
        }
    }

    #[test]
    fn another_crate_that_names_a_core_fails_however_it_does() {
        for text in [
            "use komrade_shop::{Input, Shop};",
            "use komrade_shop::Shop as Store;",
            "use komrade_shop::*;",
            "fn sold(shop: &komrade_shop::Shop) {}",
            "fn sell() { komrade_shop::Shop::new(); }",
            "fn sell() { core::Shop::new(); } use komrade_shop as core;",
            "use komrade_shop::{self as core, Input}; struct Till(Option<core::Shop>);",
        ] {
            assert_eq!(
                said(CORE, ("komrade_till", text), &[], &[]),
                [
                    "crates/komrade_till/src/lib.rs:1: names the core `Shop`, which `komrade_shop_server` owns alone; \
                  ask that server for what you need"
                ],
                "{text}"
            );
            let let_off = [("komrade_till", "Shop")];
            assert_eq!(said(CORE, ("komrade_till", text), &[], &let_off), [""; 0]);
        }
    }

    #[test]
    fn another_type_of_that_name_and_test_code_pass() {
        let text = "use komrade_shop::Input; use komrade_shop_api::Shop; fn sell(shop: Shop) {}
                    #[cfg(test)] mod tests { use komrade_shop::Shop; }";

        assert_eq!(said(CORE, ("komrade_till", text), &[], &[]), [""; 0]);
    }

    #[test]
    fn a_core_without_handle_that_is_let_off_has_one_owner_too() {
        let core = "impl Shop { pub fn sell(&mut self) {} }";
        let till = ("komrade_till", "use komrade_shop::Shop;");

        assert_eq!(said(core, till, &["Shop"], &[]).len(), 1);
    }

    #[test]
    fn what_is_let_off_and_needs_it_no_more_fails() {
        assert_eq!(
            said(CORE, NOBODY, &["Shop"], &[("komrade_till", "Shop")]),
            [
                "the core `Shop` is let off, and nothing changes it beside `handle`; take it off the list in \
                 `xtask/src/core_owner.rs`",
                "`komrade_till` is let off, and does not name the core `Shop`; take it off the list in \
                 `xtask/src/core_owner.rs`",
            ]
        );
    }
}
