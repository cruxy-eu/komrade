//! How many files the daemon may have open.

use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

/// How many files are enough. macOS lets no process ask for more than this, whatever its hard limit says.
const ENOUGH: u64 = 10_240;

/// Lets this process, and what it starts from now on, have as many files open as the system allows, up to 10,240.
///
/// A service of launchd may have 256, and the watch over the branches of the clones takes a twelfth of the limit at
/// most: seven clones.
pub fn raise_open_files() {
    let limit = getrlimit(Resource::Nofile);
    let Some(raised) = raised(&limit) else {
        return;
    };
    let files = raised.current;
    match setrlimit(Resource::Nofile, raised) {
        Ok(()) => tracing::debug!(files, "more files may be open"),
        Err(error) => {
            tracing::warn!(%error, before = limit.current, "no more files may be open, so some clones may not be watched");
        }
    }
}

/// The limit to have in place of `limit`, when it is a higher one.
fn raised(limit: &Rlimit) -> Option<Rlimit> {
    let wanted = limit.maximum.map_or(ENOUGH, |hard| hard.min(ENOUGH));
    let is_higher = limit.current.is_some_and(|soft| soft < wanted);
    is_higher.then_some(Rlimit {
        current: Some(wanted),
        maximum: limit.maximum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_is_raised_as_far_as_the_system_allows_and_never_lowered() {
        let raised_to = |current, maximum| {
            let raised = raised(&Rlimit { current, maximum })?;
            assert_eq!(raised.maximum, maximum, "the hard limit stays");
            raised.current
        };

        assert_eq!(
            raised_to(Some(256), None),
            Some(ENOUGH),
            "as launchd has it"
        );
        assert_eq!(raised_to(Some(1024), Some(524_288)), Some(ENOUGH));
        assert_eq!(raised_to(Some(256), Some(4096)), Some(4096));
        assert_eq!(raised_to(Some(4096), Some(4096)), None);
        assert_eq!(raised_to(Some(65_536), None), None);
        assert_eq!(raised_to(None, None), None);
    }
}
