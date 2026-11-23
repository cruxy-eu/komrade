#![allow(clippy::collapsible_if)]

use crate::config::BranchConfig;

/// Words of the prompt that make it into a branch name.
const MAX_DESCRIPTION_WORDS: usize = 5;

/// Words of an issue's title, taken from its link, that make it into a branch name.
const MAX_LINK_TITLE_WORDS: usize = 3;

/// Words that say nothing in a branch name.
const FILLER_WORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "can", "for", "from", "i", "in", "into", "is",
    "it", "its", "me", "my", "of", "on", "or", "our", "please", "should", "so", "some", "that",
    "the", "this", "to", "we", "when", "where", "which", "with",
];

pub struct BranchNameBuilder<'a> {
    config: &'a BranchConfig,
    branch_type: Option<String>,
    component: Option<String>,
    description: Option<String>,
}

impl<'a> BranchNameBuilder<'a> {
    pub fn new(config: &'a BranchConfig) -> Self {
        Self {
            config,
            branch_type: None,
            component: None,
            description: None,
        }
    }

    #[tracing::instrument(skip_all)]
    pub fn parse_input(&mut self, input: &str) {
        let words: Vec<&str> = input.split_whitespace().collect();
        let mut remaining_words: Vec<&str> = Vec::new();
        let mut i = 0;

        while i < words.len() {
            let word = words[i].to_lowercase();

            if self.branch_type.is_none() {
                if let Some(bt) = Self::parse_type_keyword(&word) {
                    self.branch_type = Some(bt);
                    i += 1;
                    continue;
                }
            }

            if self.component.is_none() && self.config.components.contains(&word) {
                self.component = Some(word);
                i += 1;
                continue;
            }

            remaining_words.push(words[i]);
            i += 1;
        }

        let description = remaining_words
            .iter()
            .map(|word| Self::shorten_link(word).unwrap_or_else(|| Self::slugify(word)))
            .filter(|word| !word.is_empty() && !FILLER_WORDS.contains(&word.as_str()))
            .take(MAX_DESCRIPTION_WORDS)
            .collect::<Vec<_>>()
            .join("-");
        if !description.is_empty() {
            self.description = Some(description);
        }
    }

    /// The short name of a link to an issue or pull request: the Linear key
    /// with the first words of its title, `issue-69` or `pr-69` on GitHub,
    /// and the last segment of its path for any other link.
    fn shorten_link(word: &str) -> Option<String> {
        let rest = word
            .strip_prefix("https://")
            .or_else(|| word.strip_prefix("http://"))?;
        let rest = rest.split(['?', '#']).next().unwrap_or_default();
        let mut segments = rest.split('/').filter(|s| !s.is_empty());
        let host = segments.next()?.trim_start_matches("www.");
        let path: Vec<&str> = segments.collect();

        let short = match (host, path.as_slice()) {
            ("linear.app", [_, "issue", key, title @ ..]) => {
                let title = title.first().map(|t| Self::slugify(t)).unwrap_or_default();
                let title = title
                    .split('-')
                    .filter(|word| !FILLER_WORDS.contains(word))
                    .take(MAX_LINK_TITLE_WORDS);
                std::iter::once(Self::slugify(key))
                    .chain(title.map(str::to_string))
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("-")
            }
            ("github.com", [_, _, "issues", number, ..]) => format!("issue-{number}"),
            ("github.com", [_, _, "pull", number, ..]) => format!("pr-{number}"),
            (_, [.., last]) => last.to_string(),
            (host, []) => Self::slugify(host.split('.').next().unwrap_or(host)),
        };
        Some(Self::slugify(&short))
    }

    fn parse_type_keyword(word: &str) -> Option<String> {
        match word {
            "fix" | "fixing" | "bugfix" => Some("fix".to_string()),
            "feat" | "feature" | "adding" | "add" => Some("feat".to_string()),
            "chore" => Some("chore".to_string()),
            "docs" | "doc" => Some("docs".to_string()),
            "refactor" | "refactoring" => Some("refactor".to_string()),
            "test" | "testing" => Some("test".to_string()),
            "style" | "styling" => Some("style".to_string()),
            "perf" | "performance" => Some("perf".to_string()),
            "ci" => Some("ci".to_string()),
            "build" => Some("build".to_string()),
            _ => None,
        }
    }

