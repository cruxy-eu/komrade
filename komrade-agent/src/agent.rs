use serde::{Deserialize, Serialize};

macro_rules! newtype_string {
    ($name:ident) => {
        #[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{}", self.0)
            }
        }

        impl From<String> for $name {
            fn from(s: String) -> Self {
                Self(s)
            }
        }

        impl From<&str> for $name {
            fn from(s: &str) -> Self {
                Self(s.to_string())
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }
    };
}

newtype_string!(AgentId);
newtype_string!(AgentName);
newtype_string!(AgentRole);
newtype_string!(AgentTool);
newtype_string!(AgentTag);
newtype_string!(AgentPrompt);

/// Named emoji for agent identity.
/// Values are emoji names, not characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Emoji {
    Hammer,
    Wrench,
    Gear,
    Magnifier,
    Shield,
    Rocket,
    Brain,
    Lightbulb,
    Star,
    Sparkles,
    Fire,
    Bolt,
    Eye,
    Pencil,
    Book,
    Clipboard,
    Bug,
    Broom,
    Seedling,
    Robot,
}

impl Emoji {
    pub fn as_char(&self) -> &str {
        match self {
            Self::Hammer => "\u{1f528}",
            Self::Wrench => "\u{1f527}",
            Self::Gear => "\u{2699}\u{fe0f}",
            Self::Magnifier => "\u{1f50d}",
            Self::Shield => "\u{1f6e1}\u{fe0f}",
            Self::Rocket => "\u{1f680}",
            Self::Brain => "\u{1f9e0}",
            Self::Lightbulb => "\u{1f4a1}",
            Self::Star => "\u{2b50}",
            Self::Sparkles => "\u{2728}",
            Self::Fire => "\u{1f525}",
            Self::Bolt => "\u{26a1}",
            Self::Eye => "\u{1f441}\u{fe0f}",
            Self::Pencil => "\u{270f}\u{fe0f}",
            Self::Book => "\u{1f4d6}",
            Self::Clipboard => "\u{1f4cb}",
            Self::Bug => "\u{1f41b}",
            Self::Broom => "\u{1f9f9}",
            Self::Seedling => "\u{1f331}",
            Self::Robot => "\u{1f916}",
        }
    }
}

impl std::fmt::Display for Emoji {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_char())
    }
}

/// AI model identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentModel {
    Opus,
    Sonnet,
    Haiku,
}

impl std::fmt::Display for AgentModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Opus => write!(f, "opus"),
            Self::Sonnet => write!(f, "sonnet"),
            Self::Haiku => write!(f, "haiku"),
        }
    }
}

/// A collection of tags with lookup methods.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Tags(Vec<AgentTag>);

impl Tags {
    pub fn new(tags: Vec<AgentTag>) -> Self {
        Self(tags)
    }

    pub fn contains(&self, tag: &AgentTag) -> bool {
        self.0.contains(tag)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, AgentTag> {
        self.0.iter()
    }
}

impl<'a> IntoIterator for &'a Tags {
    type Item = &'a AgentTag;
    type IntoIter = std::slice::Iter<'a, AgentTag>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl IntoIterator for Tags {
    type Item = AgentTag;
    type IntoIter = std::vec::IntoIter<AgentTag>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl From<Vec<AgentTag>> for Tags {
    fn from(tags: Vec<AgentTag>) -> Self {
        Self(tags)
    }
}

/// The agent's persona identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentIdentity {
    pub name: AgentName,
    pub emoji: Emoji,
    pub role: AgentRole,
}

/// The parsed content of an agent file, without an id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSpec {
    pub identity: AgentIdentity,
    pub description: String,
    pub model: Option<AgentModel>,
    pub tools: Vec<AgentTool>,
    pub tags: Tags,
    pub prompt: AgentPrompt,
}

impl AgentSpec {
    /// Attach an id to produce a full `Agent`.
    pub fn into_agent(self, id: AgentId) -> Agent {
        Agent {
            id,
            identity: self.identity,
            description: self.description,
            model: self.model,
            tools: self.tools,
            tags: self.tags,
            prompt: self.prompt,
        }
    }
}

