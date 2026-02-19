use komrade_core::status::{CheckResult, StatusValue};

/// Format diff stats from check results as "+N -N" with ANSI colors.
pub fn format_diff_stats(checks: &[CheckResult]) -> String {
    for result in checks {
        if result.check_id == "diff"
            && let StatusValue::DiffStats(diff) = &result.value
        {
            if diff.lines_added == 0 && diff.lines_removed == 0 {
                return String::new();
            }
            return format!(
                "\x1b[32m+{}\x1b[0m \x1b[31m-{}\x1b[0m",
                diff.lines_added, diff.lines_removed
            );
        }
    }
    String::new()
}
