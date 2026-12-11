//! What the release workflow asks of the workspace, which are no checks: its version, and the gate.
//!
//! `cargo xtask version` prints the version of the workspace, `[workspace.package]` in `Cargo.toml`.
//!
//! `cargo xtask release-gate` lets a release through only when all of these hold:
//!
//! - the ref (`GITHUB_REF`) is a tag `v<version>`, and `<version>` is the version of the workspace;
//! - the commit (`GITHUB_SHA`) is on `origin/main`;
//! - the latest `CI` check run of GitHub Actions on that commit concluded `success`.
//!   A check run of another GitHub App, under the same name, does not count.
//!
//! It fails closed: a `CI` run that is queued, in progress, failed, cancelled, skipped, timed out or not there stops
//! the release, and the output says which. Running the release again once `CI` is green lets it through; nothing
//! polls. The check runs come from `gh api` (`GH_TOKEN` in the environment), or from `--check-runs <file>`, a saved
//! answer of the same API.
//!
//! `--report-only` prints the verdicts and succeeds whatever they are: the dry run of a manual run of the workflow.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;

/// The name of the job `ci-success` of the workflow of CI, the one check that branch protection requires.
const CHECK_NAME: &str = "CI";

/// The GitHub App whose check runs are those of the workflows: GitHub Actions.
const CHECK_APP: &str = "github-actions";

/// The branch a release comes from.
const MAIN: &str = "origin/main";

/// The workspace manifest, relative to the workspace root.
const MANIFEST: &str = "Cargo.toml";

/// The argument of the gate that asks for the verdicts alone.
const REPORT_ONLY: &str = "--report-only";

/// The argument of the gate that names a saved answer of the check runs.
const CHECK_RUNS: &str = "--check-runs";

/// What the release workflow asks, by the word it has on the command line.
pub enum ReleaseTask {
    /// Print the version of the workspace.
    Version,
    /// Let a release through, or stop it.
    Gate {
        /// Print the verdicts, and succeed whatever they are.
        report: Report,
        /// A saved answer of the check runs, read instead of asking GitHub.
        check_runs: Option<PathBuf>,
    },
}

/// What the gate does with its verdicts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Report {
    /// Fail when a verdict stops the release.
    Enforce,
    /// Print the verdicts and succeed: the dry run.
    Only,
}

/// Why the arguments name no task of the release that can run.
#[derive(Debug, thiserror::Error)]
pub enum UsageError {
    #[error("`version` takes no arguments")]
    VersionTakesNone,
    #[error("`{CHECK_RUNS}` needs a file")]
    NoCheckRunsFile,
    #[error("`release-gate` takes `{REPORT_ONLY}` and `{CHECK_RUNS} <file>`, not `{argument}`")]
    UnknownArgument { argument: String },
}

impl ReleaseTask {
    /// The task that the arguments name, `None` when the first is no task of the release, or why they are wrong.
    pub fn parse(arguments: &[String]) -> Option<Result<Self, UsageError>> {
        let (task, rest) = arguments.split_first()?;
        match task.as_str() {
            "version" if rest.is_empty() => Some(Ok(ReleaseTask::Version)),
            "version" => Some(Err(UsageError::VersionTakesNone)),
            "release-gate" => Some(Self::gate(rest)),
            _ => None,
        }
    }

    fn gate(arguments: &[String]) -> Result<Self, UsageError> {
        let mut report = Report::Enforce;
        let mut check_runs = None;
        let mut arguments = arguments.iter();
        while let Some(argument) = arguments.next() {
            match argument.as_str() {
                REPORT_ONLY => report = Report::Only,
                CHECK_RUNS => {
                    let file = arguments.next().ok_or(UsageError::NoCheckRunsFile)?;
                    check_runs = Some(PathBuf::from(file));
                }
                other => {
                    return Err(UsageError::UnknownArgument {
                        argument: other.to_owned(),
                    });
                }
            }
        }
        Ok(ReleaseTask::Gate { report, check_runs })
    }

    /// Runs the task in the workspace at `root`.
    pub fn run(&self, root: &Path) -> Result<(), ReleaseError> {
        match self {
            ReleaseTask::Version => {
                println!("{}", workspace_version(root)?);
                Ok(())
            }
            ReleaseTask::Gate { report, check_runs } => gate(root, *report, check_runs.as_deref()),
        }
    }
}

