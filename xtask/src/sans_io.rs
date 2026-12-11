//! The check that sans-IO code stays sans-IO, as `crates.md` says under "Sans-IO code".
//!
//! A crate whose row in `crates.md` does not say "This crate does IO" is sans-IO as a whole.
//! Of the crates that exist today, [`SANS_IO_EXISTING`] are sans-IO as a whole, and every other one does IO.
//! A crate that does IO declares the modules it keeps sans-IO in its manifest:
//!
//! ```toml
//! [package.metadata.komrade]
//! sans_io_modules = ["schedule"]
//! ```
//!
//! `schedule` is then `src/schedule.rs` or `src/schedule/mod.rs`, with every file below `src/schedule/`.
//!
//! A sans-IO crate may hold code that does IO behind a cargo feature, such as the view of its state.
//! It declares that feature, and is sans-IO with the feature off, which is how the check reads it:
//!
//! ```toml
//! [package.metadata.komrade]
//! io_features = ["ui"]
//! ```
//!
//! What only such a feature builds is not the sans-IO crate: a dependency that is optional and that no other
//! feature turns on, and code under `#[cfg(feature = "ui")]`, with the files of a module that is declared under it.
//! Such a feature is never on by default.
//!
//! The check reads the dependencies of a sans-IO crate, and the source of all sans-IO code.
//!
//! - A sans-IO crate depends on no crate that does IO, and on no package that is async or does IO.
//!   [`IO_PACKAGES`] lists the packages the check knows.
//!   A crate that the tables plan, and the workspace does not hold yet, is held to the crates its row lists.
//! - Sans-IO code has no `async fn` with a body, no `async` block or closure, and no `.await`.
//!   A trait may declare an async method: an `async fn` without a body is a signature, and it runs nothing.
//!   A method of a trait whose whole body is one `async` block is an `async fn` with a body, written out
//!   so that its signature can say that its future is `Send`. The check reads it as one.
//! - Sans-IO code names nothing that does IO: no path into a package of [`IO_PACKAGES`], no `Future`,
//!   and none of the paths and names of the standard library in [`STANDARD_LIBRARY`], [`NAMES`] and [`PATHS`],
//!   which stand for sockets, files, the system clock, the process, threads, the environment and global randomness.
//!   One place may name `Future`: the return type of a method of a trait, where the trait declares the method
//!   and where a type implements it. That is how a trait declares an async method whose future is `Send`,
//!   and how an implementation hands on the future of the code it calls.
//! - A sans-IO module names nothing of its own crate outside the sans-IO modules.
//!   A path that starts with `crate`, `self` or `super` ends inside one of them.
//!
//! What the check does not catch:
//!
//! - A method call. `path.exists()` and `instant.elapsed()` do IO, and no path names them.
//! - What a name stands for. The check reads names and does not resolve them:
//!   a renamed import hides a name, and a function of a package outside [`IO_PACKAGES`] passes whatever it does.
//! - A sans-IO module that names another crate that does IO.
//!   The check cannot tell that crate's plain types from the rest.
//! - Code that a macro writes, test code, and the dev-dependencies. See [`source`].
//! - Randomness in the order of a `HashMap`.

use std::fmt;
use std::path::PathBuf;

use proc_macro2::{TokenStream, TokenTree};
use syn::visit::{self, Visit};
use syn::{
    Block, Expr, ExprAsync, ExprAwait, ExprClosure, ImplItemFn, Item, ItemFn, ItemImpl, ItemMod,
    ItemUse, Macro, Signature, Stmt, TraitItemFn, UseTree, Visibility,
};

use std::collections::BTreeSet;

use crate::crate_layout::{self, CrateLayout, DOES_IO};
use crate::crate_names;
use crate::source::{self, SourceError, SourceFile};
use crate::workspace::{Member, Workspace};

/// The crates that exist today and are sans-IO as a whole: sans-IO crates depend on them, and the check reads them.
/// Every other crate of [`crate_names::EXISTING`] does IO.
pub const SANS_IO_EXISTING: [&str; 2] = ["kibernetika_apimachinery", "komrade_kernel"];

/// The packages that are async or do IO, each with its family:
/// `tokio` stands for `tokio-util` and `tokio-stream` too, and `async` for `async-std` and `async-trait`.
const IO_PACKAGES: [&str; 31] = [
    "async",
    "axum",
    "backon",
    "crossterm",
    "dioxus",
    "dirs",
    "futures",
    "gethostname",
    "getrandom",
    "gix",
    "gpui",
    "hyper",
    "iroh",
    "mio",
    "nanoid",
    "notify",
    "objc2",
    "reqwest",
    "rust_embed",
    "smol",
    "socket2",
    "tempfile",
    "tokio",
    "tonic",
    "tower",
    "tracing_subscriber",
    "tungstenite",
    "turso",
    "ureq",
    "web_sys",
    "which",
];

/// The crates that hold the standard library.
const STANDARD_LIBRARY_CRATES: [&str; 3] = ["std", "core", "alloc"];

/// The paths of the standard library that do IO, without the crate they start with.
/// `std::io` is not among them: its traits read and write whatever the caller hands over.
/// `std::net` is not either: an address is a plain value, and [`NAMES`] holds the sockets.
const STANDARD_LIBRARY: [(&[&str], Reach); 13] = [
    (&["env"], Reach::Environment),
    (&["fs"], Reach::FileSystem),
    (&["future"], Reach::Async),
    (&["io", "stderr"], Reach::Process),
    (&["io", "stdin"], Reach::Process),
    (&["io", "stdout"], Reach::Process),
    (&["os"], Reach::Process),
    (&["process"], Reach::Process),
    (&["task"], Reach::Async),
    (&["thread"], Reach::Thread),
    (&["time", "Instant"], Reach::SystemClock),
    (&["time", "SystemTime"], Reach::SystemClock),
    (&["time", "UNIX_EPOCH"], Reach::SystemClock),
];

/// The names that do IO wherever they appear in a path, whichever package they come from.
const NAMES: [(&str, Reach); 12] = [
    ("Future", Reach::Future),
    ("OsRng", Reach::Randomness),
    ("SystemTime", Reach::SystemClock),
    ("TcpListener", Reach::Socket),
    ("TcpStream", Reach::Socket),
    ("ThreadRng", Reach::Randomness),
    ("ToSocketAddrs", Reach::Socket),
    ("UdpSocket", Reach::Socket),
    ("UnixDatagram", Reach::Socket),
    ("UnixListener", Reach::Socket),
    ("UnixStream", Reach::Socket),
    ("thread_rng", Reach::Randomness),
];

/// The pairs of names that do IO wherever they follow each other in a path.
/// `Instant` alone is not among [`NAMES`]: review's `Instant` is a moment that the caller hands in.
const PATHS: [(&[&str], Reach); 6] = [
    (&["Instant", "now"], Reach::SystemClock),
    (&["Local", "now"], Reach::SystemClock),
    (&["OffsetDateTime", "now_utc"], Reach::SystemClock),
    (&["Utc", "now"], Reach::SystemClock),
    (&["rand", "random"], Reach::Randomness),
    (&["rand", "rng"], Reach::Randomness),
];

