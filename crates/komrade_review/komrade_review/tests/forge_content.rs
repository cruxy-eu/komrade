//! Scenarios about what a forge says of a pull request in full: when it is asked, and what its followers are told.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use common::{HEAD, NEXT_HEAD, Scene};
use komrade_review::{
    ChangeHead, ChangeId, ChangeUpdate, CheckCounts, Checks, CommitId, ContentError, ContentNow,
    FeedError, ForgeChecks, ForgeContent, ForgeSwitch, Happened, Input, KeptContent, KnownContent,
    LastSaid, LongText, Opened, Output, PullRequestId, PullRequestSummary, Request, Review, Shown,
    TextLimits, Ticket, Timeline, TimelineEntry, Timestamp,
};

/// Review whose forge has pull request 1 of `feature/one` and 2 of `feature/two`.
struct Stage {
    scene: Scene,
    review: Review,
    minutes: i64,
}

impl Stage {
    fn new(config: komrade_review::ReviewConfig) -> Self {
        let mut stage = Self {
            scene: Scene::new(),
            review: Review::new(config),
            minutes: 0,
        };
        let both = vec![stage.pull_request(1), stage.pull_request(2)];
        stage.deliver(both);
        stage
    }

    fn change(&self, number: u64) -> ChangeId {
        self.scene.change(&self.scene.widgets(), branch(number))
    }

    fn pull_request(&self, number: u64) -> PullRequestSummary {
        self.scene
            .pull_request(&self.scene.widgets(), number, branch(number), "main")
    }

    /// Takes `input` a minute after the last one.
    fn handle(&mut self, input: Input) -> Vec<Output> {
        self.minutes += 1;
        self.review.handle(input, self.scene.at(self.minutes))
    }

    fn deliver(&mut self, pull_requests: Vec<PullRequestSummary>) -> Vec<Output> {
        let delivery = self.scene.delivery(pull_requests);
        self.handle(Input::Delivered(delivery))
    }

    fn follow(&mut self, number: u64, followers: u32) -> Vec<Output> {
        let change = self.change(number);
        self.handle(Input::ChangeFollowersChanged {
            change,
            unread: ChangeHead::Pushed,
            followers,
        })
    }

    fn refresh(&mut self) -> Vec<Output> {
        self.handle(Input::Requested {
            id: Ticket::new(1),
            request: Request::Refresh { repository: None },
        })
    }

    fn answer(&mut self, number: u64, answer: Result<ForgeContent, ContentError>) -> Vec<Output> {
        let pull_request = self.pull_request(number).id();
        self.handle(Input::ContentRead {
            pull_request,
            answer,
        })
    }

    fn now(&self) -> Timestamp {
        self.scene.at(self.minutes)
    }

    /// How the content of the pull request stands for somebody who starts to follow it now.
    fn content(&self, number: u64) -> Option<ContentNow> {
        let content = self
            .review
            .content(&self.change(number), ChangeHead::Pushed);
        content.expect("it is known").on_forge
    }
}

fn branch(number: u64) -> &'static str {
    match number {
        1 => "feature/one",
        _ => "feature/two",
    }
}

/// The numbers of the pull requests whose content the forge is asked for.
fn asked(outputs: &[Output]) -> Vec<u64> {
    let asked = outputs.iter().filter_map(|output| match output {
        Output::ReadContent { host, pull_request } => {
            assert_eq!(*host, Scene::host());
            Some(pull_request.number.get())
        }
        _ => None,
    });
    asked.collect()
}

/// What the followers are told of the content, one after the other.
fn told(outputs: &[Output]) -> Vec<Option<ContentNow>> {
    let told = outputs.iter().filter_map(|output| match output {
        Output::PublishChange {
            update: ChangeUpdate::OnForge { now, .. },
            ..
        } => Some(now.clone()),
        _ => None,
    });
    told.collect()
}

fn says(text: &str) -> ForgeContent {
    ForgeContent {
        head_commit: CommitId::new(HEAD).unwrap(),
        opened: Opened {
            by: None,
            at: Timestamp::UNIX_EPOCH,
        },
        description: LongText::whole(text),
        checks: ForgeChecks::NotSaid,
        timeline: Timeline::default(),
    }
}

