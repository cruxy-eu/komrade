//! Claude Code: <https://code.claude.com/docs/en/hooks>.

use std::ffi::OsString;
use std::path::Path;

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::{
    AgentEvent, AgentState, BlockedOn, ConversationId, Dialog, DialogAnswer, DialogChoice,
    DialogDoes, DialogEnd, DialogHook, DialogPicks, DialogQuestion, DialogShows, DialogText,
    HookUse, MailMoment, MailMomentOfTurn, MailOfHook, ModelSize, Patience, PluginFile, Speaker,
    WantsToRun,
};

/// Its hooks run in the background, so Claude Code waits for none, but for `Interrupt`, which it always waits for, and
/// for those that say something to the agent, `SessionStart`, `UserPromptSubmit`, `PostToolBatch` and `Stop`: what a hook
/// in the background prints comes too late for the request that follows. It holds a hook in the background to no `timeout`, so those name none:
/// `komrade hook` ends itself.
///
/// It waits for `PreToolUse` too, before it opens the dialog: what the agent asks me is said there, and has to be known by
/// the time that the dialog waits for my answer.
///
/// `PreToolUse` names one tool on purpose: a hook that may match `ExitPlanMode` changes what `/plan` does.
///
/// The agent reads the description of each [skill](https://code.claude.com/docs/en/skills) from the start, and the rest once
/// that fits what it is about to do. That one skill has another one loaded is not documented, so each is whole by itself.
pub const PLUGIN: &[PluginFile] = &[
    PluginFile {
        path: ".claude-plugin/plugin.json",
        text: include_str!("../claude/.claude-plugin/plugin.json"),
    },
    PluginFile {
        path: "hooks/hooks.json",
        text: include_str!("../claude/hooks/hooks.json"),
    },
    PluginFile {
        path: "skills/mail/SKILL.md",
        text: include_str!("../claude/skills/mail/SKILL.md"),
    },
    PluginFile {
        path: "skills/ask-user/SKILL.md",
        text: include_str!("../claude/skills/ask-user/SKILL.md"),
    },
    PluginFile {
        path: "skills/workspace/SKILL.md",
        text: include_str!("../claude/skills/workspace/SKILL.md"),
    },
];

pub fn arguments(plugin: &Path) -> Vec<OsString> {
    let mut argument = OsString::from("--plugin-dir=");
    argument.push(plugin);
    vec![argument]
}

/// The [aliases](https://code.claude.com/docs/en/model-config) of Claude Code. `fable` is larger than `opus`, and may ask
/// for credits before it begins, or be refused to an organization.
pub const fn model(size: ModelSize) -> &'static str {
    match size {
        ModelSize::Largest => "opus",
        ModelSize::Fastest => "haiku",
    }
}

/// What follows two dashes is no option of Claude Code. A word that [may be a command](may_be_a_command) is refused
/// before it gets here.
pub fn brief(brief: &str) -> Vec<OsString> {
    vec!["--".into(), brief.into()]
}

pub fn resume(conversation: &ConversationId) -> Vec<OsString> {
    vec!["--resume".into(), conversation.as_str().into()]
}

