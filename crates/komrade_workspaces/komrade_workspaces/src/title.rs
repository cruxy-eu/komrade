//! What a workspace is called in a list.

use komrade_kernel::WorkspaceName;

/// What a workspace is about, in a few words.
///
/// One that [I type](Self::new) is a line that says something, of [`LONGEST`](Self::LONGEST) characters at most and
/// without a control character. The [name](Self::of_name) of a workspace and a title that [was kept](Self::kept) need not
/// keep to that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceTitle(String);

/// Why a text is no title.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkspaceTitleError {
    #[error("a title says something")]
    Empty,
    #[error("a title has {longest} characters at most, and this one has {length}")]
    TooLong { length: usize, longest: usize },
    /// A terminal that lists it would carry it out.
    #[error("a title has no control character: {title:?}")]
    ControlCharacter { title: String },
}

impl WorkspaceTitle {
    /// The most characters of a title.
    pub const LONGEST: usize = 60;

    /// `text` on one line.
    ///
    /// # Errors
    ///
    /// [`WorkspaceTitleError`] when that is no title. One that is too long is refused and not cut, because I typed it.
    pub fn new(text: &str) -> Result<Self, WorkspaceTitleError> {
        let title = on_one_line(text);
        let length = title.chars().count();
        if title.is_empty() {
            Err(WorkspaceTitleError::Empty)
        } else if title.contains(char::is_control) {
            Err(WorkspaceTitleError::ControlCharacter { title })
        } else if length > Self::LONGEST {
            Err(WorkspaceTitleError::TooLong {
                length,
                longest: Self::LONGEST,
            })
        } else {
            Ok(Self(title))
        }
    }

    /// The title that a store kept, whatever it is: a rule that came later makes no record unreadable.
    pub fn kept(title: String) -> Self {
        Self(title)
    }

    /// The whole name, which may be a little longer than a title that I type.
    pub fn of_name(name: &WorkspaceName) -> Self {
        Self(name.to_string())
    }

    /// The first line of `prompt` that says something, without its control characters, cut after a word when it is long.
    /// None when no line does.
    pub(crate) fn of_prompt(prompt: &str) -> Option<Self> {
        let line = prompt
            .lines()
            .map(|line| {
                on_one_line(&line.replace(|it: char| it.is_control() && !it.is_whitespace(), ""))
            })
            .find(|line| !line.is_empty())?;
        if line.chars().count() <= Self::LONGEST {
            return Some(Self(line));
        }
        // The `…` counts too.
        let (end, _) = line.char_indices().nth(Self::LONGEST - 1)?;
        let cut = &line[..end];
        let cut = match cut.rfind(' ') {
            Some(space) if !line[end..].starts_with(' ') => &cut[..space],
            _ => cut,
        };
        Some(Self(format!("{cut}…")))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn on_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of_prompt(prompt: &str) -> Option<String> {
        WorkspaceTitle::of_prompt(prompt).map(|title| title.as_str().to_owned())
    }

    #[test]
    fn a_title_is_one_line_that_says_something_and_is_not_too_long() {
        let title = |text: &str| WorkspaceTitle::new(text).map(|title| title.as_str().to_owned());
        let longest = "é".repeat(WorkspaceTitle::LONGEST);

        assert_eq!(
            title(" Roles  for\neveryone "),
            Ok("Roles for everyone".into())
        );
        assert_eq!(title(&longest), Ok(longest.clone()));
        assert_eq!(title(" \n "), Err(WorkspaceTitleError::Empty));
        assert_eq!(
            title(&format!("{longest}é")),
            Err(WorkspaceTitleError::TooLong {
                length: 61,
                longest: 60
            })
        );
        let red = "\u{1b}[31mRoles".to_owned();
        assert_eq!(
            title(&red),
            Err(WorkspaceTitleError::ControlCharacter { title: red })
        );
    }

    #[test]
    fn a_name_that_is_longer_than_a_title_is_one_in_full() {
        let longest = "a".repeat(WorkspaceName::LONGEST);
        let name = WorkspaceName::new(&longest).expect("a name");

        assert!(WorkspaceTitle::new(&longest).is_err());
        assert_eq!(WorkspaceTitle::of_name(&name).as_str(), longest);
    }

    #[test]
    fn a_title_is_the_first_line_of_a_prompt_cut_after_a_word() {
        assert_eq!(
            of_prompt("\n  fix   the inbox \nand more").as_deref(),
            Some("fix the inbox")
        );
        assert_eq!(of_prompt(" \n "), None);
        assert_eq!(
            of_prompt("\u{7}\n\u{1b}[31mfix\tthe \u{1b} inbox\u{7}").as_deref(),
            Some("[31mfix the inbox")
        );
        let long = of_prompt(&"word ".repeat(30)).expect("a title");
        assert_eq!(long, format!("{}…", ["word"; 12].join(" ")));
        let longest = "é".repeat(WorkspaceTitle::LONGEST);
        assert_eq!(of_prompt(&longest), Some(longest));
        assert_eq!(
            of_prompt(&"é".repeat(80)).expect("a title").chars().count(),
            WorkspaceTitle::LONGEST
        );
    }
}
