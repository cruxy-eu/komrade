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
        let query_trimmed = query.trim();

        // Empty or whitespace-only queries never match
        if query_trimmed.is_empty() {
            return vec![];
        }

        let query_lower = query_trimmed.to_lowercase();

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
            .filter(|s| s.dir_name().is_some_and(|d| matches_text(d, &query_lower)))
            .collect();
        if !dir_matches.is_empty() {
            return dir_matches;
        }

        // Try branch name match
        let branch_matches: Vec<_> = self
            .iter()
            .filter(|s| matches_text(&s.branch, &query_lower))
            .collect();
        if !branch_matches.is_empty() {
            return branch_matches;
        }

        // Try prompt word match
        let prompt_matches: Vec<_> = self
            .iter()
            .filter(|s| matches_text(&s.prompt, &query_lower))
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

/// Check if a text matches a query using flexible word matching.
///
/// Matches if:
/// 1. The text contains the full query as a substring, OR
/// 2. All words in the query are found in the text (in any order, partial matches allowed)
///
/// Returns false for empty or whitespace-only queries.
fn matches_text(text: &str, query: &str) -> bool {
    let query_trimmed = query.trim();

    // Empty or whitespace-only queries never match
    if query_trimmed.is_empty() {
        return false;
    }

    let text_lower = text.to_lowercase();
    let query_lower = query_trimmed.to_lowercase();

    // Check if text contains the full query
    if text_lower.contains(&query_lower) {
        return true;
    }

    // Check if all query words are present in the text (partial word matching)
    let query_words: Vec<&str> = query_lower.split_whitespace().collect();

    // Only use word matching if there are multiple words in the query
    if query_words.len() > 1 {
        return query_words.iter().all(|qw| text_lower.contains(qw));
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Test helper for creating sessions with named fields for better readability.
    struct TestSession {
        id: &'static str,
        dir: &'static str,
        branch: &'static str,
        prompt: &'static str,
    }

    impl TestSession {
        fn build(self) -> Session {
            Session::builder()
                .id(self.id)
                .path(format!("/project/{}", self.dir))
                .branch(self.branch)
                .prompt(self.prompt)
                .build()
        }
    }

    #[test]
    fn test_match_by_exact_id() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "fix-bug",
                branch: "fix/bug",
                prompt: "fix the bug",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "feat-login",
                branch: "feat/login",
                prompt: "add login",
            }
            .build(),
        ];

        let matches = sessions.find_matches("01aryz6s41tsp7tt7k0k5ks1ks");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].branch, "fix/bug");
    }

    #[test]
    fn test_match_by_id_prefix() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "fix-bug",
                branch: "fix/bug",
                prompt: "fix the bug",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "feat-login",
                branch: "feat/login",
                prompt: "add login",
            }
            .build(),
        ];

        let matches = sessions.find_matches("01aryz6s41");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].branch, "fix/bug");
    }

    #[test]
    fn test_match_by_directory_name() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "fix-bug",
                branch: "fix/bug",
                prompt: "fix the bug",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "feat-login",
                branch: "feat/login",
                prompt: "add login",
            }
            .build(),
        ];

        let matches = sessions.find_matches("fix-bug");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].branch, "fix/bug");
    }

    #[test]
    fn test_match_by_branch() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "fix-bug",
                branch: "fix/api-bug",
                prompt: "fix the bug",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "feat-login",
                branch: "feat/login",
                prompt: "add login",
            }
            .build(),
        ];

        let matches = sessions.find_matches("api-bug");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].branch, "fix/api-bug");
    }

    #[test]
    fn test_match_by_prompt_word() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "fix-bug",
                branch: "fix/bug",
                prompt: "fix this stupid thing",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "feat-login",
                branch: "feat/login",
                prompt: "add login page",
            }
            .build(),
        ];

        let matches = sessions.find_matches("stupid");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].prompt, "fix this stupid thing");
    }

    #[test]
    fn test_match_case_insensitive() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "Fix-Bug",
                branch: "fix/Bug",
                prompt: "Fix the BUG",
            }
            .build(),
        ];

        assert_eq!(sessions.find_matches("fix-bug").len(), 1);
        assert_eq!(sessions.find_matches("FIX-BUG").len(), 1);
        assert_eq!(sessions.find_matches("bug").len(), 1);
    }

    #[test]
    fn test_find_one_returns_none_for_multiple() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "fix-bug-1",
                branch: "fix/bug-1",
                prompt: "fix bug one",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "fix-bug-2",
                branch: "fix/bug-2",
                prompt: "fix bug two",
            }
            .build(),
        ];

        // "fix" matches both
        assert!(sessions.find_one("fix").is_none());

        // Specific match works
        assert!(sessions.find_one("bug-1").is_some());
    }

    #[test]
    fn test_no_matches() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "fix-bug",
                branch: "fix/bug",
                prompt: "fix the bug",
            }
            .build(),
        ];

        let matches = sessions.find_matches("nonexistent");
        assert!(matches.is_empty());
    }

    #[test]
    fn test_match_by_multi_word_directory() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "foo-2",
                branch: "feat/foo-2",
                prompt: "foo two",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "foo-3",
                branch: "feat/foo-3",
                prompt: "foo three",
            }
            .build(),
        ];

        // Single word matches both
        let matches = sessions.find_matches("foo");
        assert_eq!(matches.len(), 2);

        // Multi-word query should narrow down to one
        let matches = sessions.find_matches("foo 2");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].dir_name(), Some("foo-2"));

        // Should also work with the other session
        let matches = sessions.find_matches("foo 3");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].dir_name(), Some("foo-3"));
    }

    #[test]
    fn test_match_by_multi_word_directory_word_order() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "foo-bar-2",
                branch: "feat/foo-bar-2",
                prompt: "foo bar two",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "foo-bar-3",
                branch: "feat/foo-bar-3",
                prompt: "foo bar three",
            }
            .build(),
        ];

        // Word order shouldn't matter
        let matches = sessions.find_matches("2 foo");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].dir_name(), Some("foo-bar-2"));

        let matches = sessions.find_matches("bar 2");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].dir_name(), Some("foo-bar-2"));

        let matches = sessions.find_matches("2 bar foo");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].dir_name(), Some("foo-bar-2"));
    }

    #[test]
    fn test_match_by_multi_word_directory_case_insensitive() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "Foo-Bar-2",
                branch: "feat/foo-bar-2",
                prompt: "foo bar",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "Foo-Bar-3",
                branch: "feat/foo-bar-3",
                prompt: "foo bar",
            }
            .build(),
        ];

        // Case shouldn't matter in multi-word queries
        let matches = sessions.find_matches("FOO 2");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].dir_name(), Some("Foo-Bar-2"));

        let matches = sessions.find_matches("foo BAR 3");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].dir_name(), Some("Foo-Bar-3"));
    }

    #[test]
    fn test_match_by_multi_word_directory_partial_words() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "feature-authentication",
                branch: "feat/auth",
                prompt: "add auth",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "feature-authorization",
                branch: "feat/authz",
                prompt: "add authz",
            }
            .build(),
        ];

        // Partial words should match in multi-word queries
        let matches = sessions.find_matches("feat authent");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].dir_name(), Some("feature-authentication"));

        let matches = sessions.find_matches("feat authoriz");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].dir_name(), Some("feature-authorization"));
    }

    #[test]
    fn test_match_by_multi_word_no_match() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "foo-2",
                branch: "feat/foo-2",
                prompt: "foo two",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "foo-3",
                branch: "feat/foo-3",
                prompt: "foo three",
            }
            .build(),
        ];

        // Multi-word query that doesn't match anything
        let matches = sessions.find_matches("foo 5");
        assert!(matches.is_empty());

        // One word matches, but combined they don't
        let matches = sessions.find_matches("foo bar");
        assert!(matches.is_empty());
    }

    #[test]
    fn test_match_by_multi_word_branch() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "work-1",
                branch: "feat/api-auth",
                prompt: "api auth",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "work-2",
                branch: "feat/api-users",
                prompt: "api users",
            }
            .build(),
        ];

        // Single word matches both on branch
        let matches = sessions.find_matches("api");
        assert_eq!(matches.len(), 2);

        // Multi-word query should narrow down
        let matches = sessions.find_matches("api auth");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].branch, "feat/api-auth");
    }

    #[test]
    fn test_match_by_multi_word_branch_with_slashes() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "work-1",
                branch: "feature/user-login",
                prompt: "user login",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "work-2",
                branch: "feature/user-logout",
                prompt: "user logout",
            }
            .build(),
        ];

        // Multi-word query should work with branch slashes
        let matches = sessions.find_matches("user login");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].branch, "feature/user-login");

        let matches = sessions.find_matches("feature logout");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].branch, "feature/user-logout");
    }

    #[test]
    fn test_match_by_multi_word_prompt() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "feat-doing-shit",
                branch: "feat/doing-shit",
                prompt: "doing shit",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "feat-login",
                branch: "feat/login",
                prompt: "add login page",
            }
            .build(),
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

    #[test]
    fn test_find_one_with_multi_word_narrowing() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "crap-2",
                branch: "feat/crap-2",
                prompt: "crap two",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "crap-3",
                branch: "feat/crap-3",
                prompt: "crap three",
            }
            .build(),
            TestSession {
                id: "01aryz6s43def9tt0k2k7ks3mu",
                dir: "crap-4",
                branch: "feat/crap-4",
                prompt: "crap four",
            }
            .build(),
        ];

        // Single word matches multiple - find_one returns None
        assert!(sessions.find_one("crap").is_none());

        // Multi-word query narrows to one - find_one succeeds
        assert!(sessions.find_one("crap 2").is_some());
        assert_eq!(
            sessions.find_one("crap 2").unwrap().dir_name(),
            Some("crap-2")
        );

        assert!(sessions.find_one("crap 3").is_some());
        assert_eq!(
            sessions.find_one("crap 3").unwrap().dir_name(),
            Some("crap-3")
        );

        assert!(sessions.find_one("crap 4").is_some());
        assert_eq!(
            sessions.find_one("crap 4").unwrap().dir_name(),
            Some("crap-4")
        );
    }

    #[test]
    fn test_match_empty_sessions() {
        let sessions: Vec<Session> = vec![];

        let matches = sessions.find_matches("foo");
        assert!(matches.is_empty());

        let matches = sessions.find_matches("foo bar");
        assert!(matches.is_empty());

        assert!(sessions.find_one("foo").is_none());
    }

    #[test]
    fn test_match_whitespace_query() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "foo-bar",
                branch: "feat/foo-bar",
                prompt: "foo bar",
            }
            .build(),
        ];

        // Extra whitespace should be handled
        let matches = sessions.find_matches("  foo   bar  ");
        assert_eq!(matches.len(), 1);
    }

    #[test]
    fn test_match_priority_directory_over_branch() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "api-v2",
                branch: "unrelated/branch",
                prompt: "unrelated prompt",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "something",
                branch: "feat/api-v3",
                prompt: "another prompt",
            }
            .build(),
        ];

        // Should match directory first (api-v2), not branch (api-v3)
        let matches = sessions.find_matches("api v2");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].dir_name(), Some("api-v2"));
    }

    #[test]
    fn test_match_falls_through_to_branch() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "work-1",
                branch: "feat/special-feature",
                prompt: "some prompt",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "work-2",
                branch: "fix/special-bug",
                prompt: "other prompt",
            }
            .build(),
        ];

        // "special feature" doesn't match directory, falls through to branch
        let matches = sessions.find_matches("special feature");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].branch, "feat/special-feature");

        let matches = sessions.find_matches("special bug");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].branch, "fix/special-bug");
    }

    #[test]
    fn test_match_falls_through_to_prompt() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "work-1",
                branch: "feat/task-1",
                prompt: "implement user authentication",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "work-2",
                branch: "feat/task-2",
                prompt: "implement user authorization",
            }
            .build(),
        ];

        // Query that only matches prompts
        let matches = sessions.find_matches("user authentication");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].prompt, "implement user authentication");

        let matches = sessions.find_matches("user authorization");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].prompt, "implement user authorization");
    }

    #[test]
    fn test_match_numbers_only() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "task-123",
                branch: "feat/task-123",
                prompt: "task 123",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "task-456",
                branch: "feat/task-456",
                prompt: "task 456",
            }
            .build(),
        ];

        // Just the number as part of multi-word query
        let matches = sessions.find_matches("task 123");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].dir_name(), Some("task-123"));
    }

    // ==================== Edge Case Tests ====================

    #[test]
    fn test_empty_query() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "foo-bar",
                branch: "feat/foo-bar",
                prompt: "foo bar",
            }
            .build(),
        ];

        // Empty query should not match anything
        let matches = sessions.find_matches("");
        assert!(matches.is_empty());

        assert!(sessions.find_one("").is_none());
    }

    #[test]
    fn test_whitespace_only_query() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "foo-bar",
                branch: "feat/foo-bar",
                prompt: "foo bar",
            }
            .build(),
        ];

        // Whitespace-only queries should not match
        let matches = sessions.find_matches("   ");
        assert!(matches.is_empty());

        let matches = sessions.find_matches("\t\n");
        assert!(matches.is_empty());
    }

    #[test]
    fn test_special_characters_in_query() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "fix-bug#123",
                branch: "fix/bug#123",
                prompt: "fix bug #123",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "feat_new-feature",
                branch: "feat/new_feature",
                prompt: "add new_feature",
            }
            .build(),
        ];

        // Hash symbol
        let matches = sessions.find_matches("#123");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].dir_name(), Some("fix-bug#123"));

        // Underscore
        let matches = sessions.find_matches("new_feature");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].dir_name(), Some("feat_new-feature"));

        // Multi-word with special chars
        let matches = sessions.find_matches("bug #123");
        assert_eq!(matches.len(), 1);
    }

    #[test]
    fn test_unicode_in_query() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "feature-日本語",
                branch: "feat/日本語",
                prompt: "add 日本語 support",
            }
            .build(),
        ];

        let matches = sessions.find_matches("日本語");
        assert_eq!(matches.len(), 1);

        let matches = sessions.find_matches("add 日本語");
        assert_eq!(matches.len(), 1);
    }

    #[test]
    fn test_emoji_in_query() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "fix-🐛-bug",
                branch: "fix/🐛",
                prompt: "fix 🐛 bug",
            }
            .build(),
        ];

        let matches = sessions.find_matches("🐛");
        assert_eq!(matches.len(), 1);

        let matches = sessions.find_matches("fix 🐛");
        assert_eq!(matches.len(), 1);
    }

    #[test]
    fn test_very_long_query() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "short",
                branch: "feat/short",
                prompt: "short prompt",
            }
            .build(),
        ];

        // Very long query that doesn't match
        let long_query = "a".repeat(1000);
        let matches = sessions.find_matches(&long_query);
        assert!(matches.is_empty());
    }

    #[test]
    fn test_query_with_regex_metacharacters() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "fix-bug.v2",
                branch: "fix/bug.v2",
                prompt: "fix bug (v2)",
            }
            .build(),
        ];

        // Dot (regex metachar)
        let matches = sessions.find_matches("bug.v2");
        assert_eq!(matches.len(), 1);

        // Parentheses
        let matches = sessions.find_matches("(v2)");
        assert_eq!(matches.len(), 1);

        // Brackets, asterisks, etc. in query should be treated literally
        let matches = sessions.find_matches("[test]");
        assert!(matches.is_empty());

        let matches = sessions.find_matches("bug*");
        assert!(matches.is_empty());
    }

    #[test]
    fn test_session_with_empty_fields() {
        // Session with empty prompt
        let session = Session::builder()
            .id("01aryz6s41tsp7tt7k0k5ks1ks")
            .path("/project/foo")
            .branch("feat/foo")
            .prompt("")
            .build();
        let sessions = vec![session];

        // Should still match on directory
        let matches = sessions.find_matches("foo");
        assert_eq!(matches.len(), 1);

        // Empty prompt shouldn't cause issues
        let matches = sessions.find_matches("nonexistent");
        assert!(matches.is_empty());
    }

    #[test]
    fn test_single_character_query() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "x-work",
                branch: "feat/x",
                prompt: "work x",
            }
            .build(),
            TestSession {
                id: "01aryz6s42abc8tt9k1k6ks2lt",
                dir: "y-work",
                branch: "feat/y",
                prompt: "work y",
            }
            .build(),
        ];

        // Single char should match only the session containing it
        let matches = sessions.find_matches("x");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].dir_name(), Some("x-work"));

        let matches = sessions.find_matches("y");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].dir_name(), Some("y-work"));

        // "w" appears in both "work" directories
        let matches = sessions.find_matches("w");
        assert_eq!(matches.len(), 2);
    }

    #[test]
    fn test_query_with_newlines_and_tabs() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "foo-bar",
                branch: "feat/foo-bar",
                prompt: "foo bar",
            }
            .build(),
        ];

        // Newlines and tabs should be treated as whitespace separators
        let matches = sessions.find_matches("foo\nbar");
        assert_eq!(matches.len(), 1);

        let matches = sessions.find_matches("foo\tbar");
        assert_eq!(matches.len(), 1);
    }

    #[test]
    fn test_duplicate_words_in_query() {
        let sessions = vec![
            TestSession {
                id: "01aryz6s41tsp7tt7k0k5ks1ks",
                dir: "foo-bar",
                branch: "feat/foo-bar",
                prompt: "foo bar",
            }
            .build(),
        ];

        // Duplicate words in query should still work
        let matches = sessions.find_matches("foo foo");
        assert_eq!(matches.len(), 1);

        let matches = sessions.find_matches("foo bar foo");
        assert_eq!(matches.len(), 1);
    }
}

