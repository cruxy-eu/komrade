//! What the database keeps of how the panes of a workspace are laid out, as a document of its own, and how it is read
//! back.

use komrade_kernel::{SessionId, WorkspaceAddress};
use komrade_workspaces::{
    Direction, Pane, PaneId, PaneLayout, PaneLayoutParts, PaneTree, Share, Split, SplitId, Tab,
};
use serde::{Deserialize, Serialize};

/// What is kept is no layout that this build reads, or a layout could not be written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("what is kept of a layout is not what this build keeps of one: {reason}")]
pub(crate) struct KeptLayoutError {
    reason: String,
}

#[derive(Serialize, Deserialize)]
struct KeptLayout {
    root: KeptTree,
    closed: Vec<String>,
    next: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptTree {
    Pane {
        id: u64,
        tabs: Vec<TabOfAnyKomrade>,
    },
    Split {
        id: u64,
        direction: KeptDirection,
        /// In millionths.
        share: u32,
        first: Box<KeptTree>,
        second: Box<KeptTree>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum TabOfAnyKomrade {
    Known(KeptTab),
    /// A kind of tab that this build does not know.
    Later(serde_json::Value),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptTab {
    Session(String),
    Changes,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptDirection {
    Across,
    Down,
}

/// The document of `layout`: everything of it but its address.
pub(crate) fn write(layout: &PaneLayout) -> Result<String, KeptLayoutError> {
    let parts = layout.clone().into_parts();
    let document = KeptLayout {
        root: kept(parts.root),
        closed: parts.closed.iter().map(ToString::to_string).collect(),
        next: parts.next,
    };
    serde_json::to_string(&document).map_err(failed)
}

/// A layout as it was kept, but for the tabs that this build cannot show.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ReadLayout {
    pub(crate) layout: PaneLayout,
    /// How many tabs of a kind that this build does not know are not in it, nor the panes that had nothing else.
    pub(crate) left_out: usize,
}

/// The layout of `workspace` of which `document` is the document.
pub(crate) fn read(
    workspace: WorkspaceAddress,
    document: &str,
) -> Result<ReadLayout, KeptLayoutError> {
    let KeptLayout { root, closed, next } = serde_json::from_str(document).map_err(failed)?;
    let mut left_out = 0;
    let root = tree(root, &mut left_out)?;
    let layout = PaneLayout::from_parts(PaneLayoutParts {
        workspace,
        root: match left_out {
            0 => root,
            _ => root.without_empty_panes(),
        },
        closed: closed.into_iter().map(SessionId::from).collect(),
        next,
    })
    .map_err(failed)?;
    Ok(ReadLayout { layout, left_out })
}

fn kept(tree: PaneTree) -> KeptTree {
    match tree {
        PaneTree::Pane(Pane { id, tabs }) => KeptTree::Pane {
            id: id.0,
            tabs: tabs
                .into_iter()
                .map(|tab| {
                    TabOfAnyKomrade::Known(match tab {
                        Tab::Session { id } => KeptTab::Session(id.to_string()),
                        Tab::Changes => KeptTab::Changes,
                    })
                })
                .collect(),
        },
        PaneTree::Split(split) => KeptTree::Split {
            id: split.id.0,
            direction: match split.direction {
                Direction::Across => KeptDirection::Across,
                Direction::Down => KeptDirection::Down,
            },
            share: split.share.millionths(),
            first: Box::new(kept(split.first)),
            second: Box::new(kept(split.second)),
        },
    }
}

/// The panes of `kept`, and how many tabs it left out of them.
fn tree(kept: KeptTree, left_out: &mut usize) -> Result<PaneTree, KeptLayoutError> {
    Ok(match kept {
        KeptTree::Pane { id, tabs } => PaneTree::Pane(Pane {
            id: PaneId(id),
            tabs: tabs
                .into_iter()
                .filter_map(|tab| match tab {
                    TabOfAnyKomrade::Known(KeptTab::Session(id)) => {
                        Some(Tab::Session { id: id.into() })
                    }
                    TabOfAnyKomrade::Known(KeptTab::Changes) => Some(Tab::Changes),
                    TabOfAnyKomrade::Later(_) => {
                        *left_out += 1;
                        None
                    }
                })
                .collect(),
        }),
        KeptTree::Split {
            id,
            direction,
            share,
            first,
            second,
        } => PaneTree::Split(Box::new(Split {
            id: SplitId(id),
            direction: match direction {
                KeptDirection::Across => Direction::Across,
                KeptDirection::Down => Direction::Down,
            },
            share: Share::new(share).map_err(failed)?,
            first: tree(*first, left_out)?,
            second: tree(*second, left_out)?,
        })),
    })
}

fn failed(error: impl ToString) -> KeptLayoutError {
    KeptLayoutError {
        reason: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn main() -> WorkspaceAddress {
        "kp/main".parse().expect("an address")
    }

    const DOCUMENT: &str = r#"{"root":{"split":{"id":3,"direction":"across","share":300000,"first":{"pane":{"id":1,"tabs":[{"session":"a1b2c3d4"},"changes"]}},"second":{"pane":{"id":2,"tabs":[{"session":"b2c3d4e5"}]}}}},"closed":["c3d4e5f6"],"next":4}"#;

    #[test]
    fn a_layout_is_kept_as_this_document() {
        let ReadLayout { layout, left_out } = read(main(), DOCUMENT).expect("it reads");

        assert_eq!(left_out, 0);
        assert_eq!(write(&layout).as_deref(), Ok(DOCUMENT));
        assert_eq!(layout.root().panes().len(), 2);
    }

    #[test]
    fn a_tab_of_a_later_komrade_is_left_out_alone_and_so_is_a_pane_with_nothing_else() {
        let file = r#"{"file":"README.md"}"#;
        let next_to_another = DOCUMENT.replace(r#""changes""#, file);
        let alone = DOCUMENT.replace(r#"{"session":"b2c3d4e5"}"#, file);

        let next_to_another = read(main(), &next_to_another).expect("it reads");
        let alone = read(main(), &alone).expect("it reads");

        assert_eq!((next_to_another.left_out, alone.left_out), (1, 1));
        assert_eq!(
            write(&next_to_another.layout),
            Ok(DOCUMENT.replace(r#","changes""#, ""))
        );
        let one_pane = r#"{"root":{"pane":{"id":1,"tabs":[{"session":"a1b2c3d4"},"changes"]}},"closed":["c3d4e5f6"],"next":4}"#;
        assert_eq!(write(&alone.layout).as_deref(), Ok(one_pane));
    }

    #[test]
    fn a_document_that_is_no_layout_is_not_read() {
        let no_share = DOCUMENT.replace("300000", "1000000");
        let used = DOCUMENT.replace(r#""next":4"#, r#""next":3"#);
        for document in ["{}", "not a document", &no_share, &used] {
            assert!(read(main(), document).is_err(), "{document}");
        }
    }
}