/// Why a task of the release could not run, or why the gate stopped the release.
#[derive(Debug, thiserror::Error)]
pub enum ReleaseError {
    #[error("{MANIFEST} cannot be read: {reason}")]
    ManifestUnreadable { reason: String },
    #[error("{MANIFEST} is no manifest: {reason}")]
    NotAManifest { reason: String },
    #[error("{MANIFEST} has no `version` under `[workspace.package]`")]
    NoVersion,
    #[error("{name} is not set")]
    NotSet { name: &'static str },
    #[error("git cannot be started: {reason}")]
    GitDidNotStart { reason: String },
    #[error("release gate: stop before building")]
    Stopped,
}

/// The version of the workspace: `version` under `[workspace.package]` of the workspace manifest.
pub fn workspace_version(root: &Path) -> Result<String, ReleaseError> {
    let text = std::fs::read_to_string(root.join(MANIFEST)).map_err(|error| {
        ReleaseError::ManifestUnreadable {
            reason: error.to_string(),
        }
    })?;
    version_of(&text)
}

fn version_of(manifest: &str) -> Result<String, ReleaseError> {
    #[derive(Deserialize)]
    struct Manifest {
        workspace: Option<WorkspaceTable>,
    }
    #[derive(Deserialize)]
    struct WorkspaceTable {
        package: Option<Package>,
    }
    #[derive(Deserialize)]
    struct Package {
        version: Option<String>,
    }
    let manifest: Manifest =
        toml::from_str(manifest).map_err(|error| ReleaseError::NotAManifest {
            reason: error.to_string(),
        })?;
    manifest
        .workspace
        .and_then(|workspace| workspace.package)
        .and_then(|package| package.version)
        .ok_or(ReleaseError::NoVersion)
}

/// Why the check runs of the commit could not be read.
#[derive(Debug, thiserror::Error)]
enum CheckRunsError {
    #[error("{file} cannot be read: {reason}")]
    Unreadable { file: String, reason: String },
    #[error("GITHUB_REPOSITORY is not set")]
    NoRepository,
    #[error("gh cannot be started: {reason}")]
    GhDidNotStart { reason: String },
    #[error("gh api {path} failed ({status})")]
    GhFailed { path: String, status: String },
    #[error("they are no answer of the check runs API: {reason}")]
    NotCheckRuns { reason: String },
}

/// An answer of the check runs API: `GET /repos/{owner}/{repo}/commits/{ref}/check-runs`, in the part the gate reads.
#[derive(Debug, Deserialize)]
struct CheckRuns {
    #[serde(default)]
    check_runs: Vec<CheckRun>,
}

#[derive(Debug, Deserialize)]
struct CheckRun {
    id: u64,
    name: String,
    status: String,
    conclusion: Option<String>,
    started_at: Option<String>,
    html_url: Option<String>,
    /// The GitHub App that made the run; any app can make a run of any name.
    app: Option<CheckApp>,
}

#[derive(Debug, Deserialize)]
struct CheckApp {
    slug: String,
}

impl CheckRuns {
    fn parse(text: &str) -> Result<Self, CheckRunsError> {
        serde_json::from_str(text).map_err(|error| CheckRunsError::NotCheckRuns {
            reason: error.to_string(),
        })
    }
}

impl CheckRun {
    /// Whether this is a run of the job `CI` of the workflows, and not one of another app under its name.
    fn is_ci(&self) -> bool {
        self.name == CHECK_NAME && self.app.as_ref().is_some_and(|app| app.slug == CHECK_APP)
    }
}

/// One rule of the gate, and why it holds or not.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Verdict {
    proceed: Proceed,
    why: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Proceed {
    Yes,
    No,
}

impl Verdict {
    fn proceed(why: String) -> Self {
        Self {
            proceed: Proceed::Yes,
            why,
        }
    }