/// The text and the moment of what the forge last said.
fn last(now: Option<&ContentNow>) -> Option<(String, Timestamp)> {
    let known = match now? {
        ContentNow::Reading { known } | ContentNow::NotRead { known, .. } => known.as_ref()?,
        ContentNow::Read(known) => known,
    };
    let text = known.content().description.text.clone().into_string();
    Some((text, known.at()))
}

fn unreachable() -> FeedError {
    FeedError::Unreachable {
        reason: "timed out".into(),
    }
}

#[test]
fn the_first_follower_has_the_forge_asked_and_every_follower_is_told_what_it_said() {
    let mut stage = Stage::new(Scene::config());

    let first = stage.follow(1, 1);
    assert_eq!(asked(&first), [1]);
    assert_eq!(told(&first), [], "a snapshot says that it is on its way");
    assert_eq!(stage.content(1), Some(ContentNow::Reading { known: None }));
    assert_eq!(asked(&stage.follow(1, 2)), [] as [u64; 0]);

    let answered = stage.answer(1, Ok(says("It stops.")));

    let told = told(&answered);
    let [Some(ContentNow::Read(known))] = told.as_slice() else {
        panic!("it was read, and told once");
    };
    assert_eq!(known.content(), &says("It stops."));
    assert_eq!(known.at(), stage.now());
    assert_eq!(stage.content(1), Some(ContentNow::Read(known.clone())));
}

#[test]
fn a_moved_head_other_checks_a_comment_and_a_refresh_have_it_read_again_and_nothing_else_does() {
    let mut stage = Stage::new(Scene::config());
    stage.follow(1, 1);
    stage.answer(1, Ok(says("It stops.")));
    let read_at = stage.now();
    let mut now = stage.pull_request(1);
    let two = stage.pull_request(2);

    now.title = "another title".into();
    assert_eq!(
        asked(&stage.deliver(vec![now.clone(), two.clone()])),
        [] as [u64; 0]
    );

    now.head_commit = CommitId::new(NEXT_HEAD).unwrap();
    let moved = stage.deliver(vec![now.clone(), two.clone()]);
    assert_eq!(asked(&moved), [1]);
    let told = told(&moved);
    let [reading] = told.as_slice() else {
        panic!("it is told once");
    };
    assert!(matches!(reading, Some(ContentNow::Reading { .. })));
    let before = Some(("It stops.".to_owned(), read_at));
    assert_eq!(last(reading.as_ref()), before, "it stays until then");
    stage.answer(1, Ok(says("It goes on.")));

    let one_failed = Checks::Counted(CheckCounts {
        failed: 1,
        ..CheckCounts::default()
    });
    now.checks = one_failed;
    let mut other = two;
    other.checks = one_failed;
    assert_eq!(asked(&stage.deliver(vec![now.clone(), other.clone()])), [1]);
    stage.answer(1, Ok(says("It goes on.")));

    now.updated_at = stage.now();
    let commented = vec![now, other];
    assert_eq!(asked(&stage.deliver(commented.clone())), [1]);
    stage.answer(1, Ok(says("It goes on.")));
    assert_eq!(asked(&stage.deliver(commented)), [] as [u64; 0]);

    assert_eq!(asked(&stage.refresh()), [1]);
}

#[test]
fn while_a_question_is_with_the_forge_the_next_one_waits_and_only_a_head_that_moved_needs_it() {
    let mut stage = Stage::new(Scene::config());
    stage.follow(1, 1);

    assert_eq!(asked(&stage.refresh()), [] as [u64; 0]);
    let answered = stage.answer(1, Ok(says("It stops.")));
    assert_eq!(asked(&answered), [] as [u64; 0], "it is as good");

    stage.refresh();
    let mut moved = stage.pull_request(1);
    moved.head_commit = CommitId::new(NEXT_HEAD).unwrap();
    assert_eq!(asked(&stage.deliver(vec![moved])), [] as [u64; 0]);
    let answered = stage.answer(1, Ok(says("It stops.")));
    assert_eq!(asked(&answered), [1], "the answer may be of the old head");
    assert_eq!(told(&answered).len(), 1);
}

