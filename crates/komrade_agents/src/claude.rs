//! Claude Code: <https://code.claude.com/docs/en/hooks>.

use std::ffi::OsString;
use std::path::Path;

use serde::Deserialize;

use crate::{AgentEvent, AgentState, BlockedOn, PluginFile, Speaker};

/// Its hooks run in the background, so Claude Code waits for none, but for `Interrupt`, which it always waits for.
///
/// `PreToolUse` names one tool on purpose: a hook that may match `ExitPlanMode` changes what `/plan` does.
pub const PLUGIN: &[PluginFile] = &[
    PluginFile {
        path: ".claude-plugin/plugin.json",
        text: include_str!("../claude/.claude-plugin/plugin.json"),
    },
    PluginFile {
        path: "hooks/hooks.json",
        text: include_str!("../claude/hooks/hooks.json"),
    },
];

pub fn arguments(plugin: &Path) -> Vec<OsString> {
    let mut argument = OsString::from("--plugin-dir=");
    argument.push(plugin);
    vec![argument]
}

/// The tool with which it asks me a question.
const ASKS_ME: &str = "AskUserQuestion";

/// What is read of the input of a hook. The rest, my prompt among it, is never held.
#[derive(Deserialize)]
struct Told {
    hook_event_name: String,
    /// The subagent that the hook runs in.
    agent_id: Option<String>,
    tool_name: Option<String>,
    notification_type: Option<String>,
    /// How a session started.
    source: Option<String>,
    /// What runs on when a turn ends.
    background_tasks: Option<Vec<Task>>,
}

#[derive(Deserialize)]
struct Task {
    r#type: Option<String>,
}

