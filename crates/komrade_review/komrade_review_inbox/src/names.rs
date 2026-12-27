//! The names of the inbox: what a source chose for a row and for a group.

use std::fmt;

/// Declares a name that a source of rows chose for something it states: any text, which stays the same
/// for as long as the thing is the same. The inbox compares it, and reads nothing in it but whether a group is of a
/// configured project.
macro_rules! chosen_name {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(String);

        impl $name {
            pub fn new(name: &str) -> Self {
                Self(name.into())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

chosen_name! {
    /// What names a group of the inbox, as `project:komrade`. The source of its rows chose it,
    /// and the inbox chooses one for the changes of a repository that no checkout is of.
    GroupId
}

/// What the group of a project of `[projects]` in the user's config starts with. It leaves with `[projects]`.
const CONFIGURED_PROJECT: &str = "configured-project:";

impl GroupId {
    /// The group of the project `name` of `[projects]` in the user's config, which is no project of the fleet.
    pub fn of_configured_project(name: &str) -> Self {
        Self(format!("{CONFIGURED_PROJECT}{name}"))
    }

    pub(crate) fn is_of_configured_project(&self) -> bool {
        self.0.starts_with(CONFIGURED_PROJECT)
    }
}

chosen_name! {
    /// What names a row of the inbox, as `worktree:/work/widgets/one`. Its source chose it,
    /// and no two rows of the inbox have the same.
    RowId
}
