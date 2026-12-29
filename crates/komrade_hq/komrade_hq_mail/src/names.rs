//! What those who take part in a safehouse are called on its screen: as short as tells them apart.

use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::{Address, WorkspaceAddress};

/// What I am called.
const YOU: &str = "You";

/// The names of those who take part in a safehouse.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Names {
    of: BTreeMap<Address, String>,
}

impl Names {
    /// The names of `addresses`, of which `me` is mine. A session has the name of its workspace, with its own when another
    /// one there takes part too. A workspace has as much of its path as no other name ends with.
    pub fn new<'a>(addresses: impl IntoIterator<Item = &'a Address>, me: Option<&Address>) -> Self {
        let addresses: BTreeSet<_> = addresses.into_iter().collect();
        let name = |address: &Address| {
            if me == Some(address) {
                return YOU.to_owned();
            }
            let Some(workspace) = workspace_of(address) else {
                return address.to_string();
            };
            let short = short(workspace, &addresses);
            let mut others = addresses.iter().filter(|it| **it != address);
            let is_alone = !others.any(|it| workspace_of(it) == Some(workspace));
            match address {
                Address::Session { session, .. } if !is_alone => format!("{session}@{short}"),
                Address::Session { .. } | Address::Workspace { .. } | Address::Name { .. } => short,
            }
        };
        Self {
            of: addresses
                .iter()
                .map(|it| ((*it).clone(), name(it)))
                .collect(),
        }
    }

    /// The name of `address`, which is all of it for one that takes no part.
    pub fn of(&self, address: &Address) -> String {
        let name = self.of.get(address);
        name.cloned().unwrap_or_else(|| address.to_string())
    }

    /// Whether no more than two take part, so whoever did not write a message is who it is to.
    pub fn are_two(&self) -> bool {
        self.of.len() <= 2
    }
}

fn workspace_of(address: &Address) -> Option<&WorkspaceAddress> {
    match address {
        Address::Workspace { workspace } | Address::Session { workspace, .. } => Some(workspace),
        Address::Name { .. } => None,
    }
}

/// The least of the end of the path of `workspace` that is not the end of another one.
fn short(workspace: &WorkspaceAddress, addresses: &BTreeSet<&Address>) -> String {
    let path = path(workspace);
    let others = addresses
        .iter()
        .filter_map(|it| match workspace_of(it) {
            Some(it) => (it != workspace).then(|| self::path(it)),
            None => Some(vec![it.to_string()]),
        })
        .chain([vec![YOU.to_owned()]]);
    let others: Vec<_> = others.collect();
    let ends = (0..path.len()).rev().map(|from| &path[from..]);
    let mut free = ends.filter(|end| !others.iter().any(|it| it.ends_with(end)));
    free.next().unwrap_or(&path).join("/")
}

fn path(workspace: &WorkspaceAddress) -> Vec<String> {
    let text = workspace.to_string();
    text.split('/').map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What each of `addresses` is called, when `tom` is me.
    fn names<const N: usize>(addresses: [&str; N]) -> [String; N] {
        let addresses = addresses.map(|it| it.parse::<Address>().unwrap());
        let names = Names::new(&addresses, Some(&"tom".parse().unwrap()));
        addresses.map(|it| names.of(&it))
    }

    #[test]
    fn a_session_is_called_as_its_workspace_and_i_am_you() {
        let of = names(["tom", "claude@platform/0.19/fail-fetch", "yuri"]);
        assert_eq!(of, ["You", "fail-fetch", "yuri"]);
    }

    #[test]
    fn two_sessions_of_one_workspace_add_the_session() {
        let of = names(["claude@kp/main", "codex@kp/main", "claude@kp/spike"]);
        assert_eq!(of, ["claude@main", "codex@main", "spike"]);
        let of = names(["kp/main", "codex@kp/main"]);
        assert_eq!(of, ["main", "codex@main"], "the workspace is one of them");
    }

    #[test]
    fn two_workspaces_of_one_name_add_as_much_of_the_path_as_tells_them_apart() {
        let of = names(["claude@kp/0.19/main", "claude@kp/0.20/main"]);
        assert_eq!(of, ["0.19/main", "0.20/main"]);
        let of = names(["claude@kp/0.19/main", "claude@kris/0.19/main"]);
        assert_eq!(of, ["kp/0.19/main", "kris/0.19/main"]);
        let of = names(["claude@kp/main", "claude@kp/0.19/main"]);
        assert_eq!(of, ["kp/main", "0.19/main"]);
    }

    #[test]
    fn a_workspace_that_is_called_as_a_komrade_adds_its_project() {
        assert_eq!(names(["yuri", "claude@kp/yuri"]), ["yuri", "kp/yuri"]);
    }

    #[test]
    fn whoever_takes_no_part_has_the_whole_address() {
        let names = Names::new(&[], None);
        let address = "claude@kp/main".parse().unwrap();
        assert_eq!(names.of(&address), "claude@kp/main");
    }
}
