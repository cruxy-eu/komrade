//! What the palette offers of the inbox next to its commands: every workspace, session and pull request to go to, the
//! lines of Display options that are the inbox's, the worktrees of a project to adopt, and
//! the repositories to add to the open workspace.

use std::borrow::Cow;

use komrade_hq_shell::{
    Mark, Offer, Page, RowId, Symbol, THIS_WORKSPACE, Then, Timestamp, UnreadCounts, Within,
};
use komrade_review_api::{Group, PullRequest, Row};
use komrade_sessions_api::{AgentCli, Session};

use crate::adding;
use crate::apart::Worktree;
use crate::arrange::{self, Attached, ChangedIn, Filter, Listing, Show};
use crate::state::{InboxCommand, InboxState};
use crate::tiles::{self, Tile};
use crate::view::{self, ChecksMark};
use crate::words;

/// What the name of the page of the worktrees of a group starts with. The rest names the group.
const NOT_ADOPTED: &str = "not-adopted:";

/// The page of the worktrees of `group` that nobody adopted.
pub(crate) fn page_of_not_adopted(group: &Group) -> Page {
    let asks = match &group.title {
        Some(title) => format!("Adopt a worktree of {title}"),
        None => "Adopt a worktree".to_owned(),
    };
    Page {
        name: Cow::Owned(format!("{NOT_ADOPTED}{}", group.id)),
        asks: Cow::Owned(asks),
    }
}

/// What the palette has of `inbox` on `page`.
pub(crate) fn offers(inbox: &InboxState, page: &Page, now: Timestamp) -> Vec<Offer<InboxCommand>> {
    if *page == Page::EVERYTHING {
        places(inbox, now)
    } else if *page == Page::DISPLAY_OPTIONS {
        display_options(inbox)
    } else if *page == Page::NEW_TAB {
        // The page is about the open workspace, so a line does not say so again.
        let commands = adding::commands(inbox).into_iter();
        let line = |offer| Offer {
            under: THIS_WORKSPACE,
            kind: None,
            beside: String::new(),
            ..offer
        };
        commands.map(line).collect()
    } else if let Some(group) = page.name.strip_prefix(NOT_ADOPTED) {
        not_adopted(inbox, group)
    } else {
        Vec::new()
    }
}

/// Every workspace, session and pull request, whatever the list leaves out: each goes to its tile.
fn places(inbox: &InboxState, now: Timestamp) -> Vec<Offer<InboxCommand>> {
    let listing = Listing {
        within: &Within::Everything,
        filter: Filter::All,
        show: Show::Everything,
        changed_in: ChangedIn::AnyTime,
        ..inbox.listing(&[])
    };
    let arranged = arrange::arranged(&inbox.apart().inbox, listing);
    let mut workspaces = Vec::new();
    let mut sessions = Vec::new();
    let mut pull_requests = Vec::new();
    for (group, items) in &arranged.listed {
        for section in arrange::sections(group, items, listing) {
            for item in &section.items {
                for tile in tiles::of_item(item) {
                    if !tiles::has_no_workspace(tile.row) {
                        workspaces.push(workspace(group, item, &tile, now));
                    }
                    sessions.extend(sessions_of(group, &tile, listing));
                    let rows = tile.opens().iter();
                    pull_requests.extend(rows.filter_map(|row| pull_request(row, &tile)));
                }
            }
        }
    }
    workspaces.extend(sessions);
    workspaces.extend(pull_requests);
    workspaces
}

/// The workspace of `tile`, by the name of its row alone, which is how the app knows it among the ones I opened.
fn workspace(group: &Group, item: &Row, tile: &Tile<'_>, now: Timestamp) -> Offer<InboxCommand> {
    let mut place = tiles::place_of(group, item, tile);
    let name = place.pop().unwrap_or_default();
    let of_changes = tile.opens().iter().flat_map(|row| {
        let branch = row.branch().map(|(branch, _)| branch.to_owned());
        let title = row.pull_request().map(|it| it.title.clone());
        branch.into_iter().chain(title)
    });
    let changed_at = tile.row.changed_at;
    Offer {
        id: tile.row.id.clone(),
        under: "Workspaces",
        kind: None,
        symbol: Some(Symbol::Workspace),
        title: name,
        beside: place.join("/"),
        right: changed_at.map_or_else(String::new, |at| words::age(at, now)),
        mark: None,
        words: of_changes.collect::<Vec<_>>().join(" "),
        command: InboxCommand::GoTo {
            row: RowId::new(&tile.row.id),
        },
        then: Then::Closes,
    }
}

/// What runs in a session, as far as `said` names it.
pub(crate) fn symbol(said: Option<&Session>) -> Symbol {
    match said.and_then(|session| session.agent).map(|it| it.cli) {
        Some(AgentCli::Claude) => Symbol::Claude,
        Some(AgentCli::Unknown) | None => Symbol::Session,
    }
}

