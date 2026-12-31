//! The process next to an agent, with a program in place of the agent.

use std::fs::File;
use std::io::{BufRead as _, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use backon::{ConstantBuilder, Retryable as _};
use komrade_agent_status::{AgentReport, AgentRun};
use komrade_agents::{AgentCli, AgentEvent};
use komrade_kernel::SessionId;
use komrade_machine::agent_files::{AgentFiles, now};

/// Starts the watcher as `komrade agent` does, and becomes a program that does not know of it.
const AGENT: &str = r#"
"$0" agent-watch claude --session a1b2c3d4 --run one --process $$ --socket "$1" >/dev/null || exit 1
echo watched
exec sleep 600 </dev/null
"#;

/// The directory of the files of agents, for a home at `home`.
fn files_in(home: &Path) -> PathBuf {
    home.join("komrade/agent-files")
}

/// An agent of the session `id` that is watched, with `home` as its home.
fn watched(home: &Path, id: &SessionId) -> Child {
    let files = AgentFiles::new(files_in(home));
    let started = AgentReport {
        cli: AgentCli::Claude,
        run: AgentRun::new("one"),
        process: None,
        moment: now(),
        conversation: None,
        wants: None,
        event: AgentEvent::Started,
    };
    files.take(id, started).unwrap();
    let runs = files.run(id).unwrap();
    let mut agent = Command::new("sh")
        .args(["-c", AGENT, env!("CARGO_BIN_EXE_komrade")])
        .arg(home.join("none.sock"))
        .env("HOME", home)
        .env("XDG_RUNTIME_DIR", home)
        .stdin(runs.into_input())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    let mut said = String::new();
    let mut output = BufReader::new(agent.stdout.take().unwrap());
    output.read_line(&mut said).unwrap();
    assert_eq!(said, "watched\n");
    agent
}

/// Returns once `is_so`, for which there are ten seconds.
async fn soon(what: &str, is_so: impl Fn() -> bool) {
    let for_ten_seconds = ConstantBuilder::default()
        .with_delay(Duration::from_millis(100))
        .with_max_times(100);
    let look = || async { is_so().then_some(()).ok_or(()) };
    let seen = look.retry(for_ten_seconds).await;
    assert!(seen.is_ok(), "it does not come to this: {what}");
}

fn has_ended(files: &AgentFiles, id: &SessionId) -> bool {
    files.read(id).unwrap().unwrap().ended.is_some()
}

#[tokio::test]
async fn the_watcher_is_no_child_of_the_agent_and_is_gone_soon_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let files = AgentFiles::new(files_in(dir.path()));
    let id = SessionId::from("a1b2c3d4");
    let mut agent = watched(dir.path(), &id);

    let children = Command::new("pgrep")
        .args(["-P", &agent.id().to_string()])
        .output()
        .unwrap();
    let is_held = files.is_running(&id).unwrap();
    agent.kill().unwrap();
    agent.wait().unwrap();

    assert_eq!(String::from_utf8_lossy(&children.stdout), "");
    assert!(is_held);
    soon("no agent runs", || !files.is_running(&id).unwrap()).await;
    soon("its end is kept", || has_ended(&files, &id)).await;
}

#[tokio::test]
async fn the_end_of_an_agent_is_kept_on_a_slow_disk_and_no_other_agent_waits_for_that() {
    let dir = tempfile::tempdir().unwrap();
    let files = AgentFiles::new(files_in(dir.path()));
    let id = SessionId::from("a1b2c3d4");
    let mut agent = watched(dir.path(), &id);
    // Nothing is written while this is held, as on a disk that does not answer.
    let disk = File::open(files_in(dir.path()).join("writing.lock")).unwrap();
    disk.lock().unwrap();

    agent.kill().unwrap();
    agent.wait().unwrap();

    soon("another may start", || !files.is_running(&id).unwrap()).await;
    assert!(!has_ended(&files, &id), "the disk answers");
    disk.unlock().unwrap();
    soon("its end is kept", || has_ended(&files, &id)).await;
}
