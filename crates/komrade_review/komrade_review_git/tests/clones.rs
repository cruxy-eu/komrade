//! Review's clones over repositories in a temporary directory: a repository that plays the forge, and the clones
//! that fetch from it. Nothing reaches a network.

use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use komrade_git::GitoxideBackend;
use komrade_kernel::Repository;
use komrade_review::{
    BaseRead, BranchName, ChangeHead, Clones, CommitId, CommitRange, CommitsSince, FetchError,
    FetchSource, FileAtHead, HeadToFetch, ReadError,
};
use komrade_review_git::{Access, GitClones, GitClonesConfiguration, OwnAccess};
use tempfile::TempDir;
use tokio::task::JoinHandle;

/// A repository that plays the forge: it has branches, and keeps the head of each pull request under a ref of its
/// own, as a forge does.
struct Forge {
    directory: TempDir,
}

impl Forge {
    /// A forge whose repository has one commit, on `main`.
    fn new() -> Self {
        let forge = Self {
            directory: tempfile::tempdir().expect("a directory"),
        };
        forge.git(&["init", "--quiet", "--initial-branch=main"]);
        forge.commit("README.md", "widgets\n", "start");
        forge
    }

    fn path(&self) -> &Path {
        self.directory.path()
    }

    fn git(&self, arguments: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(self.path())
            .args(["-c", "user.name=Ada", "-c", "user.email=ada@example.com"])
            .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
            .args(arguments)
            .env("GIT_AUTHOR_DATE", "2026-11-28T09:14:02Z")
            .env("GIT_COMMITTER_DATE", "2026-11-28T09:14:02Z")
            .output()
            .expect("git runs");
        assert!(
            output.status.success(),
            "git {arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    /// Writes `content` to `file` on the branch that is checked out, commits it, and returns the commit.
    fn commit(&self, file: &str, content: impl AsRef<[u8]>, title: &str) -> CommitId {
        let path = self.path().join(file);
        std::fs::create_dir_all(path.parent().expect("a file in the repository"))
            .expect("its directory is made");
        std::fs::write(path, content).expect("the file is written");
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "--message", title]);
        self.head()
    }

    fn head(&self) -> CommitId {
        CommitId::new(&self.git(&["rev-parse", "HEAD"])).expect("a commit")
    }

    /// Starts `branch` from `from`, and checks it out.
    fn branch(&self, branch: &str, from: &str) {
        self.git(&["switch", "--quiet", "--create", branch, from]);
    }

    /// A clone of it on this machine, as the user has one, with `main` checked out.
    fn cloned(&self) -> Self {
        let mine = Self {
            directory: tempfile::tempdir().expect("a directory"),
        };
        self.git(&["clone", "--quiet", ".", &mine.path().display().to_string()]);
        mine
    }

    /// The forge keeps the head of pull request `number` at what is checked out.
    fn pull_request(&self, number: u64) {
        self.git(&["update-ref", &head_ref(number), "HEAD"]);
    }

    /// Every ref of the repository, with its commit.
    fn refs(&self) -> String {
        self.git(&["for-each-ref"])
    }

    /// The head `commit` of pull request `number`, which merges into `base`, as review asks for it.
    fn wanted(&self, number: u64, commit: &CommitId, base: &str) -> HeadToFetch {
        HeadToFetch {
            repository: repository(),
            source: FetchSource {
                address: self.path().display().to_string(),
                head_ref: head_ref(number),
            },
            which: ChangeHead::Pushed,
            head: commit.clone(),
            base: BranchName::new(base).expect("a branch"),
        }
    }

    /// The head `commit` of the branch `branch` that is not pushed, which is compared with `base`.
    fn wanted_here(&self, branch: &str, commit: &CommitId, base: &str) -> HeadToFetch {
        HeadToFetch {
            source: FetchSource {
                address: self.path().display().to_string(),
                head_ref: format!("refs/heads/{branch}"),
            },
            which: ChangeHead::Local,
            ..self.wanted(0, commit, base)
        }
    }
}

fn head_ref(number: u64) -> String {
    format!("refs/pull/{number}/head")
}

fn repository() -> Repository {
    "example.com/acme/widgets".parse().expect("a repository")
}

/// A fetch from a forge that takes the connection and says nothing, so it holds up the others into that clone.
struct Hanging {
    fetch: JoinHandle<bool>,
    says_nothing: TcpStream,
}

impl Hanging {
    /// Has the clones fetch `head` from there, and returns once that is on its way.
    async fn fetch(kept: &Kept, mut head: HeadToFetch) -> Self {
        let silent = TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = silent.local_addr().expect("an address").port();
        head.source.address = format!("http://127.0.0.1:{port}/widgets.git");
        let clones = kept.clones.clone();
        let fetch = tokio::spawn(async move { clones.fetch(&head).await.is_err() });
        let connected = tokio::task::spawn_blocking(move || silent.accept()).await;
        let (says_nothing, _) = connected.expect("it runs").expect("a connection");
        Self {
            fetch,
            says_nothing,
        }
    }

    /// The forge hangs up. The fetch was on its way until now.
    async fn end(self) {
        assert!(!self.fetch.is_finished());
        drop(self.says_nothing);
        assert!(self.fetch.await.expect("it ends"));
    }
}

/// Clones in a directory of their own.
struct Kept {
    clones: GitClones<GitoxideBackend>,
    directory: TempDir,
}

impl Kept {
    fn new() -> Self {
        let directory = tempfile::tempdir().expect("a directory");
        let clones = GitClones::new(
            GitoxideBackend::without_repository(),
            GitClonesConfiguration::new(directory.path().join("clones")),
        );
        Self { clones, directory }
    }

    /// Has the clones fetch `head`, and says which commits make its change.
    async fn fetch(&self, head: &HeadToFetch) -> exn::Result<CommitRange, FetchError> {
        Ok(self.clones.fetch(head).await?.range)
    }

    /// The clones of the next run of the daemon, over the same directory.
    fn next_run(self) -> Self {
        self.next_run_that_waits(GitClonesConfiguration::FETCH_LIMIT)
    }