impl Told {
    /// Whether no subagent waits for me after this event of the agent itself.
    fn ends_the_subagents(&self) -> bool {
        match self.hook_event_name.as_str() {
            "SessionStart" | "UserPromptSubmit" | "Interrupt" => true,
            "Stop" => self.background_tasks.as_ref().is_some_and(|tasks| {
                let mut kinds = tasks.iter().map(|task| task.r#type.as_deref());
                kinds.all(|kind| matches!(kind, Some("shell" | "monitor" | "MCP task")))
            }),
            _ => false,
        }
    }
}

pub fn read_hook(input: &str) -> Option<AgentEvent> {
    let told: Told = serde_json::from_str(input).ok()?;
    let blocked = |on| AgentState::Blocked { on: Some(on) };
    let state = match told.hook_event_name.as_str() {
        // Its context is compacted in the middle of a turn, which goes on.
        "SessionStart" if told.source.as_deref() == Some("compact") => return None,
        "SessionStart" => AgentState::Idle,
        "UserPromptSubmit" => AgentState::Working,
        "PreToolUse" | "PermissionRequest" if told.tool_name.as_deref() == Some(ASKS_ME) => {
            blocked(BlockedOn::Question)
        }
        "PermissionRequest" => blocked(BlockedOn::Permission),
        "Notification" => match told.notification_type.as_deref()? {
            "permission_prompt" => blocked(BlockedOn::Permission),
            "elicitation_dialog" | "elicitation_url_dialog" => blocked(BlockedOn::Question),
            _ => return None,
        },
        "PostToolUse" | "PostToolUseFailure" => AgentState::Working,
        // Whatever kept the subagent from going on does so no more.
        "SubagentStop" => AgentState::Working,
        "Stop" => AgentState::Done,
        "StopFailure" => AgentState::Error,
        "Interrupt" => AgentState::Idle,
        _ => return None,
    };
    let is_of_a_subagent = told.hook_event_name == "SubagentStop";
    let ends_the_subagents = told.ends_the_subagents();
    let who = match told.agent_id.filter(|id| !id.is_empty()) {
        Some(id) => Speaker::Helper { id },
        None if is_of_a_subagent => return None,
        None if ends_the_subagents => Speaker::AgentAlone,
        None => Speaker::Agent,
    };
    Some(AgentEvent::Became { state, who })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn told(event: &str, more: &str) -> Option<AgentEvent> {
        read_hook(&format!(r#"{{ "hook_event_name": "{event}"{more} }}"#))
    }

    fn state(event: &str, more: &str) -> Option<AgentState> {
        match told(event, more)? {
            AgentEvent::Became { state, .. } => Some(state),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn each_event_says_what_the_agent_does_after_it() {
        let blocked = |on| Some(AgentState::Blocked { on: Some(on) });
        let permission = blocked(BlockedOn::Permission);
        let question = blocked(BlockedOn::Question);
        for (event, more, after) in [
            (
                "SessionStart",
                r#", "source": "startup""#,
                Some(AgentState::Idle),
            ),
            ("SessionStart", r#", "source": "compact""#, None),
            ("UserPromptSubmit", "", Some(AgentState::Working)),
            (
                "PreToolUse",
                r#", "tool_name": "AskUserQuestion""#,
                question,
            ),
            ("PreToolUse", r#", "tool_name": "Bash""#, None),
            (
                "PermissionRequest",
                r#", "tool_name": "AskUserQuestion""#,
                question,
            ),
            ("PermissionRequest", r#", "tool_name": "Bash""#, permission),
            (
                "Notification",
                r#", "notification_type": "permission_prompt""#,
                permission,
            ),
            (
                "Notification",
                r#", "notification_type": "elicitation_dialog""#,
                question,
            ),
            (
                "Notification",
                r#", "notification_type": "idle_prompt""#,
                None,
            ),
            (
                "PostToolUse",
                r#", "tool_name": "Bash""#,
                Some(AgentState::Working),
            ),
            ("PostToolUseFailure", "", Some(AgentState::Working)),
            ("Stop", "", Some(AgentState::Done)),
            ("StopFailure", "", Some(AgentState::Error)),
            ("Interrupt", "", Some(AgentState::Idle)),
            ("SessionEnd", "", None),
            ("SomethingNew", "", None),
        ] {
            assert_eq!(state(event, more), after, "{event}{more}");
        }
        assert_eq!(read_hook("no JSON"), None);
    }

    #[test]
    fn nothing_that_was_said_is_in_an_event() {
        let secret = r#", "prompt": "SECRET", "tool_name": "Bash", "tool_input": { "command": "SECRET" },
            "last_assistant_message": "SECRET", "message": "SECRET", "cwd": "/SECRET", "transcript_path": "/SECRET",
            "notification_type": "permission_prompt", "agent_id": "a7", "agent_type": "SECRET""#;
        let hooks: serde_json::Value = serde_json::from_str(PLUGIN[1].text).unwrap();
        for event in hooks["hooks"].as_object().unwrap().keys() {
            let read = format!("{:?}", told(event, secret));
            assert!(!read.contains("SECRET"), "{event}: {read}");
        }
    }

    #[test]
    fn a_subagent_is_named_by_its_id_and_ends_as_itself_alone() {
        let who = Speaker::Helper {
            id: "a7".to_owned(),
        };
        assert_eq!(
            told("SubagentStop", r#", "agent_id": "a7""#),
            Some(AgentEvent::Became {
                state: AgentState::Working,
                who,
            })
        );
        assert_eq!(told("SubagentStop", ""), None);
    }

    #[test]
    fn a_prompt_and_an_end_with_no_subagent_say_that_none_waits_for_me() {
        let who = |event, more| match told(event, more) {
            Some(AgentEvent::Became { who, .. }) => who,
            other => panic!("{other:?}"),
        };
        for (event, more, speaker) in [
            ("UserPromptSubmit", "", Speaker::AgentAlone),
            ("Interrupt", "", Speaker::AgentAlone),
            ("PostToolUse", "", Speaker::Agent),
            ("Stop", r#", "background_tasks": []"#, Speaker::AgentAlone),
            (
                "Stop",
                r#", "background_tasks": [{ "id": "1", "type": "shell" }]"#,
                Speaker::AgentAlone,
            ),
            (
                "Stop",
                r#", "background_tasks": [{ "id": "1", "type": "subagent" }]"#,
                Speaker::Agent,
            ),
            ("Stop", "", Speaker::Agent),
        ] {
            assert_eq!(who(event, more), speaker, "{event}{more}");
        }
    }

    #[test]
    fn claude_code_waits_for_no_hook_but_the_one_that_it_always_waits_for() {
        let hooks: serde_json::Value = serde_json::from_str(PLUGIN[1].text).unwrap();
        let mut waited_for = BTreeSet::new();
        for (event, groups) in hooks["hooks"].as_object().unwrap() {
            for hook in groups.as_array().unwrap().iter().flat_map(|group| {
                let hooks = group["hooks"].as_array().unwrap();
                hooks.iter()
            }) {
                let command = hook["command"].as_str().unwrap();
                assert_eq!(
                    command,
                    r#""$KOMRADE_BIN" hook claude >/dev/null 2>&1 || true"#
                );
                if hook["async"] != true {
                    waited_for.insert(event.as_str());
                }
            }
        }
        assert_eq!(waited_for, ["Interrupt"].into());
        assert_eq!(hooks["hooks"]["PreToolUse"][0]["matcher"], ASKS_ME);
    }

    #[test]
    fn the_plugin_is_named_in_one_argument() {
        assert_eq!(
            arguments(Path::new("/data/agent plugins/claude")),
            ["--plugin-dir=/data/agent plugins/claude"]
        );
    }
}
