//! The process next to an agent, with a program in place of the agent.

use std::io::{BufRead as _, BufReader};
use std::process::{Command, Stdio};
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

#[tokio::test]
async fn the_watcher_is_no_child_of_the_agent_and_is_gone_soon_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let files = AgentFiles::new(dir.path().join("komrade/agent-files"));
    let id = SessionId::from("a1b2c3d4");
    let started = AgentReport {
        cli: AgentCli::Claude,
        run: AgentRun::new("one"),
        process: None,
        moment: now(),
        conversation: None,
        wants: None,
        event: AgentEvent::Started,
    };
    files.take(&id, started).unwrap();
    let runs = files.run(&id).unwrap();
    let mut agent = Command::new("sh")
        .args(["-c", AGENT, env!("CARGO_BIN_EXE_komrade")])
        .arg(dir.path().join("none.sock"))
        .env("HOME", dir.path())
        .env("XDG_RUNTIME_DIR", dir.path())
        .stdin(runs.into_input())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    let mut said = String::new();
    let mut output = BufReader::new(agent.stdout.take().unwrap());
    output.read_line(&mut said).unwrap();
    let children = Command::new("pgrep")
        .args(["-P", &agent.id().to_string()])
        .output()
        .unwrap();
    let is_held = files.is_running(&id).unwrap();
    agent.kill().unwrap();
    agent.wait().unwrap();

    assert_eq!(said, "watched\n");
    assert_eq!(String::from_utf8_lossy(&children.stdout), "");
    assert!(is_held);
    let for_ten_seconds = ConstantBuilder::default()
        .with_delay(Duration::from_millis(100))
        .with_max_times(100);
    let is_gone = || async {
        match files.is_running(&id) {
            Ok(false) => Ok(()),
            other => Err(other),
        }
    };
    is_gone.retry(for_ten_seconds).await.unwrap();
    assert!(files.read(&id).unwrap().unwrap().ended.is_some());
}