    /// The same, where a fetch may take as long as `fetch_limit`.
    fn next_run_that_waits(self, fetch_limit: Duration) -> Self {
        let configuration = GitClonesConfiguration::new(self.directory.path().join("clones"));
        let clones = GitClones::new(
            GitoxideBackend::without_repository(),
            GitClonesConfiguration {
                fetch_limit,
                ..configuration
            },
        );
        Self { clones, ..self }
    }

    /// Where the clone is once it was put aside.
    fn aside(&self) -> PathBuf {
        self.clone_path().with_extension("spoiled")
    }

    /// The files of the clone below `directory` whose names end with `end`.
    fn files(&self, directory: &str, end: &str) -> Vec<PathBuf> {
        let entries = std::fs::read_dir(self.clone_path().join(directory)).expect("a directory");
        let files = entries.map(|entry| entry.expect("an entry").path());
        let files: Vec<PathBuf> = files
            .filter(|path| path.to_string_lossy().ends_with(end))
            .collect();
        assert!(!files.is_empty(), "{directory} has no `{end}`");
        files
    }

    fn clone_path(&self) -> PathBuf {
        self.directory
            .path()
            .join("clones/example.com/acme/widgets.git")
    }
}

/// The titles of the commits of `range`, and the patch.
async fn read(clones: &GitClones<GitoxideBackend>, range: &CommitRange) -> (Vec<String>, String) {
    let diff = clones.read(&repository(), range).await.expect("read");
    let titles = diff
        .commits
        .into_iter()
        .map(|commit| commit.title)
        .collect();
    (titles, diff.patch)
}

#[tokio::test]
async fn a_head_is_fetched_with_what_it_changes_against_its_base() {
    let forge = Forge::new();
    let start = forge.head();
    forge.branch("feature/one", "main");
    forge.commit("one.txt", "one\n", "add one");
    let head = forge.commit("two.txt", "two\n", "add two");
    forge.pull_request(7);
    // The base branch moves on after the change left it, and that is no part of the change.
    forge.git(&["switch", "--quiet", "main"]);
    forge.commit("README.md", "widgets, and more\n", "say more");
    let kept = Kept::new();

    let range = kept
        .fetch(&forge.wanted(7, &head, "main"))
        .await
        .expect("fetched");
    let diff = kept.clones.read(&repository(), &range).await.expect("read");

    assert_eq!(
        range,
        CommitRange {
            base: start,
            head: head.clone()
        }
    );
    let titles: Vec<&str> = diff
        .commits
        .iter()
        .map(|commit| commit.title.as_str())
        .collect();
    assert_eq!(titles, ["add one", "add two"]);
    assert_eq!(diff.commits[1].id, head);
    assert_eq!(diff.commits[1].author, "Ada");
    assert_eq!(
        diff.commits[1].authored_at.to_rfc3339(),
        "2026-11-28T09:14:02+00:00"
    );
    assert!(
        diff.patch
            .starts_with("diff --git a/one.txt b/one.txt\nnew file mode 100644\n"),
        "{}",
        diff.patch
    );
    assert!(diff.patch.contains("\ndiff --git a/two.txt b/two.txt\n"));
    assert!(!diff.patch.contains("README.md"), "{}", diff.patch);
    assert!(kept.clone_path().join("HEAD").is_file());
}

#[tokio::test]
async fn the_patch_of_a_head_reads_as_the_files_that_it_changes() {
    use komrade_review_diff::{FileStatus, Patch};

    let forge = Forge::new();
    forge.commit(
        "docs/guide.md",
        "a line of the guide\n".repeat(8),
        "write the guide",
    );
    forge.commit("old.txt", "to go\n", "add what goes");
    forge.branch("feature/one", "main");
    forge.git(&["mv", "docs/guide.md", "docs/manual.md"]);
    forge.git(&["rm", "--quiet", "old.txt"]);
    forge.commit(
        "docs/manual.md",
        &("a line of the guide\n".repeat(8) + "and one more\n"),
        "rename",
    );
    let head = forge.commit("README.md", "widgets\nand gadgets", "say more");
    forge.pull_request(7);
    let kept = Kept::new();

    let range = kept
        .fetch(&forge.wanted(7, &head, "main"))
        .await
        .expect("fetched");
    let diff = kept.clones.read(&repository(), &range).await.expect("read");

    let patch = Patch::parse(&diff.patch).expect("a patch that review reads");
    let files: Vec<_> = patch
        .files()
        .iter()
        .map(|file| {
            (
                file.path(),
                file.status().clone(),
                file.added(),
                file.removed(),
            )
        })
        .collect();
    assert_eq!(
        files,
        [
            ("README.md", FileStatus::Modified, 1, 0),
            (
                "docs/manual.md",
                FileStatus::Renamed {
                    from: "docs/guide.md".to_owned()
                },
                1,
                0
            ),
            ("old.txt", FileStatus::Deleted, 0, 1),
        ]
    );
}

/// The lines that the patch of one file has on the new side, each with its number and with its end.
fn new_side(patch: &str) -> Vec<(usize, String)> {
    let mut lines: Vec<(usize, String)> = Vec::new();
    let mut next = None;
    for line in patch.split_inclusive('\n') {
        if let Some(header) = line.strip_prefix("@@ ") {
            let (_, new) = header.split_once('+').expect("a new side");
            let start = new.split([',', ' ']).next().expect("a start");
            next = Some(start.parse().expect("a number"));
        } else if let Some(number) = &mut next
            && let Some(text) = line.strip_prefix(['+', ' '])
        {
            lines.push((*number, text.to_owned()));
            *number += 1;
        }
    }
    lines
}