/// The sessions of `tile`, each with its workspace and how it stands, as far as the sessions of the machine say.
fn sessions_of(
    group: &Group,
    tile: &Tile<'_>,
    listing: Listing<'_>,
) -> impl Iterator<Item = Offer<InboxCommand>> {
    let row = tile.row;
    row.sessions().map(move |(id, terminal)| {
        let said = listing.said_sessions.and_then(|said| said.get(id));
        let session = view::tile_session(row, id, terminal, listing.said_sessions);
        let stands = session.stands.and_then(|it| it.says);
        let about = [group.title.clone(), session.about];
        Offer {
            id: format!("{}#session:{id}", row.id),
            under: "Sessions",
            kind: None,
            symbol: Some(symbol(said)),
            title: session.name,
            beside: format!("in {}", row.title),
            right: stands.unwrap_or_default().to_owned(),
            mark: None,
            words: about.into_iter().flatten().collect::<Vec<_>>().join(" "),
            command: InboxCommand::GoToSession {
                row: RowId::new(&row.id),
                session: id.clone(),
            },
            then: Then::Closes,
        }
    })
}

/// The pull request of `row`, a repository of `tile`, when it has one.
fn pull_request(row: &Row, tile: &Tile<'_>) -> Option<Offer<InboxCommand>> {
    let pull_request = row.pull_request()?;
    let branch = row.branch().map(|(branch, _)| branch).unwrap_or_default();
    let (author, workspace) = (&pull_request.author, &tile.row.title);
    Some(Offer {
        id: format!("{}#pull-request", row.id),
        under: "Pull requests",
        kind: None,
        symbol: match pull_request.draft {
            true => Some(Symbol::Draft),
            false => Some(Symbol::PullRequest),
        },
        title: pull_request.title.clone(),
        beside: String::new(),
        right: called(row, pull_request),
        mark: match pull_request.checks.map(view::mark) {
            Some(ChecksMark::Passed) => Some(Mark::Passed),
            Some(ChecksMark::Running) => Some(Mark::Running),
            Some(ChecksMark::Failed) => Some(Mark::Failed),
            Some(ChecksMark::NoChecks) | None => None,
        },
        words: format!("{branch} {author} {workspace}"),
        command: InboxCommand::GoToChanges {
            row: RowId::new(&row.id),
        },
        then: Then::Closes,
    })
}

/// How a pull request is called where no heading says its repository: `kp#13` with the code of that, and
/// `widgets #13` without one.
fn called(row: &Row, pull_request: &PullRequest) -> String {
    let reference = arrange::reference(pull_request);
    match row.change_ref() {
        Some(change) if pull_request.code.is_none() => {
            format!("{} {reference}", change.repository.name())
        }
        _ => reference,
    }
}

/// The inbox's lines of Display options, each with the value it has. Choosing one goes to its next value.
fn display_options(inbox: &InboxState) -> Vec<Offer<InboxCommand>> {
    let options = inbox.display();
    let line = |id: &str, title: &str, value: &str, command| Offer {
        id: format!("option:{id}"),
        under: "",
        kind: None,
        symbol: Some(Symbol::Options),
        title: title.to_owned(),
        beside: String::new(),
        right: value.to_owned(),
        mark: None,
        words: String::new(),
        command,
        then: Then::Stays,
    };
    // Any time comes first, and then each window narrower than the one before it.
    let changed_in = match options.changed_in {
        ChangedIn::AnyTime => ChangedIn::LastMonth,
        ChangedIn::LastMonth => ChangedIn::LastWeek,
        ChangedIn::LastWeek => ChangedIn::LastDay,
        ChangedIn::LastDay => ChangedIn::AnyTime,
    };
    let counts = match options.unread_counts {
        UnreadCounts::Pushed => UnreadCounts::Here,
        UnreadCounts::Here => UnreadCounts::Pushed,
    };
    let show = match options.show {
        Show::Everything => Show::WithPullRequest,
        Show::WithPullRequest => Show::Everything,
    };
    vec![
        line(
            "changed-in",
            "Changed in",
            words::changed_in(options.changed_in),
            InboxCommand::ChangeIn { changed_in },
        ),
        line(
            "unread-counts",
            "Unread counts",
            words::unread_counts(options.unread_counts),
            InboxCommand::CountUnread { counts },
        ),
        line(
            "show",
            "Show",
            words::show(options.show),
            InboxCommand::ShowItems { show },
        ),
    ]
}

/// The worktrees of `group` that nobody adopted, by their names. Choosing one adopts it.
fn not_adopted(inbox: &InboxState, group: &str) -> Vec<Offer<InboxCommand>> {
    let worktrees = inbox.apart().behind(group, &[]).into_iter();
    // A search of the inbox that goes on here may have the name of the group in it.
    let of_the_group = inbox.apart().inbox.group(group);
    let of_the_group = of_the_group.and_then(|it| it.title.as_deref());
    let of_the_group = of_the_group.unwrap_or_default();
    let line = |worktree: Worktree| {
        let line = worktree.line;
        let branch = line.branch.unwrap_or_default();
        let is_running = inbox.adoptions().is_running(line.row.as_str());
        Offer {
            id: line.row.as_str().to_owned(),
            under: "",
            kind: None,
            symbol: Some(Symbol::Workspace),
            title: line.name,
            beside: String::new(),
            right: match is_running {
                true => "adopting…".to_owned(),
                false => branch.clone(),
            },
            mark: line.unread.then_some(Mark::Unread),
            words: format!("{of_the_group} {branch}"),
            command: InboxCommand::ChooseWorktree { row: line.row },
            then: Then::Closes,
        }
    };
    worktrees.map(line).collect()
}