/// An agent definition with its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    pub id: AgentId,
    pub identity: AgentIdentity,
    pub description: String,
    pub model: Option<AgentModel>,
    pub tools: Vec<AgentTool>,
    pub tags: Tags,
    pub prompt: AgentPrompt,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_id_from_str() {
        let id = AgentId::from("architect");
        assert_eq!(id.as_str(), "architect");
    }

    #[test]
    fn agent_id_display() {
        let id = AgentId::from("architect");
        assert_eq!(id.to_string(), "architect");
    }

    #[test]
    fn agent_name_from_str() {
        let name = AgentName::from("Bob");
        assert_eq!(name.as_str(), "Bob");
    }

    #[test]
    fn emoji_display_shows_character() {
        assert_eq!(Emoji::Hammer.to_string(), "\u{1f528}");
        assert_eq!(Emoji::Sparkles.to_string(), "\u{2728}");
    }

    #[test]
    fn emoji_as_char() {
        assert_eq!(Emoji::Rocket.as_char(), "\u{1f680}");
    }

    #[test]
    fn agent_model_display() {
        assert_eq!(AgentModel::Opus.to_string(), "opus");
        assert_eq!(AgentModel::Sonnet.to_string(), "sonnet");
        assert_eq!(AgentModel::Haiku.to_string(), "haiku");
    }

    #[test]
    fn agent_id_equality() {
        let a = AgentId::from("architect");
        let b = AgentId::from("architect");
        let c = AgentId::from("reviewer");
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn agent_identity_fields() {
        let identity = AgentIdentity {
            name: AgentName::from("Bob"),
            emoji: Emoji::Hammer,
            role: AgentRole::from("Software Architect"),
        };
        assert_eq!(identity.name.as_str(), "Bob");
        assert_eq!(identity.emoji, Emoji::Hammer);
        assert_eq!(identity.role.as_str(), "Software Architect");
    }

    #[test]
    fn agent_construction() {
        let agent = Agent {
            id: AgentId::from("architect"),
            identity: AgentIdentity {
                name: AgentName::from("Bob"),
                emoji: Emoji::Hammer,
                role: AgentRole::from("Software Architect"),
            },
            description: "Designs system architecture".to_string(),
            model: Some(AgentModel::Opus),
            tools: vec![AgentTool::from("Read"), AgentTool::from("Grep")],
            tags: Tags::new(vec![AgentTag::from("design"), AgentTag::from("review")]),
            prompt: AgentPrompt::from("You are a senior software architect."),
        };
        assert_eq!(agent.id.as_str(), "architect");
        assert_eq!(agent.identity.name.as_str(), "Bob");
        assert_eq!(agent.description, "Designs system architecture");
        assert_eq!(agent.model, Some(AgentModel::Opus));
        assert_eq!(agent.tools.len(), 2);
        assert_eq!(agent.tags.len(), 2);
    }

    #[test]
    fn agent_optional_fields_default_to_none_and_empty() {
        let agent = Agent {
            id: AgentId::from("minimal"),
            identity: AgentIdentity {
                name: AgentName::from("Eve"),
                emoji: Emoji::Sparkles,
                role: AgentRole::from("Assistant"),
            },
            description: String::new(),
            model: None,
            tools: vec![],
            tags: Tags::default(),
            prompt: AgentPrompt::from("You help."),
        };
        assert!(agent.model.is_none());
        assert!(agent.tools.is_empty());
        assert!(agent.tags.is_empty());
    }

    #[test]
    fn tags_contains() {
        let tags = Tags::new(vec![AgentTag::from("design"), AgentTag::from("review")]);
        assert!(tags.contains(&AgentTag::from("design")));
        assert!(!tags.contains(&AgentTag::from("ops")));
    }

    #[test]
    fn tags_iter() {
        let tags = Tags::new(vec![AgentTag::from("a"), AgentTag::from("b")]);
        let names: Vec<&str> = tags.iter().map(|t| t.as_str()).collect();
        assert_eq!(names, vec!["a", "b"]);
    }
}
