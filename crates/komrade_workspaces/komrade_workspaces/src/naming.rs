//! What a branch and a worktree are called after the prompt that they were started with.

/// Words of the prompt that make it into a branch name.
const MAX_DESCRIPTION_WORDS: usize = 5;

/// Words of an issue's title, taken from its link, that make it into a branch name.
const MAX_LINK_TITLE_WORDS: usize = 3;

/// Words that say nothing in a branch name.
const FILLER_WORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "can", "for", "from", "i", "is", "it", "its",
    "me", "my", "of", "on", "or", "our", "please", "should", "so", "some", "that", "the", "this",
    "we", "when", "where", "which", "with",
];

/// How branches are named after a prompt: `fix the api login` gives `fix/api/login`, when `api` is a component.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchNaming {
    /// The words that name a part of the code, in lowercase: the first one in a prompt gets a segment of its own.
    pub components: Vec<String>,
    /// The type of a branch whose prompt names none.
    pub default_type: String,
}

impl Default for BranchNaming {
    fn default() -> Self {
        Self {
            components: Vec::new(),
            default_type: "feat".into(),
        }
    }
}

/// What a prompt says of a name: the type of the work, the component, and a few words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptWords {
    branch_type: String,
    component: Option<String>,
    description: Option<String>,
}

impl PromptWords {
    /// The name of the branch: `fix/api/login`.
    pub fn branch(&self) -> String {
        self.joined("/")
    }

    /// The name of the directory of its worktree: `fix-api-login`.
    pub fn directory(&self) -> String {
        self.joined("-")
    }

    /// Whether the prompt said nothing but, at most, the type of the work.
    pub fn is_none(&self) -> bool {
        self.component.is_none() && self.description.is_none()
    }

    fn joined(&self, separator: &str) -> String {
        std::iter::once(self.branch_type.as_str())
            .chain(self.component.as_deref())
            .chain(self.description.as_deref())
            .collect::<Vec<_>>()
            .join(separator)
    }
}

impl BranchNaming {
    /// What `prompt` says of a name.
    pub fn words_of(&self, prompt: &str) -> PromptWords {
        let mut branch_type = None;
        let mut component = None;
        let mut others = Vec::new();
        for word in prompt.split_whitespace() {
            let lowercase = word.to_lowercase();
            if branch_type.is_none()
                && let Some(named) = parse_type_keyword(&lowercase)
            {
                branch_type = Some(named);
            } else if component.is_none() && self.components.contains(&lowercase) {
                component = Some(lowercase);
            } else {
                others.push(word);
            }
        }
        let description = others
            .into_iter()
            .map(|word| shorten_link(word).unwrap_or_else(|| slugify(word)))
            .filter(|word| !word.is_empty() && !FILLER_WORDS.contains(&word.as_str()))
            .take(MAX_DESCRIPTION_WORDS)
            .collect::<Vec<_>>()
            .join("-");
        PromptWords {
            branch_type: branch_type.unwrap_or_else(|| self.default_type.clone()),
            component,
            description: (!description.is_empty()).then_some(description),
        }
    }
}

/// The first words of the `title` of a pull request or an issue that say something, without the type in front:
/// `retry failed uploads` for `fix(upload): Retry the failed uploads`.
pub(crate) fn words_of_title(title: &str) -> String {
    let text = title
        .split_once(':')
        .filter(|(before, _)| is_type_of_work(before))
        .map_or(title, |(_, text)| text);
    let words = text.replace(['\'', '’'], "");
    let words = words.split(|c: char| !c.is_alphanumeric());
    words
        .map(str::to_lowercase)
        .filter(|word| !word.is_empty() && !FILLER_WORDS.contains(&word.as_str()))
        .take(MAX_DESCRIPTION_WORDS)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether `text` is what a conventional title has in front of its colon: `feat`, `fix(upload)` or `refactor!`.
fn is_type_of_work(text: &str) -> bool {
    let text = text.strip_suffix('!').unwrap_or(text);
    let word = match text.strip_suffix(')') {
        Some(scoped) => scoped.split_once('(').map_or("", |(word, _)| word),
        None => text,
    };
    word == "revert" || parse_type_keyword(word).is_some()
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
            let title = title.first().map(|t| slugify(t)).unwrap_or_default();
            let title = title
                .split('-')
                .filter(|word| !FILLER_WORDS.contains(word))
                .take(MAX_LINK_TITLE_WORDS);
            std::iter::once(slugify(key))
                .chain(title.map(str::to_string))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("-")
        }
        ("github.com", [_, _, "issues", number, ..]) => format!("issue-{number}"),
        ("github.com", [_, _, "pull", number, ..]) => format!("pr-{number}"),
        (_, [.., last]) => last.to_string(),
        (host, []) => slugify(host.split('.').next().unwrap_or(host)),
    };
    Some(slugify(&short))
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

