//! The layouts of the panes: what each change makes of one, and what is kept of it.

use komrade_kernel::{SessionId, WorkspaceAddress};
use komrade_workspaces::{
    ChangePanes, ChangePanesError, LONGEST_SESSION_ID, Layouts, LayoutsOutput, MOST_PANES,
    MOST_TABS, PaneId, PaneLayout, PaneLayoutError, PaneLayoutParts, PaneTree, PanesError, Share,
    SplitId, Tab, TabPlace, Way,
};

fn authz() -> WorkspaceAddress {
    "kp/0.19/authz".parse().expect("an address")
}

fn ids(ids: &[&str]) -> Vec<SessionId> {
    ids.iter().map(|id| SessionId::from(*id)).collect()
}

fn session(id: &str) -> Tab {
    Tab::Session { id: id.into() }
}

/// The panes as text: `1[a b] 2[changes]`, each split as `(first 3| second)`, or with `3-` when it is one above the
/// other.
fn drawn(tree: &PaneTree) -> String {
    match tree {
        PaneTree::Pane(pane) => {
            let tabs = pane.tabs.iter().map(|tab| match tab {
                Tab::Session { id } => id.to_string(),
                Tab::Changes => "changes".to_owned(),
            });
            let tabs: Vec<_> = tabs.collect();
            format!("{}[{}]", pane.id.0, tabs.join(" "))
        }
        PaneTree::Split(split) => {
            let line = match split.direction {
                komrade_workspaces::Direction::Across => '|',
                komrade_workspaces::Direction::Down => '-',
            };
            let (first, second) = (drawn(&split.first), drawn(&split.second));
            format!("({first} {}{line} {second})", split.id.0)
        }
    }
}

/// The layout of one workspace, whose client sees the sessions `sees`.
struct Window {
    layouts: Layouts,
    sees: Vec<SessionId>,
}

impl Window {
    fn seeing(sees: &[&str]) -> Self {
        Self {
            layouts: Layouts::default(),
            sees: ids(sees),
        }
    }

    fn change(&mut self, change: ChangePanes) -> Result<String, ChangePanesError> {
        let (layout, _) = self.layouts.change(&authz(), change)?;
        Ok(drawn(layout.root()))
    }

    fn place(&mut self, tab: Tab, at: TabPlace) -> Result<String, ChangePanesError> {
        let sessions = self.sees.clone();
        self.change(ChangePanes::Place { sessions, tab, at })
    }

    fn close(&mut self, tab: Tab) -> Result<String, ChangePanesError> {
        let sessions = self.sees.clone();
        self.change(ChangePanes::Close { sessions, tab })
    }

    fn now(&self) -> String {
        let layout = self.layouts.all().next().expect("a layout");
        drawn(layout.root())
    }
}

fn last_in(pane: u64) -> TabPlace {
    TabPlace::In {
        pane: PaneId(pane),
        before: None,
    }
}

fn beside(pane: u64, way: Way) -> TabPlace {
    TabPlace::Beside {
        pane: PaneId(pane),
        way,
    }
}

fn refused(error: PanesError) -> Result<String, ChangePanesError> {
    Err(ChangePanesError::Refused { error })
}

#[test]
fn a_tab_goes_into_a_pane_or_makes_one() {
    let mut window = Window::seeing(&["a", "b"]);

    let steps = [
        window.place(Tab::Changes, last_in(1)),
        window.place(session("b"), beside(1, Way::Right)),
        window.place(Tab::Changes, beside(2, Way::Up)),
        window.place(session("a"), beside(4, Way::Left)),
        window.place(
            session("b"),
            TabPlace::In {
                pane: PaneId(6),
                before: Some(session("a")),
            },
        ),
        window.place(session("a"), TabPlace::BesideAll { way: Way::Down }),
    ];

    let steps: Vec<_> = steps.into_iter().map(|it| it.expect("changed")).collect();
    assert_eq!(
        steps,
        [
            "1[a b changes]",
            "(1[a changes] 3| 2[b])",
            "(1[a] 3| (4[changes] 5- 2[b]))",
            // Pane 1 had this tab alone, so it is gone, and the split that it was in.
            "((6[a] 7| 4[changes]) 5- 2[b])",
            "(6[b a] 7| 4[changes])",
            "((6[b] 7| 4[changes]) 9- 8[a])",
        ]
    );
}

#[test]
fn the_only_tab_of_a_pane_stays_when_it_is_moved_beside_it() {
    let mut window = Window::seeing(&["a"]);

    assert_eq!(
        window.place(session("a"), beside(1, Way::Left)).as_deref(),
        Ok("1[a]")
    );
    let everywhere = TabPlace::BesideAll { way: Way::Left };
    assert_eq!(
        window.place(session("a"), everywhere).as_deref(),
        Ok("1[a]")
    );
}

