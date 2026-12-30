//! How a test writes a program that it runs.

use std::path::Path;
use std::process::Command;

/// Writes the program `text` to `path`, from a process of its own, and as a new file also where there is one already.
///
/// Linux runs no program that is open for writing, and a process that another test starts meanwhile has for a moment
/// whatever is open here.
pub fn write_program(path: &Path, text: &str) {
    let script = r#"printf %s "$2" > "$1.new" && chmod 755 "$1.new" && mv "$1.new" "$1""#;
    let written = Command::new("/bin/sh")
        .args(["-c", script, "sh"])
        .arg(path)
        .arg(text)
        .status()
        .expect("sh runs");
    assert!(written.success(), "`{}` was not written", path.display());
}
