//! GitHub pull requests, read through the `gh` CLI.
//!
//! [`PullRequestSource`] is the port; [`GhCli`] is the real thing.
//! [`PullRequests`] keeps the last answer per repository, so readers never
//! wait on the network.
//!
//! Next to it, [`GitHubApi`] asks GitHub's GraphQL API one question, for review:
//! which open pull requests concern the login, each whole, with how its checks stand.

mod api;

pub use api::{
    AskError, BRANCHES_PER_QUESTION, CommitChecks, Cursor, FoundPullRequests, GitHubApi,
    GitHubClient, GitHubClientConfig, GitHubClientError, HeadBranch, ListPage, MergedBranch,
    MergedPullRequest, OpenPullRequest, PAGE_SIZE, Page, Pages, RepositoryName, StackPlace,
    UnmergedPullRequest,
};

use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::RwLock;

#[derive(Debug, thiserror::Error)]
pub enum GitHubError {
    #[error("failed to run gh: {0}")]
    Spawn(std::io::Error),
    #[error("gh failed: {0}")]
    Command(String),
    #[error("unexpected output from gh: {0}")]
    Parse(serde_json::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum PullRequestState {
    Open,
    Merged,
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub state: PullRequestState,
    pub is_draft: bool,
    /// The branch it merges into.
    #[serde(rename = "baseRefName")]
    pub base: String,
    /// The branch it comes from.
    #[serde(rename = "headRefName")]
    pub head: String,
    pub url: String,
}

/// How a pull request is merged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeMethod {
    Squash,
    Merge,
    Rebase,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AllowedMergeMethods {
    squash_merge_allowed: bool,
    merge_commit_allowed: bool,
    rebase_merge_allowed: bool,
}

impl MergeMethod {
    /// The flag `gh pr merge` takes for it.
    fn flag(self) -> &'static str {
        match self {
            Self::Squash => "--squash",
            Self::Merge => "--merge",
            Self::Rebase => "--rebase",
        }
    }

    /// What it is called in a sentence.
    pub fn label(self) -> &'static str {
        match self {
            Self::Squash => "squash",
            Self::Merge => "merge commit",
            Self::Rebase => "rebase",
        }
    }

    /// The method a repository merges with, from what it allows: squash
    /// when allowed, else a merge commit, else a rebase.
    fn preferred(json: &[u8]) -> Result<Self, GitHubError> {
        let allowed: AllowedMergeMethods =
            serde_json::from_slice(json).map_err(GitHubError::Parse)?;
        if allowed.squash_merge_allowed {
            Ok(Self::Squash)
        } else if allowed.merge_commit_allowed {
            Ok(Self::Merge)
        } else if allowed.rebase_merge_allowed {
            Ok(Self::Rebase)
        } else {
            Err(GitHubError::Command(
                "the repository allows no merge method".to_string(),
            ))
        }
    }
}

/// Where pull requests come from.
pub trait PullRequestSource {
    /// The pull requests of the repository that has a worktree at
    /// `worktree`, newest first.
    fn pull_requests(&self, worktree: &Path) -> Result<Vec<PullRequest>, GitHubError>;
}

/// GitHub through the `gh` CLI, with the user's own login.
#[derive(Debug, Clone, Copy, Default)]
pub struct GhCli;

impl GhCli {
    /// How many pull requests are read per repository.
    const LIMIT: &str = "200";

    fn parse(json: &[u8]) -> Result<Vec<PullRequest>, GitHubError> {
        serde_json::from_slice(json).map_err(GitHubError::Parse)
    }

    /// Run `gh` with `args` in `worktree` and return what it prints.
    fn run(worktree: &Path, args: &[&str]) -> Result<Vec<u8>, GitHubError> {
        let output = Command::new("gh")
            .args(args)
            .current_dir(worktree)
            .output()
            .map_err(GitHubError::Spawn)?;
        if !output.status.success() {
            return Err(GitHubError::Command(
                String::from_utf8_lossy(&output.stderr).trim().to_string(),
            ));
        }
        Ok(output.stdout)
    }

    /// Merge pull request `number` of the repository that has a worktree
    /// at `worktree`, with the method the repository prefers. Returns that
    /// method. The branches, local and remote, stay.
    pub fn merge(&self, worktree: &Path, number: u64) -> Result<MergeMethod, GitHubError> {
        let allowed = Self::run(
            worktree,
            &[
                "repo",
                "view",
                "--json",
                "squashMergeAllowed,mergeCommitAllowed,rebaseMergeAllowed",
            ],
        )?;
        let method = MergeMethod::preferred(&allowed)?;
        Self::run(
            worktree,
            &["pr", "merge", &number.to_string(), method.flag()],
        )?;
        Ok(method)
    }
}

impl PullRequestSource for GhCli {
    fn pull_requests(&self, worktree: &Path) -> Result<Vec<PullRequest>, GitHubError> {
        let output = Self::run(
            worktree,
            &[
                "pr",
                "list",
                "--state",
                "all",
                "--limit",
                Self::LIMIT,
                "--json",
                "number,title,state,isDraft,baseRefName,headRefName,url",
            ],
        )?;
        Self::parse(&output)
    }
}

/// The last known pull requests of each repository. Reading never touches
/// the network; [`PullRequests::refresh`] does, and is meant for a
/// background task.
#[derive(Debug, Default)]
pub struct PullRequests {
    by_repository: RwLock<HashMap<PathBuf, Vec<PullRequest>>>,
}