/// Whether a package is async or does IO, by its name in a manifest or in a path.
fn is_io_package(name: &str) -> bool {
    let name = name.replace('-', "_");
    IO_PACKAGES.iter().any(|family| {
        name.strip_prefix(family)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('_'))
    })
}

/// What a path reaches that sans-IO code stays away from, whichever crate the code is in.
fn reach_of(segments: &[&str]) -> Option<Reach> {
    if let [first, rest @ ..] = segments
        && !rest.is_empty()
    {
        if is_io_package(first) {
            return Some(Reach::Package);
        }
        if STANDARD_LIBRARY_CRATES.contains(first) {
            let known = STANDARD_LIBRARY
                .iter()
                .find(|(path, _)| rest.starts_with(path));
            if let Some(&(_, reach)) = known {
                return Some(reach);
            }
        }
    }
    let in_a_row = PATHS
        .iter()
        .find(|(path, _)| segments.windows(path.len()).any(|window| window == *path));
    if let Some(&(_, reach)) = in_a_row {
        return Some(reach);
    }
    NAMES
        .iter()
        .find(|(name, _)| segments.contains(name))
        .map(|&(_, reach)| reach)
}

/// Whether a crate does IO: its row says so, or it is a crate of today outside [`SANS_IO_EXISTING`].
/// `None` for a new crate without a row.
fn does_io(layout: &CrateLayout, name: &str) -> Option<bool> {
    if crate_names::is_existing(name) {
        return Some(!SANS_IO_EXISTING.contains(&name));
    }
    layout.does_io(name)
}

/// Everything in which the sans-IO code of the workspace is not sans-IO.
pub fn violations(
    layout: &CrateLayout,
    workspace: &Workspace,
) -> Result<Vec<SansIoViolation>, SourceError> {
    let mut violations = Vec::new();
    for member in workspace
        .members
        .iter()
        .filter(|member| !member.is_tooling())
    {
        // A new crate without a row fails the check of the dependencies, and this check waits for the row.
        let Some(does_io) = does_io(layout, &member.name) else {
            continue;
        };
        violations.extend(feature_violations(member, does_io));
        if !does_io {
            violations.extend(dependency_violations(member, layout));
        }
        if !does_io || !member.sans_io_modules.is_empty() {
            let files = source::of(&workspace.root, member)?;
            violations.extend(source_violations(member, does_io, &files));
        }
    }
    violations.extend(planned_violations(layout, workspace));
    Ok(violations)
}

/// The crates that the tables plan as sans-IO, and whose rows list a crate that does IO.
/// The workspace does not hold them yet, so their rows are all the check can read.
fn planned_violations(layout: &CrateLayout, workspace: &Workspace) -> Vec<SansIoViolation> {
    let mut violations = Vec::new();
    for (name, listed) in layout.rows() {
        let exists = workspace.members.iter().any(|member| member.name == name);
        if exists || layout.does_io(name) != Some(false) {
            continue;
        }
        let doing_io = listed.filter(|dependency| does_io(layout, dependency) == Some(true));
        violations.extend(
            doing_io.map(|dependency| SansIoViolation::DependsOnIoCrate {
                name: name.to_owned(),
                dependency: dependency.to_owned(),
            }),
        );
    }
    violations
}

/// What is wrong with the features that a crate declares as the ones that do IO.
/// `does_io` says whether the crate does IO as a whole, which leaves such a feature without a use.
fn feature_violations(member: &Member, does_io: bool) -> Vec<SansIoViolation> {
    let name = &member.name;
    if does_io {
        let declares = !member.io_features.is_empty();
        return declares
            .then(|| SansIoViolation::DeclaresFeatures { name: name.clone() })
            .into_iter()
            .collect();
    }
    let on_by_default = on_by_default(member);
    let mut violations = Vec::new();
    for feature in &member.io_features {
        if !member.features.contains_key(feature) {
            violations.push(SansIoViolation::NoSuchFeature {
                name: name.clone(),
                feature: feature.clone(),
            });
        } else if on_by_default.contains(feature.as_str()) {
            violations.push(SansIoViolation::IoFeatureByDefault {
                name: name.clone(),
                feature: feature.clone(),
            });
        }
    }
    violations
}

/// The feature of a crate that is on when nobody asks for one.
const DEFAULT: &str = "default";

/// The features of a crate that are on by default: what `default` turns on, and what those turn on in turn.
fn on_by_default(member: &Member) -> BTreeSet<&str> {
    let mut on = BTreeSet::new();
    let mut to_follow = vec![DEFAULT];
    while let Some(feature) = to_follow.pop() {
        let Some(turns_on) = member.features.get(feature) else {
            continue;
        };
        for entry in turns_on {
            if member.features.contains_key(entry) && on.insert(entry.as_str()) {
                to_follow.push(entry);
            }
        }
    }
    on
}

/// The dependencies of a crate that only its IO features build, by the names of their packages: each is optional,
/// and every feature that turns it on is one that the crate declares as doing IO.
fn behind_io_features(member: &Member) -> BTreeSet<&str> {
    member
        .optional_dependencies
        .iter()
        .filter(|(_, key)| {
            let mut turned_on_by = member
                .features
                .iter()
                .filter(|(_, turns_on)| {
                    turns_on.iter().any(|entry| turns_on_dependency(entry, key))
                })
                .map(|(feature, _)| feature)
                .peekable();
            turned_on_by.peek().is_some()
                && turned_on_by.all(|feature| member.io_features.contains(feature))
        })
        .map(|(package, _)| package.as_str())
        .collect()
}

/// Whether an entry of a feature turns on the dependency that the manifest calls `key`: `dep:gpui`, `gpui`, or
/// `gpui/metal`, which asks for a feature of it. `gpui?/metal` asks for that only where something else turns
/// `gpui` on.
fn turns_on_dependency(entry: &str, key: &str) -> bool {
    let entry = entry.strip_prefix("dep:").unwrap_or(entry);
    match entry.split_once('/') {
        Some((dependency, _)) => dependency == key,
        None => entry == key,
    }
}

/// The dependencies of a sans-IO crate that are async or do IO.
fn dependency_violations(member: &Member, layout: &CrateLayout) -> Vec<SansIoViolation> {
    let behind_io_features = behind_io_features(member);
    let crates = member
        .dependencies
        .iter()
        .filter(|dependency| !behind_io_features.contains(dependency.as_str()))
        .filter(|dependency| does_io(layout, dependency) == Some(true))
        .map(|dependency| SansIoViolation::DependsOnIoCrate {
            name: member.name.clone(),
            dependency: dependency.clone(),
        });
    let packages = member
        .outside_dependencies
        .iter()
        .filter(|package| !behind_io_features.contains(package.as_str()))
        .filter(|package| is_io_package(package))
        .map(|package| SansIoViolation::DependsOnIoPackage {
            name: member.name.clone(),
            package: package.clone(),
        });
    crates.chain(packages).collect()
}

