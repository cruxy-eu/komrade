//! Each agent CLI that komrade knows, as data: what it is started with, and what its hooks mean.
//!
//! | Type | Is |
//! |---|---|
//! | [`AgentCli`] | An agent CLI, with its [program](AgentCli::program), its [arguments](AgentCli::arguments) and the [files](AgentCli::plugin) that hand it komrade's hooks. |
//! | [`ModelSize`] | The largest or the fastest model of an agent CLI, for [`AgentCli::model`]. |
//! | [`first_message`] | What an agent is told first about the work that a workspace is for, which may be a [`ForgeItem`]. |
//! | [`with_text`] | The first message of an agent that starts on a pull request or an issue, with the [`ItemText`] of that. |
//! | [`mail_text`] | The mail that a command prints, each a [`MailToRead`], with whose words they are. |
//! | [`MailHandedOver`] | The mail that a hook hands an agent, for [`AgentCli::handed_over_text`]. [`AgentCli::read_hook_use`] says when, and [`AgentCli::hook_answer`] is what the hook prints. |
//! | [`AgentState`], [`BlockedOn`] | What an agent does: the states and the kinds of the Program Status Protocol. |
//! | [`ConversationId`] | What an agent CLI calls one of its conversations. [`AgentCli::read_conversation`] reads it, and [`AgentCli::resume`] goes on with it. |
//! | [`AgentEvent`] | What happened to an agent. [`AgentCli::read_hook`] reads one from what a hook is told. |
//! | [`WantsToRun`] | What an agent asks me to allow. [`AgentCli::read_wants`] reads it, next to the event. |
//! | [`Dialog`] | What an agent asks me in a dialog of its CLI. [`AgentCli::read_dialog`] reads it, and [`AgentCli::dialog_answer`] is what the hook prints that answers it. |
//! | [`environment`] | The variables that komrade gives an agent, and those by which a command knows that an agent runs it. |
//!
//! It starts no process and writes no file.
//!
//! # What it reads
//!
//! A hook is told my prompt, what a tool is called with and what the agent said. Of all that, an [`AgentEvent`] holds
//! nothing: it says which state follows, and which helper of the agent it is about. Two alone
//! hold text of the agent, and no `Debug` says it: a [`DialogHook`], of the dialog in which it asks me something, and
//! [`WantsToRun`], the command that waits for me.
//!
//! ```
//! use komrade_agents::{AgentCli, AgentEvent, AgentState, Speaker};
//!
//! let told = r#"{ "hook_event_name": "UserPromptSubmit", "prompt": "fix the inbox" }"#;
//! let event = AgentCli::Claude.read_hook(told);
//! let working = AgentEvent::Became { state: AgentState::Working, who: Speaker::Agent };
//! assert_eq!(event, Some(working));
//! ```

mod claude;
mod conversation;
mod delivery;
mod dialog;
pub mod environment;
mod first_message;
mod harmless;
mod introduction;
mod mail;
mod wants;

use std::path::Path;

pub use conversation::{ConversationId, ConversationIdError};
pub use delivery::{
    HandedOverText, MailHandedOver, MessageThatWaits, RestOfMail, UnreadMail, unread_text,
    wake_text,
};
pub use dialog::{
    Dialog, DialogAnswer, DialogChoice, DialogDoes, DialogEnd, DialogHook, DialogPicks,
    DialogQuestion, DialogShows, DialogTakes, DialogText,
};
pub use first_message::{ForgeItem, ItemKind, ItemText, TextTold, first_message, with_text};
pub use introduction::{SessionOfAgent, introduction_text};
pub use mail::{
    LineWidth, MailToRead, MailWriter, RepliedToRead, mail_text, message_text, quoted_cell,
    what_mail_counts_for,
};
pub use wants::WantsToRun;

/// An agent CLI that komrade starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentCli {
    /// Claude Code.
    Claude,
}

/// Which of the models of an agent CLI, when that is not the one that it takes by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelSize {
    Largest,
    Fastest,
}

/// What an agent does. These are the states of the Program Status Protocol, OSC 7501.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentState {
    /// It waits for my next prompt.
    Idle,
    /// A turn of it runs.
    Working,
    /// Its turn ended.
    Done,
    /// It cannot go on without me. `None` when nothing says on what.
    Blocked { on: Option<BlockedOn> },
    /// Its turn failed.
    Error,
}

/// What a blocked agent needs of me. These are the kinds of the Program Status Protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockedOn {
    /// That I allow something.
    Permission,
    /// That I answer a question.
    Question,
    /// A login or a credential.
    Auth,
}

