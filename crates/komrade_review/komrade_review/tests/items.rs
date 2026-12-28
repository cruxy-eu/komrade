//! Scenarios about a pull request or an issue that somebody names by its number.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use std::collections::BTreeMap;

use common::{DEFAULT_BRANCH, Scene};
use komrade_kernel::{ItemNumber, Repository};
use komrade_review::{
    Answer, AskForge, Extent, FeedError, ForgeItem, ForgeSwitch, FoundTitles, Input, IssueState,
    ItemKind, ItemText, ItemTextError, LookedUp, Output, PullRequestState, Request, RequestId,
    Review, TitleWords, TitlesKnown,
};

const ID: RequestId = RequestId::new(7);

fn number(number: u64) -> ItemNumber {
    ItemNumber::new(number).unwrap()
}

/// Review whose forge delivered open pull request 1 of the widgets, a minute after the start.
fn review(scene: &Scene) -> Review {
    let mut review = Review::new(Scene::config());
    let open = scene.pull_request(&scene.widgets(), 1, "feature/one", DEFAULT_BRANCH);
    review.handle(Input::Delivered(scene.delivery(vec![open])), scene.at(1));
    review
}

fn asked(asked: u64, repositories: &[Repository]) -> Input {
    Input::LookUpAsked {
        id: ID,
        number: number(asked),
        repositories: repositories.iter().cloned().collect(),
        ask: AskForge::IfOn,
    }
}

fn answered(
    repositories: &[Repository],
    answer: Result<BTreeMap<Repository, Option<ForgeItem>>, FeedError>,
) -> Input {
    Input::ItemsAnswered {
        id: ID,
        host: Scene::host(),
        repositories: repositories.to_vec(),
        answer,
    }
}

fn said(answer: impl IntoIterator<Item = (Repository, LookedUp)>) -> [Output; 1] {
    [Output::AnswerLookUp {
        id: ID,
        answer: answer.into_iter().collect(),
    }]
}

fn issue(repository: Repository, of: u64) -> ForgeItem {
    ForgeItem {
        repository,
        number: number(of),
        title: "the tail stops".into(),
        author: "ada".into(),
        kind: ItemKind::Issue {
            state: IssueState::Open,
        },
    }
}

/// Pull request 1 of the widgets, as it was known when the forge was last heard.
fn known(scene: &Scene) -> LookedUp {
    let open = scene.pull_request(&scene.widgets(), 1, "feature/one", DEFAULT_BRANCH);
    LookedUp::KnownItem {
        item: ForgeItem {
            repository: open.repository,
            number: number(1),
            title: open.title,
            author: open.author,
            kind: ItemKind::PullRequest {
                state: PullRequestState::Open,
                head: open.head,
                base: open.base,
                from_fork: false,
            },
        },
        as_of: scene.at(1),
    }
}

#[test]
fn a_forge_is_asked_once_about_all_its_repositories_and_nothing_of_the_answer_is_kept() {
    let scene = Scene::new();
    let mut review = review(&scene);
    let both = [scene.gadgets(), scene.widgets()];

    let question = review.handle(asked(12, &both), scene.at(2));

    let [
        Output::AskItems {
            id: ID,
            host,
            number: asked_about,
            repositories,
        },
    ] = question.as_slice()
    else {
        panic!("one question, and not {question:?}");
    };
    assert_eq!((host, *asked_about), (&Scene::host(), number(12)));
    let mut about = repositories.clone();
    about.sort();
    let mut expected = both.to_vec();
    expected.sort();
    assert_eq!(about, expected);

    let found = issue(scene.widgets(), 12);
    let answer = BTreeMap::from([
        (scene.gadgets(), None),
        (scene.widgets(), Some(found.clone())),
    ]);
    let answer = review.handle(answered(&both, Ok(answer)), scene.at(2));
    let expected = [
        (scene.gadgets(), LookedUp::Nothing),
        (scene.widgets(), LookedUp::Item(found)),
    ];
    assert_eq!(answer, said(expected));

    let again = review.handle(asked(12, &both), scene.at(3));
    assert!(matches!(again.as_slice(), [Output::AskItems { .. }]));
}

