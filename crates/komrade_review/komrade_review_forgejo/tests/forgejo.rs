//! What is asked of a Forgejo, and what comes of its answers, over HTTP with a server of the test.
//!
//! The answers in `recorded/` are those of Forgejo 15.0.15 and 17.0.5 to these questions, about a made-up organization.
//! Of a repository and of a user in them only some keys are kept. What no Forgejo could be brought to answer here is
//! written by hand: long lists, `null` in the place of an entry, refusals and redirects.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use komrade_kernel::{ItemNumber, Repository};
use komrade_review::{
    ChangeId, CheckCounts, Checks, Concern, Extent, FeedError, ForgeHost, IssueState, ItemKind,
    ItemText, MergedBranch, PullRequestState, PullRequestSummary, TitleWords, UnmergedState,
};
use komrade_review_forgejo::{ForgejoAddress, ForgejoClient, ForgejoConfig, ForgejoToken};
use serde::Deserialize;
use serde_json::{Value, json};

const TOKEN: &str = "t0ps3cret";
const ONE: &str = "1111111111111111111111111111111111111111";
const VERSIONS: [&str; 2] = ["15", "17"];
const TWO: &str = "2222222222222222222222222222222222222222";

/// A Forgejo below `/git`, which answers what it was told to, and `404` to all else.
#[derive(Clone, Default)]
struct Forgejo {
    answers: Arc<Mutex<BTreeMap<String, Answer>>>,
    /// What it answers the first time that it is asked something, before its answer in `answers`.
    at_first: Arc<Mutex<BTreeMap<String, Answer>>>,
    asked: Arc<Mutex<Vec<String>>>,
    at_once: Arc<AtomicUsize>,
    /// The most requests that were with it at once.
    most_at_once: Arc<AtomicUsize>,
}

#[derive(Clone, Deserialize)]
struct Answer {
    status: u16,
    total: Option<usize>,
    /// Of a redirect, where it goes.
    body: Value,
}

async fn answer(State(forgejo): State<Forgejo>, request: Request) -> axum::response::Response {
    let now = forgejo.at_once.fetch_add(1, Ordering::SeqCst) + 1;
    forgejo.most_at_once.fetch_max(now, Ordering::SeqCst);
    // Whatever else is on its way arrives.
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    let answer = forgejo.answer(&request);
    forgejo.at_once.fetch_sub(1, Ordering::SeqCst);
    answer
}

impl Forgejo {
    /// The one of `version`, as it answered.
    fn recorded(version: &str) -> Self {
        let recorded = match version {
            "15" => include_str!("recorded/15.json"),
            "17" => include_str!("recorded/17.json"),
            other => panic!("Forgejo {other} was not recorded"),
        };
        let forgejo = Self::default();
        *forgejo.answers.lock().unwrap() = serde_json::from_str(recorded).unwrap();
        forgejo
    }