#[test]
fn a_forge_that_does_not_say_it_leaves_what_it_said_and_is_asked_again_once_it_delivers() {
    let mut stage = Stage::new(Scene::config());
    stage.follow(1, 1);
    stage.answer(1, Ok(says("It stops.")));
    let read_at = stage.now();
    stage.refresh();

    let error = ContentError::NotAnswered {
        error: unreachable(),
    };
    let failed = stage.answer(1, Err(error.clone()));

    assert_eq!(asked(&failed), [] as [u64; 0], "it is not asked in a loop");
    let now = stage.content(1);
    let Some(ContentNow::NotRead { error: why, .. }) = &now else {
        panic!("it was not read");
    };
    assert_eq!(*why, error);
    assert_eq!(last(now.as_ref()), Some(("It stops.".into(), read_at)));
    let both = vec![stage.pull_request(1), stage.pull_request(2)];
    assert_eq!(asked(&stage.deliver(both)), [1]);
    stage.answer(1, Err(error));
    assert_eq!(asked(&stage.refresh()), [1]);
}

#[test]
fn what_the_forge_said_is_told_once_and_a_delivery_that_changes_nothing_tells_nothing_of_it() {
    let last = |outputs: &[Output]| {
        let last = outputs.iter().filter_map(|output| match output {
            Output::PublishChange {
                update: ChangeUpdate::OnForge { last, .. },
                ..
            } => Some(*last),
            _ => None,
        });
        last.collect::<Vec<_>>()
    };
    let mut stage = Stage::new(Scene::config());
    stage.follow(1, 1);
    let answered = stage.answer(1, Ok(says("It stops.")));
    assert_eq!(last(&answered), [LastSaid::Another]);

    let both = vec![stage.pull_request(1), stage.pull_request(2)];
    assert_eq!(last(&stage.deliver(both)), []);
    assert_eq!(last(&stage.refresh()), [LastSaid::AsBefore]);
    let the_same = stage.answer(1, Ok(says("It stops.")));
    assert_eq!(last(&the_same), [LastSaid::AsBefore]);
    stage.refresh();
    let another = stage.answer(1, Ok(says("It goes on.")));
    assert_eq!(last(&another), [LastSaid::Another]);
}

#[test]
fn a_text_that_is_too_long_is_cut_at_a_character_and_says_so() {
    let limits = TextLimits {
        description: 4,
        entry: 3,
    };
    let mut stage = Stage::new(Scene::config().with_texts_up_to(limits));
    let comment = |text: LongText| Happened::Comment {
        text,
        url: "https://example.com/c".into(),
    };
    let at = stage.now();
    let entry = |text: &str| TimelineEntry {
        by: None,
        at,
        what: comment(LongText::whole(text)),
    };
    let mut content = says("héé, it stops");
    content.timeline.entries = vec![entry("why"), entry("why?")];
    stage.follow(1, 1);
    stage.answer(1, Ok(content));

    let Some(ContentNow::Read(known)) = stage.content(1) else {
        panic!("it was read");
    };
    let cut = |text: &str| LongText {
        shown: Shown::Cut,
        ..LongText::whole(text)
    };
    assert_eq!(known.content().description, cut("hé"));
    let entries = known.content().timeline.entries.iter();
    let texts: Vec<_> = entries.map(|it| it.what.clone()).collect();
    assert_eq!(
        texts,
        [comment(LongText::whole("why")), comment(cut("why"))]
    );
}

