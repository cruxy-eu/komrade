use super::Session;

/// Extension trait for matching sessions by query
pub trait SessionMatch {
    /// Find sessions matching a query string
    ///
    /// Matches against (in order of priority):
    /// 1. Exact ID match
    /// 2. ID prefix match (like git short hashes)
    /// 3. Directory name match
    /// 4. Branch name match
    /// 5. Prompt word match (partial)
    fn find_matches(&self, query: &str) -> Vec<&Session>;

    /// Find a single session by query, returns None if zero or multiple matches
    fn find_one(&self, query: &str) -> Option<&Session>;
}

impl SessionMatch for [Session] {
    fn find_matches(&self, query: &str) -> Vec<&Session> {
        let query_lower = query.to_lowercase();

        // First try exact ID match
        if let Some(session) = self.iter().find(|s| s.id.as_str() == query_lower) {
            return vec![session];
        }

        // Try ID prefix match
        let id_matches: Vec<_> = self
            .iter()
            .filter(|s| s.id.as_str().starts_with(&query_lower))
            .collect();
        if !id_matches.is_empty() {
            return id_matches;
        }

        // Try directory name match
        let dir_matches: Vec<_> = self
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
        let branch_matches: Vec<_> = self
            .iter()
            .filter(|s| s.branch.to_lowercase().contains(&query_lower))
            .collect();
        if !branch_matches.is_empty() {
            return branch_matches;
        }

        // Try prompt word match
        let prompt_matches: Vec<_> = self
            .iter()
            .filter(|s| matches_prompt(&s.prompt, &query_lower))
            .collect();
        if !prompt_matches.is_empty() {
            return prompt_matches;
        }

        vec![]
    }

    fn find_one(&self, query: &str) -> Option<&Session> {
        let matches = self.find_matches(query);
        if matches.len() == 1 {
            Some(matches[0])
        } else {
            None
        }
    }
}

/// Check if the prompt matches the query.
///
/// Matches if:
/// 1. The prompt contains the full query as a substring, OR
/// 2. All words in the query are found in the prompt (in any order)
fn matches_prompt(prompt: &str, query: &str) -> bool {
    let prompt_lower = prompt.to_lowercase();
    let query_lower = query.to_lowercase();

    // Check if prompt contains the full query
    if prompt_lower.contains(&query_lower) {
        return true;
    }

    // Check if all query words are present in the prompt
    let prompt_words: Vec<&str> = prompt_lower.split_whitespace().collect();
    let query_words: Vec<&str> = query_lower.split_whitespace().collect();

    query_words
        .iter()
        .all(|qw| prompt_words.iter().any(|pw| pw.contains(qw)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_session(id: &str, path: &str, branch: &str, prompt: &str) -> Session {
        Session::builder()
            .id(id)
            .path(path)
            .branch(branch)
            .prompt(prompt)
            .build()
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

        let matches = sessions.find_matches("01aryz6s41tsp7tt7k0k5ks1ks");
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

        let matches = sessions.find_matches("01aryz6s41");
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

        let matches = sessions.find_matches("fix-bug");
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

        let matches = sessions.find_matches("api-bug");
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

        let matches = sessions.find_matches("stupid");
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

        assert_eq!(sessions.find_matches("fix-bug").len(), 1);
        assert_eq!(sessions.find_matches("FIX-BUG").len(), 1);
        assert_eq!(sessions.find_matches("bug").len(), 1);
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
        assert!(sessions.find_one("fix").is_none());

        // Specific match works
        assert!(sessions.find_one("bug-1").is_some());
    }

    #[test]
    fn test_no_matches() {
        let sessions = vec![make_session(
            "01aryz6s41tsp7tt7k0k5ks1ks",
            "/project/fix-bug",
            "fix/bug",
            "fix the bug",
        )];

        let matches = sessions.find_matches("nonexistent");
        assert!(matches.is_empty());
    }

    #[test]
    fn test_match_by_multi_word_prompt() {
        let sessions = vec![
            make_session(
                "01aryz6s41tsp7tt7k0k5ks1ks",
                "/project/feat-doing-shit",
                "feat/doing-shit",
                "doing shit",
            ),
            make_session(
                "01aryz6s42abc8tt9k1k6ks2lt",
                "/project/feat-login",
                "feat/login",
                "add login page",
            ),
        ];

        // Multi-word query should match
        let matches = sessions.find_matches("doing shit");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].prompt, "doing shit");

        // Words in different order should also match
        let matches = sessions.find_matches("shit doing");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].prompt, "doing shit");

        // Partial words should match
        let matches = sessions.find_matches("do shi");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].prompt, "doing shit");
    }
}