#[test]
fn a_session_that_nobody_placed_is_where_every_window_shows_it() {
    let mut window = Window::seeing(&["a", "b"]);
    window
        .place(session("b"), beside(1, Way::Right))
        .expect("changed");

    // `a` is not there any more, as far as this window knows, so the first pane with one that is there is the second.
    window.sees = ids(&["b", "c"]);
    let placed = window.place(Tab::Changes, last_in(2));

    assert_eq!(placed.as_deref(), Ok("(1[a] 3| 2[b c changes])"));
}

#[test]
fn what_a_client_does_not_see_is_neither_lost_nor_closed() {
    let mut window = Window::seeing(&["a", "b"]);
    window.place(Tab::Changes, last_in(1)).expect("changed");
    window.sees = ids(&[]);

    let closed = window.close(Tab::Changes);

    assert_eq!(closed.as_deref(), Ok("1[a b]"));
    let layout = window.layouts.all().next().expect("a layout");
    assert!(layout.closed().is_empty());
}

#[test]
fn a_closed_session_comes_back_only_when_i_open_it() {
    let mut window = Window::seeing(&["a", "b"]);

    let closed = window.close(session("a"));
    let another = window.place(Tab::Changes, last_in(1));
    let opened = window.place(session("a"), last_in(1));

    assert_eq!(closed.as_deref(), Ok("1[b]"));
    assert_eq!(another.as_deref(), Ok("1[b changes]"));
    assert_eq!(opened.as_deref(), Ok("1[b changes a]"));
}

#[test]
fn a_pane_that_is_gone_is_refused_and_its_number_is_never_given_again() {
    let mut window = Window::seeing(&["a", "b"]);
    window
        .place(session("b"), beside(1, Way::Right))
        .expect("changed");
    window.place(session("b"), last_in(1)).expect("changed");
    let share = Share::new(300_000).expect("a share");

    let into = window.place(session("b"), last_in(2));
    let shared = window.change(ChangePanes::Share {
        split: SplitId(3),
        share,
    });
    // As it is after a restart: what was kept is all there is.
    let kept: Vec<_> = window.layouts.all().cloned().collect();
    window.layouts = Layouts::holding(kept);
    let again = window.place(session("b"), beside(1, Way::Right));

    assert_eq!(into, refused(PanesError::UnknownPane { pane: PaneId(2) }));
    assert_eq!(
        shared,
        refused(PanesError::UnknownSplit { split: SplitId(3) })
    );
    assert_eq!(again.as_deref(), Ok("(1[a] 5| 4[b])"));
}

#[test]
fn a_session_that_ended_leaves_and_no_client_that_is_behind_names_it_again() {
    let mut window = Window::seeing(&["a", "b", "c"]);
    window
        .place(session("b"), beside(1, Way::Right))
        .expect("changed");
    window.close(session("c")).expect("changed");

    window.layouts.session_ended("b".into());
    window.layouts.session_ended("c".into());
    let after = window.now();
    let placed = window.place(session("b"), last_in(1));
    let closed = window.close(session("c"));
    let changes = window.place(Tab::Changes, last_in(1));

    assert_eq!(after, "1[a]");
    let session = SessionId::from("b");
    assert_eq!(placed, Err(ChangePanesError::SessionEnded { session }));
    assert_eq!(closed.as_deref(), Ok("1[a]"));
    assert_eq!(changes.as_deref(), Ok("1[a changes]"));
    let layout = window.layouts.all().next().expect("a layout");
    assert!(layout.closed().is_empty());
}

#[test]
fn a_broken_client_does_not_fill_the_archive() {
    let mut window = Window::seeing(&[]);
    for number in 0..MOST_PANES {
        let tab = session(&format!("s{number}"));
        let way = TabPlace::BesideAll { way: Way::Right };
        window.place(tab, way).expect("there is room");
    }
    let before = window.now();

    let pane = window.place(Tab::Changes, TabPlace::BesideAll { way: Way::Right });
    let long = "x".repeat(LONGEST_SESSION_ID + 1);
    let id = window.close(session(&long));
    window.sees = (0..MOST_TABS)
        .map(|number| SessionId::from(format!("t{number}")))
        .collect();
    let tabs = window.close(Tab::Changes);

    assert_eq!(pane, refused(PanesError::TooManyPanes { most: MOST_PANES }));
    let (length, longest) = (long.len(), LONGEST_SESSION_ID);
    assert_eq!(
        id,
        refused(PanesError::SessionIdTooLong { length, longest })
    );
    assert_eq!(tabs, refused(PanesError::TooManyTabs { most: MOST_TABS }));
    assert_eq!(window.now(), before);
}