#[test]
fn a_forge_that_is_off_is_not_asked_and_is_once_it_is_on_again() {
    let mut stage = Stage::new(Scene::config());
    let switched = |switch| Input::ForgeSwitched {
        host: Scene::host(),
        switch,
    };
    stage.handle(switched(ForgeSwitch::Off));

    assert_eq!(asked(&stage.follow(1, 1)), [] as [u64; 0]);
    assert_eq!(asked(&stage.refresh()), [] as [u64; 0]);
    let off = ContentError::NotAnswered {
        error: FeedError::SwitchedOff,
    };
    let not_read = ContentNow::NotRead {
        error: off,
        known: None,
    };
    assert_eq!(stage.content(1), Some(not_read));

    assert_eq!(asked(&stage.handle(switched(ForgeSwitch::On))), [1]);
    stage.answer(1, Ok(says("It stops.")));
    stage.handle(switched(ForgeSwitch::Off));
    let on_again = stage.handle(switched(ForgeSwitch::On));
    assert_eq!(asked(&on_again), [1], "it may say something else by now");
}

#[test]
fn a_change_with_no_pull_request_has_none_and_asks_nobody() {
    let mut stage = Stage::new(Scene::config());
    let widgets = stage.scene.widgets();
    let three = stage.scene.checkout(&widgets, "feature/three");
    let stated = stage.scene.stated(5, vec![three]);
    stage.handle(stated);
    let change = stage.scene.change(&widgets, "feature/three");

    let followed = stage.handle(Input::ChangeFollowersChanged {
        change: change.clone(),
        unread: ChangeHead::Pushed,
        followers: 1,
    });

    assert_eq!(asked(&followed), [] as [u64; 0]);
    let content = stage.review.content(&change, ChangeHead::Pushed);
    assert_eq!(content.expect("it is known").on_forge, None);
}

#[test]
fn what_was_read_is_there_at_once_for_the_ones_that_were_followed_last() {
    let mut stage = Stage::new(Scene::config().keeping_contents(1));
    for number in [1, 2] {
        stage.follow(number, 1);
        stage.answer(number, Ok(says("It stops.")));
        stage.follow(number, 0);
    }

    assert_eq!(last(stage.content(1).as_ref()), None, "2 came after it");
    assert!(last(stage.content(2).as_ref()).is_some());

    assert_eq!(asked(&stage.follow(2, 1)), [2], "it is read again");
    assert!(last(stage.content(2).as_ref()).is_some());
    // An answer about one that was let go is of no use to anybody.
    assert_eq!(told(&stage.answer(1, Ok(says("Late.")))), []);
    assert_eq!(last(stage.content(1).as_ref()), None);
}

/// What the store is told, one after the other: `load 1`, `save 1`, `remove 1`.
fn stored(outputs: &[Output]) -> Vec<String> {
    let stored = outputs.iter().filter_map(|output| match output {
        Output::LoadKnownContent { pull_request } => {
            Some(format!("load {}", pull_request.number.get()))
        }
        Output::SaveKnownContent(known) => {
            Some(format!("save {}", known.pull_request().number.get()))
        }
        Output::NoteSaidAgain { kept, .. } => {
            Some(format!("again {}", kept.pull_request.number.get()))
        }
        Output::RemoveKnownContent(pull_request) => {
            Some(format!("remove {}", pull_request.number.get()))
        }
        _ => None,
    });
    stored.collect()
}

#[test]
fn what_was_kept_is_shown_until_the_forge_says_more_and_never_over_that() {
    let mut stage = Stage::new(Scene::config());
    let id = stage.pull_request(1).id();
    let at = stage.now();
    let kept = KnownContent::new(id.clone(), at, says("It stops."));
    let listed = KeptContent {
        pull_request: id.clone(),
        at,
    };
    stage.handle(Input::KnownContentListed { kept: vec![listed] });
    let loaded = |id: &PullRequestId, content: Option<&KnownContent>| Input::KnownContentLoaded {
        pull_request: id.clone(),
        content: content.cloned().map(Box::new),
    };

    let followed = stage.follow(1, 1);
    assert_eq!(stored(&followed), ["load 1"]);
    assert_eq!(asked(&followed), [1], "the forge is asked at the same time");
    let told = told(&stage.handle(loaded(&id, Some(&kept))));
    let [Some(ContentNow::Reading { known })] = told.as_slice() else {
        panic!("it is told once, and still on its way");
    };
    assert_eq!(known.as_deref(), Some(&kept));

    assert_eq!(
        stored(&stage.answer(1, Ok(says("It goes on.")))),
        ["save 1"]
    );
    stage.handle(loaded(&id, Some(&kept)));
    let (text, _) = last(stage.content(1).as_ref()).expect("it is known");
    assert_eq!(text, "It goes on.");
    assert_eq!(stored(&stage.follow(1, 0)), [] as [&str; 0]);
    assert_eq!(stored(&stage.follow(1, 1)), [] as [&str; 0], "it is held");
}