#[tokio::test]
async fn each_line_of_a_whole_file_is_the_one_that_the_patch_of_that_head_has() {
    use komrade_review_diff::Patch;

    /// Twelve lines that end with `end`, of which the sixth is `sixth`.
    fn twelve(sixth: &[u8], end: &[u8]) -> Vec<u8> {
        let line = |number: u8| match number {
            6 => sixth.to_vec(),
            _ => format!("line {number}").into_bytes(),
        };
        (1..=12)
            .flat_map(|number| [line(number), end.to_vec()].concat())
            .collect()
    }

    let forge = Forge::new();
    let files: [(&str, &[u8], &[u8]); 4] = [
        ("crlf.txt", b"new", b"\r\n"),
        // A byte of another encoding, and a character of UTF-8 that is cut off at the end of its line.
        ("latin.txt", b"caf\xe9", b"\n"),
        ("cut_off.txt", b"5 \xe2\x82", b"\n"),
        ("plain.txt", b"new", b"\n"),
    ];
    for (path, _, end) in files {
        forge.commit(path, twelve(b"old", end), path);
    }
    forge.commit("no_end.txt", "one\ntwo\n", "add one that has an end");
    forge.commit("film.bin", b"a\0b", "add a film");
    forge.branch("feature/one", "main");
    for (path, new, end) in files {
        forge.commit(path, twelve(new, end), path);
    }
    forge.commit("no_end.txt", "one\nthree", "take its end");
    let head = forge.commit("film.bin", b"a\0c", "change the film");
    forge.pull_request(7);
    let kept = Kept::new();
    let range = kept
        .fetch(&forge.wanted(7, &head, "main"))
        .await
        .expect("fetched");
    let diff = kept.clones.read(&repository(), &range).await.expect("read");

    let changed = Patch::split(&diff.patch).expect("a patch that review reads");
    assert_eq!(changed.len(), 6, "{}", diff.patch);
    for (file, patch) in changed {
        let whole = kept
            .clones
            .file(&repository(), &head, file.path())
            .await
            .expect("read");
        if file.path() == "film.bin" {
            assert!(file.is_binary());
            assert_eq!(whole, Some(FileAtHead::Binary { bytes: 3 }));
            continue;
        }
        let Some(FileAtHead::Text(text)) = whole else {
            panic!("{} is no text: {whole:?}", file.path());
        };
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        let shown = new_side(patch);
        assert!(!shown.is_empty(), "{patch}");
        for (number, line) in shown {
            // The patch ends each of its own lines, and says apart that the file does not.
            let no_end = file.path() == "no_end.txt" && number == lines.len();
            let line = if no_end { line.trim_end() } else { &line };
            assert_eq!(lines[number - 1], line, "{}:{number}", file.path());
        }
    }
    let text = |text: &str| Some(FileAtHead::Text(text.to_owned()));
    let file = async |path: &str| {
        let read = kept.clones.file(&repository(), &head, path).await;
        read.expect("read")
    };
    assert_eq!(file("no_end.txt").await, text("one\nthree"));
    assert!(diff.patch.contains("+caf\u{fffd}\n"), "{}", diff.patch);
    assert!(diff.patch.contains("+new\r\n"), "{}", diff.patch);
}

#[tokio::test]
async fn a_head_that_the_clone_no_longer_has_is_not_held() {
    let forge = Forge::new();
    forge.branch("feature/one", "main");
    let head = forge.commit("one.txt", "one\n", "add one");
    forge.pull_request(7);
    let kept = Kept::new();
    let read = async || {
        let read = kept.clones.file(&repository(), &head, "one.txt").await;
        read.map_err(|error| (*error).clone())
    };
    kept.fetch(&forge.wanted(7, &head, "main"))
        .await
        .expect("fetched");
    assert_eq!(read().await, Ok(Some(FileAtHead::Text("one\n".to_owned()))));

    std::fs::remove_dir_all(kept.clone_path()).expect("the clone is gone");

    assert_eq!(read().await, Err(ReadError::NotFetched));
}

#[tokio::test]
async fn a_head_that_was_fetched_is_read_again_with_its_forge_gone() {
    let forge = Forge::new();
    forge.branch("feature/one", "main");
    let head = forge.commit("one.txt", "one\n", "add one");
    forge.pull_request(7);
    let wanted = forge.wanted(7, &head, "main");
    let kept = Kept::new();
    let first = kept.fetch(&wanted).await.expect("fetched");
    let before = read(&kept.clones, &first).await;

    drop(forge);
    let again = kept.fetch(&wanted).await.expect("held already");

    assert_eq!(again, first);
    assert_eq!(kept.clones.held(&wanted).await.expect("held"), first);
    assert_eq!(read(&kept.clones, &again).await, before);
    assert_eq!(before.0, ["add one"]);
}

#[tokio::test]
async fn a_pushed_head_that_is_held_gets_the_base_of_its_forge_again_only_when_it_is_refreshed() {
    let forge = Forge::new();
    forge.branch("feature/one", "main");
    let first = forge.commit("one.txt", "one\n", "add one");
    let head = forge.commit("two.txt", "two\n", "add two");
    forge.pull_request(7);
    let wanted = forge.wanted(7, &head, "main");
    let kept = Kept::new();
    let before = kept.fetch(&wanted).await.expect("fetched");

    // The first of its two commits is merged meanwhile.
    forge.git(&["update-ref", "refs/heads/main", first.as_str()]);
    let looked_at = kept.fetch(&wanted).await.expect("held already");
    let refreshed = kept.clones.fetch_again(&wanted).await.expect("fetched");

    assert_eq!(looked_at, before);
    assert_eq!((refreshed.base, &refreshed.head), (first.clone(), &head));
    drop(forge);
    let failed = kept.clones.fetch_again(&wanted).await;
    assert!(failed.is_err());
    let held = kept.clones.held(&wanted).await.expect("held");
    assert_eq!(held.base, first);
}

#[tokio::test]
async fn a_head_that_only_a_forge_that_is_switched_off_has_is_not_fetched() {
    let forge = Forge::new();
    forge.branch("feature/one", "main");
    let head = forge.commit("one.txt", "one\n", "add one");
    forge.pull_request(7);
    let kept = Kept::new();

    let not_held = kept.clones.held(&forge.wanted(7, &head, "main")).await;

    assert_eq!(*not_held.expect_err("not held"), FetchError::SwitchedOff);
    assert!(!kept.clone_path().exists(), "nothing was made for it");
}

#[tokio::test]
async fn a_head_that_moves_is_fetched_again_and_both_heads_stay_readable() {
    let forge = Forge::new();
    forge.branch("feature/one", "main");
    let first = forge.commit("one.txt", "one\n", "add one");
    forge.pull_request(7);
    let kept = Kept::new();
    let at_first = kept
        .fetch(&forge.wanted(7, &first, "main"))
        .await
        .expect("fetched");

    let second = forge.commit("two.txt", "two\n", "add two");
    forge.pull_request(7);
    let at_second = kept
        .fetch(&forge.wanted(7, &second, "main"))
        .await
        .expect("fetched");

    assert_eq!(at_second.base, at_first.base);
    assert_eq!(read(&kept.clones, &at_first).await.0, ["add one"]);
    assert_eq!(
        read(&kept.clones, &at_second).await.0,
        ["add one", "add two"]
    );
}