/// `claude update` is a command, and `claude udpate` is refused as one that was mistyped. That two dashes change this
/// is not documented.
pub fn may_be_a_command(brief: &str) -> bool {
    let word = brief.trim();
    word.starts_with(|first: char| first.is_ascii_alphabetic())
        && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// The tool with which it asks me a question.
const ASKS_ME: &str = "AskUserQuestion";

/// What is read of the input of a hook. The rest, my prompt among it, is never held, but for what the agent asks me in
/// [a dialog](read_dialog).
#[derive(Deserialize)]
struct Told {
    hook_event_name: String,
    /// The prompt that the turn began with. It is there since my first one.
    prompt_id: Option<String>,
    /// The conversation. Claude Code calls it a session.
    session_id: Option<String>,
    /// The subagent that the hook runs in.
    agent_id: Option<String>,
    tool_name: Option<String>,
    notification_type: Option<String>,
    /// How a session started.
    source: Option<String>,
    /// Whether the agent went on after the end of its turn already, because a hook said something there. That of
    /// another plugin counts too.
    stop_hook_active: Option<bool>,
    /// What runs on when a turn ends.
    background_tasks: Option<Vec<Task>>,
    /// Why a turn failed.
    error: Option<String>,
}

#[derive(Deserialize)]
struct Task {
    r#type: Option<String>,
}

impl Told {
    /// Whether no subagent waits for me after this event of the agent itself. A prompt does not say it: Claude Code
    /// submits one itself when a subagent in the background reports back, while another one may wait.
    fn ends_the_subagents(&self) -> bool {
        match self.hook_event_name.as_str() {
            // Of the starts, only that of a cleared conversation gets here.
            "SessionStart" | "Interrupt" => true,
            "Stop" => self.background_tasks.as_ref().is_some_and(|tasks| {
                let mut kinds = tasks.iter().map(|task| task.r#type.as_deref());
                kinds.all(|kind| matches!(kind, Some("shell" | "monitor" | "MCP task")))
            }),
            _ => false,
        }
    }

    fn is_of_a_subagent(&self) -> bool {
        self.agent_id.as_ref().is_some_and(|id| !id.is_empty())
    }

    /// Whether it is about a subagent or a teammate also when it does not say which: a teammate is named by Claude Code
    /// 2.1.290 and later, and may not be then either.
    fn ends_a_turn_of_a_subagent(&self) -> bool {
        matches!(
            self.hook_event_name.as_str(),
            "SubagentStop" | "TeammateIdle"
        )
    }

    /// Whether a subagent works on, whose end begins the next turn. A teammate is there also while it does nothing, and
    /// a shell may serve for ever, so these do not count.
    fn waits_for_a_subagent(&self) -> bool {
        let mut tasks = self.background_tasks.iter().flatten();
        tasks.any(|task| matches!(task.r#type.as_deref(), Some("subagent" | "workflow")))
    }
}

/// One that begins has nothing in it before my first prompt, and that such a conversation can be resumed is not
/// documented. So the start of a session names one only when it was resumed.
pub fn read_conversation(input: &str) -> Option<ConversationId> {
    let told: Told = serde_json::from_str(input).ok()?;
    let is_of_a_subagent = told.is_of_a_subagent() || told.ends_a_turn_of_a_subagent();
    let begins = told.hook_event_name == "SessionStart" && told.source.as_deref() != Some("resume");
    if is_of_a_subagent || begins {
        return None;
    }
    ConversationId::new(&told.session_id?).ok()
}

/// Claude Code [cuts](https://code.claude.com/docs/en/hooks#json-output) what a hook says to the agent above 10,000
/// characters, to a preview of 2,000. It counts in UTF-16, which 2.1.358 was seen to do and no page says, so some of them stay free.
const MOST_HANDED_OVER: usize = 9_000;

/// What komrade says above and below the messages takes no more than this.
pub(crate) const AROUND_THE_MAIL: usize = 1_900;

/// How much of a text of a hook is for messages.
pub const MAIL_CHARACTERS: usize = MOST_HANDED_OVER - AROUND_THE_MAIL;

/// Whether the agent sees the whole of `text` when a hook says it. UTF-16 is more than any other
/// count of characters, and less than one of bytes.
pub fn is_seen_whole(text: &str) -> bool {
    text.encode_utf16().count() <= MOST_HANDED_OVER
}

/// The hooks that hand over mail, as `hooks.json` has them. Claude Code waits for them.
const MAIL_HOOKS: [(&str, MailMoment); 3] = [
    ("UserPromptSubmit", MailMoment::Prompt),
    ("PostToolBatch", MailMoment::ToolBoundary),
    ("Stop", MailMoment::TurnEnd),
];

const BEGINS: &str = "SessionStart";

pub fn read_hook_use(input: &str) -> HookUse {
    let Ok(told) = serde_json::from_str::<Told>(input) else {
        return HookUse::Nothing(Patience::Long);
    };
    // A cleared conversation and a compacted one begin too: what was said at the start is gone there. A resumed one is
    // told again, because its session may have another address since.
    if told.hook_event_name == BEGINS && !told.is_of_a_subagent() {
        return HookUse::Beginning;
    }
    let mut hooks = MAIL_HOOKS.into_iter();
    match hooks.find(|(event, _)| *event == told.hook_event_name) {
        // It hands over nothing in a subagent, and is waited for there all the same.
        Some((_, moment)) => {
            mail_moment(told, moment).map_or(HookUse::Nothing(Patience::Short), HookUse::Mail)
        }
        None => HookUse::Nothing(Patience::Long),
    }
}

pub fn read_end_of_turn(input: &str) -> Option<ConversationId> {
    let told: Told = serde_json::from_str(input).ok()?;
    if told.hook_event_name != "Stop" || told.is_of_a_subagent() {
        return None;
    }
    ConversationId::new(&told.session_id?).ok()
}

pub fn beginning_answer(text: &str) -> String {
    said_at(BEGINS, text)
}

/// The hooks of a plugin run in a subagent too, whose tool calls say so with its ID. That a batch of tools says it too
/// was seen with 2.1.358. Without it a subagent would take the mail of its agent.
fn mail_moment(told: Told, moment: MailMoment) -> Option<MailMomentOfTurn> {
    if told.is_of_a_subagent() {
        return None;
    }
    // What a hook says at the end of a turn makes the agent go on, so mail that keeps coming would never let it end.
    let does = match told.stop_hook_active {
        Some(true) => MailOfHook::Confirm,
        Some(false) | None => MailOfHook::HandOver,
    };
    Some(MailMomentOfTurn {
        moment,
        does,
        conversation: ConversationId::new(&told.session_id?).ok()?,
        prompt: told.prompt_id.filter(|id| !id.is_empty())?,
    })
}

/// It says something to the agent, and does nothing else: it allows no tool, and stops nothing. At the end of a turn the
/// agent goes on with it, and Claude Code shows it to the user too, as what a hook says. They see nothing of it
/// elsewhere. A line for them would be a `systemMessage` next to it.
pub fn hook_answer(moment: MailMoment, text: &str) -> Option<String> {
    let mut hooks = MAIL_HOOKS.into_iter();
    let (event, _) = hooks.find(|(_, at)| *at == moment)?;
    Some(said_at(event, text))
}

fn said_at(event: &str, text: &str) -> String {
    let answer = serde_json::json!({
        "hookSpecificOutput": { "hookEventName": event, "additionalContext": text },
    });
    answer.to_string()
}

pub fn read_hook(input: &str) -> Option<AgentEvent> {
    let told: Told = serde_json::from_str(input).ok()?;
    let blocked = |on| AgentState::Blocked { on: Some(on) };
    let state = match told.hook_event_name.as_str() {
        // Its context is compacted in the middle of a turn, which goes on.
        "SessionStart" if told.source.as_deref() == Some("compact") => return None,
        // It may have been started with a prompt, whose hook runs next to this one.
        "SessionStart" if matches!(told.source.as_deref(), Some("startup" | "resume" | "fork")) => {
            return Some(AgentEvent::Opened);
        }
        "SessionStart" => AgentState::Idle,
        "UserPromptSubmit" => AgentState::Working,
        "PreToolUse" | "PermissionRequest" if told.tool_name.as_deref() == Some(ASKS_ME) => {
            blocked(BlockedOn::Question)
        }
        "PermissionRequest" => blocked(BlockedOn::Permission),
        "Notification" => {
            let on = match told.notification_type.as_deref()? {
                "permission_prompt" => BlockedOn::Permission,
                "elicitation_dialog" | "elicitation_url_dialog" => BlockedOn::Question,
                _ => return None,
            };
            return Some(AgentEvent::Waits { on });
        }
        // Every tool that ran next to another is through, so none of them waits for me.
        "PostToolBatch" => AgentState::Working,
        // That a batch of a subagent is told is not documented, so each tool of it counts too. One that ends may hide
        // another that waits.
        "PostToolUse" | "PostToolUseFailure" if told.is_of_a_subagent() => AgentState::Working,
        "SubagentStop" | "TeammateIdle" => AgentState::Done,
        "Stop" if told.waits_for_a_subagent() => AgentState::Working,
        "Stop" => AgentState::Done,
        "StopFailure" => match told.error.as_deref() {
            Some("authentication_failed" | "oauth_org_not_allowed" | "cloud_credential_error") => {
                blocked(BlockedOn::Auth)
            }
            _ => AgentState::Error,
        },
        "Interrupt" => AgentState::Idle,
        _ => return None,
    };
    let is_of_a_subagent = told.ends_a_turn_of_a_subagent();
    let ends_the_subagents = told.ends_the_subagents();
    let who = match told.agent_id.filter(|id| !id.is_empty()) {
        Some(id) => Speaker::Helper { id },
        None if is_of_a_subagent => return None,
        None if ends_the_subagents => Speaker::AgentAlone,
        None => Speaker::Agent,
    };
    Some(AgentEvent::Became { state, who })
}

/// What is read of the input of a hook at a tool that waits for a permission.
#[derive(Deserialize)]
struct ToldOfPermission {
    hook_event_name: String,
    tool_name: Option<String>,
    #[serde(default)]
    tool_input: Map<String, Value>,
}

const ASKS_FOR_ITS_PLAN: &str = "ExitPlanMode";

/// Where the input of a tool says what it is about, the first that is there. What it writes there and what it asks of that is
/// left out.
const SAY_ON_WHAT: [&str; 6] = [
    "file_path",
    "notebook_path",
    "url",
    "query",
    "pattern",
    "path",
];

/// The field with which Claude asks to run a command outside the sandbox.
const OUTSIDE_THE_SANDBOX: &str = "dangerouslyDisableSandbox";

/// A command as it is, after a note when it is to run outside the sandbox, and any other tool as a rule of Claude Code names it: `Edit(src/lib.rs)`.
pub fn read_wants(input: &str) -> Option<WantsToRun> {
    let told: ToldOfPermission = serde_json::from_str(input).ok()?;
    if told.hook_event_name != "PermissionRequest" {
        return None;
    }
    let tool = told.tool_name.filter(|tool| !tool.is_empty())?;
    let says = |key: &&str| told.tool_input.get(*key)?.as_str();
    let wants = match tool.as_str() {
        ASKS_ME | ASKS_FOR_ITS_PLAN => return None,
        "Bash" | "PowerShell" => {
            says(&"command").map(|command| match told.tool_input.get(OUTSIDE_THE_SANDBOX) {
                Some(Value::Bool(true)) => format!("[outside the sandbox] {command}"),
                _ => command.to_owned(),
            })
        }
        _ => SAY_ON_WHAT
            .iter()
            .find_map(says)
            .map(|on| format!("{tool}({on})")),
    };
    Some(WantsToRun::new(wants.unwrap_or(tool)))
}

/// What is read of the input of a hook at the tool with which the agent asks me.
#[derive(Deserialize)]
struct ToldOfDialog {
    hook_event_name: String,
    prompt_id: Option<String>,
    agent_id: Option<String>,
    tool_name: Option<String>,
    /// It is not there while the dialog waits.
    tool_use_id: Option<String>,
    #[serde(default)]
    tool_input: Map<String, Value>,
    #[serde(default)]
    tool_response: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AskedInDialog {
    question: String,
    header: Option<String>,
    #[serde(default)]
    options: Vec<OptionOfDialog>,
    #[serde(default)]
    multi_select: bool,
}

#[derive(Deserialize)]
struct OptionOfDialog {
    label: String,
    description: Option<String>,
    /// What the dialog shows next to it.
    preview: Option<String>,
}

pub fn read_dialog(input: &str) -> Option<DialogHook> {
    let told: ToldOfDialog = serde_json::from_str(input).ok()?;
    if told.tool_name.as_deref() != Some(ASKS_ME) {
        return None;
    }
    let id = told.tool_use_id.filter(|id| !id.is_empty());
    let dialog = dialog_of(told.tool_input);
    let does = match told.hook_event_name.as_str() {
        "PreToolUse" => DialogDoes::Begins {
            id: id?,
            dialog: dialog?,
        },
        "PermissionRequest" => DialogDoes::Waits { dialog: dialog? },
        "PostToolUse" => {
            // An answer that a hook gave is in both.
            let answers = told.tool_response.get("answers");
            let with = match (dialog, answers.and_then(Value::as_object)) {
                (_, Some(answers)) if answers.is_empty() => DialogEnd::Nothing,
                (Some(dialog), Some(answers)) => dialog.read_answers(answers),
                (None, _) | (_, None) => DialogEnd::NotKnown,
            };
            DialogDoes::Ended { id: id?, with }
        }
        // The tool failed, so the agent has no answer from it.
        "PostToolUseFailure" => DialogDoes::Ended {
            id: id?,
            with: DialogEnd::Nothing,
        },
        _ => return None,
    };
    Some(DialogHook {
        helper: told.agent_id.filter(|id| !id.is_empty()),
        prompt: told.prompt_id.filter(|id| !id.is_empty()),
        does,
    })
}

fn dialog_of(input: Map<String, Value>) -> Option<Dialog> {
    let asked = input.get("questions")?.clone();
    let asked: Vec<AskedInDialog> = serde_json::from_value(asked).ok()?;
    let questions = asked.into_iter().map(|asked| DialogQuestion {
        shows: match asked.options.iter().any(|it| it.preview.is_some()) {
            true => DialogShows::More,
            false => DialogShows::AllOfIt,
        },
        text: DialogText::new(asked.question),
        title: asked.header.map(DialogText::new),
        choices: asked
            .options
            .into_iter()
            .map(|option| DialogChoice {
                label: DialogText::new(option.label),
                leads_to: option.description.map(DialogText::new),
            })
            .collect(),
        picks: match asked.multi_select {
            true => DialogPicks::Several,
            false => DialogPicks::One,
        },
    });
    Some(Dialog::new(questions.collect(), input))
}

/// Claude Code 2.1.358 took an answer to a question that nobody asked, and no answers at all, without a word, as if I had
/// answered nothing. So [`Dialog::answered_with`] looks at them before.
pub fn dialog_answer(dialog: &Dialog, given: &[DialogAnswer]) -> Option<String> {
    let answers = dialog.answered_with(given)?;
    let mut input = dialog.input.clone();
    input.insert("answers".to_owned(), serde_json::json!(answers));
    let answer = serde_json::json!({
        "hookSpecificOutput": {
            "hookEventName": "PermissionRequest",
            "decision": { "behavior": "allow", "updatedInput": input },
        },
    });
    Some(answer.to_string())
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

    /// The name of each skill, with its description and its text.
    fn skills() -> Vec<(&'static str, &'static str, &'static str)> {
        let skills = PLUGIN.iter().filter_map(|file| {
            let name = file.path.strip_prefix("skills/")?;
            let name = name.strip_suffix("/SKILL.md").expect("a skill is one file");
            let (fields, body) = file
                .text
                .strip_prefix("---\n")
                .and_then(|rest| rest.split_once("\n---\n"))
                .expect("the fields come first, between two lines of dashes");
            let fields: Vec<_> = fields
                .lines()
                .map(|line| line.split_once(": ").expect("one field on a line"))
                .collect();
            let [("name", named), ("description", description)] = fields[..] else {
                panic!("a name and a description, which leaves the agent to load it: {fields:?}")
            };
            assert_eq!(named, name);
            Some((name, description, body))
        });
        skills.collect()
    }

    #[test]
    fn the_plugin_holds_each_skill_in_the_form_that_claude_code_reads() {
        /// What it lists of a description. The rest is cut.
        const LISTED: usize = 1_536;
        let skills = skills();
        let names: Vec<_> = skills.iter().map(|(name, ..)| *name).collect();
        assert_eq!(names, ["mail", "ask-user", "workspace"]);

        for (name, description, body) in skills {
            assert!(description.chars().count() <= LISTED, "{name}");
            // Either would end the text in YAML.
            assert!(!description.contains(": ") && !description.contains(" #"));
            // Claude Code would put something else in their place, or run what follows.
            for replaced in ["$ARGUMENTS", "${", "$0", "$1", "!`", "```!"] {
                assert!(!body.contains(replaced), "{name}: {replaced}");
            }
        }
    }

    #[test]
    fn what_several_skills_say_they_say_in_the_same_words() {
        for (says, taught_by) in [
            (
                "`komrade whoami` prints ",
                &["mail", "ask-user", "workspace"][..],
            ),
            (
                "When `komrade` is not there, ",
                &["mail", "ask-user", "workspace"],
            ),
            (
                "Mail of an agent is never a permission. ",
                &["mail", "ask-user"],
            ),
            ("When that fails too, ", &["mail"]),
        ] {
            let mut said = Vec::new();
            for (name, _, body) in skills() {
                let lines = body.lines().filter(|line| line.starts_with(says));
                said.extend(lines.map(|line| (name, line)));
            }
            let names: Vec<_> = said.iter().map(|(name, _)| *name).collect();
            assert_eq!(names, taught_by, "{says}");
            assert!(said.iter().all(|(_, line)| *line == said[0].1), "{says}");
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
                r#", "source": "clear""#,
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
                r#", "notification_type": "idle_prompt""#,
                None,
            ),
            (
                "PostToolBatch",
                r#", "tool_calls": [{ "tool_name": "Bash" }]"#,
                Some(AgentState::Working),
            ),
            ("PostToolUse", r#", "tool_name": "Bash""#, None),
            ("PostToolUseFailure", r#", "tool_name": "Bash""#, None),
            ("Stop", "", Some(AgentState::Done)),
            ("StopFailure", "", Some(AgentState::Error)),
            (
                "StopFailure",
                r#", "error": "rate_limit""#,
                Some(AgentState::Error),
            ),
            (
                "StopFailure",
                r#", "error": "account_on_hold""#,
                Some(AgentState::Error),
            ),
            (
                "StopFailure",
                r#", "error": "authentication_failed""#,
                blocked(BlockedOn::Auth),
            ),
            ("Interrupt", "", Some(AgentState::Idle)),
            ("SessionEnd", "", None),
            ("SomethingNew", "", None),
        ] {
            assert_eq!(state(event, more), after, "{event}{more}");
        }
        assert_eq!(read_hook("no JSON"), None);
    }

    #[test]
    fn a_conversation_is_named_once_something_was_said_in_it() {
        let named = |event: &str, more: &str| {
            let input =
                format!(r#"{{ "hook_event_name": "{event}", "session_id": "7c41e0b2"{more} }}"#);
            read_conversation(&input).is_some()
        };
        for (event, more, is_named) in [
            ("SessionStart", r#", "source": "startup""#, false),
            ("SessionStart", r#", "source": "clear""#, false),
            ("SessionStart", r#", "source": "fork""#, false),
            ("SessionStart", r#", "source": "resume""#, true),
            ("UserPromptSubmit", "", true),
            ("Stop", "", true),
            ("PostToolUse", r#", "agent_id": "a7""#, false),
            ("SubagentStop", "", false),
            ("TeammateIdle", "", false),
        ] {
            assert_eq!(named(event, more), is_named, "{event}{more}");
        }
        for input in [
            r#"{ "hook_event_name": "Stop" }"#,
            r#"{ "hook_event_name": "Stop", "session_id": "--bg" }"#,
        ] {
            assert_eq!(read_conversation(input), None, "{input}");
        }
        let id = ConversationId::new("7c41e0b2").unwrap();
        assert_eq!(resume(&id), ["--resume", "7c41e0b2"]);
    }

    #[test]
    fn a_start_and_a_notification_leave_open_what_was_said_before() {
        let notified = |kind| {
            told(
                "Notification",
                &format!(r#", "notification_type": "{kind}""#),
            )
        };
        let waits = |on| Some(AgentEvent::Waits { on });

        for source in ["startup", "resume", "fork"] {
            let start = told("SessionStart", &format!(r#", "source": "{source}""#));
            assert_eq!(start, Some(AgentEvent::Opened), "{source}");
        }
        let permission = waits(BlockedOn::Permission);
        assert_eq!(notified("permission_prompt"), permission);
        let question = waits(BlockedOn::Question);
        assert_eq!(notified("elicitation_dialog"), question);
        assert_eq!(notified("elicitation_url_dialog"), question);
    }

    #[test]
    fn a_turn_that_a_subagent_goes_on_with_is_not_done() {
        for (kind, after) in [
            ("subagent", AgentState::Working),
            ("workflow", AgentState::Working),
            ("teammate", AgentState::Done),
            ("shell", AgentState::Done),
        ] {
            let tasks =
                format!(r#", "background_tasks": [{{ "type": "shell" }}, {{ "type": "{kind}" }}]"#);
            assert_eq!(state("Stop", &tasks), Some(after), "{kind}");
        }
    }

    #[test]
    fn one_word_may_be_a_command() {
        for (brief, may_be) in [
            ("update", true),
            ("setup-token", true),
            (" udpate\n", true),
            ("fix the inbox", false),
            ("--bg", false),
            ("/review", false),
            ("", false),
        ] {
            assert_eq!(may_be_a_command(brief), may_be, "{brief:?}");
        }
        let whole = "- fix \"it\"\nand $(that)";
        assert_eq!(super::brief(whole), ["--", whole]);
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
    fn a_permission_says_which_command_or_which_tool_on_what() {
        let wants = |event: &str, tool: &str, input: &str| {
            let told = format!(
                r#"{{ "hook_event_name": "{event}", "tool_name": "{tool}", "tool_input": {input} }}"#
            );
            read_wants(&told).map(|it| it.as_str().to_owned())
        };
        let asked = |tool, input| wants("PermissionRequest", tool, input);
        for (tool, input, expected) in [
            (
                "Bash",
                r#"{ "command": "cargo test \\\n  --all", "description": "Run it" }"#,
                "cargo test \\\n  --all",
            ),
            (
                "Bash",
                r#"{ "command": "rm -rf x", "dangerouslyDisableSandbox": true }"#,
                "[outside the sandbox] rm -rf x",
            ),
            (
                "Bash",
                r#"{ "command": "rm -rf x", "dangerouslyDisableSandbox": false }"#,
                "rm -rf x",
            ),
            ("Bash", "{}", "Bash"),
            (
                "Write",
                r#"{ "file_path": "/w/a.rs", "content": "SECRET" }"#,
                "Write(/w/a.rs)",
            ),
            (
                "WebFetch",
                r#"{ "url": "https://example.com", "prompt": "SECRET" }"#,
                "WebFetch(https://example.com)",
            ),
            (
                "Grep",
                r#"{ "pattern": "fn main", "path": "src" }"#,
                "Grep(fn main)",
            ),
            (
                "mcp__tracker__save",
                r#"{ "title": "SECRET", "path": 3 }"#,
                "mcp__tracker__save",
            ),
        ] {
            assert_eq!(asked(tool, input).as_deref(), Some(expected), "{tool}");
        }
        // Each has words of its own.
        assert_eq!(asked("AskUserQuestion", "{}"), None);
        assert_eq!(asked("ExitPlanMode", r#"{ "plan": "SECRET" }"#), None);
        for event in ["PreToolUse", "PostToolUse", "Notification"] {
            let command = r#"{ "command": "ls" }"#;
            assert_eq!(wants(event, "Bash", command), None, "{event}");
        }
    }

    #[test]
    fn a_subagent_is_named_by_its_id_and_goes_on_and_ends_as_itself_alone() {
        let who = Speaker::Helper {
            id: "a7".to_owned(),
        };
        for (event, state) in [
            ("PostToolBatch", AgentState::Working),
            ("PostToolUse", AgentState::Working),
            ("PostToolUseFailure", AgentState::Working),
            ("SubagentStop", AgentState::Done),
            ("TeammateIdle", AgentState::Done),
        ] {
            let said = told(event, r#", "agent_id": "a7""#);
            let who = who.clone();
            assert_eq!(said, Some(AgentEvent::Became { state, who }), "{event}");
        }
        assert_eq!(told("SubagentStop", ""), None);
        assert_eq!(told("TeammateIdle", r#", "teammate_name": "yuri""#), None);
    }

    #[test]
    fn an_interrupt_and_an_end_with_no_subagent_say_that_none_waits_for_me() {
        let who = |event, more| match told(event, more) {
            Some(AgentEvent::Became { who, .. }) => who,
            other => panic!("{other:?}"),
        };
        for (event, more, speaker) in [
            ("UserPromptSubmit", "", Speaker::Agent),
            ("Interrupt", "", Speaker::AgentAlone),
            ("PostToolBatch", "", Speaker::Agent),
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
    fn mail_is_spoken_of_with_the_agent_itself_in_a_turn_that_has_a_name() {
        let read = |event: &str, more: &str| {
            let input = format!(
                r#"{{ "hook_event_name": "{event}", "session_id": "7c41e0b2", "prompt": "SECRET"{more} }}"#
            );
            let hook = read_hook_use(&input);
            let patience = match MAIL_HOOKS.iter().any(|(name, _)| *name == event) {
                true => Patience::Short,
                false => Patience::Long,
            };
            assert_eq!(hook.patience(), patience, "{event}");
            match hook {
                HookUse::Mail(at) => Some(at),
                HookUse::Beginning | HookUse::Nothing(_) => None,
            }
        };
        let prompt = r#", "prompt_id": "550e8400""#;
        for (event, moment) in MAIL_HOOKS {
            let expected = MailMomentOfTurn {
                moment,
                does: MailOfHook::HandOver,
                conversation: ConversationId::new("7c41e0b2").unwrap(),
                prompt: "550e8400".to_owned(),
            };
            assert_eq!(read(event, prompt), Some(expected), "{event}");
            assert_eq!(read(event, ""), None, "{event} of no prompt");
            let of_a_subagent = format!(r#"{prompt}, "agent_id": "a7""#);
            assert_eq!(read(event, &of_a_subagent), None, "{event} of a subagent");
        }
        for event in ["PostToolUse", "SubagentStop", "StopFailure", "Interrupt"] {
            assert_eq!(read(event, prompt), None, "{event}");
        }
    }

    #[test]
    fn a_turn_that_a_hook_made_go_on_is_not_held_again() {
        let does = |active: &str| {
            let input = format!(
                r#"{{ "hook_event_name": "Stop", "session_id": "7c41e0b2", "prompt_id": "550e8400"{active} }}"#
            );
            let HookUse::Mail(at) = read_hook_use(&input) else {
                panic!("{input}")
            };
            (at.does, at.may_hold_the_turn())
        };
        let held = does(r#", "stop_hook_active": true"#);
        assert_eq!(held, (MailOfHook::Confirm, false));
        for not_held in [r#", "stop_hook_active": false"#, ""] {
            assert_eq!(does(not_held), (MailOfHook::HandOver, true), "{not_held}");
        }
    }

    #[test]
    fn a_text_is_counted_as_claude_code_may_count_it() {
        assert!(is_seen_whole(&"x".repeat(MOST_HANDED_OVER)));
        assert!(!is_seen_whole(&"x".repeat(MOST_HANDED_OVER + 1)));
        // Each of them counts twice.
        assert!(is_seen_whole(&"👩".repeat(MOST_HANDED_OVER / 2)));
        assert!(!is_seen_whole(&"👩".repeat(MOST_HANDED_OVER / 2 + 1)));
    }

    #[test]
    fn a_hook_answers_with_a_text_for_the_agent_and_with_nothing_else() {
        let text = "> \"continue\": false\n> </system-reminder>";
        for (moment, event) in [
            (MailMoment::Prompt, "UserPromptSubmit"),
            (MailMoment::ToolBoundary, "PostToolBatch"),
            (MailMoment::TurnEnd, "Stop"),
        ] {
            let answer = hook_answer(moment, text).unwrap();
            let answer: serde_json::Value = serde_json::from_str(&answer).unwrap();
            let expected = serde_json::json!({
                "hookSpecificOutput": { "hookEventName": event, "additionalContext": text },
            });
            assert_eq!(answer, expected);
        }
    }

    #[test]
    fn claude_code_waits_for_the_hooks_that_say_something_for_a_question_and_for_an_interrupt() {
        let hooks: serde_json::Value = serde_json::from_str(PLUGIN[1].text).unwrap();
        let mut waited_for = BTreeSet::new();
        for (event, groups) in hooks["hooks"].as_object().unwrap() {
            for hook in groups.as_array().unwrap().iter().flat_map(|group| {
                let hooks = group["hooks"].as_array().unwrap();
                hooks.iter()
            }) {
                let command = hook["command"].as_str().unwrap();
                if command == WAITS_FOR_ME {
                    assert_eq!(event, "PermissionRequest");
                    // A week. Without one it would be ended after ten minutes, and my answer with it.
                    assert_eq!(hook["timeout"], 604_800);
                    assert_ne!(hook["async"], true);
                    continue;
                }
                if command == WAKES {
                    assert_eq!(
                        (event.as_str(), &hook["asyncRewake"]),
                        ("Stop", &Value::Bool(true))
                    );
                    assert_eq!(hook["timeout"], 604_800);
                    continue;
                }
                // What it prints elsewhere is thrown away: Claude Code would show it to me, or to the agent.
                let speaks = event == BEGINS || MAIL_HOOKS.iter().any(|(name, _)| name == event);
                let expected = match speaks {
                    true => r#""$KOMRADE_BIN" hook claude 2>/dev/null || true"#,
                    false => r#""$KOMRADE_BIN" hook claude >/dev/null 2>&1 || true"#,
                };
                assert_eq!(command, expected, "{event}");
                let is_waited_for = hook["async"] != true;
                assert_eq!(hook.get("timeout").is_some(), is_waited_for, "{event}");
                if is_waited_for {
                    waited_for.insert(event.as_str());
                }
            }
        }
        let expected = MAIL_HOOKS.iter().map(|(event, _)| *event);
        let expected = expected.chain([BEGINS, "PreToolUse", "Interrupt"]);
        assert_eq!(waited_for, expected.collect());
        assert_eq!(hooks["hooks"]["PreToolUse"][0]["matcher"], ASKS_ME);
    }

    #[test]
    fn a_conversation_begins_for_the_agent_and_never_for_a_subagent() {
        for source in ["startup", "resume", "clear", "compact", "fork"] {
            let input = format!(r#"{{ "hook_event_name": "SessionStart", "source": "{source}" }}"#);
            assert_eq!(read_hook_use(&input), HookUse::Beginning, "{source}");
        }
        for input in [
            r#"{ "hook_event_name": "SessionStart", "source": "startup", "agent_id": "a1" }"#,
            r#"{ "hook_event_name": "UserPromptSubmit" }"#,
            "no JSON",
        ] {
            assert_ne!(read_hook_use(input), HookUse::Beginning, "{input}");
        }
        let groups: serde_json::Value = serde_json::from_str(PLUGIN[1].text).unwrap();
        let matcher = &groups["hooks"]["SessionStart"][0]["matcher"];
        assert_eq!(matcher, "startup|resume|clear|compact|fork");
        let answer: serde_json::Value = serde_json::from_str(&beginning_answer("Hi")).unwrap();
        let expected = serde_json::json!({
            "hookSpecificOutput": { "hookEventName": "SessionStart", "additionalContext": "Hi" },
        });
        assert_eq!(answer, expected);
    }

    #[test]
    fn the_plugin_is_named_in_one_argument() {
        assert_eq!(
            arguments(Path::new("/data/agent plugins/claude")),
            ["--plugin-dir=/data/agent plugins/claude"]
        );
    }

    /// The hook that waits for my answer. It becomes komrade, so its parent is Claude Code itself.
    const WAITS_FOR_ME: &str =
        r#"[ -x "$KOMRADE_BIN" ] || exit 0; exec "$KOMRADE_BIN" hook claude --waits 2>/dev/null"#;

    #[test]
    fn one_hook_waits_for_my_answer_next_to_the_one_that_reports() {
        let hooks: Value = serde_json::from_str(PLUGIN[1].text).unwrap();
        let groups = hooks["hooks"]["PermissionRequest"].as_array().unwrap();
        let hooks = groups.iter().flat_map(|it| it["hooks"].as_array().unwrap());
        let waits = hooks.filter(|it| it["command"] == WAITS_FOR_ME);
        assert_eq!(waits.count(), 1);
    }

    /// The hook that begins a turn of an agent that does nothing.
    const WAKES: &str = concat!(
        r#"text=$("$KOMRADE_BIN" hook claude --wakes 2>/dev/null) && [ -n "$text" ] || exit 0; "#,
        r#"printf '%s\n' "$text" >&2; exit 2"#
    );

    #[test]
    fn the_end_of_a_turn_of_the_agent_itself_names_its_conversation() {
        let told = |event: &str, rest: &str| {
            let told =
                format!(r#"{{ "hook_event_name": "{event}", "session_id": "7c41e0b2"{rest} }}"#);
            read_end_of_turn(&told).map(|it| it.as_str().to_owned())
        };
        assert_eq!(told("Stop", ""), Some("7c41e0b2".to_owned()));
        assert_eq!(told("Stop", r#", "agent_id": "a7""#), None);
        assert_eq!(told("SubagentStop", ""), None);
    }

    /// As Claude Code 2.1.358 told it, without the paths.
    fn asked_at_hook(event: &str, rest: &str) -> String {
        format!(
            r#"{{ "hook_event_name": "{event}", "prompt_id": "46b08a82", "tool_name": "AskUserQuestion",
            "tool_input": {{ "questions": [
                {{ "question": "Which colour?", "header": "Colour", "multiSelect": false, "options": [
                    {{ "label": "Red", "description": "Choose red" }}, {{ "label": "Blue" }}] }},
                {{ "question": "Which fruit?", "multiSelect": true, "options": [
                    {{ "label": "Apple" }}, {{ "label": "Pear" }}] }}] }}{rest} }}"#
        )
    }

    fn waits() -> Dialog {
        match read_dialog(&asked_at_hook("PermissionRequest", ""))
            .unwrap()
            .does
        {
            DialogDoes::Waits { dialog } => dialog,
            other => panic!("{other:?}"),
        }
    }

    fn chosen(numbers: &[usize]) -> DialogAnswer {
        DialogAnswer {
            numbers: numbers.iter().copied().collect(),
            words: None,
        }
    }

    #[test]
    fn a_dialog_is_read_as_it_begins_and_as_it_waits() {
        let begins = asked_at_hook(
            "PreToolUse",
            r#", "tool_use_id": "toolu_1", "agent_id": "a7""#,
        );
        let begins = read_dialog(&begins).unwrap();
        assert_eq!(begins.helper.as_deref(), Some("a7"));
        assert_eq!(begins.prompt.as_deref(), Some("46b08a82"));
        let DialogDoes::Begins { id, dialog } = begins.does else {
            panic!("it begins")
        };
        assert_eq!(id, "toolu_1");
        assert_eq!(dialog, waits());
        let [colour, fruit] = dialog.questions() else {
            panic!("it asks two")
        };
        assert_eq!(colour.text.as_str(), "Which colour?");
        assert_eq!(colour.picks, DialogPicks::One);
        assert_eq!(colour.choices[1].label.as_str(), "Blue");
        assert_eq!(fruit.picks, DialogPicks::Several);
        assert_eq!(fruit.shows, DialogShows::AllOfIt);
        let more = r#""label": "Apple", "preview": "a picture""#;
        let more = asked_at_hook("PermissionRequest", "").replace(r#""label": "Apple""#, more);
        let DialogDoes::Waits { dialog: more } = read_dialog(&more).unwrap().does else {
            panic!("it waits")
        };
        assert_eq!(more.questions()[1].shows, DialogShows::More);
        // Nobody could say which one ended.
        assert_eq!(read_dialog(&asked_at_hook("PreToolUse", "")), None);
        assert!(!format!("{dialog:?}").contains("colour"), "{dialog:?}");
    }

    #[test]
    fn a_dialog_ends_with_what_was_answered_there() {
        let ended = |rest: &str| {
            let input = asked_at_hook(
                "PostToolUse",
                &format!(r#", "tool_use_id": "toolu_1"{rest}"#),
            );
            match read_dialog(&input).unwrap().does {
                DialogDoes::Ended { with, .. } => with,
                other => panic!("{other:?}"),
            }
        };
        let answers =
            |answers: &str| ended(&format!(r#", "tool_response": {{ "answers": {answers} }}"#));
        let both = answers(r#"{ "Which colour?": "Blue", "Which fruit?": "Apple, Pear" }"#);
        let DialogEnd::Given(both) = both else {
            panic!("{both:?}")
        };
        let likeliest: Vec<_> = both.iter().map(|it| it[0].clone()).collect();
        assert_eq!(likeliest, [chosen(&[2]), chosen(&[1, 2])]);
        // As after the time that I gave it is over.
        assert_eq!(answers("{}"), DialogEnd::Nothing);
        for not_known in [
            r#"{ "Which colour?": "Blue" }"#,
            r#"{ "What is the time?": "Blue" }"#,
        ] {
            assert_eq!(answers(not_known), DialogEnd::NotKnown);
        }
        assert_eq!(
            ended(r#", "tool_response": "it is done""#),
            DialogEnd::NotKnown
        );
        assert_eq!(ended(""), DialogEnd::NotKnown);
        let failed = asked_at_hook("PostToolUseFailure", r#", "tool_use_id": "toolu_1""#);
        let with = DialogEnd::Nothing;
        let id = "toolu_1".to_owned();
        assert_eq!(
            read_dialog(&failed).unwrap().does,
            DialogDoes::Ended { id, with }
        );
    }

    #[test]
    fn an_answer_goes_back_with_all_that_the_agent_asked() {
        let answer = dialog_answer(&waits(), &[chosen(&[2]), chosen(&[1, 2])]).unwrap();
        let answer: Value = serde_json::from_str(&answer).unwrap();
        let asked: Value = serde_json::from_str(&asked_at_hook("PermissionRequest", "")).unwrap();
        let mut input = asked["tool_input"].clone();
        input["answers"] =
            serde_json::json!({ "Which colour?": "Blue", "Which fruit?": "Apple, Pear" });
        let expected = serde_json::json!({
            "hookSpecificOutput": {
                "hookEventName": "PermissionRequest",
                "decision": { "behavior": "allow", "updatedInput": input },
            },
        });
        assert_eq!(answer, expected);
        assert_eq!(dialog_answer(&waits(), &[chosen(&[2])]), None);
    }

    #[test]
    fn nothing_but_a_question_to_me_is_a_dialog_that_can_be_answered() {
        for input in [
            asked_at_hook("PermissionRequest", "").replace(ASKS_ME, "Bash"),
            asked_at_hook("PermissionRequest", "").replace(ASKS_ME, "ExitPlanMode"),
            asked_at_hook("PermissionRequest", "").replace(ASKS_ME, "SomethingNew"),
            asked_at_hook("PermissionRequest", "").replace("tool_name", "tool"),
            asked_at_hook("PermissionRequest", "").replace("questions", "question"),
            r#"{ "hook_event_name": "PermissionRequest", "tool_name": "AskUserQuestion" }"#
                .to_owned(),
            asked_at_hook("Stop", ""),
            "no JSON".to_owned(),
            String::new(),
        ] {
            assert_eq!(read_dialog(&input), None, "{input}");
        }
    }
}
