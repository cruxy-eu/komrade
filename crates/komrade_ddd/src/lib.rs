//! The marks of the building blocks of a domain.
//!
//! The crate is `komrade_ddd`, and the root `Cargo.toml` names it `ddd`, so that a mark reads `#[ddd::aggregate]`.

/// Marks an aggregate root, and writes its `impl` of [`AggregateRoot`].
///
/// A root is closed: it is a struct, each of its fields has a name, and none of them is `pub`.
/// So no other crate writes its fields, and none makes one by writing them down.
///
/// ```
/// # extern crate komrade_ddd as ddd;
/// #[ddd::aggregate]
/// pub struct Basket {
///     items: Vec<String>,
///     pub(crate) changed: bool,
/// }
/// # fn root(_: &impl ddd::AggregateRoot) {}
/// # root(&Basket { items: Vec::new(), changed: false });
/// ```
///
/// `pub(crate)`, `pub(super)` and `pub(in …)` pass, because a root is closed to other crates:
/// what else is in its crate is its own core.
///
/// A field that is `pub` does not compile:
///
/// ```compile_fail
/// # extern crate komrade_ddd as ddd;
/// #[ddd::aggregate]
/// pub struct Basket {
///     pub items: Vec<String>,
/// }
/// ```
///
/// Nor does a tuple struct, whose field has no name to speak of it by:
///
/// ```compile_fail
/// # extern crate komrade_ddd as ddd;
/// #[ddd::aggregate]
/// pub struct Basket(Vec<String>);
/// ```
///
/// Nor a struct without a field, which has nothing to close, so every crate could make one:
///
/// ```compile_fail
/// # extern crate komrade_ddd as ddd;
/// #[ddd::aggregate]
/// pub struct Basket {}
/// ```
///
/// Nor an enum, because all that a variant holds is public. Such a root is a struct that keeps the enum in a field:
///
/// ```compile_fail
/// # extern crate komrade_ddd as ddd;
/// #[ddd::aggregate]
/// pub enum Basket {
///     Empty,
///     Full(Vec<String>),
/// }
/// ```
///
/// A root with parameters is one for each of them, with the bounds that it has:
///
/// ```
/// # extern crate komrade_ddd as ddd;
/// #[ddd::aggregate]
/// pub struct Basket<T: Clone> {
///     items: Vec<T>,
/// }
/// # fn root(_: &impl ddd::AggregateRoot) {}
/// # root(&Basket { items: vec![1] });
/// ```
///
/// What the mark does not see:
///
/// - A method that hands out `&mut` of a field.
/// - A derived `Default` or `Deserialize`, which makes a root past its constructor. `cargo xtask marked-roots` does.
/// - A type that nobody marked. That check does when the `save` of a store takes it.
pub use komrade_ddd_macros::aggregate;

/// What holds its own rules, and what a store keeps: whole, as a review log, or in parts, as a journal by its entries.
///
/// [`aggregate`] writes the `impl`. By hand it would say of a type that it is closed, and nothing would have looked.
pub trait AggregateRoot {}
