//! What a new shell in a directory is called.

use std::path::{Component, Path};

use komrade_pty::PtyName;

/// The names a new shell in the directory at `path` can get, shortest first: `main`, `komrade/main`, up to its path below
/// `home`. `.` and `:` are special in a tmux target, so they become `_`.
pub(crate) fn shell_names(home: Option<&Path>, path: &Path) -> Vec<PtyName> {
    let parts: Vec<String> = home
        .and_then(|home| path.strip_prefix(home).ok())
        .unwrap_or(path)
        .components()
        .filter_map(|part| match part {
            Component::Normal(name) => Some(name.to_string_lossy().replace(['.', ':'], "_")),
            _ => None,
        })
        .collect();
    (1..=parts.len())
        .map(|taken| PtyName::new(parts[parts.len() - taken..].join("/")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_shell_is_named_after_as_few_directories_as_tell_it_apart() {
        let home = Path::new("/home/tom");
        let names = |path: &str| -> Vec<String> {
            shell_names(Some(home), Path::new(path))
                .iter()
                .map(PtyName::to_string)
                .collect()
        };

        assert_eq!(
            names("/home/tom/git/kp/0.19/main"),
            ["main", "0_19/main", "kp/0_19/main", "git/kp/0_19/main"]
        );
        assert_eq!(names("/srv/my.app"), ["my_app", "srv/my_app"]);
    }
}