#[test]
fn one_save_of_a_layout_runs_at_a_time_and_the_newest_waits() {
    let mut layouts = Layouts::default();
    let place = |layouts: &mut Layouts, id: &str| {
        let change = ChangePanes::Place {
            sessions: Vec::new(),
            tab: session(id),
            at: last_in(1),
        };
        layouts.change(&authz(), change).expect("changed")
    };

    let (first, saved_at_once) = place(&mut layouts, "a");
    let (second, waits) = place(&mut layouts, "b");
    let (third, _) = place(&mut layouts, "c");
    let (_, unchanged) = place(&mut layouts, "c");
    let next = layouts.saved(&authz());
    let last = layouts.saved(&authz());

    assert_eq!(
        saved_at_once,
        [
            LayoutsOutput::Changed(first.clone()),
            LayoutsOutput::Save(first)
        ]
    );
    assert_eq!(waits, [LayoutsOutput::Changed(second)]);
    assert_eq!(unchanged, []);
    assert_eq!(next, Some(LayoutsOutput::Save(third)));
    assert_eq!(last, None);
}

#[test]
fn a_workspace_that_was_removed_takes_its_layout_along() {
    let mut window = Window::seeing(&["a"]);
    window.place(Tab::Changes, last_in(1)).expect("changed");
    window.close(Tab::Changes).expect("changed");

    let removed = window.layouts.workspace_removed(&authz());

    assert_eq!(removed, Some(LayoutsOutput::Removed(authz())));
    assert_eq!(window.layouts.all().count(), 0);
    assert_eq!(window.layouts.saved(&authz()), None);
    assert_eq!(window.layouts.workspace_removed(&authz()), None);
}

#[test]
fn layouts_that_were_not_read_are_not_changed() {
    let mut layouts = Layouts::not_read("the disk is gone".into());
    let change = ChangePanes::Close {
        sessions: Vec::new(),
        tab: Tab::Changes,
    };

    let reason = "the disk is gone".to_owned();
    assert_eq!(
        layouts.change(&authz(), change),
        Err(ChangePanesError::NotRead { reason })
    );
}

#[test]
fn what_no_change_makes_is_no_layout() {
    let default = || PaneLayout::new(authz()).into_parts();
    let tabs = |tabs: Vec<Tab>| {
        PaneTree::Pane(komrade_workspaces::Pane {
            id: PaneId(1),
            tabs,
        })
    };
    let split = |first: PaneTree, second: PaneTree| {
        PaneTree::Split(Box::new(komrade_workspaces::Split {
            id: SplitId(2),
            direction: komrade_workspaces::Direction::Down,
            share: Share::new(1).expect("a share"),
            first,
            second,
        }))
    };
    let made = |parts: PaneLayoutParts| PaneLayout::from_parts(parts).map(PaneLayout::into_parts);

    let given = PaneLayoutParts {
        next: 1,
        ..default()
    };
    let twice = PaneLayoutParts {
        root: split(tabs(vec![Tab::Changes]), tabs(vec![session("a")])),
        next: 3,
        ..default()
    };
    let shown_twice = PaneLayoutParts {
        root: tabs(vec![session("a"), session("a")]),
        ..default()
    };
    let closed_too = PaneLayoutParts {
        root: tabs(vec![session("a")]),
        closed: ["a".into()].into(),
        ..default()
    };
    let empty = PaneLayoutParts {
        root: split(
            tabs(vec![Tab::Changes]),
            PaneTree::Pane(komrade_workspaces::Pane {
                id: PaneId(3),
                tabs: Vec::new(),
            }),
        ),
        next: 4,
        ..default()
    };

    assert_eq!(made(default()), Ok(default()));
    assert_eq!(
        made(given),
        Err(PaneLayoutError::NumberNotGivenYet { id: 1, next: 1 })
    );
    assert_eq!(made(twice), Err(PaneLayoutError::NumberTwice { id: 1 }));
    assert_eq!(made(shown_twice), Err(PaneLayoutError::TabTwice));
    assert_eq!(made(closed_too), Err(PaneLayoutError::TabTwice));
    assert_eq!(
        made(empty),
        Err(PaneLayoutError::EmptyPane { pane: PaneId(3) })
    );
}

#[test]
fn what_was_read_after_all_names_no_session_that_ended_or_had_no_record() {
    let mut window = Window::seeing(&["a", "b", "c"]);
    window.close(session("a")).expect("changed");
    let kept: Vec<_> = window.layouts.all().cloned().collect();
    let mut layouts = Layouts::not_read("the disk is gone".into());

    let recorded = layouts.sessions_recorded(ids(&["b", "c", "d"]).into_iter().collect());
    let ended = layouts.session_ended("c".into());
    let outputs = layouts.read_again(kept.clone());

    assert_eq!((recorded, ended), (vec![], vec![]));
    assert_eq!(outputs.first(), Some(&LayoutsOutput::Read(kept)));
    assert_eq!(layouts.why_not_read(), None);
    let layout = layouts.all().next().expect("a layout");
    assert_eq!(drawn(layout.root()), "1[b]");
    assert!(layout.closed().is_empty());
}
