/// Template variables for layout substitution.
#[derive(Debug, Clone, Default)]
pub struct TemplateVars {
    /// The original prompt/description (e.g., "fix the auth bug")
    pub prompt: String,
    /// The git branch name (e.g., "feat/fix-auth-bug")
    pub branch: String,
    /// The worktree directory name (e.g., "fix-auth-bug")
    pub dir: String,
}

impl TemplateVars {
    /// Create new template variables.
    pub fn new(
        prompt: impl Into<String>,
        branch: impl Into<String>,
        dir: impl Into<String>,
    ) -> Self {
        Self {
            prompt: prompt.into(),
            branch: branch.into(),
            dir: dir.into(),
        }
    }

    /// Substitute template variables in a string.
    /// Replaces `{{prompt}}`, `{{branch}}`, and `{{dir}}` with their values.
    pub fn substitute(&self, s: &str) -> String {
        s.replace("{{prompt}}", &self.prompt)
            .replace("{{branch}}", &self.branch)
            .replace("{{dir}}", &self.dir)
    }
}

/// Represents a complete tmux layout configuration.
#[derive(Debug, Clone, Default)]
pub struct Layout {
    pub panes: Vec<Pane>,
}

impl Layout {
    /// Substitute template variables in all pane commands and args.
    /// Returns a new Layout with substituted values.
    pub fn substitute_variables(&self, vars: &TemplateVars) -> Self {
        Self {
            panes: self
                .panes
                .iter()
                .map(|p| p.substitute_variables(vars))
                .collect(),
        }
    }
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
    /// Args containing spaces or special characters are quoted.
    pub fn full_command(&self) -> Option<String> {
        self.command.as_ref().map(|cmd| {
            if self.args.is_empty() {
                cmd.clone()
            } else {
                let quoted_args: Vec<String> = self
                    .args
                    .iter()
                    .map(|arg| {
                        // Quote args that contain spaces or shell special characters
                        if arg.contains(' ')
                            || arg.contains('"')
                            || arg.contains('\'')
                            || arg.contains('$')
                            || arg.contains('\\')
                        {
                            // Use single quotes and escape any single quotes in the arg
                            format!("'{}'", arg.replace("'", "'\\''"))
                        } else {
                            arg.clone()
                        }
                    })
                    .collect();
                format!("{} {}", cmd, quoted_args.join(" "))
            }
        })
    }

    /// Substitute template variables in command, args, and children.
    /// Returns a new Pane with substituted values.
    pub fn substitute_variables(&self, vars: &TemplateVars) -> Self {
        Self {
            command: self.command.as_ref().map(|c| vars.substitute(c)),
            args: self.args.iter().map(|a| vars.substitute(a)).collect(),
            size: self.size,
            split_direction: self.split_direction,
            children: self
                .children
                .iter()
                .map(|p| p.substitute_variables(vars))
                .collect(),
            focus: self.focus,
        }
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

    #[test]
    fn test_template_vars_substitute() {
        let vars = TemplateVars::new("fix the auth bug", "feat/fix-auth", "fix-auth");

        assert_eq!(vars.substitute("{{prompt}}"), "fix the auth bug");
        assert_eq!(vars.substitute("{{branch}}"), "feat/fix-auth");
        assert_eq!(vars.substitute("{{dir}}"), "fix-auth");
        assert_eq!(
            vars.substitute("claude -p \"{{prompt}}\""),
            "claude -p \"fix the auth bug\""
        );
        assert_eq!(vars.substitute("no vars here"), "no vars here");
    }

    #[test]
    fn test_pane_substitute_variables() {
        let vars = TemplateVars::new("fix bug", "feat/fix", "fix");
        let pane = Pane {
            command: Some("claude".to_string()),
            args: vec!["-p".to_string(), "{{prompt}}".to_string()],
            ..Default::default()
        };

        let substituted = pane.substitute_variables(&vars);
        assert_eq!(substituted.command, Some("claude".to_string()));
        assert_eq!(substituted.args, vec!["-p", "fix bug"]);
    }

    #[test]
    fn test_layout_substitute_variables_recursive() {
        let vars = TemplateVars::new("task", "main", "dir");
        let layout = Layout {
            panes: vec![Pane {
                command: Some("echo".to_string()),
                args: vec!["{{branch}}".to_string()],
                children: vec![Pane {
                    command: Some("{{dir}}".to_string()),
                    args: vec!["{{prompt}}".to_string()],
                    ..Default::default()
                }],
                ..Default::default()
            }],
        };

        let substituted = layout.substitute_variables(&vars);
        assert_eq!(substituted.panes[0].args, vec!["main"]);
        assert_eq!(
            substituted.panes[0].children[0].command,
            Some("dir".to_string())
        );
        assert_eq!(substituted.panes[0].children[0].args, vec!["task"]);
    }

    #[test]
    fn test_full_command_quotes_args_with_spaces() {
        let pane = Pane {
            command: Some("claude".to_string()),
            args: vec!["-p".to_string(), "fix the auth bug".to_string()],
            ..Default::default()
        };
        assert_eq!(
            pane.full_command(),
            Some("claude -p 'fix the auth bug'".to_string())
        );
    }

    #[test]
    fn test_full_command_escapes_single_quotes() {
        let pane = Pane {
            command: Some("echo".to_string()),
            args: vec!["it's working".to_string()],
            ..Default::default()
        };
        assert_eq!(
            pane.full_command(),
            Some("echo 'it'\\''s working'".to_string())
        );
    }
}
