use serde::{Deserialize, Serialize};

use super::macros::newtype_string;

newtype_string!(Tag);

/// A collection of tags with lookup methods.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Tags(Vec<Tag>);

impl Tags {
    pub fn new(tags: Vec<Tag>) -> Self {
        Self(tags)
    }

    pub fn contains(&self, tag: &Tag) -> bool {
        self.0.contains(tag)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Tag> {
        self.0.iter()
    }
}

impl<'a> IntoIterator for &'a Tags {
    type Item = &'a Tag;
    type IntoIter = std::slice::Iter<'a, Tag>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl IntoIterator for Tags {
    type Item = Tag;
    type IntoIter = std::vec::IntoIter<Tag>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl From<Vec<Tag>> for Tags {
    fn from(tags: Vec<Tag>) -> Self {
        Self(tags)
    }
}

impl From<&str> for Tags {
    /// Parses comma-separated tags, trimming whitespace.
    fn from(s: &str) -> Self {
        if s.is_empty() {
            return Self::default();
        }
        Self(s.split(',').map(|t| Tag::from(t.trim())).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains() {
        let tags = Tags::from("design, review");
        assert!(tags.contains(&Tag::from("design")));
        assert!(!tags.contains(&Tag::from("ops")));
    }

    #[test]
    fn from_comma_separated() {
        let tags = Tags::from("design, review, ops");
        assert_eq!(tags.len(), 3);
        assert!(tags.contains(&Tag::from("design")));
        assert!(tags.contains(&Tag::from("review")));
        assert!(tags.contains(&Tag::from("ops")));
    }

    #[test]
    fn from_empty_string() {
        let tags = Tags::from("");
        assert!(tags.is_empty());
    }

    #[test]
    fn iter() {
        let tags = Tags::from("a, b");
        let names: Vec<&str> = tags.iter().map(|t| t.as_str()).collect();
        assert_eq!(names, vec!["a", "b"]);
    }

    #[test]
    fn empty_default() {
        let tags = Tags::default();
        assert!(tags.is_empty());
        assert_eq!(tags.len(), 0);
    }
}