impl PullRequests {
    /// The pull request for `branch` in `repository`: the open one, or else
    /// the newest.
    pub fn find(&self, repository: &Path, branch: &str) -> Option<PullRequest> {
        let by_repository = self.by_repository.read().unwrap();
        let of_branch: Vec<&PullRequest> = by_repository
            .get(repository)?
            .iter()
            .filter(|pull_request| pull_request.head == branch)
            .collect();
        of_branch
            .iter()
            .find(|pull_request| pull_request.state == PullRequestState::Open)
            .or_else(|| {
                of_branch
                    .iter()
                    .max_by_key(|pull_request| pull_request.number)
            })
            .map(|pull_request| (*pull_request).clone())
    }

    /// Read the pull requests of `repository` again, through its worktree
    /// at `worktree`. A repository that cannot be read keeps what it had.
    /// Returns whether anything changed.
    pub fn refresh<S: PullRequestSource>(
        &self,
        source: &S,
        repository: &Path,
        worktree: &Path,
    ) -> bool {
        let Ok(pull_requests) = source.pull_requests(worktree) else {
            return false;
        };
        let mut by_repository = self.by_repository.write().unwrap();
        if by_repository.get(repository) == Some(&pull_requests) {
            return false;
        }
        by_repository.insert(repository.to_path_buf(), pull_requests);
        true
    }

    /// Forget every repository not among `repositories`.
    pub fn retain(&self, repositories: &[PathBuf]) {
        self.by_repository
            .write()
            .unwrap()
            .retain(|repository, _| repositories.contains(repository));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed(Result<Vec<PullRequest>, ()>);

    impl PullRequestSource for Fixed {
        fn pull_requests(&self, _worktree: &Path) -> Result<Vec<PullRequest>, GitHubError> {
            self.0
                .clone()
                .map_err(|()| GitHubError::Command("not a GitHub repository".to_string()))
        }
    }

    fn pull_request(number: u64, head: &str, state: PullRequestState) -> PullRequest {
        PullRequest {
            number,
            title: format!("change {number}"),
            state,
            is_draft: false,
            base: "main".to_string(),
            head: head.to_string(),
            url: format!("https://github.com/acme/app/pull/{number}"),
        }
    }

    #[test]
    fn gh_output_parses_into_pull_requests() {
        let json = br#"[{"baseRefName":"main","headRefName":"feat/login","isDraft":true,"number":83,"state":"OPEN","title":"add login","url":"https://github.com/acme/app/pull/83"},{"baseRefName":"release/1","headRefName":"fix/crash","isDraft":false,"number":80,"state":"MERGED","title":"fix crash","url":"https://github.com/acme/app/pull/80"}]"#;

        let pull_requests = GhCli::parse(json).unwrap();

        assert_eq!(
            pull_requests[0],
            PullRequest {
                number: 83,
                title: "add login".to_string(),
                state: PullRequestState::Open,
                is_draft: true,
                base: "main".to_string(),
                head: "feat/login".to_string(),
                url: "https://github.com/acme/app/pull/83".to_string(),
            }
        );
        assert_eq!(pull_requests[1].state, PullRequestState::Merged);
        assert_eq!(pull_requests[1].base, "release/1");
    }

    #[test]
    fn a_repository_merges_with_squash_when_it_allows_it() {
        let method = |squash: bool, merge: bool, rebase: bool| {
            MergeMethod::preferred(
                format!(
                    r#"{{"mergeCommitAllowed":{merge},"rebaseMergeAllowed":{rebase},"squashMergeAllowed":{squash}}}"#
                )
                .as_bytes(),
            )
        };

        assert_eq!(method(true, true, true).unwrap(), MergeMethod::Squash);
        assert_eq!(method(false, true, true).unwrap(), MergeMethod::Merge);
        assert_eq!(method(false, false, true).unwrap(), MergeMethod::Rebase);
        assert!(method(false, false, false).is_err());
    }

    #[test]
    fn the_open_pull_request_of_a_branch_wins_over_newer_closed_ones() {
        let cache = PullRequests::default();
        let repository = Path::new("/repos/app/.git");
        let source = Fixed(Ok(vec![
            pull_request(9, "feat/login", PullRequestState::Closed),
            pull_request(7, "feat/login", PullRequestState::Open),
            pull_request(5, "feat/login", PullRequestState::Merged),
            pull_request(8, "fix/crash", PullRequestState::Merged),
            pull_request(3, "fix/crash", PullRequestState::Closed),
        ]));

        assert!(cache.refresh(&source, repository, Path::new("/repos/app")));

        assert_eq!(cache.find(repository, "feat/login").unwrap().number, 7);
        assert_eq!(cache.find(repository, "fix/crash").unwrap().number, 8);
        assert_eq!(cache.find(repository, "main"), None);
        assert_eq!(
            cache.find(Path::new("/repos/other/.git"), "feat/login"),
            None
        );
    }

    #[test]
    fn a_failed_read_keeps_what_was_known() {
        let cache = PullRequests::default();
        let repository = Path::new("/repos/app/.git");
        let worktree = Path::new("/repos/app");
        let known = Fixed(Ok(vec![pull_request(
            7,
            "feat/login",
            PullRequestState::Open,
        )]));
        cache.refresh(&known, repository, worktree);

        assert!(!cache.refresh(&known, repository, worktree));
        assert!(!cache.refresh(&Fixed(Err(())), repository, worktree));

        assert_eq!(cache.find(repository, "feat/login").unwrap().number, 7);
    }

    #[test]
    fn repositories_that_are_gone_are_forgotten() {
        let cache = PullRequests::default();
        let repository = Path::new("/repos/app/.git");
        let source = Fixed(Ok(vec![pull_request(
            7,
            "feat/login",
            PullRequestState::Open,
        )]));
        cache.refresh(&source, repository, Path::new("/repos/app"));

        cache.retain(&[PathBuf::from("/repos/other/.git")]);

        assert_eq!(cache.find(repository, "feat/login"), None);
    }
}
