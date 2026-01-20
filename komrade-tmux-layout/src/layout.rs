/// Represents a complete tmux layout configuration.
#[derive(Debug, Clone, Default)]
pub struct Layout {
    pub panes: Vec<Pane>,
}

/// Represents a single pane or a container with nested panes.
#[derive(Debug, Clone)]
pub struct Pane {
    /// Command to run in this pane (None = shell)
    pub command: Option<String>,
    /// Arguments for the command
    pub args: Vec<String>,
    /// Size of the pane (percentage or fixed)
    pub size: Option<Size>,
    /// How children are arranged when this pane has nested panes
    pub split_direction: SplitDirection,
    /// Nested child panes
    pub children: Vec<Pane>,
    /// Whether this pane should be focused after layout creation
    pub focus: bool,
}

impl Default for Pane {
    fn default() -> Self {
        Self {
            command: None,
            args: Vec::new(),
            size: None,
            split_direction: SplitDirection::Horizontal,
            children: Vec::new(),
            focus: false,
        }
    }
}

impl Pane {
    /// Returns true if this pane has children (is a container).
    pub fn is_container(&self) -> bool {
        !self.children.is_empty()
    }

    /// Returns true if this is a leaf pane (no children).
    pub fn is_leaf(&self) -> bool {
        self.children.is_empty()
    }

    /// Returns the full command string (command + args joined).
    pub fn full_command(&self) -> Option<String> {
        self.command.as_ref().map(|cmd| {
            if self.args.is_empty() {
                cmd.clone()
            } else {
                format!("{} {}", cmd, self.args.join(" "))
            }
        })
    }
}

/// Pane size specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    /// Percentage of parent (e.g., 60%)
    Percent(u8),
    /// Fixed number of lines/columns
    Fixed(u16),
}

impl Size {
    /// Get the percentage value for tmux split commands.
    /// For fixed sizes, this returns None as they need different handling.
    pub fn as_percent(&self) -> Option<u8> {
        match self {
            Size::Percent(p) => Some(*p),
            Size::Fixed(_) => None,
        }
    }
}

/// Direction in which child panes are arranged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SplitDirection {
    /// Children arranged left-to-right (horizontal splits)
    #[default]
    Horizontal,
    /// Children arranged top-to-bottom (vertical splits)
    Vertical,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pane_defaults() {
        let pane = Pane::default();
        assert!(pane.command.is_none());
        assert!(pane.size.is_none());
        assert_eq!(pane.split_direction, SplitDirection::Horizontal);
        assert!(pane.children.is_empty());
    }

    #[test]
    fn test_pane_is_container() {
        let mut pane = Pane::default();
        assert!(!pane.is_container());
        assert!(pane.is_leaf());

        pane.children.push(Pane::default());
        assert!(pane.is_container());
        assert!(!pane.is_leaf());
    }

    #[test]
    fn test_size_as_percent() {
        assert_eq!(Size::Percent(60).as_percent(), Some(60));
        assert_eq!(Size::Fixed(10).as_percent(), None);
    }
}
