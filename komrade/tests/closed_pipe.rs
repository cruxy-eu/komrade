//! A command whose output nobody reads any more, as in `komrade workspace list | head -1`.

use std::process::Command;

#[test]
fn a_command_whose_reader_is_gone_ends_as_it_would_have() {
    let home = tempfile::tempdir().unwrap();
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);

    // It prints several lines, and asks no daemon.
    let ended = Command::new(env!("CARGO_BIN_EXE_komrade"))
        .args(["config", "view"])
        .current_dir(home.path())
        .env_clear()
        .env("HOME", home.path())
        .stdout(writer)
        .output()
        .unwrap();

    assert_eq!(String::from_utf8_lossy(&ended.stderr), "");
    assert!(ended.status.success(), "{}", ended.status);
}
