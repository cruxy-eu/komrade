use super::Session;

/// Match sessions by various criteria
pub struct SessionMatcher;

impl SessionMatcher {
    /// Find sessions matching a query string
    ///
    /// Matches against (in order of priority):
    /// 1. Exact ID match
    /// 2. ID prefix match (like git short hashes)
    /// 3. Directory name match
    /// 4. Branch name match
    /// 5. Prompt word match (partial)
    pub fn find_matches<'a>(sessions: &'a [Session], query: &str) -> Vec<&'a Session> {
        let query_lower = query.to_lowercase();

        // First try exact ID match
        if let Some(session) = sessions.iter().find(|s| s.id == query_lower) {
            return vec![session];
        }

        // Try ID prefix match
        let id_matches: Vec<_> = sessions
            .iter()
            .filter(|s| s.id.starts_with(&query_lower))
            .collect();
        if !id_matches.is_empty() {
            return id_matches;
        }

        // Try ID suffix match (short_id returns last 8 chars)
        let id_suffix_matches: Vec<_> = sessions
            .iter()
            .filter(|s| s.id.ends_with(&query_lower))
            .collect();
        if !id_suffix_matches.is_empty() {
            return id_suffix_matches;
        }

        // Try directory name match
        let dir_matches: Vec<_> = sessions
            .iter()
            .filter(|s| {
                s.dir_name()
                    .is_some_and(|d| d.to_lowercase().contains(&query_lower))
            })
            .collect();
        if !dir_matches.is_empty() {
            return dir_matches;
        }

        // Try branch name match
        let branch_matches: Vec<_> = sessions
            .iter()
            .filter(|s| s.branch.to_lowercase().contains(&query_lower))
            .collect();
        if !branch_matches.is_empty() {
            return branch_matches;
        }

        // Try prompt word match
        let prompt_matches: Vec<_> = sessions
            .iter()
            .filter(|s| Self::matches_prompt(&s.prompt, &query_lower))
            .collect();
        if !prompt_matches.is_empty() {
            return prompt_matches;
        }

        vec![]
    }

    /// Check if any word in the prompt matches the query
    fn matches_prompt(prompt: &str, query: &str) -> bool {
        prompt
            .to_lowercase()
            .split_whitespace()
            .any(|word| word.contains(query))
    }

    /// Find a single session by query, returns None if zero or multiple matches
    pub fn find_one<'a>(sessions: &'a [Session], query: &str) -> Option<&'a Session> {
        let matches = Self::find_matches(sessions, query);
        if matches.len() == 1 {
            Some(matches[0])
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use std::path::PathBuf;

    fn make_session(id: &str, path: &str, branch: &str, prompt: &str) -> Session {
        Session::with_id(
            id.to_string(),
            PathBuf::from(path),
            branch.to_string(),
            prompt.to_string(),
            Utc::now(),
        )
    }

    #[test]
    fn test_match_by_exact_id() {
        let sessions = vec![
            make_session(
                "01aryz6s41tsp7tt7k0k5ks1ks",
                "/project/fix-bug",
                "fix/bug",
                "fix the bug",
            ),
            make_session(
                "01aryz6s42abc8tt9k1k6ks2lt",
                "/project/feat-login",
                "feat/login",
                "add login",
            ),
        ];

        let matches = SessionMatcher::find_matches(&sessions, "01aryz6s41tsp7tt7k0k5ks1ks");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].branch, "fix/bug");
    }

    #[test]
    fn test_match_by_id_prefix() {
        let sessions = vec![
            make_session(
                "01aryz6s41tsp7tt7k0k5ks1ks",
                "/project/fix-bug",
                "fix/bug",
                "fix the bug",
            ),
            make_session(
                "01aryz6s42abc8tt9k1k6ks2lt",
                "/project/feat-login",
                "feat/login",
                "add login",
            ),
        ];

        let matches = SessionMatcher::find_matches(&sessions, "01aryz6s41");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].branch, "fix/bug");
    }

    #[test]
    fn test_match_by_id_suffix() {
        let sessions = vec![
            make_session(
                "01aryz6s41tsp7tt7k0k5ks1ks",
                "/project/fix-bug",
                "fix/bug",
                "fix the bug",
            ),
            make_session(
                "01aryz6s42abc8tt9k1k6ks2lt",
                "/project/feat-login",
                "feat/login",
                "add login",
            ),
        ];

        // Match by last 8 chars (short_id)
        let matches = SessionMatcher::find_matches(&sessions, "k5ks1ks");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].branch, "fix/bug");
    }

    #[test]
    fn test_match_by_directory_name() {
        let sessions = vec![
            make_session(
                "01aryz6s41tsp7tt7k0k5ks1ks",
                "/project/fix-bug",
                "fix/bug",
                "fix the bug",
            ),
            make_session(
                "01aryz6s42abc8tt9k1k6ks2lt",
                "/project/feat-login",
                "feat/login",
                "add login",
            ),
        ];

        let matches = SessionMatcher::find_matches(&sessions, "fix-bug");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].branch, "fix/bug");
    }

    #[test]
    fn test_match_by_branch() {
        let sessions = vec![
            make_session(
                "01aryz6s41tsp7tt7k0k5ks1ks",
                "/project/fix-bug",
                "fix/api-bug",
                "fix the bug",
            ),
            make_session(
                "01aryz6s42abc8tt9k1k6ks2lt",
                "/project/feat-login",
                "feat/login",
                "add login",
            ),
        ];

        let matches = SessionMatcher::find_matches(&sessions, "api-bug");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].branch, "fix/api-bug");
    }

    #[test]
    fn test_match_by_prompt_word() {
        let sessions = vec![
            make_session(
                "01aryz6s41tsp7tt7k0k5ks1ks",
                "/project/fix-bug",
                "fix/bug",
                "fix this stupid thing",
            ),
            make_session(
                "01aryz6s42abc8tt9k1k6ks2lt",
                "/project/feat-login",
                "feat/login",
                "add login page",
            ),
        ];

        let matches = SessionMatcher::find_matches(&sessions, "stupid");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].prompt, "fix this stupid thing");
    }

    #[test]
    fn test_match_case_insensitive() {
        let sessions = vec![make_session(
            "01aryz6s41tsp7tt7k0k5ks1ks",
            "/project/Fix-Bug",
            "fix/Bug",
            "Fix the BUG",
        )];

        assert_eq!(SessionMatcher::find_matches(&sessions, "fix-bug").len(), 1);
        assert_eq!(SessionMatcher::find_matches(&sessions, "FIX-BUG").len(), 1);
        assert_eq!(SessionMatcher::find_matches(&sessions, "bug").len(), 1);
    }

    #[test]
    fn test_find_one_returns_none_for_multiple() {
        let sessions = vec![
            make_session(
                "01aryz6s41tsp7tt7k0k5ks1ks",
                "/project/fix-bug-1",
                "fix/bug-1",
                "fix bug one",
            ),
            make_session(
                "01aryz6s42abc8tt9k1k6ks2lt",
                "/project/fix-bug-2",
                "fix/bug-2",
                "fix bug two",
            ),
        ];

        // "fix" matches both
        assert!(SessionMatcher::find_one(&sessions, "fix").is_none());

        // Specific match works
        assert!(SessionMatcher::find_one(&sessions, "bug-1").is_some());
    }

    #[test]
    fn test_no_matches() {
        let sessions = vec![make_session(
            "01aryz6s41tsp7tt7k0k5ks1ks",
            "/project/fix-bug",
            "fix/bug",
            "fix the bug",
        )];

        let matches = SessionMatcher::find_matches(&sessions, "nonexistent");
        assert!(matches.is_empty());
    }
}