#[test]
fn a_forge_that_is_off_is_asked_nothing_and_an_open_pull_request_is_said_as_it_was() {
    let scene = Scene::new();
    let mut review = review(&scene);
    let off = Input::ForgeSwitched {
        host: Scene::host(),
        switch: ForgeSwitch::Off,
    };
    review.handle(off, scene.at(2));

    let first = review.handle(asked(1, &[scene.widgets()]), scene.at(3));
    let other = review.handle(asked(2, &[scene.widgets()]), scene.at(3));

    assert_eq!(first, said([(scene.widgets(), known(&scene))]));
    let error = FeedError::SwitchedOff;
    let not_answered = LookedUp::NotAnswered { error };
    assert_eq!(other, said([(scene.widgets(), not_answered)]));

    let once = Input::LookUpAsked {
        id: ID,
        number: number(2),
        repositories: [scene.widgets()].into(),
        ask: AskForge::Once,
    };
    let question = review.handle(once, scene.at(4));
    assert!(
        matches!(question.as_slice(), [Output::AskItems { .. }]),
        "{question:?}"
    );
    let after = review.handle(Input::BringUpToDate, scene.at(5));
    let asks = |it: &Output| matches!(it, Output::AskNow { .. } | Output::FeedWorks { .. });
    assert!(!after.iter().any(asks), "it stays off: {after:?}");
}

#[test]
fn a_number_that_no_forge_is_to_be_asked_about_is_known_or_was_not_asked() {
    let scene = Scene::new();
    let mut review = review(&scene);
    let mut look_up = |of| {
        let asked = Input::LookUpAsked {
            id: ID,
            number: number(of),
            repositories: [scene.widgets()].into(),
            ask: AskForge::Known,
        };
        review.handle(asked, scene.at(3))
    };

    assert_eq!(look_up(1), said([(scene.widgets(), known(&scene))]));
    assert_eq!(look_up(2), said([(scene.widgets(), LookedUp::NotAsked)]));
}

#[test]
fn a_forge_that_gives_no_answer_leaves_what_it_said_before() {
    let scene = Scene::new();
    let mut review = review(&scene);
    let error = FeedError::NotSignedIn;
    let both = [scene.gadgets(), scene.widgets()];

    review.handle(asked(1, &both), scene.at(2));
    let answer = review.handle(answered(&both, Err(error.clone())), scene.at(2));

    let expected = [
        (scene.gadgets(), LookedUp::NotAnswered { error }),
        (scene.widgets(), known(&scene)),
    ];
    assert_eq!(answer, said(expected));
}

#[test]
fn a_repository_that_the_forge_says_nothing_of_is_not_said_to_lack_the_number() {
    let scene = Scene::new();
    let mut review = review(&scene);
    let gadgets = [scene.gadgets()];

    review.handle(asked(12, &gadgets), scene.at(2));
    let answer = review.handle(answered(&gadgets, Ok(BTreeMap::new())), scene.at(2));

    let [Output::AnswerLookUp { answer, .. }] = answer.as_slice() else {
        panic!("one answer, and not {answer:?}");
    };
    let of_gadgets = &answer[&scene.gadgets()];
    assert!(
        matches!(of_gadgets, LookedUp::NotAnswered { .. }),
        "{of_gadgets:?}"
    );
}

#[test]
fn a_repository_of_no_forge_is_said_at_once() {
    let scene = Scene::new();
    let mut review = review(&scene);
    let elsewhere: Repository = "code.example.org/acme/gears".parse().unwrap();

    let answer = review.handle(asked(1, std::slice::from_ref(&elsewhere)), scene.at(2));

    assert_eq!(answer, said([(elsewhere, LookedUp::NoForge)]));
}

fn text_of(repository: Repository) -> Input {
    Input::Requested {
        id: ID,
        request: Request::ReadItemText {
            repository,
            number: number(12),
        },
    }
}

fn read(read: Result<ItemText, ItemTextError>) -> [Output; 1] {
    [Output::Answer {
        id: ID,
        answer: Answer::ItemTextRead(read),
    }]
}

#[test]
fn the_text_of_a_number_is_what_its_forge_says_now() {
    let scene = Scene::new();
    let mut review = review(&scene);
    let text = ItemText::new("They stop.");
    let error = FeedError::NotSignedIn;
    let nothing = ItemTextError::NoItem {
        repository: scene.widgets(),
        number: number(12),
    };

    for (answer, expected) in [
        (Ok(Some(text.clone())), Ok(text)),
        (Ok(None), Err(nothing)),
        (
            Err(error.clone()),
            Err(ItemTextError::NotAnswered { error }),
        ),
    ] {
        let question = review.handle(text_of(scene.widgets()), scene.at(2));
        let asked = Output::AskItemText {
            id: ID,
            host: Scene::host(),
            repository: scene.widgets(),
            number: number(12),
        };
        assert_eq!(question, [asked]);

        let answered = Input::ItemTextAnswered {
            id: ID,
            repository: scene.widgets(),
            number: number(12),
            answer,
        };
        assert_eq!(review.handle(answered, scene.at(2)), read(expected));
    }
}