/// What the sans-IO source of one crate does that sans-IO code does not.
/// `does_io` says whether the crate does IO, so that only the modules it declares are sans-IO.
fn source_violations(member: &Member, does_io: bool, files: &[SourceFile]) -> Vec<SansIoViolation> {
    let name = &member.name;
    if !does_io {
        let mut violations = Vec::new();
        if !member.sans_io_modules.is_empty() {
            violations.push(SansIoViolation::DeclaresModules { name: name.clone() });
        }
        let code = Code::Crate { name: name.clone() };
        let behind_io_features = source::modules_behind(files, &member.io_features);
        let sans_io_files = files.iter().filter(|file| {
            !behind_io_features
                .iter()
                .any(|module| file.module.starts_with(module))
        });
        for file in sans_io_files {
            let found = read(file, None, &member.io_features);
            violations.extend(
                found
                    .into_iter()
                    .map(|(line, found)| in_source(file, line, &code, found)),
            );
        }
        return violations;
    }

    let mut violations = Vec::new();
    let mut modules = Vec::new();
    for declared in &member.sans_io_modules {
        let module: Vec<String> = declared.split("::").map(str::to_owned).collect();
        if files.iter().any(|file| file.module == module) {
            modules.push(module);
        } else {
            violations.push(SansIoViolation::NoSuchModule {
                name: name.clone(),
                module: declared.clone(),
            });
        }
    }
    for file in files {
        let Some(module) = modules
            .iter()
            .find(|module| file.module.starts_with(module))
        else {
            continue;
        };
        let code = Code::Module {
            name: name.clone(),
            module: module.join("::"),
        };
        let found = read(file, Some(&modules), &[]);
        violations.extend(
            found
                .into_iter()
                .map(|(line, found)| in_source(file, line, &code, found)),
        );
    }
    violations
}

fn in_source(file: &SourceFile, line: usize, code: &Code, found: Found) -> SansIoViolation {
    SansIoViolation::InSource {
        path: file.path.clone(),
        line,
        code: code.clone(),
        found,
    }
}

/// What one file holds that sans-IO code does not, each with its line.
/// `sans_io_modules` are the sans-IO modules of a crate that does IO, or `None` for a crate that is sans-IO as a whole.
/// `io_features` are the features that such a crate declares as doing IO: the code that only they build is passed over.
fn read(
    file: &SourceFile,
    sans_io_modules: Option<&[Vec<String>]>,
    io_features: &[String],
) -> Vec<(usize, Found)> {
    if file.is_test() || source::needs_a_feature(&file.syntax.attrs, io_features) {
        return Vec::new();
    }
    let mut reader = Reader {
        sans_io_modules,
        io_features,
        module: file.module.clone(),
        implements_a_trait: false,
        reads_a_trait_method: false,
        returns_of_a_trait_method: false,
        found: Vec::new(),
    };
    reader.visit_file(&file.syntax);
    reader.found.sort_by_key(|(line, _)| *line);
    reader.found.dedup();
    reader.found
}

/// Walks one file, and notes what it finds.
struct Reader<'a> {
    sans_io_modules: Option<&'a [Vec<String>]>,
    io_features: &'a [String],
    /// The module that the walk is in.
    module: Vec<String>,
    /// Whether the walk is in an `impl` of a trait, whose methods are the ones that the trait declares.
    implements_a_trait: bool,
    /// Whether the signature that the walk reads next is that of a method of a trait.
    reads_a_trait_method: bool,
    /// Whether the walk is in the return type of a method of a trait, which may name `Future`.
    returns_of_a_trait_method: bool,
    found: Vec<(usize, Found)>,
}

