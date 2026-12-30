//! Scenarios about the heads that review's clones keep: when review asks for them, and which it lets go of.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use common::{HEAD, NEXT_HEAD, Scene};
use komrade_review::{
    BaseRead, BranchName, ChangeDiff, ChangeHead, ChangeId, ChangeMarks, CommitId, CommitRange,
    Input, KeptReviewLog, LastVerdict, ListedReviewLog, ListedReviewLogs, LoadedChangeMarks,
    Looked, Output, Request, Review, ReviewLogSummary, Ticket, Verdict,
};

const MERGE_BASE: &str = "0000000000000000000000000000000000000000";

fn commit(digit: char) -> CommitId {
    CommitId::new(&digit.to_string().repeat(40)).unwrap()
}

fn head(id: &str) -> CommitId {
    CommitId::new(id).unwrap()
}

fn range(head: &CommitId) -> CommitRange {
    CommitRange {
        base: CommitId::new(MERGE_BASE).unwrap(),
        head: head.clone(),
    }
}

fn loaded(marks: Vec<ChangeMarks>, not_read: Vec<ChangeId>) -> Input {
    Input::ChangeMarksLoaded(LoadedChangeMarks { marks, not_read })
}

/// The repositories whose clone review asks for its heads, among what it returned.
fn listed(outputs: &[Output]) -> Vec<String> {
    let listed = outputs.iter().filter_map(|output| match output {
        Output::ListHeads { repository } => Some(repository.to_string()),
        _ => None,
    });
    listed.collect()
}

/// The heads that review lets go of, among what it returned.
fn let_go(outputs: &[Output]) -> Vec<CommitId> {
    let let_go = outputs.iter().filter_map(|output| match output {
        Output::LetGoOfHeads { heads, .. } => Some(heads.clone()),
        _ => None,
    });
    let_go.flatten().collect()
}

/// Review that nothing was said to, and what it returns at each input, a minute after the last.
struct Stage {
    scene: Scene,
    review: Review,
    minute: i64,
}

impl Stage {
    fn new() -> Self {
        let mut stage = Self::with_logs_unlisted();
        stage.logs(Vec::new(), 0);
        stage
    }

    fn with_logs_unlisted() -> Self {
        Self {
            scene: Scene::new(),
            review: Review::new(Scene::config()),
            minute: 0,
        }
    }

    /// The store keeps `logs`, and `nameless` ones besides.
    fn logs(&mut self, logs: Vec<ListedReviewLog>, nameless: usize) -> Vec<Output> {
        let listed = ListedReviewLogs { logs, nameless };
        let listed = Input::ReviewLogsListed(listed);
        self.review.handle(listed, self.scene.at(self.minute))
    }

    fn handle(&mut self, input: Input) -> Vec<Output> {
        self.minute += 1;
        self.review.handle(input, self.scene.at(self.minute))
    }

    fn one(&self) -> ChangeId {
        self.scene.change(&self.scene.widgets(), "feature/one")
    }

    /// Every checkout is found: the one of `feature/one`.
    fn found(&mut self) -> Vec<Output> {
        let checkout = self.scene.checkout(&self.scene.widgets(), "feature/one");
        self.handle(self.scene.stated(self.minute, vec![checkout]))
    }

    /// The forge says which pull requests are open: the one of `feature/one`, at [`HEAD`].
    fn delivered(&mut self) -> Vec<Output> {
        let widgets = self.scene.widgets();
        let open = self.scene.pull_request(&widgets, 1, "feature/one", "main");
        self.handle(Input::Delivered(self.scene.delivery(vec![open])))
    }

    fn heads(&mut self, heads: &[CommitId]) -> Vec<Output> {
        self.handle(Input::HeadsListed {
            repository: self.scene.widgets(),
            heads: heads.to_vec(),
        })
    }
}

