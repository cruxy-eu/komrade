//! What every store of review does, as one check: the stores in memory and those of the archive on SQLite both pass it.
//!
//! ```ignore
//! komrade_review_conformance::check::<MyStoresUnderTest>().await;
//! ```
//!
//! What a store does with a row that is damaged is not in it: only a store that has rows can say how one gets there.

mod examples;

use komrade_review::{
    ChangeMarksStore, DiffStore, FeedError, ForgeHost, KeptContent, KeptDiff, KeptReviewLog,
    KnownContent, KnownContentStore, KnownPullRequests, KnownPullRequestsStore, ListedReviewLog,
    ListedReviewLogs, LoadedChangeMarks, PullRequestId, PullRequestNumber, ReviewId, ReviewLog,
    ReviewLogParts, ReviewLogSummary, ReviewStore, ReviewStores, SourceStatus,
};

use examples::{
    change, commit, content, marks, moment, pull_request, reviews, sending, state, threads,
    whole_pull_request,
};

const FORGE: &str = "example.com";
const ANOTHER_FORGE: &str = "elsewhere.example";

/// The stores to check, made empty for each part of the check.
pub trait StoresUnderTest {
    type Stores: ReviewStores;

    /// New stores that have kept nothing, with whatever they need to live.
    fn new() -> impl Future<Output = Self>;

    fn stores(&self) -> &Self::Stores;
}

/// Runs every part of the check, each on stores of its own, and panics at the first that fails.
pub async fn check<T: StoresUnderTest>() {
    what_each_forge_last_said_is_kept_until_it_is_removed::<T>().await;
    how_the_last_question_to_a_forge_ended_is_kept::<T>().await;
    what_a_forge_said_in_full_is_kept_until_it_is_removed::<T>().await;
    what_a_forge_says_again_moves_only_the_moment_that_is_kept::<T>().await;
    the_marks_of_each_change_are_kept_until_they_are_removed::<T>().await;
    the_log_of_each_change_is_kept_until_it_is_emptied::<T>().await;
    since_when_a_change_is_gone_stands_next_to_its_log::<T>().await;
    a_diff_is_kept_once_under_its_state_until_it_is_removed::<T>().await;
}

fn forge(host: &str) -> ForgeHost {
    ForgeHost::new(host).expect("a host")
}

/// What the forge of `host` said of the pull requests of `numbers`, the last of them with everything it can hold.
fn said(host: &str, numbers: &[u64]) -> KnownPullRequests {
    let (last, first) = numbers.split_last().expect("a number");
    let first = first.iter().map(|number| pull_request(host, *number));
    let all = first.chain([whole_pull_request(host, *last)]);
    KnownPullRequests::new(forge(host), all, SourceStatus::Current { at: moment(0) })
}

/// Every root of `store`, by the host of its forge.
async fn every_forge(store: &impl KnownPullRequestsStore) -> Vec<KnownPullRequests> {
    let mut known = store.load().await.expect("the roots load");
    known.sort_by(|one, other| one.host().cmp(other.host()));
    known
}

async fn what_each_forge_last_said_is_kept_until_it_is_removed<T: StoresUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.stores().known_pull_requests();
    assert_eq!(every_forge(store).await, []);

    let (before, after) = (said(FORGE, &[1, 2]), said(FORGE, &[3]));
    let elsewhere = said(ANOTHER_FORGE, &[7]);
    for known in [&elsewhere, &before] {
        store.save(known).await.expect("saved");
    }
    assert_eq!(every_forge(store).await, [elsewhere.clone(), before]);

    store.save(&after).await.expect("saved");
    assert_eq!(every_forge(store).await, [elsewhere, after.clone()]);

    for _ in 0..2 {
        let removed = store.remove(&forge(ANOTHER_FORGE)).await;
        removed.expect("removing it again changes nothing");
    }
    assert_eq!(every_forge(store).await, [after]);
}

async fn how_the_last_question_to_a_forge_ended_is_kept<T: StoresUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.stores().known_pull_requests();
    let old = |error| SourceStatus::Old {
        since: moment(1),
        error,
    };
    let unreachable = FeedError::Unreachable {
        reason: "connection refused".to_owned(),
    };
    for ending in [
        SourceStatus::Waiting,
        SourceStatus::Current { at: moment(0) },
        old(FeedError::NotSignedIn),
        old(FeedError::ProgramMissing {
            program: "gh".to_owned(),
        }),
        old(FeedError::AskedToWait { until: moment(10) }),
        old(unreachable),
    ] {
        let known = KnownPullRequests::new(forge(FORGE), [pull_request(FORGE, 1)], ending);
        store.save(&known).await.expect("saved");
        assert_eq!(every_forge(store).await, [known]);
    }
}