#[tokio::test]
async fn a_head_that_was_pushed_over_keeps_its_old_commits_readable() {
    let forge = Forge::new();
    forge.branch("feature/one", "main");
    let first = forge.commit("one.txt", "one\n", "add one");
    forge.pull_request(7);
    let kept = Kept::new();
    let at_first = kept
        .fetch(&forge.wanted(7, &first, "main"))
        .await
        .expect("fetched");

    // The branch is written again from its base: the forge no longer has the first head.
    forge.git(&["reset", "--quiet", "--hard", "main"]);
    let second = forge.commit("one.txt", "one, again\n", "add one, again");
    forge.pull_request(7);
    forge.git(&["reflog", "expire", "--expire=now", "--all"]);
    forge.git(&["gc", "--quiet", "--prune=now"]);
    let at_second = kept
        .fetch(&forge.wanted(7, &second, "main"))
        .await
        .expect("fetched");

    let (old_titles, old_patch) = read(&kept.clones, &at_first).await;
    let (new_titles, new_patch) = read(&kept.clones, &at_second).await;
    assert_eq!(old_titles, ["add one"]);
    assert!(old_patch.contains("\n+one\n"), "{old_patch}");
    assert_eq!(new_titles, ["add one, again"]);
    assert!(new_patch.contains("\n+one, again\n"), "{new_patch}");
    // The first head is gone from its forge, and the clone still has it without asking.
    drop(forge);
    assert_eq!(
        kept.fetch(&HeadToFetch {
            head: first,
            ..wanted_without_a_forge()
        })
        .await
        .expect("held already"),
        at_first
    );
}

#[tokio::test]
async fn the_commits_past_a_read_mark_are_counted_and_a_mark_that_was_pushed_over_is_no_ancestor() {
    let forge = Forge::new();
    forge.branch("feature/one", "main");
    let read_up_to = forge.commit("one.txt", "one\n", "add one");
    forge.pull_request(7);
    let kept = Kept::new();
    kept.fetch(&forge.wanted(7, &read_up_to, "main"))
        .await
        .expect("fetched");
    forge.commit("two.txt", "two\n", "add two");
    let pushed = forge.commit("three.txt", "three\n", "add three");
    forge.pull_request(7);
    kept.fetch(&forge.wanted(7, &pushed, "main"))
        .await
        .expect("fetched");
    forge.git(&["reset", "--quiet", "--hard", "main"]);
    let rewritten = forge.commit("one.txt", "one, again\n", "add one, again");
    forge.pull_request(7);
    kept.fetch(&forge.wanted(7, &rewritten, "main"))
        .await
        .expect("fetched");
    let count = async |from: &CommitId, to: &CommitId| {
        kept.clones
            .count(&repository(), from, to)
            .await
            .expect("counted")
    };

    assert_eq!(count(&read_up_to, &pushed).await, CommitsSince::Counted(2));
    assert_eq!(count(&pushed, &pushed).await, CommitsSince::Counted(0));
    assert_eq!(count(&pushed, &read_up_to).await, CommitsSince::Counted(0));
    assert_eq!(
        count(&read_up_to, &rewritten).await,
        CommitsSince::NotAnAncestor
    );
    let never_fetched = CommitId::new(&"9".repeat(40)).expect("a commit");
    let error = kept
        .clones
        .count(&repository(), &read_up_to, &never_fetched)
        .await
        .expect_err("not in the clone");
    assert_eq!(*error, ReadError::NotFetched);
}

/// What review asks for when the forge of the repository is gone: an address that nothing answers at.
fn wanted_without_a_forge() -> HeadToFetch {
    HeadToFetch {
        repository: repository(),
        source: FetchSource {
            address: "/nowhere/widgets.git".to_owned(),
            head_ref: head_ref(7),
        },
        which: ChangeHead::Pushed,
        head: CommitId::new(&"0".repeat(40)).expect("a commit"),
        base: BranchName::new("main").expect("a branch"),
    }
}

#[tokio::test]
async fn a_change_that_is_stacked_is_compared_with_the_branch_below_it() {
    let forge = Forge::new();
    forge.branch("feature/one", "main");
    let below = forge.commit("one.txt", "one\n", "add one");
    forge.pull_request(7);
    forge.branch("feature/two", "feature/one");
    let head = forge.commit("two.txt", "two\n", "add two");
    forge.pull_request(8);
    let kept = Kept::new();

    let range = kept
        .fetch(&forge.wanted(8, &head, "feature/one"))
        .await
        .expect("fetched");

    assert_eq!(range.base, below);
    assert_eq!(read(&kept.clones, &range).await.0, ["add two"]);
}

#[tokio::test]
async fn a_pull_request_is_compared_with_the_branch_of_its_forge_also_after_a_fetch_from_my_clone()
{
    let forge = Forge::new();
    let start = forge.head();
    let mine = forge.cloned();
    // The `main` of my clone stays behind the one of the forge.
    let main = forge.commit("README.md", "widgets, and more\n", "say more");
    forge.branch("feature/one", "main");
    let pushed = forge.commit("one.txt", "one\n", "add one");
    forge.pull_request(7);
    mine.branch("feature/two", "main");
    let local = mine.commit("two.txt", "two\n", "add two");
    let kept = Kept::new();
    let pull_request = forge.wanted(7, &pushed, "main");
    let here = mine.wanted_here("feature/two", &local, "main");

    let of_forge = kept.fetch(&pull_request).await.expect("fetched");
    let of_mine = kept.fetch(&here).await.expect("fetched");

    assert_eq!((&of_forge.base, &of_mine.base), (&main, &start));
    let again = kept.fetch(&pull_request).await.expect("held");
    assert_eq!(again, of_forge);
    let held = kept.clones.held(&pull_request).await.expect("held");
    assert_eq!(held, of_forge);
}

