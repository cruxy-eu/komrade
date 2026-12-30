//! What is asked of a Forgejo, and what comes of its answers, over HTTP with a server of the test.
//!
//! The answers are written after the documentation of Forgejo and the source of Gitea 1.22, and were not recorded.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use komrade_kernel::{ItemNumber, Repository};
use komrade_review::{
    ChangeId, Checks, Concern, Extent, FeedError, ForgeHost, IssueState, ItemKind, ItemText,
    MergedBranch, PullRequestState, TitleWords, UnmergedState,
};
use komrade_review_forgejo::{ForgejoClient, ForgejoClientError, ForgejoConfig, ForgejoToken};
use serde_json::{Value, json};

const TOKEN: &str = "t0ps3cret";
const ONE: &str = "1111111111111111111111111111111111111111";
const TWO: &str = "2222222222222222222222222222222222222222";

/// A Forgejo below `/git`, which answers what it was told to, and `404` to all else.
#[derive(Clone, Default)]
struct Forgejo {
    answers: Arc<Mutex<BTreeMap<String, Answer>>>,
    asked: Arc<Mutex<Vec<String>>>,
}

#[derive(Clone)]
struct Answer {
    status: u16,
    total: Option<usize>,
    body: Value,
}

async fn answer(State(forgejo): State<Forgejo>, request: Request) -> axum::response::Response {
    let signed = request.headers().get("authorization");
    if signed.is_none_or(|it| it != "token t0ps3cret") {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let asked = request.uri().to_string().replace("/git/api/v1", "");
    forgejo.asked.lock().unwrap().push(asked.clone());
    let Some(answer) = forgejo.answers.lock().unwrap().get(&asked).cloned() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let status = StatusCode::from_u16(answer.status).unwrap();
    let total = answer
        .total
        .map(|total| [("x-total-count", total.to_string())]);
    (
        status,
        total.unwrap_or([("x-other", String::new())]),
        axum::Json(answer.body),
    )
        .into_response()
}

impl Forgejo {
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
        let of_each = |status: &&str| json!({ "context": "ci", "status": status });
        let statuses: Vec<_> = statuses.iter().map(of_each).collect();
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
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let app = Router::new().fallback(answer).with_state(self.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut config = ForgejoConfig {
            address: format!("http://{address}/git/"),
            ..ForgejoConfig::new(host())
        };
        set(&mut config);
        ForgejoClient::new(config, ForgejoToken::new(TOKEN)).unwrap()
    }
}

fn host() -> ForgeHost {
    ForgeHost::new("forgejo.home.lan").unwrap()
}

fn widgets() -> Repository {
    "forgejo.home.lan/acme/widgets".parse().unwrap()
}

fn search(filter: &str) -> String {
    format!("/repos/issues/search?type=pulls&state=open&{filter}=true&limit=50&page=1")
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
        "requested_reviewers": null,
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

#[tokio::test]
async fn a_pull_request_that_concerns_me_comes_whole_with_how_its_checks_stand() {
    let forgejo = Forgejo::of_tom();
    forgejo.lists(&search("created"), &[listed(4, "Tom")]);
    let mine = pull(4, "tom", "feat/sign-in", ONE);
    forgejo.holds(
        &mine,
        &[
            "success", "skipped", "pending", "failure", "error", "warning",
        ],
    );

    let found = forgejo.serve().await.concerning_me().await.unwrap();

    let [found] = &found[..] else {
        panic!("{found:?}");
    };
    assert_eq!(found.repository, widgets());
    assert_eq!((found.number.get(), found.title.as_str()), (4, "Sign in"));
    assert_eq!(found.head.as_str(), "feat/sign-in");
    assert_eq!(found.head_commit.as_str(), ONE);
    assert_eq!((found.base.as_str(), found.from_fork), ("main", false));
    assert_eq!(found.concern, Some(Concern::OpenedByMe));
    let checks = Checks {
        passed: 2,
        failed: 3,
        running: 1,
    };
    assert_eq!(found.checks, checks);
    assert_eq!(
        (found.fetch.address.as_str(), found.fetch.head_ref.as_str()),
        (
            "https://forgejo.home.lan/acme/widgets.git",
            "refs/pull/4/head"
        )
    );
}

#[tokio::test]
async fn only_what_names_me_asks_for_my_review_and_only_what_i_opened_is_mine() {
    let forgejo = Forgejo::of_tom();
    // Without knowing who asks, Forgejo leaves the filter out and lists everybody's.
    forgejo.lists(&search("created"), &[listed(1, "anna")]);
    let asking = [listed(2, "anna"), listed(3, "anna"), listed(5, "anna")];
    forgejo.lists(&search("review_requested"), &asking);
    let mut by_name = pull(2, "anna", "two", ONE);
    by_name["requested_reviewers"] = json!([null, { "login": "Tom" }]);
    let mut by_team = pull(3, "anna", "three", TWO);
    by_team["requested_reviewers"] = json!([null, { "login": "bert" }]);
    let mut closed_meanwhile = merged(5, "five", TWO);
    closed_meanwhile["requested_reviewers"] = json!([{ "login": "tom" }]);
    for pull in [by_name, by_team, closed_meanwhile] {
        forgejo.holds(&pull, &[]);
    }

    let found = forgejo.serve().await.concerning_me().await.unwrap();

    let found: Vec<_> = found
        .iter()
        .map(|it| (it.number.get(), it.concern))
        .collect();
    assert_eq!(found, [(2, Some(Concern::AsksMyReview))]);
}

#[tokio::test]
async fn a_list_is_read_page_after_page_up_to_the_limit_however_small_its_pages_are() {
    let forgejo = Forgejo::of_tom();
    let page = |page: u64| search("created").replace("page=1", &format!("page={page}"));
    for number in 1..=4 {
        let listed = json!([listed(number, "tom"), null]);
        forgejo.answers_with(&page(number), 200, Some(8), listed);
        forgejo.holds(&pull(number, "tom", "one", ONE), &[]);
    }
    let numbers = async |client: ForgejoClient| {
        let found = client.concerning_me().await.unwrap();
        found.iter().map(|it| it.number.get()).collect::<Vec<_>>()
    };

    assert_eq!(numbers(forgejo.serve().await).await, [1, 2, 3, 4]);
    let limited = forgejo.serve_with(|config| config.pull_request_limit = 3);
    assert_eq!(numbers(limited.await).await, [1, 2, 3]);
    assert!(!forgejo.asked().contains(&page(5)), "the count was reached");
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
async fn no_error_and_no_debug_says_the_token_or_what_was_searched_for() {
    let token = ForgejoToken::new(TOKEN);
    assert!(!format!("{token:?}").contains(TOKEN));
    let config = ForgejoConfig {
        address: "http://127.0.0.1:1".into(),
        ..ForgejoConfig::new(host())
    };
    let client = ForgejoClient::new(config.clone(), token.clone()).unwrap();
    let words = TitleWords::of("salary").unwrap();

    let said = client.titles(&words, &[widgets()]).await.unwrap_err();
    assert_eq!(
        said.to_string(),
        "the forge cannot be reached: no connection to Forgejo"
    );

    for address in ["forgejo.home.lan", "ssh://git@forgejo.home.lan"] {
        let config = ForgejoConfig {
            address: address.into(),
            ..config.clone()
        };
        let refused = ForgejoClient::new(config, token.clone()).err();
        let address = address.to_owned();
        assert_eq!(refused, Some(ForgejoClientError::NoAddress { address }));
    }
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
async fn a_merge_is_known_at_the_commit_that_was_merged_and_not_at_the_tip_of_its_branch() {
    let forgejo = Forgejo::of_tom();
    let pulls = [
        merged(4, "feat/sign-in", TWO),
        merged(5, "feat/no-ref", TWO),
        from_a_fork(merged(6, "feat/sign-in", TWO)),
    ];
    forgejo.lists(RECENT, &pulls);
    let git_ref = |name: &str| json!({ "ref": name, "object": { "type": "commit", "sha": ONE } });
    let asked = "/repos/acme/widgets/git/refs/pull/4/head";
    forgejo.says(asked, git_ref("refs/pull/4/head"));

    let found = merged_from(&forgejo, "feat/sign-in").await;
    let [only] = &found.pull_requests[..] else {
        panic!("{found:?}");
    };
    assert_eq!((only.number.get(), only.head.as_str()), (4, ONE));
    assert_eq!(found.unmerged, None);

    let others = [git_ref("refs/pull/4/heads"), git_ref("refs/pull/4/head")];
    forgejo.says(asked, json!(others));
    let found = merged_from(&forgejo, "feat/sign-in").await;
    assert_eq!(found.pull_requests.len(), 1);

    let found = merged_from(&forgejo, "feat/no-ref").await;
    assert_eq!(found.pull_requests, [], "nobody knows what was merged");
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

#[tokio::test]
async fn a_number_is_an_issue_a_pull_request_nothing_or_in_a_repository_that_i_may_not_read() {
    let forgejo = Forgejo::of_tom();
    let repositories = ["widgets", "gadgets", "gone"];
    let [widgets, gadgets, gone] =
        repositories.map(|name| format!("forgejo.home.lan/acme/{name}").parse().unwrap());
    forgejo.says("/repos/acme/widgets/issues/4", issue(4, "It hangs"));
    forgejo.says("/repos/acme/widgets/issues/5", listed(5, "tom"));
    forgejo.holds(&from_a_fork(merged(5, "one", ONE)), &[]);
    forgejo.says("/repos/acme/gadgets", json!({ "id": 8 }));
    let client = forgejo.serve().await;
    let all: [Repository; 3] = [widgets, gadgets, gone];

    let four = client.items(number(4), &all).await.unwrap();
    assert_eq!(four.len(), 2, "{four:?}");
    assert_eq!(four[&all[1]], None);
    let of_widgets = four[&all[0]].as_ref().unwrap();
    let state = IssueState::Open;
    assert_eq!(of_widgets.kind, ItemKind::Issue { state });

    let five = client.items(number(5), &all[..1]).await.unwrap();
    let kind = ItemKind::PullRequest {
        state: PullRequestState::Merged,
        head: "one".parse().unwrap(),
        base: "main".parse().unwrap(),
        from_fork: true,
    };
    assert_eq!(five[&all[0]].as_ref().unwrap().kind, kind);

    let text = client.item_text(number(4), &all[0]).await.unwrap();
    assert_eq!(text, Some(ItemText::new("Closes the gap.")));
    let none = client.item_text(number(4), &all[2]).await.unwrap();
    assert!(none.is_none());
}

#[tokio::test]
async fn words_find_only_titles_and_what_changed_last_comes_first() {
    let forgejo = Forgejo::of_tom();
    let mut newest = issue(3, "The SIGN is in the way");
    newest["updated_at"] = json!("2026-12-30T12:00:00Z");
    let found = [
        issue(1, "Sign in with a key"),
        issue(2, "Only its text has the words"),
        newest,
    ];
    let asked = "/repos/acme/widgets/issues?state=open&q=sign+in&limit=50&page=1";
    forgejo.lists(asked, &found);
    let words = TitleWords::of("Sign in").unwrap();
    let titles = async |client: ForgejoClient| {
        let found = client.titles(&words, &[widgets()]).await.unwrap();
        let numbers: Vec<_> = found.items.iter().map(|it| it.number.get()).collect();
        (numbers, found.extent)
    };

    let all = titles(forgejo.serve().await).await;
    assert_eq!(all, (vec![3, 1], Extent::Everything));
    let one = forgejo.serve_with(|config| config.titles_per_search = 1);
    assert_eq!(titles(one.await).await, (vec![3], Extent::Newest));
    forgejo.answers_with(asked, 200, Some(60), json!(found));
    let more = titles(forgejo.serve().await).await;
    assert_eq!(more, (vec![3, 1], Extent::Newest));
}