/// What happened to the agent of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentEvent {
    /// komrade starts it. What it does is not known until it says so.
    Started,
    /// It is there and waits for a prompt, unless it said something already: it may have one from its start.
    Opened,
    /// `who` is in `state` now.
    Became { state: AgentState, who: Speaker },
    /// Something waits for me, and whether the agent or a helper of it is not said. It is often said a second time, of
    /// what was said to be blocked before.
    Waits { on: BlockedOn },
    /// It exited.
    Ended,
}

impl AgentEvent {
    /// What happened instead of this end of a turn when the agent goes on with what its hook said there.
    pub fn held(self) -> Self {
        match self {
            Self::Became {
                state: AgentState::Done,
                who,
            } => Self::Became {
                state: AgentState::Working,
                who,
            },
            other => other,
        }
    }
}

/// Whose state an [`AgentEvent`] says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Speaker {
    /// The agent itself. What its helpers do is not said.
    Agent,
    /// The agent itself, and no helper of it waits for me any more.
    AgentAlone,
    /// A helper of the agent, which works by itself, by the ID that the agent CLI gave it.
    Helper { id: String },
}

/// What an agent is at when a hook of it can speak of its mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MailMoment {
    /// It was sent a prompt, which it did not read yet.
    Prompt,
    /// Its tools are done, and it goes on with what they brought.
    ToolBoundary,
    /// Its turn ends.
    TurnEnd,
}

/// What a hook does with the mail of its agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MailOfHook {
    /// Hand it over: the agent reads what the hook prints, and waits for it.
    HandOver,
    /// Say that the agent went on after what it was handed before, and hand over nothing. So does the end of a turn that
    /// was held already.
    Confirm,
}

/// What a hook has to say to its agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookUse {
    /// Its mail, or that some waits.
    Mail(MailMomentOfTurn),
    /// [What session it is in](introduction_text): the agent itself begins a conversation, or goes on with one whose
    /// beginning it may not have in front of it any more.
    Beginning,
    Nothing(Patience),
}

/// How long a hook may keep its agent waiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Patience {
    /// The agent, or a helper of it, goes on only once the hook is done, and such a hook runs again and again.
    Short,
    /// It comes rarely, or nobody waits for it.
    Long,
}

impl HookUse {
    pub fn patience(&self) -> Patience {
        match self {
            Self::Mail(_) => Patience::Short,
            Self::Beginning => Patience::Long,
            Self::Nothing(patience) => *patience,
        }
    }

    /// The same hook when nobody reads what it prints. It has nothing to say then, and above all takes no mail, which
    /// would count as read. It keeps its agent waiting no longer than before.
    #[must_use]
    pub fn for_nobody(self) -> Self {
        Self::Nothing(self.patience())
    }
}

/// A [`MailMoment`] in a turn of an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailMomentOfTurn {
    pub moment: MailMoment,
    pub does: MailOfHook,
    pub conversation: ConversationId,
    /// What the agent CLI calls the prompt that began the turn.
    pub prompt: String,
}

impl MailMomentOfTurn {
    /// Whether the turn goes on when the hook hands something over. Before that nobody knows whether it ends.
    pub fn may_hold_the_turn(&self) -> bool {
        self.moment == MailMoment::TurnEnd && self.does == MailOfHook::HandOver
    }
}

/// A file of the plugin that hands an agent CLI its hooks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PluginFile {
    /// Below the directory of the plugin.
    pub path: &'static str,
    pub text: &'static str,
}