    fn answer(&self, request: &Request) -> axum::response::Response {
        let asked = request.uri().to_string().replace("/git/api/v1", "");
        self.asked.lock().unwrap().push(asked.clone());
        let signed = request.headers().get("authorization");
        if signed.is_none_or(|it| it != "token t0ps3cret") {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        let at_first = self.at_first.lock().unwrap().remove(&asked);
        let answer = at_first.or_else(|| self.answers.lock().unwrap().get(&asked).cloned());
        let Some(answer) = answer else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let status = StatusCode::from_u16(answer.status).unwrap();
        let mut headers = HeaderMap::new();
        if let Some(total) = answer.total {
            headers.insert("x-total-count", total.into());
        }
        if status.is_redirection() {
            headers.insert("location", answer.body.as_str().unwrap().parse().unwrap());
        }
        (status, headers, axum::Json(answer.body)).into_response()
    }

    /// With the login `tom`, and no pull request that concerns them.
    fn of_tom() -> Self {
        let forgejo = Self::default();
        forgejo.says("/user", json!({ "id": 1, "login": "tom" }));
        forgejo.lists(&search("created"), &[]);
        forgejo.lists(&search("review_requested"), &[]);
        forgejo
    }

    fn says(&self, asked: &str, body: Value) {
        self.answers_with(asked, 200, None, body);
    }

    fn lists(&self, asked: &str, entries: &[Value]) {
        self.answers_with(asked, 200, Some(entries.len()), json!(entries));
    }

    fn answers_with(&self, asked: &str, status: u16, total: Option<usize>, body: Value) {
        let answer = Answer {
            status,
            total,
            body,
        };
        self.answers
            .lock()
            .unwrap()
            .insert(asked.to_owned(), answer);
    }

    /// Holds `pull`, whose head has these statuses.
    fn holds(&self, pull: &Value, statuses: &[&str]) {
        let (number, commit) = (&pull["number"], pull["head"]["sha"].as_str().unwrap());
        self.says(&format!("/repos/acme/widgets/pulls/{number}"), pull.clone());
        let of_each = |(at, status)| json!({ "context": format!("ci / {at}"), "status": status });
        let statuses: Vec<_> = statuses.iter().enumerate().map(of_each).collect();
        self.answers_with(
            &format!("/repos/acme/widgets/commits/{commit}/status?limit=50&page=1"),
            200,
            Some(statuses.len()),
            json!({ "state": "", "total_count": statuses.len(), "statuses": statuses }),
        );
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    async fn serve(&self) -> ForgejoClient {
        self.serve_with(|_| {}).await
    }

    async fn serve_with(&self, set: impl FnOnce(&mut ForgejoConfig)) -> ForgejoClient {
        let mut config = ForgejoConfig::new(host(), self.listen().await);
        set(&mut config);
        ForgejoClient::new(config, &token()).unwrap()
    }

    async fn listen(&self) -> ForgejoAddress {
        ForgejoAddress::new(&format!("{}/git/", self.bind().await)).unwrap()
    }

    /// Serves it, and says where: `http://127.0.0.1:4321`.
    async fn bind(&self) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let app = Router::new().fallback(answer).with_state(self.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{address}")
    }
}

fn token() -> ForgejoToken {
    ForgejoToken::new(TOKEN).unwrap()
}

fn host() -> ForgeHost {
    ForgeHost::new("forgejo.home.lan").unwrap()
}

fn widgets() -> Repository {
    "forgejo.home.lan/acme/widgets".parse().unwrap()
}

fn search(filter: &str) -> String {
    format!(
        "/repos/issues/search?type=pulls&state=open&sort=recentupdate&{filter}=true&limit=50&page=1"
    )
}

fn issue(number: u64, title: &str) -> Value {
    json!({
        "number": number,
        "title": title,
        "body": "Closes the gap.",
        "user": { "login": "tom" },
        "state": "open",
        "updated_at": "2026-12-30T10:00:00+01:00",
        "repository": { "id": 7, "name": "widgets", "owner": "acme", "full_name": "acme/widgets" },
        "pull_request": null,
    })
}

/// The same as a list of issues has it for a pull request.
fn listed(number: u64, by: &str) -> Value {
    let mut listed = issue(number, "Sign in");
    listed["user"]["login"] = json!(by);
    listed["pull_request"] = json!({ "merged": false, "merged_at": null, "draft": false });
    listed
}

fn pull(number: u64, by: &str, branch: &str, commit: &str) -> Value {
    let repository = json!({
        "id": 7,
        "full_name": "acme/widgets",
        "clone_url": "https://forgejo.home.lan/acme/widgets.git",
    });
    json!({
        "number": number,
        "title": "Sign in",
        "user": { "login": by },
        "state": "open",
        "draft": false,
        "merged": false,
        "merged_at": null,
        "updated_at": "2026-12-30T10:00:00Z",
        "html_url": format!("https://forgejo.home.lan/acme/widgets/pulls/{number}"),
        "requested_reviewers": [],
        "requested_reviewers_teams": [],
        "flow": 0,
        "base": { "label": "main", "ref": "main", "sha": ONE, "repo_id": 7, "repo": repository },
        "head": { "label": branch, "ref": branch, "sha": commit, "repo_id": 7, "repo": repository },
    })
}

fn merged(number: u64, branch: &str, tip: &str) -> Value {
    let mut pull = pull(number, "tom", branch, tip);
    pull["state"] = json!("closed");
    pull["merged"] = json!(true);
    pull["merged_at"] = json!("2026-12-29T10:00:00Z");
    pull
}

/// The same from a fork that is deleted.
fn from_a_fork(mut pull: Value) -> Value {
    pull["head"]["repo_id"] = json!(-1);
    pull["head"]["repo"] = Value::Null;
    pull["head"]["ref"] = json!(format!("refs/pull/{}/head", pull["number"]));
    pull
}

fn number(number: u64) -> ItemNumber {
    ItemNumber::new(number).unwrap()
}

/// What the open pull request `number` of mila is, in the world that was recorded.
fn found(found: &[PullRequestSummary], repository: &str, number: u64) -> PullRequestSummary {
    let is_it = |it: &&PullRequestSummary| {
        it.number.get() == number && it.repository.to_string().ends_with(repository)
    };
    found.iter().find(is_it).expect("it is found").clone()
}

#[tokio::test]
async fn what_concerns_me_comes_whole_from_each_version_and_the_newest_first() {
    for version in VERSIONS {
        let client = Forgejo::recorded(version).serve().await;

        let all = client.concerning_me().await.unwrap();

        let numbers = |concern| {
            let of_it = all.iter().filter(move |it| it.concern == Some(concern));
            let named = of_it.map(|it| (it.repository.name().to_owned(), it.number.get()));
            named.collect::<Vec<_>>()
        };
        let named = |name: &str, number| (name.to_owned(), number);
        // One that was pushed to `refs/for` among them, and what changed last first.
        assert_eq!(
            numbers(Concern::OpenedByMe),
            [
                named("widgets", 1),
                named("widgets", 14),
                named("long", 1),
                named("widgets", 10)
            ],
            "{version}"
        );
        // Not the one that asks a team alone, nor those that I reviewed and that ask my team since.
        assert_eq!(
            numbers(Concern::AsksMyReview),
            [named("widgets", 4), named("widgets", 2)],
            "{version}"
        );

        let first = found(&all, "acme/widgets", 1);
        assert_eq!(first.repository, widgets());
        assert_eq!(
            (first.title.as_str(), first.author.as_str()),
            ("Sign in with a key", "mila")
        );
        assert_eq!(
            (first.head.as_str(), first.base.as_str()),
            ("feat/sign-in", "main")
        );
        assert!(!first.draft && !first.from_fork);
        // `one` failed first and passed then, and `skipped` is as good as passed.
        let counts = CheckCounts {
            passed: 2,
            failed: 3,
            running: 1,
        };
        assert_eq!(first.checks, Checks::Counted(counts));
        assert_eq!(first.url, "https://forgejo.home.lan/acme/widgets/pulls/1");
        assert_eq!(
            first.fetch.address,
            "https://forgejo.home.lan/acme/widgets.git"
        );
        assert_eq!(first.fetch.head_ref, "refs/pull/1/head");
        assert!(
            found(&all, "acme/widgets", 14).from_fork,
            "it has no branch"
        );
        assert!(found(&all, "acme/widgets", 10).draft);
        let long = found(&all, "acme/long", 1);
        assert_eq!(long.head_commit.as_str().len(), 64, "a commit of SHA-256");
        assert_eq!(long.checks, Checks::default());
    }
}

#[tokio::test]
async fn a_merge_is_known_at_the_commit_that_was_merged_and_not_at_the_tip_of_its_branch() {
    for version in VERSIONS {
        let forgejo = Forgejo::recorded(version);
        let client = forgejo.serve().await;
        let of = async |name: &str| {
            let found = client.merged_from(&[branch(name)]).await.unwrap();
            let [found] = <[_; 1]>::try_from(found).unwrap();
            let merged = found.pull_requests.into_iter();
            let merged = merged.map(|it| (it.number.get(), it.head.to_string()));
            let unmerged = found.unmerged.map(|it| (it.number.get(), it.state));
            (merged.collect::<Vec<_>>(), unmerged)
        };
        let tip = |number: u64| {
            let asked = format!("/repos/acme/widgets/git/refs/pull/{number}/head");
            let answers = forgejo.answers.lock().unwrap();
            answers[&asked].body[0]["object"]["sha"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        let named_as_head = {
            let answers = forgejo.answers.lock().unwrap();
            let pulls = answers[RECENT].body.as_array().unwrap().clone();
            let goes_on = pulls.into_iter().find(|it| it["number"] == 6).unwrap();
            goes_on["head"]["sha"].as_str().unwrap().to_owned()
        };

        // Somebody pushed to it after the merge.
        assert_ne!(named_as_head, tip(6));
        assert_eq!(of("goes-on").await, (vec![(6, tip(6))], None));
        // Its branch was deleted.
        assert_eq!(of("is-gone").await, (vec![(7, tip(7))], None));
        let unmerged = |number, state| (Vec::new(), Some((number, state)));
        assert_eq!(of("from-bert").await, unmerged(8, UnmergedState::Open));
        // Forgejo closes one when its fork is deleted.
        assert_eq!(of("from-carl").await, unmerged(9, UnmergedState::Closed));
        assert_eq!(of("a-draft").await, unmerged(10, UnmergedState::Draft));
        assert_eq!(of("none").await, (Vec::new(), None));
    }
}

#[tokio::test]
async fn a_number_is_an_issue_a_pull_request_nothing_or_in_a_repository_that_i_may_not_read() {
    for version in VERSIONS {
        let client = Forgejo::recorded(version).serve().await;
        let [widgets, gadgets, secret] = ["acme/widgets", "acme/gadgets", "anna/secret"]
            .map(|name| format!("forgejo.home.lan/{name}").parse().unwrap());
        let all: [Repository; 3] = [widgets, gadgets, secret];
        let kind = async |of: u64| {
            let mut found = client.items(number(of), &all).await.unwrap();
            assert_eq!(found.len(), 2, "{found:?}");
            assert_eq!(found[&all[1]], None);
            found.remove(&all[0]).unwrap().unwrap().kind
        };

        let state = IssueState::Open;
        assert_eq!(kind(12).await, ItemKind::Issue { state });
        let of_a_fork = ItemKind::PullRequest {
            state: PullRequestState::Closed,
            head: "from-carl".parse().unwrap(),
            base: "main".parse().unwrap(),
            from_fork: true,
        };
        assert_eq!(kind(9).await, of_a_fork);
        let pushed_for_review = kind(14).await;
        assert!(
            matches!(
                pushed_for_review,
                ItemKind::PullRequest {
                    from_fork: true,
                    ..
                }
            ),
            "{pushed_for_review:?}"
        );

        let text = client.item_text(number(12), &all[0]).await.unwrap();
        assert_eq!(text, Some(ItemText::new("With a pen.")));
        assert_eq!(client.item_text(number(1), &all[2]).await.unwrap(), None);
    }
}

#[tokio::test]
async fn words_find_only_titles() {
    for version in VERSIONS {
        let client = Forgejo::recorded(version).serve().await;
        let words = TitleWords::of("sign").unwrap();

        let found = client.titles(&words, &[widgets()]).await.unwrap();

        let numbers: Vec<_> = found.items.iter().map(|it| it.number.get()).collect();
        // Not the issue that has the word in its text.
        assert_eq!(numbers, [1, 12], "{version}");
        assert_eq!(found.extent, Extent::Everything);
    }
}

#[tokio::test]
async fn only_so_many_titles_come_and_what_is_left_out_is_said() {
    let forgejo = Forgejo::of_tom();
    let mut newest = issue(3, "The SIGN is in the way");
    newest["updated_at"] = json!("2026-12-30T12:00:00Z");
    let found = json!([issue(1, "Sign in with a key"), null, newest]);
    let asked = "/repos/acme/widgets/issues?state=open&sort=recentupdate&q=sign+in&limit=50&page=1";
    forgejo.answers_with(asked, 200, Some(3), found.clone());
    let words = TitleWords::of("Sign in").unwrap();
    let titles = async |client: ForgejoClient| {
        let found = client.titles(&words, &[widgets()]).await.unwrap();
        let numbers: Vec<_> = found.items.iter().map(|it| it.number.get()).collect();
        (numbers, found.extent)
    };

    let one = forgejo.serve_with(|config| config.titles_per_search = 1);
    assert_eq!(titles(one.await).await, (vec![3], Extent::Newest));
    forgejo.answers_with(asked, 200, Some(60), found);
    let more = titles(forgejo.serve().await).await;
    assert_eq!(more, (vec![3, 1], Extent::Newest));
}

/// The numbers of what concerns me.
async fn numbers(client: &ForgejoClient) -> Vec<u64> {
    let found = client.concerning_me().await.unwrap();
    found.iter().map(|it| it.number.get()).collect()
}

#[tokio::test]
async fn only_what_i_opened_is_mine_also_when_forgejo_lists_everybodys() {
    let forgejo = Forgejo::of_tom();
    // As both versions do for somebody whom they do not know.
    forgejo.lists(&search("created"), &[listed(1, "anna"), listed(2, "tom")]);
    forgejo.holds(&pull(1, "anna", "one", ONE), &[]);
    forgejo.holds(&pull(2, "tom", "two", TWO), &[]);

    assert_eq!(numbers(&forgejo.serve().await).await, [2]);
}

#[tokio::test]
async fn those_that_ask_a_team_or_were_closed_meanwhile_take_no_place_of_the_limit() {
    let forgejo = Forgejo::of_tom();
    let asking: Vec<_> = (1..=5).map(|number| listed(number, "anna")).collect();
    forgejo.lists(&search("review_requested"), &asking);
    for number in 1..=5 {
        let mut asks = pull(number, "anna", "one", ONE);
        match number {
            1 => asks["requested_reviewers_teams"] = json!([null, { "id": 3 }]),
            2 => asks["state"] = json!("closed"),
            _ => asks["requested_reviewers"] = json!([null, { "login": "Tom" }]),
        }
        forgejo.holds(&asks, &[]);
    }

    let two = forgejo.serve_with(|config| config.pull_request_limit = 2);
    assert_eq!(numbers(&two.await).await, [3, 4]);
}

#[tokio::test]
async fn a_list_is_read_page_after_page() {
    let forgejo = Forgejo::of_tom();
    let page = |page: u64| search("created").replace("page=1", &format!("page={page}"));
    for number in 1..=4 {
        // Forgejo writes `null` for one that it could not put together.
        let listed = json!([listed(number, "tom"), null]);
        forgejo.answers_with(&page(number), 200, Some(8), listed);
        forgejo.holds(&pull(number, "tom", "one", ONE), &[]);
    }

    assert_eq!(numbers(&forgejo.serve().await).await, [1, 2, 3, 4]);
    assert!(!forgejo.asked().contains(&page(5)), "the count was reached");
}

#[tokio::test]
async fn a_list_that_changes_while_it_is_read_is_read_again_and_a_second_time_it_is_not_whole() {
    let forgejo = Forgejo::of_tom();
    let in_two = |of: &str| [1, 2].map(|page| of.replace("page=1", &format!("page={page}")));
    let says = |at_first: bool, asked: &str, total, body: Value| {
        let answers = if at_first {
            &forgejo.at_first
        } else {
            &forgejo.answers
        };
        let answer = Answer {
            status: 200,
            total,
            body,
        };
        answers.lock().unwrap().insert(asked.to_owned(), answer);
    };
    for number in 1..=2 {
        forgejo.holds(&pull(number, "tom", "one", ONE), &[]);
    }
    let client = forgejo.serve().await;

    // The second was changed after the first page was read, so the first slipped back to it.
    let [first, second] = in_two(&search("created"));
    says(false, &first, Some(2), json!([listed(2, "tom")]));
    says(true, &second, Some(2), json!([listed(2, "tom")]));
    says(false, &second, Some(2), json!([listed(1, "tom")]));
    assert_eq!(numbers(&client).await, [2, 1]);

    // The one that failed reported again, so the one after it slipped by.
    let [one, two] = in_two(&format!(
        "/repos/acme/widgets/commits/{ONE}/status?limit=50&page=1"
    ));
    let status = |context: &str, status: &str| json!({ "statuses": [{ "context": context, "status": status }] });
    says(false, &one, Some(2), status("lint", "success"));
    says(false, &two, Some(2), status("test", "failure"));
    let checks = async || client.concerning_me().await.unwrap()[1].checks;
    let counts = CheckCounts {
        passed: 1,
        failed: 1,
        running: 0,
    };
    assert_eq!(checks().await, Checks::Counted(counts));
    says(false, &two, Some(2), status("lint", "success"));
    assert_eq!(checks().await, Checks::NotSaid);

    says(false, &second, Some(2), json!([listed(2, "tom")]));
    let said = client.concerning_me().await.unwrap_err();
    assert!(said.to_string().contains("changed each time"), "{said}");
}

#[tokio::test]
async fn one_whose_reviews_i_may_not_read_still_waits_for_me() {
    let forgejo = Forgejo::of_tom();
    forgejo.lists(&search("review_requested"), &[listed(1, "anna")]);
    let mut asks = pull(1, "anna", "one", ONE);
    asks["requested_reviewers"] = json!([{ "login": "tom" }]);
    asks["requested_reviewers_teams"] = json!([{ "id": 3 }]);
    forgejo.holds(&asks, &[]);
    let reviews = "/repos/acme/widgets/pulls/1/reviews?limit=50&page=1";
    let client = forgejo.serve().await;

    let approved = json!({ "id": 1, "state": "APPROVED", "user": { "login": "tom" } });
    forgejo.lists(reviews, &[approved]);
    assert!(numbers(&client).await.is_empty(), "it waits for the team");
    forgejo.answers_with(reviews, 403, None, json!({}));
    assert_eq!(numbers(&client).await, [1]);
}

#[tokio::test]
async fn a_list_without_an_end_is_an_error_and_no_count_of_checks() {
    let forgejo = Forgejo::of_tom();
    let few_pages = |config: &mut ForgejoConfig| config.pages_per_list = 3;
    let mine = pull(1, "tom", "one", ONE);
    forgejo.lists(&search("created"), &[listed(1, "tom")]);
    forgejo.holds(&mine, &["success"]);
    let status =
        |page: u64| format!("/repos/acme/widgets/commits/{ONE}/status?limit=50&page={page}");
    let answers = |page: u64, total, statuses: Value| {
        let body = json!({ "statuses": statuses });
        forgejo.answers_with(&status(page), 200, total, body);
    };
    let checks = async || {
        let client = forgejo.serve_with(few_pages).await;
        client.concerning_me().await.unwrap()[0].checks
    };

    let passed = json!({ "context": "one", "status": "success" });
    for page in 1..=9 {
        let context = format!("ci / {page}");
        let passed = json!([{ "context": context, "status": "success" }]);
        answers(page, Some(900), passed);
    }
    assert_eq!(checks().await, Checks::NotSaid);
    assert!(!forgejo.asked().contains(&status(4)));
    // Forgejo counts more than it hands out.
    answers(1, Some(2), json!([passed, null]));
    assert_eq!(checks().await, Checks::NotSaid);
    answers(2, None, Value::Null);
    answers(1, Some(2), json!([passed]));
    assert_eq!(checks().await, Checks::NotSaid);
    for refused in [403, 404] {
        forgejo.answers_with(&status(1), refused, None, json!({}));
        assert_eq!(checks().await, Checks::NotSaid);
    }

    for page in 1..=9 {
        let asked = search("created").replace("page=1", &format!("page={page}"));
        forgejo.answers_with(&asked, 200, Some(900), json!([null]));
    }
    let client = forgejo.serve_with(few_pages).await;
    let said = client.concerning_me().await.unwrap_err();
    assert!(said.to_string().contains("does not end"), "{said}");
}

#[tokio::test]
async fn a_token_that_may_not_read_is_no_empty_inbox() {
    let forgejo = Forgejo::of_tom();
    let refuse = |asked: &str| forgejo.answers_with(asked, 403, None, json!({ "message": TOKEN }));
    let error = async |client: &ForgejoClient| client.concerning_me().await.unwrap_err();
    let client = forgejo.serve().await;

    let [first, second] = [1, 2].map(|number| pull(number, "tom", "one", ONE));
    forgejo.lists(&search("created"), &[listed(1, "tom"), listed(2, "tom")]);
    refuse("/repos/acme/widgets/pulls/1");
    refuse("/repos/acme/widgets/pulls/2");
    let said = error(&client).await.to_string();
    assert!(said.contains("read:repository"), "{said}");
    assert!(!said.contains(TOKEN), "{said}");

    forgejo.holds(&second, &[]);
    let found = client.concerning_me().await.unwrap();
    assert_eq!(found.len(), 1, "the code of one repository is not for me");
    forgejo.holds(&first, &[]);
    forgejo.answers_with("/repos/acme/widgets/pulls/1", 500, None, json!({}));
    let said = error(&client).await;
    assert!(matches!(said, FeedError::Unreachable { .. }), "not a part");

    refuse("/user");
    assert!(error(&client).await.to_string().contains("read:user"));
}

#[tokio::test]
async fn no_error_says_what_was_searched_for() {
    let nobody = ForgejoAddress::new("http://127.0.0.1:1").unwrap();
    let client = ForgejoClient::new(ForgejoConfig::new(host(), nobody), &token()).unwrap();
    let words = TitleWords::of("salary").unwrap();

    let said = client.titles(&words, &[widgets()]).await.unwrap_err();

    assert_eq!(
        said.to_string(),
        "the forge cannot be reached: no connection to Forgejo"
    );
}

#[tokio::test]
async fn a_repository_that_was_renamed_is_followed_and_the_token_goes_to_nobody_else() {
    let other = Forgejo::of_tom();
    let its_address = other.bind().await;
    let forgejo = Forgejo::of_tom();
    let from = "/repos/acme/widgets/issues/4";
    let sent_on = |to: String| forgejo.answers_with(from, 307, None, json!(to));
    let client = forgejo.serve().await;
    let text = async || client.item_text(number(4), &widgets()).await;

    forgejo.says("/repos/acme/renamed/issues/4", issue(4, "It hangs"));
    sent_on("/git/api/v1/repos/acme/renamed/issues/4".into());
    assert_eq!(
        text().await.unwrap(),
        Some(ItemText::new("Closes the gap."))
    );

    // Another service on the same host.
    for elsewhere in [
        "/other/git/api/v1/",
        "/git/api/v1-other/",
        "/git/api/v1/../../user",
    ] {
        sent_on(elsewhere.into());
        let asked = forgejo.asked().len();
        let said = text().await.unwrap_err().to_string();
        assert!(said.contains("sends on to another address"), "{said}");
        assert_eq!(forgejo.asked().len(), asked + 1);
    }
    sent_on(format!("{its_address}/git/api/v1{from}"));
    let said = text().await.unwrap_err().to_string();
    assert!(said.contains("sends on to another address"), "{said}");
    assert!(other.asked().is_empty());
}

#[tokio::test]
async fn so_many_requests_are_with_it_at_once_whatever_it_is_asked() {
    let forgejo = Forgejo::recorded("15");
    let client = forgejo.serve_with(|config| config.at_once = 2).await;

    let words = TitleWords::of("sign").unwrap();
    let repositories = [widgets()];
    let (mine, titles) = tokio::join!(client.concerning_me(), client.titles(&words, &repositories));

    assert!(mine.is_ok() && titles.is_ok());
    assert_eq!(forgejo.most_at_once.load(Ordering::SeqCst), 2);
}

fn branch(name: &str) -> ChangeId {
    ChangeId {
        repository: widgets(),
        branch: name.parse().unwrap(),
    }
}

const RECENT: &str = "/repos/acme/widgets/pulls?state=all&sort=recentupdate&limit=50&page=1";

async fn merged_from(forgejo: &Forgejo, name: &str) -> MergedBranch {
    let found = forgejo.serve().await.merged_from(&[branch(name)]).await;
    let [found] = <[_; 1]>::try_from(found.unwrap()).unwrap();
    found
}

#[tokio::test]
async fn a_merge_without_its_ref_is_none_and_one_of_a_fork_is_not_of_the_branch() {
    let forgejo = Forgejo::of_tom();
    let of_a_fork = from_a_fork(merged(6, "one", TWO));
    let without = merged(5, "one", TWO);
    let known = merged(4, "one", TWO);
    forgejo.lists(RECENT, &[of_a_fork, without, known]);
    let at = |name: &str| json!({ "ref": name, "object": { "type": "commit", "sha": ONE } });
    let refs = [at("refs/pull/4/heads"), at("refs/pull/4/head")];
    forgejo.says("/repos/acme/widgets/git/refs/pull/4/head", json!(refs));

    let found = merged_from(&forgejo, "one").await;

    let [only] = &found.pull_requests[..] else {
        panic!("{found:?}");
    };
    assert_eq!((only.number.get(), only.head.as_str()), (4, ONE));
    assert_eq!(found.unmerged, None);
}

#[tokio::test]
async fn of_those_that_were_not_merged_the_newest_open_one_of_the_branch_itself_counts() {
    let forgejo = Forgejo::of_tom();
    let mut closed = pull(9, "tom", "one", ONE);
    closed["state"] = json!("closed");
    let mut draft = pull(8, "tom", "one", ONE);
    draft["draft"] = json!(true);
    let of_a_fork = from_a_fork(pull(10, "anna", "one", ONE));
    let only_of_a_fork = from_a_fork(pull(11, "anna", "two", ONE));
    let pulls = [closed, draft, of_a_fork, only_of_a_fork];
    forgejo.lists(RECENT, &pulls);
    let unmerged = async |name: &str| {
        let found = merged_from(&forgejo, name).await.unmerged;
        found.map(|it| (it.number.get(), it.state))
    };

    assert_eq!(unmerged("one").await, Some((8, UnmergedState::Draft)));
    assert_eq!(unmerged("two").await, Some((11, UnmergedState::Open)));
    assert_eq!(unmerged("three").await, None);
}

#[tokio::test]
async fn the_branches_of_a_repository_are_asked_after_at_once_and_one_that_is_not_there_has_no_answer()
 {
    let forgejo = Forgejo::of_tom();
    forgejo.lists(RECENT, &[]);
    let gone = ChangeId {
        repository: "forgejo.home.lan/acme/gone".parse().unwrap(),
        ..branch("one")
    };

    let client = forgejo.serve().await;
    let branches = [branch("one"), gone, branch("two")];
    let found = client.merged_from(&branches).await.unwrap();

    let found: Vec<_> = found.into_iter().map(|it| it.change).collect();
    assert_eq!(found, [branch("one"), branch("two")]);
    assert_eq!(forgejo.asked().len(), 2, "one for each repository");
}