#[tokio::test]
async fn a_head_that_was_here_before_it_was_pushed_is_compared_with_the_base_that_its_forge_has_now()
 {
    let forge = Forge::new();
    forge.branch("feature/one", "main");
    let one = forge.commit("one.txt", "one\n", "add one");
    forge.pull_request(7);
    let kept = Kept::new();
    // The clone has the `main` of that day.
    let fetched = kept.fetch(&forge.wanted(7, &one, "main")).await;
    fetched.expect("fetched");
    // Others merge something, and an agent on this machine starts from there.
    forge.git(&["switch", "--quiet", "main"]);
    let main = forge.commit("README.md", "widgets, and more\n", "say more");
    let mine = forge.cloned();
    mine.branch("feature/two", "origin/main");
    let two = mine.commit("two.txt", "two\n", "add two");
    let here = mine.wanted_here("feature/two", &two, "main");
    let ahead = kept.fetch(&here).await.expect("fetched ahead");
    // It pushes that same commit.
    let address = mine.path().display().to_string();
    forge.git(&["fetch", "--quiet", &address, "feature/two:refs/pull/8/head"]);
    let pushed = forge.wanted(8, &two, "main");

    let not_from_there = kept.clones.held(&pushed).await.expect_err("not held");
    let range = kept.fetch(&pushed).await.expect("fetched");

    assert_eq!(*not_from_there, FetchError::SwitchedOff);
    assert_eq!((&range.base, &range.head), (&main, &two));
    assert_eq!(read(&kept.clones, &range).await.0, ["add two"]);
    assert_eq!(ahead, range);
    // From then on it is held, and its forge is asked no more.
    drop(forge);
    assert_eq!(kept.fetch(&pushed).await.expect("held"), range);
    assert_eq!(kept.clones.held(&pushed).await.expect("held"), range);
}

#[tokio::test]
async fn a_pushed_head_that_is_held_opens_while_the_fetch_of_another_one_hangs() {
    let forge = Forge::new();
    forge.branch("feature/one", "main");
    let head = forge.commit("one.txt", "one\n", "add one");
    forge.pull_request(7);
    let next = forge.commit("one.txt", "one, and more\n", "say more of one");
    let kept = Kept::new();
    let wanted = forge.wanted(7, &head, "main");
    let fetched = kept.fetch(&wanted).await.expect("fetched");

    let hanging = Hanging::fetch(&kept, forge.wanted(7, &next, "main")).await;

    let opened = tokio::time::timeout(Duration::from_secs(10), kept.fetch(&wanted)).await;

    let opened = opened.expect("it waits for no other fetch");
    assert_eq!(opened.expect("held"), fetched);
    hanging.end().await;
}

#[tokio::test]
async fn a_local_head_that_is_held_opens_with_its_old_base_while_the_fetch_of_another_one_hangs() {
    let forge = Forge::new();
    let start = forge.head();
    let mine = forge.cloned();
    mine.branch("feature/one", "main");
    let first = mine.commit("one.txt", "one\n", "add one");
    let second = mine.commit("one.txt", "one, and more\n", "say more of one");
    let wanted = mine.wanted_here("feature/one", &second, "main");
    let kept = Kept::new();
    let fetched = kept.clones.fetch(&wanted).await.expect("fetched");
    assert_eq!(
        (&fetched.range.base, fetched.base),
        (&start, BaseRead::Done)
    );

    mine.git(&["branch", "--quiet", "--force", "main", first.as_str()]);
    let hanging = Hanging::fetch(&kept, forge.wanted(7, &second, "main")).await;
    let opened = tokio::time::timeout(Duration::from_secs(10), kept.clones.fetch(&wanted)).await;
    let opened = opened.expect("it waits for no other fetch").expect("held");
    let clones = kept.clones.clone();
    let again = tokio::spawn(async move { clones.fetch_again(&wanted).await });

    assert_eq!((&opened.range.base, opened.base), (&start, BaseRead::Waits));
    hanging.end().await;
    let again = again.await.expect("it runs").expect("fetched");
    assert_eq!((again.base, again.head), (first, second));
}

#[tokio::test]
async fn an_older_base_that_comes_late_changes_nothing_for_a_pull_request_that_was_fetched() {
    let forge = Forge::new();
    let old = forge.head();
    let main = forge.commit("README.md", "widgets, and more\n", "say more");
    forge.branch("feature/one", "main");
    let head = forge.commit("one.txt", "one\n", "add one");
    forge.pull_request(7);
    let kept = Kept::new();
    let wanted = forge.wanted(7, &head, "main");
    let fetched = kept.fetch(&wanted).await.expect("fetched");
    assert_eq!(fetched.base, main);

    // As a fetch leaves it that was given up, and wrote its refs after the next one.
    let late = Command::new("git")
        .arg("-C")
        .arg(kept.clone_path())
        .args(["update-ref", "refs/komrade/bases/main", old.as_str()])
        .status();
    assert!(late.expect("git runs").success());

    assert_eq!(kept.clones.held(&wanted).await.expect("held"), fetched);
    assert_eq!(kept.fetch(&wanted).await.expect("held"), fetched);
}

#[tokio::test]
async fn a_pull_request_that_gets_another_base_is_compared_with_what_its_forge_has_there_now() {
    let forge = Forge::new();
    forge.branch("feature/one", "main");
    let one = forge.commit("one.txt", "one\n", "add one");
    forge.pull_request(7);
    forge.branch("feature/two", "feature/one");
    let two = forge.commit("two.txt", "two\n", "add two");
    forge.pull_request(8);
    let kept = Kept::new();
    for wanted in [
        forge.wanted(7, &one, "main"),
        forge.wanted(8, &two, "feature/one"),
    ] {
        kept.fetch(&wanted).await.expect("fetched");
    }

    // The one below is merged, and the other one goes into `main` now.
    forge.git(&["switch", "--quiet", "main"]);
    forge.git(&["merge", "--quiet", "--ff-only", "feature/one"]);
    let range = kept.fetch(&forge.wanted(8, &two, "main")).await;

    let range = range.expect("fetched");
    assert_eq!(range.base, one);
    assert_eq!(read(&kept.clones, &range).await.0, ["add two"]);
}