impl AgentCli {
    /// What it is called in a command and in a file.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
        }
    }

    /// The program that is started, to be found on my `PATH`.
    pub const fn program(self) -> &'static str {
        match self {
            Self::Claude => "claude",
        }
    }

    /// What it calls its model of this size. The name stays while the model behind it is replaced by a newer one.
    pub const fn model(self, size: ModelSize) -> &'static str {
        match self {
            Self::Claude => claude::model(size),
        }
    }

    /// How I get it into the terminal of a session that is there without it, as a sentence.
    pub fn by_hand(self) -> String {
        let cli = self.name();
        format!("Start it with `komrade agent {cli} \"<what it is to do>\"` in its terminal.")
    }

    /// The files of its plugin, the same for every session. Its hooks run the program that `KOMRADE_BIN` names.
    pub const fn plugin(self) -> &'static [PluginFile] {
        match self {
            Self::Claude => claude::PLUGIN,
        }
    }

    /// What makes it load the plugin in the directory `plugin`, for the one session that is started.
    pub fn arguments(self, plugin: &Path) -> Vec<std::ffi::OsString> {
        match self {
            Self::Claude => claude::arguments(plugin),
        }
    }

    /// The variable in which it tells its hooks its own process ID.
    pub const fn process_variable(self) -> &'static str {
        match self {
            Self::Claude => "CLAUDE_PID",
        }
    }

    /// The variable by which it marks every command that it runs: whoever finds it is not in a shell of mine.
    pub const fn shell_variable(self) -> &'static str {
        match self {
            Self::Claude => "CLAUDECODE",
        }
    }

    /// The variable that it sets for a session that it runs in the background, which is in no terminal, and for whatever
    /// that session runs.
    pub const fn background_variable(self) -> &'static str {
        match self {
            Self::Claude => "CLAUDE_JOB_DIR",
        }
    }

    /// What hands it `brief` as its first prompt, whatever it begins with. It comes after every other argument.
    pub fn brief(self, brief: &str) -> Vec<std::ffi::OsString> {
        match self {
            Self::Claude => claude::brief(brief),
        }
    }

    /// What makes it go on with `conversation`, as it was. Without such a conversation it says so and exits.
    pub fn resume(self, conversation: &ConversationId) -> Vec<std::ffi::OsString> {
        match self {
            Self::Claude => claude::resume(conversation),
        }
    }

    /// Whether it may take `brief` for a command of its own, and not for a prompt.
    pub fn may_be_a_command(self, brief: &str) -> bool {
        match self {
            Self::Claude => claude::may_be_a_command(brief),
        }
    }

    /// The conversation that a hook of it was told of in `input`, once something was said in it. `None` when a helper of
    /// the agent speaks.
    pub fn read_conversation(self, input: &str) -> Option<ConversationId> {
        match self {
            Self::Claude => claude::read_conversation(input),
        }
    }

    /// What it asks me to allow, when a hook of it was told of that in `input`. `None` as well for what is no tool to it, as
    /// a question and a plan.
    pub fn read_wants(self, input: &str) -> Option<WantsToRun> {
        match self {
            Self::Claude => claude::read_wants(input),
        }
    }

    /// What a hook of it is for that was told `input`.
    pub fn read_hook_use(self, input: &str) -> HookUse {
        match self {
            Self::Claude => claude::read_hook_use(input),
        }
    }

    /// The conversation whose turn a hook of it was told in `input` that it ended. `None` when it is something else, or a
    /// helper of the agent speaks.
    pub fn read_end_of_turn(self, input: &str) -> Option<ConversationId> {
        match self {
            Self::Claude => claude::read_end_of_turn(input),
        }
    }

    /// What the hook at the beginning of a conversation prints for the agent to read `text` before its first prompt.
    pub fn beginning_answer(self, text: &str) -> String {
        match self {
            Self::Claude => claude::beginning_answer(text),
        }
    }

    /// How much of the [text](Self::handed_over_text) of a hook is for messages.
    pub const fn mail_characters(self) -> usize {
        match self {
            Self::Claude => claude::MAIL_CHARACTERS,
        }
    }

    /// The text with which a hook hands over `mail`.
    pub fn handed_over_text(self, mail: &MailHandedOver<'_>) -> HandedOverText {
        match self {
            Self::Claude => delivery::handed_over_text(mail, claude::is_seen_whole),
        }
    }

    /// What a hook prints at `moment` for the agent to read `text`. `None` when it says nothing to it there.
    pub fn hook_answer(self, moment: MailMoment, text: &str) -> Option<String> {
        match self {
            Self::Claude => claude::hook_answer(moment, text),
        }
    }

    /// What a hook says of a dialog in which the agent asks me something. `None` for any other tool.
    pub fn read_dialog(self, input: &str) -> Option<DialogHook> {
        match self {
            Self::Claude => claude::read_dialog(input),
        }
    }

    /// What the hook at a dialog that waits prints to answer it. `None` when `given` has not one answer for each of its
    /// questions: the dialog then goes on to wait.
    pub fn dialog_answer(self, dialog: &Dialog, given: &[DialogAnswer]) -> Option<String> {
        match self {
            Self::Claude => claude::dialog_answer(dialog, given),
        }
    }

    /// What it means that a hook of it was told `input`. `None` when that changes nothing, or cannot be read.
    pub fn read_hook(self, input: &str) -> Option<AgentEvent> {
        match self {
            Self::Claude => claude::read_hook(input),
        }
    }
}
