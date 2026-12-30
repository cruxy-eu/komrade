//! Review's own clones: one bare clone for each repository, which review alone writes, and in which every diff is
//! read.
//!
//! `docs/specs/domains/changes.md` describes them. [`GitClones`] fills the contract `Clones` of `komrade_review`,
//! through `komrade_git`:
//!
//! - **It fetches a head once**, from the address and the ref that its forge names, with the branch it merges
//!   into, and keeps it under a ref of the clone. A head that the clone holds needs no network again.
//! - **It reads the commits and the diff** between the merge base and the head, in the clone.
//! - **It reads no working tree**, finds no clone of the user and writes into none: it knows the directory it is
//!   handed, and nothing else on the machine.
//! - **It knows no forge and no pull request**: an address and a ref are all it is told.
//! - **It gets in to a forge as it is told to**, for each host: as the user's own git does, with nothing added
//!   by komrade, or with what komrade holds for itself and nothing of the user's.
//!
//! # The refs of a clone
//!
//! | Ref | Holds |
//! |---|---|
//! | `refs/komrade/heads/<commit>` | Each head that was fetched, under its own commit, until review lets go of it: so a head that was pushed over stays readable. |
//! | `refs/komrade/bases/<branch>` | Each base branch, as it was when it was last fetched from its forge. A `/` of its name is written `%2F`. |
//! | `refs/komrade/forge-bases/<commit>/<branch>` | That base branch as the forge had it when it fetched that head with it, and what the head is compared with from then on. Without it the base that the clone has may be too old for the head. |
//! | `refs/komrade/local-bases/origin/<branch>` | The base of local heads as my own clone last fetched it from `origin`. |
//! | `refs/komrade/local-bases/heads/<branch>` | The branch of that name in my own clone. A local head is compared with the nearest of the two. |
//!
//! # IO
//!
//! This crate is part of the IO edge: it fetches and reads with gitoxide, on Tokio's blocking pool, and writes
//! the clones.
//! Where a clone is and what its refs are called is sans-IO code.

mod clones;
mod layout;

pub use clones::{GitClones, GitClonesConfiguration};
/// How a fetch gets in to a forge: they are `komrade_git`'s, and a binary names them to set the clones up.
pub use komrade_git::{Access, OwnAccess};