/// What a forge said in full of the pull request `number`, read at `minutes`.
fn in_full(number: u64, minutes: i64) -> KnownContent {
    let pull_request = PullRequestId {
        repository: change("main").repository,
        number: PullRequestNumber::new(number).expect("a number"),
    };
    KnownContent::new(pull_request, moment(minutes), content())
}

fn kept(content: &KnownContent) -> KeptContent {
    KeptContent {
        pull_request: content.pull_request().clone(),
        at: content.at(),
    }
}

async fn what_a_forge_said_in_full_is_kept_until_it_is_removed<T: StoresUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.stores().known_content();
    let (first, last, other) = (in_full(1, 1), in_full(1, 2), in_full(2, 1));
    assert_eq!(store.list().await, Ok(Vec::new()));
    assert_eq!(store.load(first.pull_request()).await, Ok(None));

    for content in [&first, &other, &last] {
        store.save(content).await.expect("saved");
    }
    let listed = store.list().await.expect("listed");
    assert_eq!(listed.len(), 2);
    assert!(listed.contains(&kept(&last)) && listed.contains(&kept(&other)));
    assert_eq!(
        store.load(last.pull_request()).await,
        Ok(Some(last.clone()))
    );

    for _ in 0..2 {
        let removed = store.remove(other.pull_request()).await;
        removed.expect("removing it again changes nothing");
    }
    assert_eq!(store.load(other.pull_request()).await, Ok(None));
    assert_eq!(store.list().await, Ok(vec![kept(&last)]));
}

async fn what_a_forge_says_again_moves_only_the_moment_that_is_kept<T: StoresUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.stores().known_content();
    let (first, later) = (in_full(1, 1), in_full(1, 5));

    let of_none = store.said_again(&kept(&first), later.at()).await;
    assert_eq!(of_none, Ok(()));
    assert_eq!(store.list().await, Ok(Vec::new()));

    store.save(&first).await.expect("saved");
    let of_another_moment = store.said_again(&kept(&in_full(1, 2)), later.at()).await;
    assert_eq!(of_another_moment, Ok(()));
    assert_eq!(
        store.load(first.pull_request()).await,
        Ok(Some(first.clone()))
    );

    let again = store.said_again(&kept(&first), later.at()).await;
    assert_eq!(again, Ok(()));
    assert_eq!(
        store.load(first.pull_request()).await,
        Ok(Some(later.clone()))
    );

    let earlier = store.said_again(&kept(&later), first.at()).await;
    assert_eq!(earlier, Ok(()), "the clock was put right");
    assert_eq!(store.load(first.pull_request()).await, Ok(Some(first)));
}

async fn the_marks_of_each_change_are_kept_until_they_are_removed<T: StoresUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.stores().change_marks();
    let of = |marks| LoadedChangeMarks {
        marks,
        not_read: Vec::new(),
    };
    assert_eq!(store.load().await.expect("loaded"), of(Vec::new()));

    let (first, last) = (marks("feature/one", '1'), marks("feature/one", '2'));
    let other = marks("feature/two", '1');
    for marks in [&first, &other, &last] {
        store.save(marks).await.expect("saved");
    }
    let mut loaded = store.load().await.expect("loaded");
    loaded
        .marks
        .sort_by(|one, two| one.change().cmp(two.change()));
    assert_eq!(loaded, of(vec![last.clone(), other.clone()]));

    for _ in 0..2 {
        let removed = store.remove(other.change()).await;
        removed.expect("removing it again changes nothing");
    }
    assert_eq!(store.load().await.expect("loaded"), of(vec![last]));
}

/// The log of the change of `branch`, with threads, whose last thread had the number `last`. Its last comment had another
/// one, so that no store takes one for the other.
fn log(branch: &str, last: u32) -> ReviewLog {
    let parts = ReviewLogParts {
        change: change(branch),
        last_thread: last,
        last_comment: last + 10,
        last_review: 3,
        threads: threads(),
        reviews: reviews(),
        sending: Some(sending()),
        ended: None,
    };
    ReviewLog::from_parts(parts).expect("a log")
}