impl Reader<'_> {
    /// Notes a path when it reaches what sans-IO code stays away from.
    fn names(&mut self, segments: &[String], line: usize) {
        let borrowed: Vec<&str> = segments.iter().map(String::as_str).collect();
        if let Some(reach) =
            reach_of(&borrowed).or_else(|| self.leaves_the_sans_io_modules(&borrowed))
        {
            if reach == Reach::Future && self.returns_of_a_trait_method {
                return;
            }
            let path = segments.join("::");
            self.found.push((line, Found::Names { path, reach }));
        }
    }

    /// Whether a path into the crate itself ends outside the sans-IO modules.
    fn leaves_the_sans_io_modules(&self, segments: &[&str]) -> Option<Reach> {
        let sans_io_modules = self.sans_io_modules?;
        // One name alone is `self` the value, or the `crate` of `pub(crate)`.
        let [first, rest @ ..] = segments else {
            return None;
        };
        if rest.is_empty() {
            return None;
        }
        let mut target: Vec<&str> = match *first {
            "crate" => Vec::new(),
            "self" | "super" => self.module.iter().map(String::as_str).collect(),
            _ => return None,
        };
        let mut rest = rest;
        if *first == "super" {
            target.pop()?;
            while let ["super", after @ ..] = rest {
                target.pop()?;
                rest = after;
            }
        }
        target.extend(rest);
        let inside = sans_io_modules.iter().any(|module| {
            target.len() >= module.len()
                && module
                    .iter()
                    .zip(&target)
                    .all(|(part, segment)| part == segment)
        });
        (!inside).then_some(Reach::RestOfTheCrate)
    }

    /// Reads the body of a method of a trait.
    ///
    /// A body that is one `async` block is the body of an `async fn`, written out so that the signature
    /// can say that the future is `Send`. It is an async function with a body, and no future made on the side.
    fn body_of_a_trait_method(&mut self, body: &Block) {
        if let [Stmt::Expr(Expr::Async(written_out), None)] = body.stmts.as_slice() {
            let line = written_out.async_token.span.start().line;
            self.found.push((line, Found::AsyncFunction));
            self.visit_block(&written_out.block);
        } else {
            self.visit_block(body);
        }
    }

    /// Reads the tokens of a macro call, which have no syntax tree.
    fn tokens(&mut self, tokens: TokenStream) {
        let trees: Vec<TokenTree> = tokens.into_iter().collect();
        let is_colon = |at: usize| matches!(trees.get(at), Some(TokenTree::Punct(punct)) if punct.as_char() == ':');
        let mut at = 0;
        while let Some(tree) = trees.get(at) {
            at += 1;
            match tree {
                TokenTree::Group(group) => self.tokens(group.stream()),
                TokenTree::Ident(ident) => {
                    let line = ident.span().start().line;
                    if ident == "async" {
                        self.found.push((line, Found::AsyncBlock));
                        continue;
                    }
                    let after_a_dot = at >= 2
                        && matches!(&trees[at - 2], TokenTree::Punct(punct) if punct.as_char() == '.');
                    if ident == "await" && after_a_dot {
                        self.found.push((line, Found::Await));
                        continue;
                    }
                    let mut segments = vec![ident.to_string()];
                    while is_colon(at)
                        && is_colon(at + 1)
                        && let Some(TokenTree::Ident(next)) = trees.get(at + 2)
                    {
                        segments.push(next.to_string());
                        at += 3;
                    }
                    self.names(&segments, line);
                }
                TokenTree::Punct(_) | TokenTree::Literal(_) => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for Reader<'_> {
    fn visit_item(&mut self, item: &'ast Item) {
        let attributes = source::attributes(item);
        if !source::is_test(attributes) && !source::needs_a_feature(attributes, self.io_features) {
            visit::visit_item(self, item);
        }
    }

    fn visit_item_mod(&mut self, module: &'ast ItemMod) {
        self.module.push(module.ident.to_string());
        visit::visit_item_mod(self, module);
        self.module.pop();
    }

    fn visit_item_fn(&mut self, function: &'ast ItemFn) {
        if let Some(asyncness) = &function.sig.asyncness {
            self.found
                .push((asyncness.span.start().line, Found::AsyncFunction));
        }
        visit::visit_item_fn(self, function);
    }

    fn visit_item_impl(&mut self, implementation: &'ast ItemImpl) {
        let around = std::mem::replace(
            &mut self.implements_a_trait,
            implementation.trait_.is_some(),
        );
        visit::visit_item_impl(self, implementation);
        self.implements_a_trait = around;
    }

    fn visit_impl_item_fn(&mut self, function: &'ast ImplItemFn) {
        if source::is_test(&function.attrs)
            || source::needs_a_feature(&function.attrs, self.io_features)
        {
            return;
        }
        if let Some(asyncness) = &function.sig.asyncness {
            self.found
                .push((asyncness.span.start().line, Found::AsyncFunction));
        }
        for attribute in &function.attrs {
            self.visit_attribute(attribute);
        }
        self.reads_a_trait_method = self.implements_a_trait;
        self.visit_signature(&function.sig);
        if self.implements_a_trait {
            self.body_of_a_trait_method(&function.block);
        } else {
            self.visit_block(&function.block);
        }
    }

    /// An `async fn` without a body declares a method and runs nothing, so only one with a body is found.
    fn visit_trait_item_fn(&mut self, function: &'ast TraitItemFn) {
        if let (Some(asyncness), Some(_)) = (&function.sig.asyncness, &function.default) {
            self.found
                .push((asyncness.span.start().line, Found::AsyncFunction));
        }
        for attribute in &function.attrs {
            self.visit_attribute(attribute);
        }
        self.reads_a_trait_method = true;
        self.visit_signature(&function.sig);
        if let Some(body) = &function.default {
            self.body_of_a_trait_method(body);
        }
    }

    /// Reads a signature, and lets the return type of a method of a trait name `Future`.
    fn visit_signature(&mut self, signature: &'ast Signature) {
        let of_a_trait_method = std::mem::take(&mut self.reads_a_trait_method);
        self.visit_generics(&signature.generics);
        for input in &signature.inputs {
            self.visit_fn_arg(input);
        }
        self.returns_of_a_trait_method = of_a_trait_method;
        self.visit_return_type(&signature.output);
        self.returns_of_a_trait_method = false;
    }

    fn visit_expr_async(&mut self, block: &'ast ExprAsync) {
        self.found
            .push((block.async_token.span.start().line, Found::AsyncBlock));
        visit::visit_expr_async(self, block);
    }

    fn visit_expr_closure(&mut self, closure: &'ast ExprClosure) {
        if let Some(asyncness) = &closure.asyncness {
            self.found
                .push((asyncness.span.start().line, Found::AsyncBlock));
        }
        visit::visit_expr_closure(self, closure);
    }

    fn visit_expr_await(&mut self, awaited: &'ast ExprAwait) {
        self.found
            .push((awaited.await_token.span.start().line, Found::Await));
        visit::visit_expr_await(self, awaited);
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        if let Some(first) = path.segments.first() {
            let segments: Vec<String> = path
                .segments
                .iter()
                .map(|segment| segment.ident.to_string())
                .collect();
            self.names(&segments, first.ident.span().start().line);
        }
        // The types between angle brackets are paths of their own.
        visit::visit_path(self, path);
    }

    fn visit_item_use(&mut self, item: &'ast ItemUse) {
        let mut used = Vec::new();
        flatten(&item.tree, &mut Vec::new(), &mut used);
        for (segments, line) in used {
            self.names(&segments, line);
        }
    }

    /// `pub(crate)` and `pub(in crate::logic)` say who sees an item, and reach nothing.
    fn visit_visibility(&mut self, _: &'ast Visibility) {}

    fn visit_macro(&mut self, call: &'ast Macro) {
        self.visit_path(&call.path);
        self.tokens(call.tokens.clone());
    }
}

/// Every path that a `use` item imports, with the line of its last name.
/// A glob import ends in `*`, and `self` in braces stands for the path before the braces.
fn flatten(tree: &UseTree, prefix: &mut Vec<String>, used: &mut Vec<(Vec<String>, usize)>) {
    let mut import = |last: Option<String>, line: usize| {
        let mut segments = prefix.clone();
        segments.extend(last);
        used.push((segments, line));
    };
    match tree {
        UseTree::Path(path) => {
            prefix.push(path.ident.to_string());
            flatten(&path.tree, prefix, used);
            prefix.pop();
        }
        UseTree::Name(name) => {
            let last = (name.ident != "self" || prefix.is_empty()).then(|| name.ident.to_string());
            import(last, name.ident.span().start().line);
        }
        UseTree::Rename(rename) => {
            let last =
                (rename.ident != "self" || prefix.is_empty()).then(|| rename.ident.to_string());
            import(last, rename.ident.span().start().line);
        }
        UseTree::Glob(glob) => import(Some("*".to_owned()), glob.star_token.spans[0].start().line),
        UseTree::Group(group) => {
            for tree in &group.items {
                flatten(tree, prefix, used);
            }
        }
    }
}

/// The code that is sans-IO: a whole crate, or one module of a crate that does IO.
#[derive(Debug, Clone, PartialEq)]
pub enum Code {
    Crate { name: String },
    Module { name: String, module: String },
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Crate { name } => write!(f, "`{name}`"),
            Self::Module { name, module } => write!(f, "the module `{module}` of `{name}`"),
        }
    }
}

/// What sans-IO code holds, and should not.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    /// An `async fn` with a body, also one that a method of a trait writes out as one `async` block.
    AsyncFunction,
    /// An `async` block or closure.
    AsyncBlock,
    /// An `.await`.
    Await,
    /// A path, as the code writes it, that reaches what sans-IO code stays away from.
    Names { path: String, reach: Reach },
}

