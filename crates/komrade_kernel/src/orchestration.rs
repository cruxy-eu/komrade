use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// How many characters come after the prefix of an ID.
const LENGTH: usize = 16;

/// What these are made of.
const CHARACTERS: &str = "abcdefghijklmnopqrstuvwxyz0123456789";

/// How many of them I am shown.
const SHOWN: usize = 8;

fn is_an_id(id: &str, prefix: &str) -> bool {
    id.strip_prefix(prefix).is_some_and(|characters| {
        characters.len() == LENGTH && characters.chars().all(|c| CHARACTERS.contains(c))
    })
}

/// The ID of one thing of orchestration, which are all alike but for their prefix.
macro_rules! id {
    ($(#[$doc:meta])* $id:ident, $error:ident, $prefix:literal, $of:literal) => {
        $(#[$doc])*
        ///
        /// The hub draws it, and none is given a second time. I am [shown](Self::short) the beginning of it, and type one,
        /// as with a commit in git. Its text is also its serde form.
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $id(String);

        #[doc = concat!("Why a text is no [`", stringify!($id), "`].")]
        #[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
        #[error("the ID of {} is `{}` and {} characters of `a-z` and `0-9`: `{id}`", $of, $prefix, LENGTH)]
        pub struct $error {
            pub id: String,
        }

        impl $id {
            /// How many characters come after its prefix.
            pub const LENGTH: usize = LENGTH;

            /// What these are made of.
            pub const CHARACTERS: &str = CHARACTERS;

            pub fn new(id: &str) -> Result<Self, $error> {
                if is_an_id(id, $prefix) {
                    Ok(Self(id.to_owned()))
                } else {
                    Err($error { id: id.into() })
                }
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }

            /// The beginning of it, with its prefix.
            pub fn short(&self) -> &str {
                &self.0[..$prefix.len() + SHOWN]
            }

            /// Whether somebody who typed this may mean it: a beginning of it, also without the prefix. One without any
            /// of its characters names none.
            pub fn begins_with(&self, typed: &str) -> bool {
                let characters = typed.strip_prefix($prefix).unwrap_or(typed);
                !characters.is_empty() && self.0[$prefix.len()..].starts_with(characters)
            }
        }

        impl fmt::Display for $id {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl FromStr for $id {
            type Err = $error;

            fn from_str(id: &str) -> Result<Self, Self::Err> {
                Self::new(id)
            }
        }

        impl TryFrom<String> for $id {
            type Error = $error;

            fn try_from(id: String) -> Result<Self, Self::Error> {
                Self::new(&id)
            }
        }

        impl From<$id> for String {
            fn from(id: $id) -> Self {
                id.0
            }
        }
    };
}

id!(
    /// What names a mission in its factory: `mis-3c1d9x7ab8c1d5e0`.
    MissionId,
    MissionIdError,
    "mis-",
    "a mission"
);
id!(
    /// What names a task in its factory, whatever its mission: `task-4k2m9x7ab8c1d5e0`.
    TaskId,
    TaskIdError,
    "task-",
    "a task"
);
id!(
    /// What names a dispatch in its factory, whatever its task: `dis-7n1p8x7ab8c1d5e0`.
    DispatchId,
    DispatchIdError,
    "dis-",
    "a dispatch"
);
id!(
    /// What names a gate in its factory: `gate-0f3g6h7ab8c1d5e0`.
    GateId,
    GateIdError,
    "gate-",
    "a gate"
);

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "task-4k2m9x7ab8c1d5e0";

    #[test]
    fn an_id_is_its_prefix_and_all_of_its_characters() {
        let id = TaskId::new(ID).unwrap();
        assert_eq!(serde_json::to_string(&id).unwrap(), format!("\"{ID}\""));
        for id in ["", "task-4k2m9x7a", &ID[5..], &ID.to_uppercase()] {
            assert!(TaskId::new(id).is_err(), "{id}");
        }
        assert!(TaskId::new(&format!("{ID}9")).is_err());
    }

    #[test]
    fn the_id_of_one_thing_is_none_of_another() {
        let characters = &ID[5..];
        assert!(MissionId::new(&format!("mis-{characters}")).is_ok());
        assert!(DispatchId::new(&format!("dis-{characters}")).is_ok());
        assert!(GateId::new(&format!("gate-{characters}")).is_ok());
        let error = MissionId::new(ID).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("the ID of a mission is `mis-` and 16 characters of `a-z` and `0-9`: `{ID}`")
        );
    }

    #[test]
    fn i_am_shown_a_beginning_of_an_id_and_type_one() {
        let id = TaskId::new(ID).unwrap();
        assert_eq!(id.short(), "task-4k2m9x7a");
        for typed in ["task-4k2m9x7a", "4k2m9x7a", "task-4k", ID] {
            assert!(id.begins_with(typed), "{typed}");
        }
        for typed in ["task-k2m9", "4k2m9x7b", "mis-4k", "task-", ""] {
            assert!(!id.begins_with(typed), "{typed}");
        }
    }
}