// ==================== Property-Based Tests ====================

#[cfg(test)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    /// Strategy for generating valid session directory names
    fn dir_name_strategy() -> impl Strategy<Value = String> {
        "[a-z][a-z0-9-]{0,20}".prop_map(|s| s.to_string())
    }

    /// Strategy for generating valid branch names
    fn branch_strategy() -> impl Strategy<Value = String> {
        "(feat|fix|chore|docs)/[a-z][a-z0-9-]{0,15}".prop_map(|s| s.to_string())
    }

    /// Strategy for generating prompts (1-5 words)
    fn prompt_strategy() -> impl Strategy<Value = String> {
        prop::collection::vec("[a-z]{2,10}", 1..=5).prop_map(|words| words.join(" "))
    }

    /// Strategy for generating session IDs
    fn id_strategy() -> impl Strategy<Value = String> {
        "[a-z0-9]{26}".prop_map(|s| s.to_string())
    }

    proptest! {
        /// Property: find_matches should never panic regardless of input
        #[test]
        fn find_matches_never_panics(query in ".*") {
            let sessions = vec![
                Session::builder()
                    .id("01aryz6s41tsp7tt7k0k5ks1ks")
                    .path("/project/test-dir")
                    .branch("feat/test")
                    .prompt("test prompt")
                    .build(),
            ];

            // Should not panic
            let _ = sessions.find_matches(&query);
        }

        /// Property: find_one should never panic regardless of input
        #[test]
        fn find_one_never_panics(query in ".*") {
            let sessions = vec![
                Session::builder()
                    .id("01aryz6s41tsp7tt7k0k5ks1ks")
                    .path("/project/test-dir")
                    .branch("feat/test")
                    .prompt("test prompt")
                    .build(),
            ];

            // Should not panic
            let _ = sessions.find_one(&query);
        }

        /// Property: exact ID match should always return exactly one result
        #[test]
        fn exact_id_match_returns_one(
            id in id_strategy(),
            dir in dir_name_strategy(),
            branch in branch_strategy(),
            prompt in prompt_strategy()
        ) {
            let session = Session::builder()
                .id(id.as_str())
                .path(format!("/project/{}", dir))
                .branch(branch.as_str())
                .prompt(prompt.as_str())
                .build();
            let sessions = vec![session];

            let matches = sessions.find_matches(&id);
            prop_assert_eq!(matches.len(), 1);
            prop_assert_eq!(matches[0].id.as_str(), id);
        }

        /// Property: case should not affect matching
        #[test]
        fn matching_is_case_insensitive(
            id in id_strategy(),
            dir in dir_name_strategy(),
            branch in branch_strategy(),
            prompt in prompt_strategy()
        ) {
            let session = Session::builder()
                .id(id.as_str())
                .path(format!("/project/{}", dir))
                .branch(branch.as_str())
                .prompt(prompt.as_str())
                .build();
            let sessions = vec![session];

            let lower_matches = sessions.find_matches(&dir.to_lowercase());
            let upper_matches = sessions.find_matches(&dir.to_uppercase());

            prop_assert_eq!(lower_matches.len(), upper_matches.len());
        }

        /// Property: multi-word query with all words present should match
        #[test]
        fn multi_word_query_matches_when_all_words_present(
            word1 in "[a-z]{3,8}",
            word2 in "[a-z]{3,8}"
        ) {
            // Ensure words are different
            prop_assume!(word1 != word2);

            let dir = format!("{}-{}", word1, word2);
            let session = Session::builder()
                .id("01aryz6s41tsp7tt7k0k5ks1ks")
                .path(format!("/project/{}", dir))
                .branch("feat/test")
                .prompt("test")
                .build();
            let sessions = vec![session];

            // Query with both words (in any order)
            let query = format!("{} {}", word1, word2);
            let matches = sessions.find_matches(&query);
            prop_assert_eq!(matches.len(), 1);

            // Reversed order should also match
            let query_reversed = format!("{} {}", word2, word1);
            let matches_reversed = sessions.find_matches(&query_reversed);
            prop_assert_eq!(matches_reversed.len(), 1);
        }

        /// Property: adding a non-matching word to query should reduce or eliminate matches
        #[test]
        fn adding_nonmatching_word_reduces_matches(
            dir in dir_name_strategy(),
            nonexistent in "[xyz]{5,10}"
        ) {
            // Ensure nonexistent doesn't appear in dir
            prop_assume!(!dir.contains(&nonexistent));

            let session = Session::builder()
                .id("01aryz6s41tsp7tt7k0k5ks1ks")
                .path(format!("/project/{}", dir))
                .branch("feat/test")
                .prompt("test")
                .build();
            let sessions = vec![session];

            // Single word match
            let single_matches = sessions.find_matches(&dir);

            // Adding nonexistent word should not match
            let query_with_nonexistent = format!("{} {}", dir, nonexistent);
            let multi_matches = sessions.find_matches(&query_with_nonexistent);

            prop_assert!(multi_matches.len() <= single_matches.len());
        }

        /// Property: find_one returns Some only when exactly one match exists
        #[test]
        fn find_one_returns_some_iff_one_match(
            query in "[a-z]{3,10}"
        ) {
            let session = Session::builder()
                .id("01aryz6s41tsp7tt7k0k5ks1ks")
                .path(format!("/project/{}", query))
                .branch("feat/test")
                .prompt("test")
                .build();
            let sessions = vec![session];

            let matches = sessions.find_matches(&query);
            let find_one_result = sessions.find_one(&query);

            if matches.len() == 1 {
                prop_assert!(find_one_result.is_some());
            } else {
                prop_assert!(find_one_result.is_none());
            }
        }

        /// Property: empty query should never match
        #[test]
        fn empty_query_never_matches(
            dir in dir_name_strategy(),
            branch in branch_strategy(),
            prompt in prompt_strategy()
        ) {
            let session = Session::builder()
                .id("01aryz6s41tsp7tt7k0k5ks1ks")
                .path(format!("/project/{}", dir))
                .branch(branch.as_str())
                .prompt(prompt.as_str())
                .build();
            let sessions = vec![session];

            let matches = sessions.find_matches("");
            prop_assert!(matches.is_empty());
        }

        /// Property: whitespace-only query should never match
        #[test]
        fn whitespace_only_query_never_matches(
            whitespace in "[ \t\n]{1,10}",
            dir in dir_name_strategy()
        ) {
            let session = Session::builder()
                .id("01aryz6s41tsp7tt7k0k5ks1ks")
                .path(format!("/project/{}", dir))
                .branch("feat/test")
                .prompt("test")
                .build();
            let sessions = vec![session];

            let matches = sessions.find_matches(&whitespace);
            prop_assert!(matches.is_empty());
        }
    }
}