impl fmt::Display for Found {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AsyncFunction => f.write_str("has an `async fn` with a body"),
            Self::AsyncBlock => f.write_str("has an `async` block or closure"),
            Self::Await => f.write_str("has an `.await`"),
            Self::Names { path, reach } => write!(f, "names `{path}`, which {reach}"),
        }
    }
}

/// What a path reaches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reach {
    /// The machinery of async code, other than `Future`.
    Async,
    /// `Future`, outside the return type of a method of a trait.
    Future,
    /// A package of [`IO_PACKAGES`].
    Package,
    Socket,
    FileSystem,
    SystemClock,
    /// The process around the code: its standard streams, its children, its exit and its operating system.
    Process,
    Thread,
    /// The environment variables of the process.
    Environment,
    Randomness,
    /// The crate's own code outside its sans-IO modules.
    RestOfTheCrate,
}

impl fmt::Display for Reach {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Async | Self::Future => "is async code",
            Self::Package => "belongs to a package that is async or does IO",
            Self::Socket => "is a socket",
            Self::FileSystem => "reaches the file system",
            Self::SystemClock => "reads the system clock",
            Self::Process => "reaches the process or its operating system",
            Self::Thread => "reaches a thread",
            Self::Environment => "reads the environment",
            Self::Randomness => "is global randomness",
            Self::RestOfTheCrate => "lies outside the sans-IO modules of the crate",
        })
    }
}

/// A way in which sans-IO code is not sans-IO.
#[derive(Debug, PartialEq)]
pub enum SansIoViolation {
    /// A sans-IO crate depends on a crate that does IO.
    DependsOnIoCrate { name: String, dependency: String },
    /// A sans-IO crate depends on a package that is async or does IO.
    DependsOnIoPackage { name: String, package: String },
    /// A sans-IO crate declares sans-IO modules, which only a crate that does IO has a use for.
    DeclaresModules { name: String },
    /// A crate declares a sans-IO module that it does not hold.
    NoSuchModule { name: String, module: String },
    /// A crate that does IO declares features that do IO, which only a sans-IO crate has a use for.
    DeclaresFeatures { name: String },
    /// A crate declares a feature that does IO, and has no such feature.
    NoSuchFeature { name: String, feature: String },
    /// A sans-IO crate has a feature that does IO on by default, so nobody gets the crate without it.
    IoFeatureByDefault { name: String, feature: String },
    /// Sans-IO code is async, or it names something that does IO.
    InSource {
        path: PathBuf,
        line: usize,
        code: Code,
        found: Found,
    },
}