async fn the_log_of_each_change_is_kept_until_it_is_emptied<T: StoresUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.stores().review_logs();
    let (first, last, other) = (log("one", 4), log("one", 5), log("two", 4));
    assert_eq!(store.list().await, Ok(ListedReviewLogs::default()));
    assert_eq!(store.load(first.change()).await, Ok(None));

    for log in [&first, &other, &last] {
        store.save(log).await.expect("saved");
    }
    assert_eq!(store.load(first.change()).await, Ok(Some(last.clone())));
    assert_eq!(store.load(other.change()).await, Ok(Some(other.clone())));

    for _ in 0..2 {
        let emptied = store.empty(other.change()).await;
        emptied.expect("emptying it again changes nothing");
    }
    let never_kept = change("three");
    store.empty(&never_kept).await.expect("there is none");
    assert_eq!(store.load(&never_kept).await, Ok(None));
    let emptied = Ok(Some(other.clone().emptied()));
    assert_eq!(store.load(other.change()).await, emptied);
    assert_eq!(store.load(last.change()).await, Ok(Some(last)));

    let never_kept = change("three");
    store.empty(&never_kept).await.expect("there is nothing");
    assert_eq!(store.load(&never_kept).await, Ok(None));
}

async fn since_when_a_change_is_gone_stands_next_to_its_log<T: StoresUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.stores().review_logs();
    let of = |gone_since| KeptReviewLog {
        change: change("one"),
        gone_since,
    };
    let gone = of(Some(moment(0)));
    let nothing = || Ok(ListedReviewLogs::default());
    let listed = |log, says| {
        Ok(ListedReviewLogs {
            logs: vec![ListedReviewLog {
                log,
                says: Some(says),
            }],
            nameless: 0,
        })
    };
    // One of two reviews names its diff, and the other one had too large a one.
    let says = || ReviewLogSummary {
        last_verdict: log("one", 4).last_verdict(),
        answered: 1,
        diffs: [state()].into(),
        last_review: Some(ReviewId(3)),
        heads: [commit('1')].into(),
    };

    store.note_gone(&gone).await.expect("noted");
    assert_eq!(store.list().await, nothing(), "no log is kept of it");

    store.save(&log("one", 4)).await.expect("saved");
    assert_eq!(store.list().await, listed(of(None), says()));
    store.note_gone(&gone).await.expect("noted");
    store.save(&log("one", 5)).await.expect("saved");
    assert_eq!(
        store.list().await,
        listed(gone.clone(), says()),
        "saving leaves it"
    );
    store.note_gone(&of(None)).await.expect("noted");
    assert_eq!(store.list().await, listed(of(None), says()));

    store.note_gone(&gone).await.expect("noted");
    store.empty(&gone.change).await.expect("emptied");
    assert_eq!(
        store.list().await,
        listed(of(None), ReviewLogSummary::default()),
        "nothing is gone"
    );
}

async fn a_diff_is_kept_once_under_its_state_until_it_is_removed<T: StoresUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.stores().kept_diffs();
    let of = |patches: &[&str]| KeptDiff::new(patches.iter().map(ToString::to_string).collect());
    let one = of(&["+\"one\"\n", "-two\r\n\\ No newline at end of file\n"]);
    let (other, nothing) = (of(&["+one\n"]), of(&[]));
    assert_eq!(store.list().await, Ok(Vec::new()));
    assert_eq!(store.load(one.state()).await, Ok(None));

    for diff in [&one, &other, &nothing, &one] {
        store.save(diff).await.expect("saved");
    }
    for diff in [&one, &other, &nothing] {
        assert_eq!(store.load(diff.state()).await, Ok(Some(diff.clone())));
    }

    let mut listed = store.list().await.expect("listed");
    listed.sort_by(|one, two| one.as_str().cmp(two.as_str()));
    let mut kept = [&one, &other, &nothing].map(|it| it.state().clone());
    kept.sort_by(|one, two| one.as_str().cmp(two.as_str()));
    assert_eq!(listed, kept, "each once");

    for _ in 0..2 {
        let removed = store.remove(one.state()).await;
        removed.expect("removing it again changes nothing");
    }
    assert_eq!(store.load(one.state()).await, Ok(None), "it was one root");
    assert_eq!(store.load(other.state()).await, Ok(Some(other)));
}