    fn slugify(text: &str) -> String {
        text.chars()
            .map(|c| {
                if c.is_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect::<String>()
            .split('-')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("-")
    }

    pub fn set_type(&mut self, branch_type: &str) {
        self.branch_type = Some(branch_type.to_string());
    }

    pub fn set_component(&mut self, component: &str) {
        self.component = Some(component.to_string());
    }

    pub fn build(&self) -> String {
        let branch_type = self
            .branch_type
            .clone()
            .unwrap_or_else(|| self.config.default_type.clone());

        let mut parts = vec![branch_type];

        if let Some(ref component) = self.component {
            parts.push(component.clone());
        }

        if let Some(ref description) = self.description {
            parts.push(description.clone());
        }

        parts.join("/")
    }

    pub fn worktree_dir_name(&self) -> String {
        let branch_type = self
            .branch_type
            .clone()
            .unwrap_or_else(|| self.config.default_type.clone());

        let mut parts = vec![branch_type];

        if let Some(ref component) = self.component {
            parts.push(component.clone());
        }

        if let Some(ref description) = self.description {
            parts.push(description.clone());
        }

        parts.join("-")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> BranchConfig {
        BranchConfig {
            components: vec![
                "api".to_string(),
                "operator".to_string(),
                "console".to_string(),
                "ui".to_string(),
            ],
            default_type: "feat".to_string(),
            on_conflict: crate::config::OnConflict::default(),
        }
    }

    #[test]
    fn test_parse_fix_with_component() {
        let config = test_config();
        let mut builder = BranchNameBuilder::new(&config);
        builder.parse_input("fixing api login-bug");

        assert_eq!(builder.build(), "fix/api/login-bug");
        assert_eq!(builder.worktree_dir_name(), "fix-api-login-bug");
    }

    #[test]
    fn test_parse_feat_with_component() {
        let config = test_config();
        let mut builder = BranchNameBuilder::new(&config);
        builder.parse_input("adding console dark-mode");

        assert_eq!(builder.build(), "feat/console/dark-mode");
        assert_eq!(builder.worktree_dir_name(), "feat-console-dark-mode");
    }

    #[test]
    fn test_parse_default_type_no_component() {
        let config = test_config();
        let mut builder = BranchNameBuilder::new(&config);
        builder.parse_input("foo-bar");

        assert_eq!(builder.build(), "feat/foo-bar");
        assert_eq!(builder.worktree_dir_name(), "feat-foo-bar");
    }

    #[test]
    fn test_parse_with_multiple_words() {
        let config = test_config();
        let mut builder = BranchNameBuilder::new(&config);
        builder.parse_input("fix api user authentication broken");

        assert_eq!(builder.build(), "fix/api/user-authentication-broken");
    }

    #[test]
    fn test_linear_link_becomes_key_and_short_title() {
        let config = test_config();
        let mut builder = BranchNameBuilder::new(&config);
        builder.parse_input(
            "https://linear.app/orgname/issue/XXX-1234/support-for-something-very-long-and-detailed",
        );

        assert_eq!(builder.build(), "feat/xxx-1234-support-something-very");
        assert_eq!(
            builder.worktree_dir_name(),
            "feat-xxx-1234-support-something-very"
        );
    }

    #[test]
    fn test_linear_link_without_title() {
        let config = test_config();
        let mut builder = BranchNameBuilder::new(&config);
        builder.parse_input("fix https://linear.app/orgname/issue/XXX-1234");

        assert_eq!(builder.build(), "fix/xxx-1234");
    }

    #[test]
    fn test_github_issue_link() {
        let config = test_config();
        let mut builder = BranchNameBuilder::new(&config);
        builder.parse_input("fix api https://github.com/org/repo/issues/69");

        assert_eq!(builder.build(), "fix/api/issue-69");
    }

    #[test]
    fn test_github_pull_request_link() {
        let config = test_config();
        let mut builder = BranchNameBuilder::new(&config);
        builder.parse_input("review https://github.com/org/repo/pull/42/files?w=1");

        assert_eq!(builder.build(), "feat/review-pr-42");
    }

    #[test]
    fn test_other_link_becomes_its_last_segment() {
        let config = test_config();
        let mut builder = BranchNameBuilder::new(&config);
        builder.parse_input("https://example.com/docs/dark-mode/");

        assert_eq!(builder.build(), "feat/dark-mode");
    }

    #[test]
    fn test_long_prompt_is_cut_short() {
        let config = test_config();
        let mut builder = BranchNameBuilder::new(&config);
        builder.parse_input("fix the flaky test in the picker that fails on every other run");

        assert_eq!(builder.build(), "fix/flaky-test-picker-fails-every");
    }

    #[test]
    fn test_slugify() {
        assert_eq!(BranchNameBuilder::slugify("Hello World"), "hello-world");
        assert_eq!(
            BranchNameBuilder::slugify("Some--weird___text"),
            "some-weird-text"
        );
        assert_eq!(
            BranchNameBuilder::slugify("  spaces  everywhere  "),
            "spaces-everywhere"
        );
    }

    #[test]
    fn test_override_type() {
        let config = test_config();
        let mut builder = BranchNameBuilder::new(&config);
        builder.parse_input("api something");
        builder.set_type("chore");

        assert_eq!(builder.build(), "chore/api/something");
    }

    #[test]
    fn test_override_component() {
        let config = test_config();
        let mut builder = BranchNameBuilder::new(&config);
        builder.parse_input("fix something");
        builder.set_component("backend");

        assert_eq!(builder.build(), "fix/backend/something");
    }
}