#[tokio::test]
async fn a_local_head_is_compared_with_the_nearest_of_the_two_branches_that_my_clone_has() {
    let forge = Forge::new();
    let start = forge.head();
    let mine = forge.cloned();
    let main = forge.commit("README.md", "widgets, and more\n", "say more");
    mine.git(&["fetch", "--quiet", "origin"]);
    // A workspace starts from what `origin` had, while the `main` of the clone stays where it was.
    mine.branch("feature/one", "origin/main");
    let one = mine.commit("one.txt", "one\n", "add one");
    // A stack that is not pushed: nobody but the clone has the branch below.
    mine.branch("feature/two", "feature/one");
    let two = mine.commit("two.txt", "two\n", "add two");
    // One that was pushed, and has a commit more since then.
    mine.git(&["push", "--quiet", "origin", "feature/two"]);
    let more = mine.commit("two.txt", "two, and more\n", "say more of two");
    mine.branch("feature/three", "feature/two");
    let three = mine.commit("three.txt", "three\n", "add three");
    assert_eq!(mine.git(&["rev-parse", "main"]), start.as_str());
    let kept = Kept::new();

    for (branch, head, base, nearest) in [
        ("feature/one", &one, "main", &main),
        ("feature/two", &two, "feature/one", &one),
        ("feature/three", &three, "feature/two", &more),
    ] {
        let wanted = mine.wanted_here(branch, head, base);
        let range = kept.fetch(&wanted).await.expect("fetched");
        assert_eq!(&range.base, nearest, "{branch}");
    }

    mine.git(&["branch", "--quiet", "--delete", "--force", "main"]);
    let without_its_own = mine.wanted_here("feature/one", &one, "main");
    let range = kept.fetch(&without_its_own).await.expect("fetched");
    assert_eq!(range.base, main);
    let nowhere = mine.wanted_here("feature/one", &one, "release");
    let missing = kept.fetch(&nowhere).await.expect_err("no such base");
    assert_eq!(*missing, FetchError::RefNotFound);
}

#[tokio::test]
async fn the_base_of_a_local_head_is_read_again_each_time_that_the_head_is_asked_for() {
    let forge = Forge::new();
    let start = forge.head();
    let mine = forge.cloned();
    mine.branch("feature/one", "main");
    let first = mine.commit("one.txt", "one\n", "add one");
    let second = mine.commit("one.txt", "one, and more\n", "say more of one");
    let wanted = mine.wanted_here("feature/one", &second, "main");
    let kept = Kept::new();
    let before = kept.fetch(&wanted).await.expect("fetched");

    mine.git(&["branch", "--quiet", "--force", "main", first.as_str()]);
    let after = kept.fetch(&wanted).await.expect("fetched again");
    // A branch that is gone from my clone counts no more.
    mine.git(&["branch", "--quiet", "--delete", "--force", "main"]);
    let without = kept.fetch(&wanted).await.expect("fetched again");

    let bases = [before, after, without].map(|range| range.base);
    assert_eq!(bases, [start.clone(), first, start]);
}

#[tokio::test]
async fn a_head_that_is_let_go_leaves_no_ref_behind() {
    let forge = Forge::new();
    forge.branch("feature/one", "main");
    let head = forge.commit("one.txt", "one\n", "add one");
    forge.pull_request(7);
    let kept = Kept::new();
    let fetched = kept.fetch(&forge.wanted(7, &head, "main")).await;
    fetched.expect("fetched");
    let refs = || {
        let listed = Command::new("git")
            .arg("-C")
            .arg(kept.clone_path())
            .args(["for-each-ref", "--format=%(refname)"])
            .output()
            .expect("git runs");
        String::from_utf8(listed.stdout).expect("names of refs")
    };
    assert!(refs().contains(head.as_str()));

    let heads = [head];
    let let_go = kept.clones.let_go(&repository(), &heads).await;
    let_go.expect("let go");

    assert_eq!(refs(), "refs/komrade/bases/main\n");
}

#[tokio::test]
async fn a_ref_that_is_not_there_says_so() {
    let forge = Forge::new();
    forge.branch("feature/one", "main");
    let head = forge.commit("one.txt", "one\n", "add one");
    forge.pull_request(7);
    let kept = Kept::new();

    let no_pull_request = kept
        .fetch(&forge.wanted(8, &head, "main"))
        .await
        .expect_err("no such pull request");
    let no_base = kept
        .fetch(&forge.wanted(7, &head, "release"))
        .await
        .expect_err("no such base");

    assert_eq!(*no_pull_request, FetchError::RefNotFound);
    assert_eq!(*no_base, FetchError::RefNotFound);
}

#[tokio::test]
async fn an_address_that_nothing_answers_at_is_unreachable() {
    let kept = Kept::new();

    let error = kept
        .fetch(&wanted_without_a_forge())
        .await
        .expect_err("nothing to fetch from");

    assert_eq!(*error, FetchError::Unreachable);
}

#[tokio::test]
async fn a_forge_that_komrade_is_to_reach_by_itself_and_has_no_access_to_says_so() {
    let forge = Forge::new();
    forge.branch("feature/one", "main");
    let head = forge.commit("one.txt", "one\n", "add one");
    forge.pull_request(7);
    let directory = tempfile::tempdir().expect("a directory");
    let own = Access::Own(OwnAccess::NotConfigured);
    let host = "example.com".parse().expect("a host");
    let clones = GitClones::new(
        GitoxideBackend::without_repository(),
        GitClonesConfiguration {
            access: [(host, own)].into(),
            ..GitClonesConfiguration::new(directory.path().join("clones"))
        },
    );
    let elsewhere = HeadToFetch {
        repository: "elsewhere.example/acme/widgets"
            .parse()
            .expect("a repository"),
        ..forge.wanted(7, &head, "main")
    };

    let error = clones
        .fetch(&forge.wanted(7, &head, "main"))
        .await
        .expect_err("no access");

    assert_eq!(*error, FetchError::NotConfigured);
    // A forge that is not named is reached as the user's own git reaches it.
    clones.fetch(&elsewhere).await.expect("fetched");
}

#[tokio::test]
async fn a_head_that_its_ref_no_longer_holds_is_not_found() {
    let forge = Forge::new();
    forge.branch("feature/one", "main");
    forge.commit("one.txt", "one\n", "add one");
    forge.pull_request(7);
    let kept = Kept::new();
    let never_pushed = CommitId::new(&"4be1c07f".repeat(5)).expect("a commit");

    let error = kept
        .fetch(&forge.wanted(7, &never_pushed, "main"))
        .await
        .expect_err("another head");

    assert_eq!(*error, FetchError::HeadNotFound);
}

