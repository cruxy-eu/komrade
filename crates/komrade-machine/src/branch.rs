#![allow(clippy::collapsible_if)]

use crate::config::BranchConfig;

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

        if !remaining_words.is_empty() {
            self.description = Some(Self::slugify(&remaining_words.join(" ")));
        }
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
