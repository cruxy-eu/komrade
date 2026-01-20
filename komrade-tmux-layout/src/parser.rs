use crate::layout::{Layout, Pane, Size, SplitDirection};
use kdl::{KdlDocument, KdlNode, KdlValue};
use thiserror::Error;

/// Errors that can occur during layout parsing.
#[derive(Error, Debug)]
pub enum LayoutError {
    #[error("Failed to parse KDL: {0}")]
    KdlError(#[from] kdl::KdlError),
    #[error("Missing 'layout' node in KDL document")]
    MissingLayout,
    #[error("Invalid size value: {0}")]
    InvalidSize(String),
}

/// Parse a KDL layout string into a Layout structure.
pub fn parse(input: &str) -> Result<Layout, LayoutError> {
    let doc: KdlDocument = input.parse()?;
    let layout_node = doc.get("layout").ok_or(LayoutError::MissingLayout)?;

    let panes = layout_node
        .children()
        .map(|children| {
            children
                .nodes()
                .iter()
                .filter(|n| n.name().value() == "pane")
                .map(|n| parse_pane(n))
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?
        .unwrap_or_default();

    Ok(Layout { panes })
}

fn parse_pane(node: &KdlNode) -> Result<Pane, LayoutError> {
    let command = node
        .get("command")
        .and_then(|e| e.as_string())
        .map(String::from);

    let size = node.get("size").and_then(|e| parse_size(e)).transpose()?;

    let split_direction = node
        .get("split_direction")
        .and_then(|e| e.as_string())
        .map(|s| match s {
            "vertical" => SplitDirection::Vertical,
            _ => SplitDirection::Horizontal,
        })
        .unwrap_or(SplitDirection::Horizontal);

    let children_doc = node.children();

    // Check for focus: first as property (focus=true), then as child node (focus true)
    let focus = node
        .get("focus")
        .and_then(|e| e.as_bool())
        .or_else(|| {
            children_doc.and_then(|c| {
                c.get("focus")
                    .and_then(|n| n.get(0))
                    .and_then(|v| v.as_bool())
            })
        })
        .unwrap_or(false);

    // Parse args from child node: args "arg1" "arg2" ...
    let args = children_doc
        .and_then(|c| c.get("args"))
        .map(|n| {
            n.entries()
                .iter()
                .filter_map(|e| e.value().as_string().map(String::from))
                .collect()
        })
        .unwrap_or_default();

    let children = children_doc
        .map(|c| {
            c.nodes()
                .iter()
                .filter(|n| n.name().value() == "pane")
                .map(|n| parse_pane(n))
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?
        .unwrap_or_default();

    Ok(Pane {
        command,
        args,
        size,
        split_direction,
        children,
        focus,
    })
}

fn parse_size(value: &KdlValue) -> Option<Result<Size, LayoutError>> {
    match value {
        KdlValue::String(s) => {
            let s = s.trim();
            if let Some(percent_str) = s.strip_suffix('%') {
                match percent_str.parse::<u8>() {
                    Ok(p) if p <= 100 => Some(Ok(Size::Percent(p))),
                    _ => Some(Err(LayoutError::InvalidSize(s.to_string()))),
                }
            } else {
                match s.parse::<u16>() {
                    Ok(f) => Some(Ok(Size::Fixed(f))),
                    Err(_) => Some(Err(LayoutError::InvalidSize(s.to_string()))),
                }
            }
        }
        KdlValue::Integer(i) => {
            if *i >= 0 && *i <= u16::MAX as i128 {
                Some(Ok(Size::Fixed(*i as u16)))
            } else {
                Some(Err(LayoutError::InvalidSize(i.to_string())))
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_simple_layout() {
        let input = r#"
layout {
    pane command="nvim ."
    pane command="cargo watch"
}
"#;
        let layout = parse(input).unwrap();
        assert_eq!(layout.panes.len(), 2);
        assert_eq!(layout.panes[0].command, Some("nvim .".to_string()));
        assert_eq!(layout.panes[1].command, Some("cargo watch".to_string()));
    }

    #[test]
    fn test_parse_layout_with_size() {
        let input = r#"
layout {
    pane command="nvim ." size="60%"
    pane command="cargo watch"
}
"#;
        let layout = parse(input).unwrap();
        assert_eq!(layout.panes[0].size, Some(Size::Percent(60)));
        assert_eq!(layout.panes[1].size, None);
    }

    #[test]
    fn test_parse_nested_layout() {
        let input = r#"
layout {
    pane command="nvim ." size="60%"
    pane split_direction="vertical" {
        pane command="npm run dev"
        pane
    }
}
"#;
        let layout = parse(input).unwrap();
        assert_eq!(layout.panes.len(), 2);
        assert_eq!(layout.panes[0].command, Some("nvim .".to_string()));
        assert!(layout.panes[1].is_container());
        assert_eq!(layout.panes[1].split_direction, SplitDirection::Vertical);
        assert_eq!(layout.panes[1].children.len(), 2);
        assert_eq!(
            layout.panes[1].children[0].command,
            Some("npm run dev".to_string())
        );
        assert_eq!(layout.panes[1].children[1].command, None);
    }

    #[test]
    fn test_parse_empty_pane() {
        let input = r#"
layout {
    pane
}
"#;
        let layout = parse(input).unwrap();
        assert_eq!(layout.panes.len(), 1);
        assert_eq!(layout.panes[0].command, None);
    }

    #[test]
    fn test_parse_fixed_size() {
        let input = r#"
layout {
    pane size="10"
}
"#;
        let layout = parse(input).unwrap();
        assert_eq!(layout.panes[0].size, Some(Size::Fixed(10)));
    }

    #[test]
    fn test_parse_missing_layout() {
        let input = r#"
pane command="nvim"
"#;
        let result = parse(input);
        assert!(matches!(result, Err(LayoutError::MissingLayout)));
    }

    #[test]
    fn test_parse_invalid_kdl() {
        let input = "this is not valid kdl {{{";
        let result = parse(input);
        assert!(matches!(result, Err(LayoutError::KdlError(_))));
    }

    #[test]
    fn test_parse_focus_child_node() {
        let input = r#"
layout {
    pane command="nvim ."
    pane command="cargo watch" {
        focus true
    }
}
"#;
        let layout = parse(input).unwrap();
        assert!(!layout.panes[0].focus);
        assert!(layout.panes[1].focus);
    }

    #[test]
    fn test_parse_focus_property() {
        let input = r#"
layout {
    pane command="nvim ."
    pane command="cargo watch" focus=true
}
"#;
        let layout = parse(input).unwrap();
        assert!(!layout.panes[0].focus);
        assert!(layout.panes[1].focus);
    }

    #[test]
    fn test_parse_args() {
        let input = r#"
layout {
    pane command="cargo" {
        args "watch" "-x" "test"
    }
}
"#;
        let layout = parse(input).unwrap();
        assert_eq!(layout.panes[0].command, Some("cargo".to_string()));
        assert_eq!(layout.panes[0].args, vec!["watch", "-x", "test"]);
        assert_eq!(
            layout.panes[0].full_command(),
            Some("cargo watch -x test".to_string())
        );
    }
}
