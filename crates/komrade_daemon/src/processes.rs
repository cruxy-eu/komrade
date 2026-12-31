//! Whose child a process is.

use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;
use std::time::Duration;

use komrade_pty::listed_by;

/// How long `ps` may take. It answers within milliseconds, and waits for a disk that hangs.
const LISTED_WITHIN: Duration = Duration::from_secs(10);

/// Why it is not known whose child a process is.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ProcessesError {
    #[error("the processes cannot be listed: {reason}")]
    NotListed { reason: String },
    /// It may have ended by now.
    #[error("the process {process} is not among those that run")]
    NoSuchProcess { process: u32 },
}

/// `process`, its parent, the parent of that, and so on.
pub(crate) fn with_those_above(process: u32) -> Result<BTreeSet<u32>, ProcessesError> {
    let mut ps = Command::new("ps");
    ps.args(["-A", "-o", "pid=,ppid="]);
    let listed = listed_by(ps, LISTED_WITHIN).map_err(|error| ProcessesError::NotListed {
        reason: error.to_string(),
    })?;
    among(&listed, process).ok_or(ProcessesError::NoSuchProcess { process })
}

/// The same among `processes`: lines of a process and its parent. `None` when `process` is not one of them.
fn among(processes: &str, process: u32) -> Option<BTreeSet<u32>> {
    let read = |line: &str| -> Option<(u32, u32)> {
        let mut numbers = line.split_whitespace().map(str::parse);
        Some((numbers.next()?.ok()?, numbers.next()?.ok()?))
    };
    let parents: BTreeMap<u32, u32> = processes.lines().filter_map(read).collect();
    let mut above = BTreeSet::from([process]);
    let mut parent = parents.get(&process)?;
    // It was listed while processes came and went, so one may be above itself.
    while above.insert(*parent) {
        match parents.get(parent) {
            Some(next) => parent = next,
            None => break,
        }
    }
    Some(above)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn those_above_a_process_are_its_parents_up_to_the_first() {
        let processes = "    1     0\n   40     1\n  41    40\n  42    41\n  50     1\n";
        assert_eq!(among(processes, 42), Some([0, 1, 40, 41, 42].into()));
        assert_eq!(among(processes, 50), Some([0, 1, 50].into()));
        assert_eq!(among(processes, 99), None);
        assert_eq!(among("7 8\n8 7\n", 7), Some([7, 8].into()));
    }

    #[test]
    fn this_process_is_the_child_of_its_parent() {
        let above = with_those_above(std::process::id()).unwrap();
        assert!(above.contains(&std::os::unix::process::parent_id()));
    }
}