#[tokio::test]
async fn a_head_that_shares_no_history_with_its_base_has_nothing_to_be_compared_with() {
    let forge = Forge::new();
    forge.git(&["switch", "--quiet", "--orphan", "elsewhere"]);
    let head = forge.commit("other.txt", "other\n", "another start");
    forge.pull_request(7);
    let kept = Kept::new();

    let error = kept
        .fetch(&forge.wanted(7, &head, "main"))
        .await
        .expect_err("no merge base");

    assert_eq!(*error, FetchError::NoMergeBase);
}

#[tokio::test]
async fn nothing_is_written_into_the_repository_that_is_fetched_from() {
    let forge = Forge::new();
    forge.branch("feature/one", "main");
    let head = forge.commit("one.txt", "one\n", "add one");
    forge.pull_request(7);
    let (refs, status) = (forge.refs(), forge.git(&["status", "--porcelain"]));
    let kept = Kept::new();

    let range = kept
        .fetch(&forge.wanted(7, &head, "main"))
        .await
        .expect("fetched");
    read(&kept.clones, &range).await;

    assert_eq!(forge.refs(), refs);
    assert_eq!(forge.git(&["status", "--porcelain"]), status);
    assert!(!forge.path().join(".git/FETCH_HEAD").exists());
}

#[tokio::test]
async fn commits_that_were_never_fetched_are_not_read_and_leave_no_clone() {
    let kept = Kept::new();
    let range = CommitRange {
        base: CommitId::new(&"0".repeat(40)).expect("a commit"),
        head: CommitId::new(&"4be1c07f".repeat(5)).expect("a commit"),
    };

    let no_clone = kept
        .clones
        .read(&repository(), &range)
        .await
        .expect_err("no clone");
    assert!(!kept.clone_path().exists());

    let forge = Forge::new();
    forge.branch("feature/one", "main");
    let head = forge.commit("one.txt", "one\n", "add one");
    forge.pull_request(7);
    kept.fetch(&forge.wanted(7, &head, "main"))
        .await
        .expect("fetched");
    let other_commits = kept
        .clones
        .read(&repository(), &range)
        .await
        .expect_err("no such commits");

    assert_eq!(*no_clone, ReadError::NotFetched);
    assert_eq!(*other_commits, ReadError::NotFetched);
}

/// A forge with a pull request, whose head the clones have.
async fn fetched_before() -> (Forge, HeadToFetch, Kept, CommitRange) {
    let forge = Forge::new();
    forge.branch("feature/one", "main");
    let head = forge.commit("one.txt", "one\n", "add one");
    forge.pull_request(7);
    let wanted = forge.wanted(7, &head, "main");
    let kept = Kept::new();
    let range = kept.fetch(&wanted).await.expect("fetched");
    (forge, wanted, kept, range)
}

/// Fetches `head` and reads what it changes, once more when the read says that it is not there: as the server does.
async fn looked_at(kept: &Kept, head: &HeadToFetch) -> (CommitRange, Vec<String>) {
    for _ in 0..2 {
        let range = kept.fetch(head).await.expect("fetched");
        match kept.clones.read(&repository(), &range).await {
            Ok(diff) => {
                let titles = diff.commits.into_iter().map(|commit| commit.title);
                return (range, titles.collect());
            }
            Err(error) => assert_eq!(*error, ReadError::NotFetched, "{error:?}"),
        }
    }
    panic!("it is not there after two fetches");
}

/// Leaves the file at `path` with nothing in it, as a power cut does with one that was not on the disk yet.
fn emptied(path: &Path) {
    make_writable(path);
    std::fs::write(path, "").expect("the file is emptied");
}

/// A pack is written for nobody to change.
fn make_writable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::Permissions::from_mode(0o644);
    std::fs::set_permissions(path, mode).expect("the file is mine");
}

#[tokio::test]
async fn a_clone_that_a_power_cut_spoiled_is_put_aside_and_fetched_anew() {
    type Cut = fn(&Kept);
    let cuts: [(&str, Cut); 7] = [
        ("HEAD is empty", |kept| {
            emptied(&kept.clone_path().join("HEAD"));
        }),
        ("a head is empty", |kept| {
            emptied(&kept.files("refs/komrade/heads", "")[0]);
        }),
        ("a pack is empty", |kept| {
            for pack in kept.files("objects/pack", ".pack") {
                emptied(&pack);
            }
        }),
        ("an index is short", |kept| {
            for index in kept.files("objects/pack", ".idx") {
                let content = std::fs::read(&index).expect("read");
                make_writable(&index);
                std::fs::write(&index, &content[..content.len() / 2]).expect("cut short");
            }
        }),
        ("the configuration is zeroes", |kept| {
            std::fs::write(kept.clone_path().join("config"), [0; 64]).expect("written");
        }),
        ("a commit is missing", |kept| {
            for end in [".pack", ".idx"] {
                for file in kept.files("objects/pack", end) {
                    std::fs::remove_file(&file).expect("it is mine");
                }
            }
        }),
        ("a lock is left", |kept| {
            std::fs::write(kept.clone_path().join("refs/komrade/bases/main.lock"), "")
                .expect("a lock");
        }),
    ];
    for (cut, spoil) in cuts {
        let (forge, wanted, kept, range) = fetched_before().await;
        forge.git(&["switch", "--quiet", "feature/one"]);
        let next = forge.commit("two.txt", "two\n", "add two");
        forge.pull_request(7);
        spoil(&kept);
        let kept = kept.next_run();

        eprintln!("{cut}");
        let (opened, titles) = looked_at(&kept, &forge.wanted(7, &next, "main")).await;

        assert_eq!(opened.base, range.base, "{cut}");
        assert_eq!(titles, ["add one", "add two"], "{cut}");
        assert!(kept.aside().join("objects").is_dir(), "{cut}: it is kept");
        // The head from before is not under its ref any more, so it is gone until somebody asks for it.
        let before = kept.clones.held(&wanted).await;
        assert_eq!(*before.expect_err("not held"), FetchError::SwitchedOff);
    }
}