#[test]
fn what_was_kept_is_shown_while_its_forge_is_off() {
    let mut stage = Stage::new(Scene::config());
    let kept = KnownContent::new(stage.pull_request(1).id(), stage.now(), says("It stops."));
    stage.handle(Input::ForgeSwitched {
        host: Scene::host(),
        switch: ForgeSwitch::Off,
    });
    stage.handle(Input::KnownContentListed {
        kept: vec![KeptContent {
            pull_request: kept.pull_request().clone(),
            at: kept.at(),
        }],
    });

    assert_eq!(stored(&stage.follow(1, 1)), ["load 1"]);
    stage.handle(Input::KnownContentLoaded {
        pull_request: kept.pull_request().clone(),
        content: Some(Box::new(kept)),
    });

    let now = stage.content(1);
    assert!(matches!(now, Some(ContentNow::NotRead { .. })));
    assert!(last(now.as_ref()).is_some());
}

#[test]
fn the_store_keeps_the_ones_that_were_read_last_and_each_that_somebody_looks_at() {
    let mut stage = Stage::new(Scene::config().keeping_contents(1));
    stage.follow(1, 1);
    assert_eq!(stored(&stage.answer(1, Ok(says("One.")))), ["save 1"]);
    stage.follow(2, 1);
    assert_eq!(stored(&stage.answer(2, Ok(says("Two.")))), ["save 2"]);
    assert_eq!(stored(&stage.follow(2, 0)), ["remove 2"], "1 is open");
    assert_eq!(stored(&stage.follow(1, 0)), [] as [&str; 0]);

    // A smaller number than in the run before.
    let mut stage = Stage::new(Scene::config().keeping_contents(1));
    let kept = [(1, 5), (2, 4)].map(|(number, minute)| KeptContent {
        pull_request: stage.pull_request(number).id(),
        at: stage.scene.at(minute),
    });
    let listed = stage.handle(Input::KnownContentListed {
        kept: kept.to_vec(),
    });
    assert_eq!(stored(&listed), ["remove 2"], "it was read first");
}

#[test]
fn what_the_forge_says_again_is_not_written_again_but_when_it_did() {
    let mut stage = Stage::new(Scene::config().keeping_contents(1));
    stage.follow(1, 1);
    let first = stage.now();
    assert_eq!(stored(&stage.answer(1, Ok(says("One.")))), ["save 1"]);

    stage.refresh();
    let again = stage.answer(1, Ok(says("One.")));
    assert_eq!(stored(&again), ["again 1"]);
    let moments = again.iter().find_map(|output| match output {
        Output::NoteSaidAgain { kept, now } => Some((kept.at, *now)),
        _ => None,
    });
    let (was, now) = moments.expect("it is noted");
    assert!(first <= was && was < now);

    stage.refresh();
    assert_eq!(stored(&stage.answer(1, Ok(says("Two.")))), ["save 1"]);
}

#[test]
fn what_is_read_after_the_clock_was_put_back_has_the_earlier_moment() {
    let mut stage = Stage::new(Scene::config().keeping_contents(1));
    stage.follow(1, 1);
    stage.minutes = 60;
    stage.answer(1, Ok(says("One.")));

    for (minutes, text, told) in [(40, "One.", "again 1"), (20, "Two.", "save 1")] {
        stage.minutes = minutes;
        stage.refresh();
        assert_eq!(stored(&stage.answer(1, Ok(says(text)))), [told]);
        let content = stage.content(1);
        let known = content.as_ref().and_then(ContentNow::known);
        assert_eq!(known.map(|it| it.at()), Some(stage.now()));
    }
}