#[test]
fn no_forge_is_asked_for_a_text_when_it_is_off_or_there_is_none() {
    let scene = Scene::new();
    let mut review = review(&scene);
    let elsewhere: Repository = "code.example.org/acme/gears".parse().unwrap();
    let off = Input::ForgeSwitched {
        host: Scene::host(),
        switch: ForgeSwitch::Off,
    };
    review.handle(off, scene.at(2));

    let switched_off = review.handle(text_of(scene.widgets()), scene.at(3));
    let no_forge = review.handle(text_of(elsewhere.clone()), scene.at(3));

    let error = FeedError::SwitchedOff;
    assert_eq!(
        switched_off,
        read(Err(ItemTextError::NotAnswered { error }))
    );
    let repository = elsewhere;
    assert_eq!(no_forge, read(Err(ItemTextError::NoForge { repository })));
}

#[test]
fn debug_does_not_repeat_a_text() {
    let text = format!("{:?}", ItemText::new("secret"));

    assert_eq!(text, "ItemText(6 bytes)");
}

/// Which titles in the widgets have `words`. The one that is known is `change 1`.
fn titled(scene: &Scene, words: &str, ask: AskForge) -> Input {
    Input::TitlesAsked {
        id: ID,
        words: TitleWords::of(words).unwrap(),
        repositories: [scene.widgets()].into(),
        ask,
    }
}

fn titles_said(
    items: Vec<(ForgeItem, Option<komrade_review::Timestamp>)>,
    extent: Option<Extent>,
) -> [Output; 1] {
    let answer = TitlesKnown { items, extent };
    [Output::AnswerTitles { id: ID, answer }]
}

fn known_item(scene: &Scene) -> ForgeItem {
    match known(scene) {
        LookedUp::KnownItem { item, .. } => item,
        other => panic!("it is known, and not {other:?}"),
    }
}

#[test]
fn words_are_answered_with_what_is_known_and_no_forge_is_asked_unless_somebody_says_so() {
    let scene = Scene::new();
    let mut review = review(&scene);

    let known = review.handle(titled(&scene, "1 CHA", AskForge::Known), scene.at(2));
    let other = review.handle(titled(&scene, "tail", AskForge::Known), scene.at(2));

    assert_eq!(known, titles_said(vec![(known_item(&scene), None)], None));
    assert_eq!(other, titles_said(vec![], None));
}

#[test]
fn a_forge_adds_the_titles_that_have_every_word_to_what_is_known() {
    let scene = Scene::new();
    let mut review = review(&scene);
    let found = ForgeItem {
        title: "Change the tail".into(),
        ..issue(scene.widgets(), 12)
    };
    let without_the_word = issue(scene.widgets(), 13);
    let elsewhere = ForgeItem {
        repository: scene.gadgets(),
        ..found.clone()
    };

    let question = review.handle(titled(&scene, "change", AskForge::IfOn), scene.at(2));
    assert_eq!(
        question,
        [Output::AskTitles {
            id: ID,
            host: Scene::host(),
            words: TitleWords::of("change").unwrap(),
            repositories: vec![scene.widgets()],
        }]
    );
    let answered = Input::TitlesAnswered {
        id: ID,
        host: Scene::host(),
        answer: Ok(FoundTitles {
            items: vec![found.clone(), without_the_word, elsewhere],
            extent: Extent::Newest,
        }),
    };
    assert_eq!(
        review.handle(answered.clone(), scene.at(3)),
        titles_said(
            vec![(found, None), (known_item(&scene), None)],
            Some(Extent::Newest)
        )
    );
    assert_eq!(review.handle(answered, scene.at(4)), [], "it is answered");
}

#[test]
fn a_forge_that_is_off_or_silent_leaves_the_known_titles_as_of_when_it_said_them() {
    let scene = Scene::new();
    let mut review = review(&scene);
    let as_of_then = || titles_said(vec![(known_item(&scene), Some(scene.at(1)))], None);

    review.handle(titled(&scene, "change", AskForge::IfOn), scene.at(2));
    let silent = Input::TitlesAnswered {
        id: ID,
        host: Scene::host(),
        answer: Err(FeedError::NotSignedIn),
    };
    assert_eq!(review.handle(silent, scene.at(2)), as_of_then());

    let off = Input::ForgeSwitched {
        host: Scene::host(),
        switch: ForgeSwitch::Off,
    };
    review.handle(off, scene.at(3));
    let asked = review.handle(titled(&scene, "change", AskForge::IfOn), scene.at(4));
    assert_eq!(asked, as_of_then());
}