#[tokio::test]
async fn a_spoiled_clone_that_is_found_by_a_read_is_not_fetched_until_it_is_asked_for_again() {
    let (_forge, wanted, kept, range) = fetched_before().await;
    for pack in kept.files("objects/pack", ".pack") {
        let mut content = std::fs::read(&pack).expect("read");
        // The length stays, as when a page of the file never came to the disk.
        content[12..].fill(0);
        make_writable(&pack);
        std::fs::write(&pack, content).expect("written");
    }
    let kept = kept.next_run();

    let spoiled = kept.clones.read(&repository(), &range).await;

    assert_eq!(*spoiled.expect_err("spoiled"), ReadError::NotFetched);
    assert!(kept.aside().is_dir());
    assert_eq!(kept.fetch(&wanted).await.expect("fetched anew"), range);
    assert_eq!(read(&kept.clones, &range).await.0, ["add one"]);
}

#[tokio::test]
async fn a_clone_is_put_aside_once_in_a_run() {
    let (_forge, wanted, kept, _) = fetched_before().await;
    emptied(&kept.files("refs/komrade/heads", "")[0]);
    let kept = kept.next_run();
    kept.fetch(&wanted).await.expect("fetched anew");
    emptied(&kept.files("refs/komrade/heads", "")[0]);

    let again = kept.fetch(&wanted).await;

    assert_eq!(*again.expect_err("spoiled again"), FetchError::Failed);
    let kept = kept.next_run();
    kept.fetch(&wanted).await.expect("the next run mends it");
    assert!(kept.aside().is_dir(), "the first one is still there");
    assert!(kept.clone_path().with_extension("spoiled-2").is_dir());
}

#[tokio::test]
async fn a_clone_that_could_not_be_looked_over_is_looked_over_again_in_the_next_run() {
    use std::os::unix::fs::PermissionsExt;

    let (_forge, wanted, kept, range) = fetched_before().await;
    let kept = kept.next_run();
    let head = kept.files("refs/komrade/heads", "")[0].clone();
    std::fs::set_permissions(&head, std::fs::Permissions::from_mode(0o000)).expect("it is mine");
    let not_known = kept.fetch(&wanted).await;
    assert_eq!(*not_known.expect_err("no right"), FetchError::Failed);
    emptied(&head);

    let spoiled = kept.fetch(&wanted).await;

    assert_eq!(*spoiled.expect_err("not looked at"), FetchError::Failed);
    assert!(!kept.aside().exists());
    let kept = kept.next_run();
    assert_eq!(kept.fetch(&wanted).await.expect("fetched anew"), range);
    assert!(kept.aside().is_dir());
}

#[tokio::test]
async fn a_clone_that_git_refuses_for_no_reason_in_its_bytes_stays() {
    let (_forge, wanted, kept, range) = fetched_before().await;
    let config = kept.clone_path().join("config");
    let before = std::fs::read_to_string(&config).expect("a configuration");
    let of_a_later_git =
        "[core]\nrepositoryformatversion = 1\n[extensions]\nobjectFormat = later\n";
    std::fs::write(&config, format!("{before}{of_a_later_git}")).expect("written");
    let kept = kept.next_run();

    let refused = kept.clones.fetch_again(&wanted).await;

    assert_eq!(*refused.expect_err("refused"), FetchError::Failed);
    assert!(!kept.aside().exists());
    std::fs::write(&config, before).expect("written");
    assert_eq!(kept.fetch(&wanted).await.expect("held"), range);
}

#[tokio::test]
async fn a_lock_says_nothing_while_a_fetch_that_took_too_long_may_hold_it() {
    let (forge, wanted, kept, _) = fetched_before().await;
    forge.git(&["switch", "--quiet", "feature/one"]);
    let next = forge.commit("two.txt", "two\n", "add two");
    forge.pull_request(7);
    let kept = kept.next_run_that_waits(Duration::from_secs(3));
    let Hanging {
        fetch,
        says_nothing,
    } = Hanging::fetch(&kept, forge.wanted(7, &next, "main")).await;
    assert!(fetch.await.expect("it is given up"));
    std::fs::write(kept.clone_path().join("refs/komrade/bases/main.lock"), "").expect("a lock");

    let locked = kept.clones.fetch_again(&wanted).await;

    assert_eq!(*locked.expect_err("locked"), FetchError::Failed);
    assert!(!kept.aside().exists());
    // The forge hangs up, and that fetch ends: now nobody holds the lock.
    drop(says_nothing);
    let ends_by = Instant::now() + Duration::from_secs(20);
    while kept.clones.fetch_again(&wanted).await.is_err() {
        assert!(Instant::now() < ends_by, "the clone is not fetched anew");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(kept.aside().is_dir());
}

#[tokio::test]
async fn no_right_no_network_and_a_disk_that_is_away_put_no_clone_aside() {
    use std::os::unix::fs::PermissionsExt;

    let (forge, wanted, mut kept, range) = fetched_before().await;
    let path = kept.clone_path();
    let sets_mode = |path: &Path, mode| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(path, mode).expect("the directory is mine");
    };

    // A head and a pack that I may not read, and a clone that I may not write.
    for (locked, mode, open) in [
        ("refs/komrade/heads", 0o000, 0o755),
        ("objects/pack", 0o000, 0o755),
        ("refs/komrade/bases", 0o555, 0o755),
    ] {
        // The clone is looked over once in a run.
        kept = kept.next_run();
        sets_mode(&path.join(locked), mode);
        let refused = kept.clones.fetch_again(&wanted).await;
        sets_mode(&path.join(locked), open);
        assert!(refused.is_err(), "{locked}");
        assert!(!kept.aside().exists(), "{locked}");
    }

    let mut nowhere = wanted.clone();
    nowhere.source.address = forge.path().join("nowhere").display().to_string();
    let unreachable = kept.clones.fetch_again(&nowhere).await;
    assert_eq!(*unreachable.expect_err("no forge"), FetchError::Unreachable);

    let away = kept.directory.path().join("away");
    std::fs::rename(kept.directory.path().join("clones"), &away).expect("the disk goes");
    let read_away = kept.clones.read(&repository(), &range).await;
    assert_eq!(*read_away.expect_err("away"), ReadError::NotFetched);
    std::fs::rename(&away, kept.directory.path().join("clones")).expect("the disk is back");

    assert!(!kept.aside().exists());
    assert_eq!(kept.fetch(&wanted).await.expect("held"), range);
    assert_eq!(read(&kept.clones, &range).await.0, ["add one"]);
}