impl fmt::Display for SansIoViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let tables = crate_layout::PATH;
        match self {
            Self::DependsOnIoCrate { name, dependency } => write!(
                f,
                "`{name}` is sans-IO, and depends on `{dependency}`, which does IO; \
                 the row of a crate that does IO says \"{DOES_IO}\" in {tables}"
            ),
            Self::DependsOnIoPackage { name, package } => write!(
                f,
                "`{name}` is sans-IO, and depends on `{package}`, a package that is async or does IO; \
                 the row of a crate that does IO says \"{DOES_IO}\" in {tables}"
            ),
            Self::DeclaresModules { name } => write!(
                f,
                "`{name}` declares `sans_io_modules`, and it is sans-IO as a whole: \
                 its row in {tables} does not say \"{DOES_IO}\""
            ),
            Self::NoSuchModule { name, module } => write!(
                f,
                "`{name}` declares the sans-IO module `{module}`, and has no file for it in `src/`"
            ),
            Self::DeclaresFeatures { name } => write!(
                f,
                "`{name}` declares `io_features`, and it does IO as a whole: \
                 its row in {tables} says \"{DOES_IO}\""
            ),
            Self::NoSuchFeature { name, feature } => write!(
                f,
                "`{name}` declares the feature `{feature}` as one that does IO, and has no such feature"
            ),
            Self::IoFeatureByDefault { name, feature } => write!(
                f,
                "`{name}` is sans-IO, and its feature `{feature}`, which does IO, is on by default"
            ),
            Self::InSource {
                path,
                line,
                code,
                found,
            } => write!(
                f,
                "{}:{line}: {code} is sans-IO, and {found}",
                path.display()
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLES: &str = "\
| Crate | Holds | Depends on |
|---|---|---|
| `komrade_review_diff` | The diff. | — |
| `komrade_review` | Review. | `komrade_review_diff`, `komrade_kernel` |
| `komrade_review_server` | The edge of review. This crate does IO. | `komrade_review` |
| `komrade_review_feed_poll` | The feed by polling. This crate does IO. | `komrade_review`, `komrade_github` |
| `komrade_hq_state` | The app as state. | `komrade_review_diff`, `komrade_review_server` |
";

    fn sans_io_crate() -> Member {
        Member::alone("komrade_review")
    }

    /// A crate that does IO, and declares its module `schedule` sans-IO.
    fn io_crate() -> Member {
        Member {
            sans_io_modules: vec!["schedule".to_owned()],
            ..Member::alone("komrade_review_feed_poll")
        }
    }

    /// What the check finds in one file of a sans-IO crate.
    fn found_in(text: &str) -> Vec<(usize, Found)> {
        read(
            &SourceFile::of_crate(&sans_io_crate().name, "lib.rs", text),
            None,
            &[],
        )
    }

    /// What the check finds in `src/schedule/next.rs` of a crate whose module `schedule` is sans-IO.
    fn found_in_schedule(text: &str) -> Vec<(usize, Found)> {
        read(
            &SourceFile::of_crate(&io_crate().name, "schedule/next.rs", text),
            Some(&[vec!["schedule".to_owned()]]),
            &[],
        )
    }

    fn names(path: &str, reach: Reach) -> Found {
        Found::Names {
            path: path.to_owned(),
            reach,
        }
    }

    #[test]
    fn plain_code_passes() {
        let found = found_in(
            "use std::collections::BTreeMap;
             use std::io::{self, Read, Write};
             use std::net::{IpAddr, SocketAddr};
             use std::sync::Arc;
             use std::time::Duration;
             use komrade_kernel::{Instant, SessionId};

             pub(crate) struct Inbox { rows: BTreeMap<SessionId, Instant>, wait: Duration }

             impl Inbox {
                 pub fn handle(&mut self, now: Instant) -> Option<Instant> {
                     let later = now.max(Instant::ZERO);
                     Some(later)
                 }
             }",
        );

        assert_eq!(found, []);
    }

    #[test]
    fn async_code_fails() {
        let found = found_in(
            "async fn wait() {}
             struct Feed;
             impl Feed {
                 async fn next(&self) {
                     self.flush().await;
                 }
             }
             trait PullRequestFeed {
                 async fn next(&self);
                 async fn rest(&self) {}
             }
             fn spawn() {
                 let block = async { 1 };
                 let closure = async || 1;
             }",
        );

        assert_eq!(
            found,
            [
                (1, Found::AsyncFunction),
                (4, Found::AsyncFunction),
                (5, Found::Await),
                // Line 9 declares an async method, and runs nothing.
                (10, Found::AsyncFunction),
                (13, Found::AsyncBlock),
                (14, Found::AsyncBlock),
            ]
        );
    }

    #[test]
    fn a_trait_declares_an_async_method() {
        let text = "pub trait PullRequestContent {
                        async fn content(&self, at: Commit) -> Content;
                        fn diff(&self, at: Commit) -> impl Future<Output = Diff> + Send;
                    }
                    impl<C: PullRequestContent> PullRequestContent for Arc<C> {
                        fn diff(&self, at: Commit) -> impl Future<Output = Diff> + Send {
                            (**self).diff(at)
                        }
                    }";

        assert_eq!(found_in(text), []);
        assert_eq!(found_in_schedule(text), []);
    }

    #[test]
    fn the_body_of_a_method_of_a_trait_is_async_code_like_any_other() {
        let found = found_in(
            "trait Feed {
                 async fn rest(&self) {}
                 fn next(&self) -> impl Future<Output = u8> + Send { async move { self.answer().await } }
                 fn wait(&self) -> impl Future<Output = ()> { tokio::time::sleep(self.wait) }
             }
             impl Feed for Poll {
                 async fn rest(&self) { self.flush().await; }
                 fn next(&self) -> impl Future<Output = u8> { std::future::ready(1) }
                 fn poll(&self, answer: Pin<&mut dyn Future<Output = u8>>) {}
                 fn later(&self) -> impl Future<Output = u8> { let answer = async { 1 }; answer }
             }
             impl Poll {
                 fn next(&self) -> impl Future<Output = u8> { async { 1 } }
             }",
        );

        assert_eq!(
            found,
            [
                (2, Found::AsyncFunction),
                // A body that is one `async` block is an `async fn` written out.
                (3, Found::AsyncFunction),
                (3, Found::Await),
                (4, names("tokio::time::sleep", Reach::Package)),
                (7, Found::AsyncFunction),
                (7, Found::Await),
                (8, names("std::future::ready", Reach::Async)),
                (9, names("Future", Reach::Future)),
                // A block next to other code makes a future on the side.
                (10, Found::AsyncBlock),
                // A method of no trait names no future, and writes no `async fn` out.
                (13, names("Future", Reach::Future)),
                (13, Found::AsyncBlock),
            ]
        );
    }

    #[test]
    fn a_future_outside_the_return_type_of_a_trait_method_fails() {
        let found = found_in(
            "struct Call<F: Future> { answer: F }
             fn later() -> impl Future<Output = u8> { answer() }
             trait Feed {
                 fn drive(&self, call: impl Future<Output = u8>);
             }
             impl Future for Call {}
             use std::task::Poll;",
        );

        assert_eq!(
            found,
            [
                (1, names("Future", Reach::Future)),
                (2, names("Future", Reach::Future)),
                (4, names("Future", Reach::Future)),
                (6, names("Future", Reach::Future)),
                (7, names("std::task::Poll", Reach::Async)),
            ]
        );
    }

    #[test]
    fn a_path_into_a_runtime_fails() {
        let found = found_in(
            "#[tokio::main]
             fn main() {
                 tokio::time::sleep(wait);
                 let stream: futures_util::stream::Empty<u8> = async_std::stream::empty();
             }",
        );

        assert_eq!(
            found,
            [
                (1, names("tokio::main", Reach::Package)),
                (3, names("tokio::time::sleep", Reach::Package)),
                (4, names("futures_util::stream::Empty", Reach::Package)),
                (4, names("async_std::stream::empty", Reach::Package)),
            ]
        );
    }

    #[test]
    fn a_socket_fails_wherever_it_comes_from() {
        let found = found_in(
            "use std::net::{SocketAddr, TcpStream};
             fn open(address: SocketAddr) {
                 let listener = net::TcpListener::bind(address);
                 let socket: Option<UnixStream> = None;
             }",
        );

        assert_eq!(
            found,
            [
                (1, names("std::net::TcpStream", Reach::Socket)),
                (3, names("net::TcpListener::bind", Reach::Socket)),
                (4, names("UnixStream", Reach::Socket)),
            ]
        );
    }

    #[test]
    fn the_file_system_fails() {
        let found = found_in(
            "use std::fs;
             use std::fs::File as Opened;
             fn read() { let text = std::fs::read_to_string(path); }",
        );

        assert_eq!(
            found,
            [
                (1, names("std::fs", Reach::FileSystem)),
                (2, names("std::fs::File", Reach::FileSystem)),
                (3, names("std::fs::read_to_string", Reach::FileSystem)),
            ]
        );
    }

    #[test]
    fn the_system_clock_fails() {
        let found = found_in(
            "use std::time::{Duration, Instant};
             fn now() {
                 let started = time::Instant::now();
                 let wall = SystemTime::now();
                 let date = chrono::Utc::now();
             }",
        );

        assert_eq!(
            found,
            [
                (1, names("std::time::Instant", Reach::SystemClock)),
                (3, names("time::Instant::now", Reach::SystemClock)),
                (4, names("SystemTime::now", Reach::SystemClock)),
                (5, names("chrono::Utc::now", Reach::SystemClock)),
            ]
        );
    }

    #[test]
    fn the_process_threads_and_the_environment_fail() {
        let found = found_in(
            "fn run() {
                 std::thread::sleep(wait);
                 let home = std::env::var(name);
                 let input = std::io::stdin();
                 std::process::exit(1);
             }",
        );

        assert_eq!(
            found,
            [
                (2, names("std::thread::sleep", Reach::Thread)),
                (3, names("std::env::var", Reach::Environment)),
                (4, names("std::io::stdin", Reach::Process)),
                (5, names("std::process::exit", Reach::Process)),
            ]
        );
    }

    #[test]
    fn global_randomness_fails() {
        let found = found_in(
            "fn roll() -> u8 {
                 let mut rng = rand::rng();
                 let seeded = rand::rngs::StdRng::seed_from_u64(seed);
                 let id = nanoid::nanoid!();
                 rand::random()
             }",
        );

        assert_eq!(
            found,
            [
                (2, names("rand::rng", Reach::Randomness)),
                (4, names("nanoid::nanoid", Reach::Package)),
                (5, names("rand::random", Reach::Randomness)),
            ]
        );
    }

    #[test]
    fn the_inside_of_a_macro_call_is_read_too() {
        let found = found_in(
            "fn run() {
                 let all = vec![std::fs::read(path), other];
                 select! { answer = socket.read().await => answer, later = async { 1 } => later }
             }",
        );

        assert_eq!(
            found,
            [
                (2, names("std::fs::read", Reach::FileSystem)),
                (3, Found::Await),
                (3, Found::AsyncBlock),
            ]
        );
    }

    #[test]
    fn comments_and_text_name_nothing() {
        let found = found_in(
            "/// Never calls `std::fs::read`, and is not async.
             fn plain() -> &'static str {
                 // tokio::spawn would be wrong here.
                 \"std::thread::sleep and .await\"
             }",
        );

        assert_eq!(found, []);
    }

    #[test]
    fn test_code_passes() {
        let found = found_in(
            "#[cfg(test)]
             mod tests {
                 #[tokio::test]
                 async fn waits() { tokio::time::sleep(wait).await; }
             }
             #[test]
             fn reads() { std::fs::read(path); }",
        );

        assert_eq!(found, []);
    }

    #[test]
    fn a_sans_io_module_stays_inside_the_sans_io_modules() {
        let found = found_in_schedule(
            "use crate::schedule::wait::Backoff;
             use crate::schedule;
             use super::order::{self, Order};
             use self::steps::Step;
             pub(crate) fn next(order: &Order) -> super::Next { crate::schedule::first(order) }
             pub(in crate::schedule) mod steps { use super::super::order::*; }",
        );

        assert_eq!(found, []);
    }

    #[test]
    fn a_sans_io_module_that_names_the_rest_of_its_crate_fails() {
        let found = found_in_schedule(
            "use crate::poll::Poller;
             use crate::FeedError;
             use super::super::config::*;
             fn next() { let gh = super::super::gh::Gh::new(); }
             mod steps { use super::super::super::summary::Summary; }",
        );

        assert_eq!(
            found,
            [
                (1, names("crate::poll::Poller", Reach::RestOfTheCrate)),
                (2, names("crate::FeedError", Reach::RestOfTheCrate)),
                (3, names("super::super::config::*", Reach::RestOfTheCrate)),
                (4, names("super::super::gh::Gh::new", Reach::RestOfTheCrate)),
                (
                    5,
                    names(
                        "super::super::super::summary::Summary",
                        Reach::RestOfTheCrate
                    )
                ),
            ]
        );
    }

    #[test]
    fn a_crate_that_is_sans_io_as_a_whole_names_all_of_itself() {
        assert_eq!(
            found_in("use crate::inbox::Row; use super::stack::Stack;"),
            []
        );
    }

    #[test]
    fn only_the_declared_modules_of_a_crate_that_does_io_are_read() {
        let member = io_crate();
        let files = [
            SourceFile::of_crate(&member.name, "lib.rs", "mod poll; mod schedule;"),
            SourceFile::of_crate(
                &member.name,
                "poll.rs",
                "async fn ask() { tokio::time::sleep(wait).await; }",
            ),
            SourceFile::of_crate(&member.name, "schedule/mod.rs", "pub(crate) mod next;"),
            SourceFile::of_crate(
                &member.name,
                "schedule/next.rs",
                "use std::time::SystemTime;",
            ),
        ];

        assert_eq!(
            source_violations(&member, true, &files),
            [SansIoViolation::InSource {
                path: PathBuf::from("crates/komrade_review_feed_poll/src/schedule/next.rs"),
                line: 1,
                code: Code::Module {
                    name: "komrade_review_feed_poll".to_owned(),
                    module: "schedule".to_owned()
                },
                found: names("std::time::SystemTime", Reach::SystemClock),
            }]
        );
    }

    #[test]
    fn a_declared_module_without_a_file_fails() {
        let member = Member {
            sans_io_modules: vec!["schedule".to_owned(), "summary".to_owned()],
            ..io_crate()
        };
        let files = [
            SourceFile::of_crate(&member.name, "lib.rs", "mod schedule;"),
            SourceFile::of_crate(&member.name, "schedule.rs", ""),
        ];

        assert_eq!(
            source_violations(&member, true, &files),
            [SansIoViolation::NoSuchModule {
                name: "komrade_review_feed_poll".to_owned(),
                module: "summary".to_owned()
            }]
        );
    }

    #[test]
    fn a_sans_io_crate_that_declares_modules_fails() {
        let member = Member {
            sans_io_modules: vec!["inbox".to_owned()],
            ..sans_io_crate()
        };

        assert_eq!(
            source_violations(&member, false, &[]),
            [SansIoViolation::DeclaresModules {
                name: "komrade_review".to_owned()
            }]
        );
    }

    #[test]
    fn every_file_of_a_sans_io_crate_is_read() {
        let member = sans_io_crate();
        let files = [
            SourceFile::of_crate(&member.name, "lib.rs", "mod marks;"),
            SourceFile::of_crate(
                &member.name,
                "marks.rs",
                "fn load() {\n    std::fs::read(path)\n}",
            ),
        ];

        let violations = source_violations(&member, false, &files);

        let lines: Vec<String> = violations.iter().map(ToString::to_string).collect();
        assert_eq!(
            lines,
            [
                "crates/komrade_review/src/marks.rs:2: `komrade_review` is sans-IO, \
              and names `std::fs::read`, which reaches the file system"
            ]
        );
    }

    #[test]
    fn a_sans_io_crate_depends_on_nothing_that_does_io() {
        let layout = CrateLayout::parse(TABLES).unwrap();
        let owned = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect();
        let member = Member {
            dependencies: owned(&[
                "komrade_kernel",
                "komrade_review_diff",
                "komrade_review_server",
                "komrade_git",
            ]),
            outside_dependencies: owned(&[
                "serde",
                "tokio",
                "tokio-util",
                "futures-core",
                "async-trait",
                "rand",
            ]),
            dev_dependencies: owned(&["tokio-test"]),
            ..sans_io_crate()
        };

        let violations = dependency_violations(&member, &layout);

        let named: Vec<&str> = violations
            .iter()
            .map(|violation| match violation {
                SansIoViolation::DependsOnIoCrate { dependency, .. } => dependency.as_str(),
                SansIoViolation::DependsOnIoPackage { package, .. } => package.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(
            named,
            [
                "komrade_git",
                "komrade_review_server",
                "async-trait",
                "futures-core",
                "tokio",
                "tokio-util"
            ]
        );
    }

    /// A sans-IO crate whose view is behind its feature `ui`, with gpui and a crate that does IO.
    fn crate_with_a_view() -> Member {
        let owned = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect();
        let optional = |pairs: &[(&str, &str)]| {
            pairs
                .iter()
                .map(|&(package, key)| (package.to_owned(), key.to_owned()))
                .collect()
        };
        Member {
            dependencies: owned(&["komrade_review_diff", "komrade_review_server"]),
            outside_dependencies: owned(&["gpui-pre", "serde"]),
            io_features: vec!["ui".to_owned()],
            features: [(
                "ui".to_owned(),
                vec![
                    "dep:gpui".to_owned(),
                    "dep:komrade_review_server".to_owned(),
                ],
            )]
            .into(),
            optional_dependencies: optional(&[
                ("gpui-pre", "gpui"),
                ("komrade_review_server", "komrade_review_server"),
            ]),
            ..sans_io_crate()
        }
    }

    #[test]
    fn what_only_an_io_feature_builds_is_no_dependency_of_the_sans_io_crate() {
        let layout = CrateLayout::parse(TABLES).unwrap();

        assert_eq!(dependency_violations(&crate_with_a_view(), &layout), []);
        assert_eq!(feature_violations(&crate_with_a_view(), false), []);
    }

    #[test]
    fn a_dependency_that_another_feature_turns_on_too_is_one_of_the_sans_io_crate() {
        let layout = CrateLayout::parse(TABLES).unwrap();
        let mut member = crate_with_a_view();
        member
            .features
            .insert("draw".to_owned(), vec!["gpui/metal".to_owned()]);
        member.features.insert(
            "wire".to_owned(),
            vec!["komrade_review_server?/json".to_owned()],
        );

        assert_eq!(
            dependency_violations(&member, &layout),
            [SansIoViolation::DependsOnIoPackage {
                name: "komrade_review".to_owned(),
                package: "gpui-pre".to_owned(),
            }]
        );
    }

    #[test]
    fn an_optional_dependency_that_no_declared_feature_turns_on_is_one_of_the_sans_io_crate() {
        let layout = CrateLayout::parse(TABLES).unwrap();
        let member = Member {
            io_features: Vec::new(),
            ..crate_with_a_view()
        };

        assert_eq!(dependency_violations(&member, &layout).len(), 2);
    }

    #[test]
    fn an_io_feature_is_one_that_the_crate_has_and_that_is_off_by_default() {
        let mut by_default = crate_with_a_view();
        by_default
            .features
            .insert("default".to_owned(), vec!["window".to_owned()]);
        by_default
            .features
            .insert("window".to_owned(), vec!["ui".to_owned()]);
        let missing = Member {
            io_features: vec!["ui".to_owned(), "draw".to_owned()],
            ..crate_with_a_view()
        };

        assert_eq!(
            feature_violations(&by_default, false),
            [SansIoViolation::IoFeatureByDefault {
                name: "komrade_review".to_owned(),
                feature: "ui".to_owned(),
            }]
        );
        assert_eq!(
            feature_violations(&missing, false),
            [SansIoViolation::NoSuchFeature {
                name: "komrade_review".to_owned(),
                feature: "draw".to_owned(),
            }]
        );
    }

    #[test]
    fn a_crate_that_does_io_has_no_use_for_io_features() {
        let member = Member {
            io_features: vec!["ui".to_owned()],
            ..io_crate()
        };

        assert_eq!(
            feature_violations(&member, true),
            [SansIoViolation::DeclaresFeatures {
                name: "komrade_review_feed_poll".to_owned(),
            }]
        );
        assert_eq!(feature_violations(&io_crate(), true), []);
    }

    #[test]
    fn the_code_that_only_an_io_feature_builds_is_passed_over() {
        let member = crate_with_a_view();
        let files = [
            SourceFile::of_crate(
                &member.name,
                "lib.rs",
                "mod state;
                 #[cfg(all(feature = \"ui\", target_os = \"macos\"))]
                 pub mod ui;
                 #[cfg(feature = \"ui\")]
                 pub fn draw() { gpui::div(); }",
            ),
            SourceFile::of_crate(&member.name, "state.rs", "pub struct State;"),
            SourceFile::of_crate(&member.name, "ui/mod.rs", "mod list; use gpui::div;"),
            SourceFile::of_crate(&member.name, "ui/list.rs", "use gpui::uniform_list;"),
        ];

        assert_eq!(source_violations(&member, false, &files), []);
    }

    #[test]
    fn code_behind_a_feature_that_is_not_declared_is_read() {
        let member = Member {
            io_features: Vec::new(),
            ..crate_with_a_view()
        };
        let files = [
            SourceFile::of_crate(
                &member.name,
                "lib.rs",
                "#[cfg(feature = \"ui\")]\npub mod ui;",
            ),
            SourceFile::of_crate(&member.name, "ui.rs", "use gpui::div;"),
        ];

        let violations = source_violations(&member, false, &files);

        let lines: Vec<String> = violations.iter().map(ToString::to_string).collect();
        assert_eq!(
            lines,
            [
                "crates/komrade_review/src/ui.rs:1: `komrade_review` is sans-IO, \
                 and names `gpui::div`, which belongs to a package that is async or does IO"
            ]
        );
    }

    #[test]
    fn the_kernel_and_the_resources_are_the_crates_of_today_that_are_sans_io() {
        let layout = CrateLayout::parse(TABLES).unwrap();

        assert_eq!(does_io(&layout, "komrade_kernel"), Some(false));
        assert_eq!(does_io(&layout, "kibernetika_apimachinery"), Some(false));
        assert_eq!(
            does_io(&layout, "kibernetika_controller_runtime"),
            Some(true)
        );
        assert_eq!(does_io(&layout, "komrade_github"), Some(true));
        assert_eq!(does_io(&layout, "komrade_review"), Some(false));
        assert_eq!(does_io(&layout, "komrade_review_server"), Some(true));
        assert_eq!(does_io(&layout, "komrade_review_git"), None);
    }

    #[test]
    fn a_planned_sans_io_crate_lists_nothing_that_does_io() {
        let layout = CrateLayout::parse(TABLES).unwrap();
        let workspace = Workspace::of(vec![sans_io_crate(), Member::alone("komrade_review_diff")]);

        assert_eq!(
            planned_violations(&layout, &workspace),
            [SansIoViolation::DependsOnIoCrate {
                name: "komrade_hq_state".to_owned(),
                dependency: "komrade_review_server".to_owned()
            }]
        );
    }

    #[test]
    fn a_crate_that_exists_is_held_to_its_manifest_and_not_to_its_row() {
        let layout = CrateLayout::parse(TABLES).unwrap();
        let workspace = Workspace::of(vec![Member::alone("komrade_hq_state")]);

        assert_eq!(planned_violations(&layout, &workspace), []);
    }

    #[test]
    fn a_package_is_known_by_its_family() {
        assert!(is_io_package("tokio"));
        assert!(is_io_package("tokio-util"));
        assert!(is_io_package("tokio_util"));
        assert!(is_io_package("tower-http"));
        assert!(is_io_package("objc2-app-kit"));
        assert!(!is_io_package("tokiometer"));
        assert!(!is_io_package("serde"));
    }

    #[test]
    fn a_violation_says_where_and_what() {
        let depends = SansIoViolation::DependsOnIoPackage {
            name: "komrade_review".to_owned(),
            package: "tokio".to_owned(),
        };
        let missing = SansIoViolation::NoSuchModule {
            name: "komrade_review_feed_poll".to_owned(),
            module: "schedule".to_owned(),
        };

        assert_eq!(
            depends.to_string(),
            "`komrade_review` is sans-IO, and depends on `tokio`, a package that is async or does IO; \
             the row of a crate that does IO says \"This crate does IO\" in docs/specs/architecture/crates.md"
        );
        assert_eq!(
            missing.to_string(),
            "`komrade_review_feed_poll` declares the sans-IO module `schedule`, and has no file for it in `src/`"
        );
    }
}