#[test]
fn heads_that_no_mark_names_and_no_change_is_at_go_and_all_others_stay() {
    let mut stage = Stage::new();
    let gone = stage.scene.change(&stage.scene.widgets(), "feature/gone");
    let marks = vec![
        ChangeMarks::new(stage.one(), Some(commit('a')), None),
        // Its marks are still kept, though the change is not there.
        ChangeMarks::new(gone, Some(commit('b')), None),
    ];
    stage.handle(loaded(marks, Vec::new()));
    stage.found();
    stage.delivered();
    stage.handle(Input::ChangeFollowersChanged {
        change: stage.one(),
        unread: ChangeHead::Pushed,
        followers: 1,
    });
    let seen = head(HEAD);
    stage.handle(Input::Fetched {
        change: stage.one(),
        which: ChangeHead::Pushed,
        against: BranchName::new("main").unwrap(),
        range: range(&seen),
        base: BaseRead::Done,
        diff: ChangeDiff {
            commits: Vec::new(),
            patch: String::new(),
        },
        counted: Vec::new(),
    });
    stage.handle(Input::Requested {
        id: Ticket::new(1),
        request: Request::MarkSeen {
            change: stage.one(),
            seen: range(&seen),
        },
    });
    // Pushed again: what I saw is at the mark alone now, and the new head is on its way.
    let widgets = stage.scene.widgets();
    let mut pushed = stage.scene.pull_request(&widgets, 1, "feature/one", "main");
    pushed.head_commit = head(NEXT_HEAD);
    stage.handle(Input::Delivered(stage.scene.delivery(vec![pushed])));

    let nothing_needs = [commit('d'), commit('e')];
    let needed = [commit('a'), commit('b'), seen, head(NEXT_HEAD)];
    let outputs = stage.heads(&[needed.as_slice(), &nothing_needs].concat());

    assert_eq!(let_go(&outputs), nothing_needs);
    assert_eq!(let_go(&stage.heads(&needed)), []);
}

#[test]
fn a_clone_is_asked_once_in_a_run_and_not_before_review_can_tell_what_is_gone() {
    let mut stage = Stage::new();
    let delivered = stage.delivered();
    let mut a_part = stage.scene.stated(0, Vec::new());
    if let Input::BranchesStated { stated, .. } = &mut a_part {
        stated.looked = Looked::NotEverywhere;
    }
    let looked_at_a_part = stage.handle(a_part);
    let found = stage.found();
    let marks_known = stage.handle(loaded(Vec::new(), Vec::new()));
    let again = stage.delivered();

    assert_eq!(listed(&delivered), [] as [&str; 0]);
    assert_eq!(listed(&looked_at_a_part), [] as [&str; 0]);
    assert_eq!(
        listed(&found),
        [] as [&str; 0],
        "the marks are not loaded yet"
    );
    assert_eq!(listed(&marks_known), [stage.scene.widgets().to_string()]);
    assert_eq!(listed(&again), [] as [&str; 0]);
}

#[test]
fn a_clone_keeps_all_its_heads_while_a_mark_of_its_repository_could_not_be_read() {
    let mut stage = Stage::new();
    let not_read = stage.one();
    stage.handle(loaded(Vec::new(), vec![not_read]));
    stage.found();
    assert_eq!(listed(&stage.delivered()), [] as [&str; 0]);

    let mut stage = Stage::new();
    stage.handle(Input::ChangeMarksNotLoaded);
    stage.found();
    assert_eq!(listed(&stage.delivered()), [] as [&str; 0]);
}

#[test]
fn the_head_of_a_review_whose_diff_was_too_large_stays_and_all_do_while_a_log_is_not_known() {
    let logs = |stage: &Stage, says| {
        vec![ListedReviewLog {
            log: KeptReviewLog {
                change: stage.one(),
                gone_since: None,
            },
            says,
        }]
    };
    let mut stage = Stage::with_logs_unlisted();
    stage.handle(loaded(Vec::new(), Vec::new()));
    stage.found();
    assert_eq!(listed(&stage.delivered()), <[String; 0]>::default());
    let unread = logs(&stage, None);
    for (logs, nameless) in [(Vec::new(), 1), (unread, 0)] {
        assert_eq!(
            listed(&stage.logs(logs, nameless)),
            <[String; 0]>::default()
        );
    }

    let says = ReviewLogSummary {
        heads: [commit('a')].into(),
        // What came after my last verdict is counted from its commit.
        last_verdict: Some(LastVerdict {
            verdict: Verdict::Approve,
            head: commit('c'),
            at: stage.scene.at(0),
        }),
        ..ReviewLogSummary::default()
    };
    let logs = logs(&stage, Some(says));
    assert_eq!(listed(&stage.logs(logs, 0)).len(), 1);
    let gone = let_go(&stage.heads(&[commit('a'), commit('b'), commit('c')]));
    assert_eq!(gone, [commit('b')]);
}

#[test]
fn heads_that_are_listed_when_review_cannot_tell_any_more_stay_and_are_asked_for_again() {
    let mut stage = Stage::new();
    stage.handle(loaded(Vec::new(), Vec::new()));
    stage.found();
    assert_eq!(listed(&stage.delivered()).len(), 1);
    let mut looks_in_a_new_place = stage.scene.stated(stage.minute, Vec::new());
    if let Input::BranchesStated { stated, .. } = &mut looks_in_a_new_place {
        stated.looked = Looked::NotEverywhere;
    }
    stage.handle(looks_in_a_new_place);

    let too_early = stage.heads(&[commit('d')]);
    let found_again = stage.found();

    assert_eq!(let_go(&too_early), []);
    assert_eq!(listed(&found_again).len(), 1);
}