    fn stop(why: String) -> Self {
        Self {
            proceed: Proceed::No,
            why,
        }
    }
}

/// Runs the gate over the environment that GitHub Actions sets.
fn gate(root: &Path, report: Report, check_runs: Option<&Path>) -> Result<(), ReleaseError> {
    let git_ref = env("GITHUB_REF")?;
    let sha = env("GITHUB_SHA")?;
    let runs = match check_runs {
        Some(file) => std::fs::read_to_string(file).map_err(|error| CheckRunsError::Unreadable {
            file: file.display().to_string(),
            reason: error.to_string(),
        }),
        None => std::env::var("GITHUB_REPOSITORY")
            .map_err(|_| CheckRunsError::NoRepository)
            .and_then(|repository| fetch_check_runs(&repository, &sha)),
    }
    .and_then(|runs| CheckRuns::parse(&runs));
    let version = workspace_version(root)?;
    let verdicts = [
        tag_verdict(&git_ref, &version),
        on_main_verdict(&sha, is_ancestor(root, &sha)?),
        runs.map_or_else(
            |error| {
                Verdict::stop(format!(
                    "the `{CHECK_NAME}` check runs cannot be read: {error}"
                ))
            },
            |runs| ci_verdict(&runs),
        ),
    ];
    for verdict in &verdicts {
        let mark = match verdict.proceed {
            Proceed::Yes => "✓",
            Proceed::No => "✗",
        };
        println!("{mark} {}", verdict.why);
    }
    if verdicts
        .iter()
        .all(|verdict| verdict.proceed == Proceed::Yes)
    {
        println!("✓ release gate: proceed");
        return Ok(());
    }
    if report == Report::Only {
        println!("⊘ report only: the gate above would stop a release");
        return Ok(());
    }
    Err(ReleaseError::Stopped)
}

fn env(name: &'static str) -> Result<String, ReleaseError> {
    std::env::var(name).map_err(|_| ReleaseError::NotSet { name })
}

/// The ref is the tag `v<version>`.
fn tag_verdict(git_ref: &str, version: &str) -> Verdict {
    let Some(tagged) = git_ref.strip_prefix("refs/tags/v") else {
        return Verdict::stop(format!("`{git_ref}` is not a `v*` tag"));
    };
    if tagged == version {
        Verdict::proceed(format!("tag v{version} is the version of the workspace"))
    } else {
        Verdict::stop(format!(
            "tag v{tagged} is not the version of the workspace, {version}"
        ))
    }
}

/// The exit code of `git merge-base --is-ancestor`: 0 is on `main`, 1 is not, and any other, or none after a signal,
/// is that git could not tell.
fn on_main_verdict(sha: &str, exit: Option<i32>) -> Verdict {
    let short = sha.get(..12).unwrap_or(sha);
    match exit {
        Some(0) => Verdict::proceed(format!("{short} is on {MAIN}")),
        Some(1) => Verdict::stop(format!("{short} is not on {MAIN}")),
        Some(code) => Verdict::stop(format!(
            "git cannot tell whether {short} is on {MAIN} (exit {code})"
        )),
        None => Verdict::stop(format!(
            "git cannot tell whether {short} is on {MAIN} (it was killed)"
        )),
    }
}

/// The latest `CI` run of GitHub Actions concluded `success`.
fn ci_verdict(check_runs: &CheckRuns) -> Verdict {
    let latest = check_runs
        .check_runs
        .iter()
        .filter(|run| run.is_ci())
        .max_by_key(|run| (run.started_at.as_deref().unwrap_or_default(), run.id));
    let Some(run) = latest else {
        return Verdict::stop(format!(
            "no `{CHECK_NAME}` check run of GitHub Actions on this commit: CI never ran"
        ));
    };
    if run.status != "completed" {
        return Verdict::stop(format!(
            "`{CHECK_NAME}` has not concluded (status `{}`); run the release again once it is green",
            run.status
        ));
    }
    match run.conclusion.as_deref() {
        Some("success") => Verdict::proceed(format!(
            "`{CHECK_NAME}` concluded `success` ({})",
            run.html_url.as_deref().unwrap_or("no link")
        )),
        Some(conclusion) => Verdict::stop(format!("`{CHECK_NAME}` concluded `{conclusion}`")),
        None => Verdict::stop(format!("`{CHECK_NAME}` is completed with no conclusion")),
    }
}

/// Whether `sha` is on `origin/main`, as the exit code of git.
fn is_ancestor(root: &Path, sha: &str) -> Result<Option<i32>, ReleaseError> {
    let status = Command::new("git")
        .current_dir(root)
        .args(["merge-base", "--is-ancestor", sha, MAIN])
        .stdout(Stdio::null())
        .status()
        .map_err(|error| ReleaseError::GitDidNotStart {
            reason: error.to_string(),
        })?;
    Ok(status.code())
}

/// The `CI` check runs of the commit, through `gh api`.
fn fetch_check_runs(repository: &str, sha: &str) -> Result<String, CheckRunsError> {
    let path = format!(
        "repos/{repository}/commits/{sha}/check-runs?check_name={CHECK_NAME}&filter=all&per_page=100"
    );
    let output = Command::new("gh")
        .args(["api", "-H", "Accept: application/vnd.github+json", &path])
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| CheckRunsError::GhDidNotStart {
            reason: error.to_string(),
        })?;
    if !output.status.success() {
        return Err(CheckRunsError::GhFailed {
            path,
            status: output.status.to_string(),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const VERSION: &str = "0.2.0";
    const SHA: &str = "3672fe4a1b2c3d4e5f60718293a4b5c6d7e8f901";
    const SHORT: &str = "3672fe4a1b2c";
    const EARLY: &str = "2026-12-09T10:00:00Z";
    const LATE: &str = "2026-12-09T11:00:00Z";
    const URL: &str = "https://github.com/cruxy-eu/komrade/runs/1";
    const OTHER_APP: &str = "someones-app";

    fn run_of(app: &str, status: &str, conclusion: Option<&str>, started: &str, id: u64) -> Value {
        json!({
            "name": CHECK_NAME,
            "status": status,
            "conclusion": conclusion,
            "started_at": started,
            "id": id,
            "html_url": URL,
            "app": { "id": 15368, "slug": app },
        })
    }

    fn run(status: &str, conclusion: Option<&str>, started: &str, id: u64) -> Value {
        run_of(CHECK_APP, status, conclusion, started, id)
    }

    fn runs(runs: &[Value]) -> CheckRuns {
        CheckRuns::parse(&json!({ "check_runs": runs }).to_string()).unwrap()
    }

    fn stop(why: &str) -> Verdict {
        Verdict::stop(why.to_owned())
    }

    fn arguments(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn the_version_is_the_one_of_the_workspace_package() {
        let manifest = "[workspace]\nmembers = []\n\n[workspace.package]\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace.dependencies]\nfoo = { version = \"2\" }\n";

        assert_eq!(version_of(manifest).unwrap(), "0.1.0");
    }

    #[test]
    fn a_manifest_without_a_workspace_version_has_none() {
        let error = version_of("[package]\nname = \"komrade\"\nversion = \"0.1.0\"\n").unwrap_err();

        assert!(matches!(error, ReleaseError::NoVersion), "{error}");
    }

    #[test]
    fn the_version_of_this_workspace_is_read() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();

        assert!(workspace_version(root).is_ok());
    }

    #[test]
    fn the_words_of_the_release_are_tasks_and_others_are_not() {
        assert!(matches!(
            ReleaseTask::parse(&arguments(&["version"])),
            Some(Ok(ReleaseTask::Version))
        ));
        assert!(matches!(
            ReleaseTask::parse(&arguments(&["release-gate", "--report-only", "--check-runs", "runs.json"])),
            Some(Ok(ReleaseTask::Gate { report: Report::Only, check_runs: Some(file) })) if file == Path::new("runs.json")
        ));
        assert!(matches!(
            ReleaseTask::parse(&arguments(&["release-gate"])),
            Some(Ok(ReleaseTask::Gate {
                report: Report::Enforce,
                check_runs: None
            }))
        ));
        assert!(ReleaseTask::parse(&arguments(&["sans-io"])).is_none());
        assert!(ReleaseTask::parse(&[]).is_none());
    }

    #[test]
    fn a_wrong_argument_of_the_gate_is_refused() {
        assert!(matches!(
            ReleaseTask::parse(&arguments(&["release-gate", "--check-runs"])),
            Some(Err(UsageError::NoCheckRunsFile))
        ));
        assert!(matches!(
            ReleaseTask::parse(&arguments(&["release-gate", "--publish"])),
            Some(Err(UsageError::UnknownArgument { argument })) if argument == "--publish"
        ));
        assert!(matches!(
            ReleaseTask::parse(&arguments(&["version", "0.2.0"])),
            Some(Err(UsageError::VersionTakesNone))
        ));
    }

    #[test]
    fn the_tag_of_the_version_proceeds() {
        assert_eq!(
            tag_verdict("refs/tags/v0.2.0", VERSION),
            Verdict::proceed("tag v0.2.0 is the version of the workspace".to_owned())
        );
    }

    #[test]
    fn a_branch_is_refused() {
        assert_eq!(
            tag_verdict("refs/heads/main", VERSION),
            stop("`refs/heads/main` is not a `v*` tag")
        );
    }

    #[test]
    fn a_tag_of_another_version_is_refused() {
        assert_eq!(
            tag_verdict("refs/tags/v0.3.0", VERSION),
            stop("tag v0.3.0 is not the version of the workspace, 0.2.0")
        );
    }

    #[test]
    fn a_commit_on_main_proceeds() {
        assert_eq!(
            on_main_verdict(SHA, Some(0)),
            Verdict::proceed(format!("{SHORT} is on origin/main"))
        );
    }

    #[test]
    fn a_commit_off_main_is_refused() {
        assert_eq!(
            on_main_verdict(SHA, Some(1)),
            stop(&format!("{SHORT} is not on origin/main"))
        );
    }

    #[test]
    fn a_commit_that_git_cannot_place_is_refused() {
        let unknown_commit = 128;

        assert_eq!(
            on_main_verdict(SHA, Some(unknown_commit)),
            stop(&format!(
                "git cannot tell whether {SHORT} is on origin/main (exit 128)"
            ))
        );
        assert_eq!(
            on_main_verdict(SHA, None),
            stop(&format!(
                "git cannot tell whether {SHORT} is on origin/main (it was killed)"
            ))
        );
    }

    #[test]
    fn a_green_ci_proceeds() {
        assert_eq!(
            ci_verdict(&runs(&[run("completed", Some("success"), EARLY, 1)])),
            Verdict::proceed(format!("`CI` concluded `success` ({URL})"))
        );
    }

    #[test]
    fn a_red_ci_is_refused() {
        for conclusion in ["failure", "cancelled", "skipped", "timed_out"] {
            assert_eq!(
                ci_verdict(&runs(&[run("completed", Some(conclusion), EARLY, 1)])),
                stop(&format!("`CI` concluded `{conclusion}`")),
            );
        }
    }

    #[test]
    fn a_running_ci_is_refused() {
        assert_eq!(
            ci_verdict(&runs(&[run("in_progress", None, EARLY, 1)])),
            stop(
                "`CI` has not concluded (status `in_progress`); run the release again once it is green"
            )
        );
    }

    #[test]
    fn no_ci_run_is_refused() {
        let other_check = json!({
            "id": 7,
            "name": "clippy",
            "status": "completed",
            "conclusion": "success",
            "app": { "slug": CHECK_APP },
        });

        for answer in [
            runs(&[]),
            runs(&[other_check]),
            CheckRuns::parse("{}").unwrap(),
        ] {
            assert_eq!(
                ci_verdict(&answer),
                stop("no `CI` check run of GitHub Actions on this commit: CI never ran")
            );
        }
    }

    #[test]
    fn a_ci_run_of_another_app_does_not_count() {
        let spoofed = runs(&[run_of(OTHER_APP, "completed", Some("success"), LATE, 2)]);
        let red_and_spoofed = runs(&[
            run("completed", Some("failure"), EARLY, 1),
            run_of(OTHER_APP, "completed", Some("success"), LATE, 2),
        ]);

        assert_eq!(
            ci_verdict(&spoofed),
            stop("no `CI` check run of GitHub Actions on this commit: CI never ran")
        );
        assert_eq!(
            ci_verdict(&red_and_spoofed),
            stop("`CI` concluded `failure`")
        );
    }

    #[test]
    fn the_latest_ci_run_decides() {
        let green_again = runs(&[
            run("completed", Some("failure"), EARLY, 1),
            run("completed", Some("success"), LATE, 2),
        ]);
        let red_again = runs(&[
            run("completed", Some("success"), EARLY, 1),
            run("completed", Some("failure"), LATE, 2),
        ]);

        assert_eq!(ci_verdict(&green_again).proceed, Proceed::Yes);
        assert_eq!(ci_verdict(&red_again), stop("`CI` concluded `failure`"));
    }

    #[test]
    fn what_is_no_answer_of_the_check_runs_cannot_be_read() {
        let error = CheckRuns::parse("[1, 2]").unwrap_err();

        assert!(
            matches!(error, CheckRunsError::NotCheckRuns { .. }),
            "{error}"
        );
    }
}
