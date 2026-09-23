use komrade_machine::status::{CheckResult, StatusValue};

/// Format a single check result's value as a display string.
pub fn format_check_value(result: &CheckResult) -> String {
    match &result.value {
        StatusValue::DiffStats(diff) => {
            if diff.lines_added == 0 && diff.lines_removed == 0 {
                String::new()
            } else {
                format!(
                    "\x1b[32m+{}\x1b[0m \x1b[31m-{}\x1b[0m",
                    diff.lines_added, diff.lines_removed
                )
            }
        }
        StatusValue::Int(n) => n.to_string(),
        StatusValue::Text(s) => s.clone(),
        StatusValue::Bool(b) => if *b { "yes" } else { "no" }.to_string(),
    }
}

/// Collect all unique check IDs across entries, preserving insertion order.
pub fn collect_check_columns(entries: &[komrade_machine::client::SessionEntry]) -> Vec<String> {
    let mut columns = Vec::new();
    for entry in entries {
        for check in &entry.checks {
            if !columns.contains(&check.check_id) {
                columns.push(check.check_id.clone());
            }
        }
    }
    columns
}

/// Format the value for a specific check_id from a list of check results.
pub fn format_check_column(checks: &[CheckResult], check_id: &str) -> String {
    checks
        .iter()
        .find(|r| r.check_id == check_id)
        .map(format_check_value)
        .unwrap_or_default()
}