pub(crate) fn slugify(text: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> BranchNaming {
        BranchNaming {
            components: vec![
                "api".to_string(),
                "operator".to_string(),
                "console".to_string(),
                "ui".to_string(),
            ],
            default_type: "feat".to_string(),
        }
    }

    #[test]
    fn test_parse_fix_with_component() {
        let config = test_config();
        let words = config.words_of("fixing api login-bug");

        assert_eq!(words.branch(), "fix/api/login-bug");
        assert_eq!(words.directory(), "fix-api-login-bug");
    }

    #[test]
    fn test_parse_feat_with_component() {
        let config = test_config();
        let words = config.words_of("adding console dark-mode");

        assert_eq!(words.branch(), "feat/console/dark-mode");
        assert_eq!(words.directory(), "feat-console-dark-mode");
    }

    #[test]
    fn test_parse_default_type_no_component() {
        let config = test_config();
        let words = config.words_of("foo-bar");

        assert_eq!(words.branch(), "feat/foo-bar");
        assert_eq!(words.directory(), "feat-foo-bar");
    }

    #[test]
    fn test_parse_with_multiple_words() {
        let config = test_config();
        let words = config.words_of("fix api user authentication broken");

        assert_eq!(words.branch(), "fix/api/user-authentication-broken");
    }

    #[test]
    fn test_linear_link_becomes_key_and_short_title() {
        let config = test_config();
        let words = config.words_of(
            "https://linear.app/orgname/issue/XXX-1234/support-for-something-very-long-and-detailed",
        );

        assert_eq!(words.branch(), "feat/xxx-1234-support-something-very");
        assert_eq!(words.directory(), "feat-xxx-1234-support-something-very");
    }

    #[test]
    fn test_linear_link_without_title() {
        let config = test_config();
        let words = config.words_of("fix https://linear.app/orgname/issue/XXX-1234");

        assert_eq!(words.branch(), "fix/xxx-1234");
    }

    #[test]
    fn test_github_issue_link() {
        let config = test_config();
        let words = config.words_of("fix api https://github.com/org/repo/issues/69");

        assert_eq!(words.branch(), "fix/api/issue-69");
    }

    #[test]
    fn test_github_pull_request_link() {
        let config = test_config();
        let words = config.words_of("review https://github.com/org/repo/pull/42/files?w=1");

        assert_eq!(words.branch(), "feat/review-pr-42");
    }

    #[test]
    fn test_other_link_becomes_its_last_segment() {
        let config = test_config();
        let words = config.words_of("https://example.com/docs/dark-mode/");

        assert_eq!(words.branch(), "feat/dark-mode");
    }

    #[test]
    fn test_long_prompt_is_cut_short() {
        let config = test_config();
        let words =
            config.words_of("fix the flaky test in the picker that fails on every other run");

        assert_eq!(words.branch(), "fix/flaky-test-in-picker-fails");
    }

    #[test]
    fn the_words_of_a_title_come_without_its_type() {
        for (title, words) in [
            (
                "feat(fetch): Retry the failed uploads",
                "retry failed uploads",
            ),
            ("fix!: don't lose offsets", "dont lose offsets"),
            (
                "Partition metrics are off by one",
                "partition metrics off one",
            ),
            ("offsets: they overflow", "offsets they overflow"),
            ("one two three four five six", "one two three four five"),
            ("feat:", ""),
        ] {
            assert_eq!(words_of_title(title), words, "{title}");
        }
    }

    #[test]
    fn test_slugify() {
        assert_eq!(slugify("Hello World"), "hello-world");
        assert_eq!(slugify("Some--weird___text"), "some-weird-text");
        assert_eq!(slugify("  spaces  everywhere  "), "spaces-everywhere");
    }

    #[test]
    fn a_prompt_of_filler_words_says_nothing_of_a_name() {
        for prompt in ["", "  ", "fix", "fix the", "..."] {
            assert!(test_config().words_of(prompt).is_none(), "{prompt}");
        }
        assert!(!test_config().words_of("api").is_none());
    }
}
