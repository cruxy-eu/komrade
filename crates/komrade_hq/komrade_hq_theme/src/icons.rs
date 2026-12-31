//! The icons of the mockup, drawn in the colour of the text around them.

use std::borrow::Cow;

use gpui::{AssetSource, Hsla, SharedString, Styled, Svg, px, svg};

/// One icon of the mockup `docs/specs/pr-review-v2.html`, or one drawn like those.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    PullRequest,
    /// Something to do, on a forge.
    Issue,
    /// Something that is not there, or not known.
    Alert,
    Draft,
    Check,
    Failed,
    Running,
    /// A pull request that has no checks.
    NoChecks,
    Session,
    /// The agent Claude Code.
    Claude,
    /// The ring of what works, which turns.
    Works,
    /// The part that turns of the ring around an agent that works.
    Turn,
    Branch,
    Stack,
    File,
    /// What somebody means to do, written down.
    Plan,
    Folder,
    Chevron,
    ChevronDown,
    Search,
    Filter,
    Refresh,
    /// How things are shown, as Display options.
    Options,
    /// The list at the side of the window.
    Sidebar,
    /// The files at the other side.
    Files,
    /// The code in two columns.
    Columns,
    /// Dismiss what is said.
    Cross,
    /// Make a new one.
    Plus,
    /// The menu of what stands next to it.
    More,
    /// It is the one that is chosen.
    Tick,
    /// A name that I typed.
    Text,
    /// Nothing takes it back.
    Lock,
    /// Messages.
    WalkieTalkie,
    /// What happened, one under the other.
    Journal,
    /// The daemon itself.
    Daemon,
    /// A pull request that was merged.
    Merged,
    /// Something that I am asked.
    Question,
    /// Something else waits for it.
    HoldsUp,
    /// Its agent waits for it.
    StandsStill,
    /// Nothing waits for it.
    CanWait,
    /// Somebody wrote something.
    Comment,
    /// Commits came to it.
    Pushed,
    /// It opens in the browser.
    LeadsOut,
    /// A test for it is missing.
    Test,
    /// It stays as it is.
    Keep,
    /// It needs another name.
    Rename,
    /// It is bad.
    Bad,
    /// It is more than it needs to be.
    Overdone,
    /// It goes.
    Delete,
    /// It belongs somewhere else.
    Move,
    /// I want to see evidence.
    ProveIt,
    /// Take off what is there.
    TakeOff,
    /// I write something myself.
    MyWords,
    /// I say something.
    Voice,
}

/// Every icon, with the path it is asked for by and what it draws.
const ICONS: [(Icon, &str, &[u8]); 54] = [
    (
        Icon::Journal,
        "icons/journal.svg",
        include_bytes!("../assets/icons/journal.svg"),
    ),
    (
        Icon::Daemon,
        "icons/daemon.svg",
        include_bytes!("../assets/icons/daemon.svg"),
    ),
    (
        Icon::Merged,
        "icons/merged.svg",
        include_bytes!("../assets/icons/merged.svg"),
    ),
    (
        Icon::PullRequest,
        "icons/pull-request.svg",
        include_bytes!("../assets/icons/pull-request.svg"),
    ),
    (
        Icon::Issue,
        "icons/issue.svg",
        include_bytes!("../assets/icons/issue.svg"),
    ),
    (
        Icon::Alert,
        "icons/alert.svg",
        include_bytes!("../assets/icons/alert.svg"),
    ),
    (
        Icon::Draft,
        "icons/draft.svg",
        include_bytes!("../assets/icons/draft.svg"),
    ),
    (
        Icon::Check,
        "icons/check.svg",
        include_bytes!("../assets/icons/check.svg"),
    ),
    (
        Icon::Failed,
        "icons/failed.svg",
        include_bytes!("../assets/icons/failed.svg"),
    ),
    (
        Icon::Running,
        "icons/running.svg",
        include_bytes!("../assets/icons/running.svg"),
    ),
    (
        Icon::NoChecks,
        "icons/no-checks.svg",
        include_bytes!("../assets/icons/no-checks.svg"),
    ),
    (
        Icon::Session,
        "icons/session.svg",
        include_bytes!("../assets/icons/session.svg"),
    ),
    (
        Icon::Claude,
        "icons/claude.svg",
        include_bytes!("../assets/icons/claude.svg"),
    ),
    (
        Icon::Works,
        "icons/works.svg",
        include_bytes!("../assets/icons/works.svg"),
    ),
    (
        Icon::Turn,
        "icons/turn.svg",
        include_bytes!("../assets/icons/turn.svg"),
    ),
    (
        Icon::Branch,
        "icons/branch.svg",
        include_bytes!("../assets/icons/branch.svg"),
    ),
    (
        Icon::Stack,
        "icons/stack.svg",
        include_bytes!("../assets/icons/stack.svg"),
    ),
    (
        Icon::File,
        "icons/file.svg",
        include_bytes!("../assets/icons/file.svg"),
    ),
    (
        Icon::Plan,
        "icons/plan.svg",
        include_bytes!("../assets/icons/plan.svg"),
    ),
    (
        Icon::Chevron,
        "icons/chevron.svg",
        include_bytes!("../assets/icons/chevron.svg"),
    ),
    (
        Icon::ChevronDown,
        "icons/chevron-down.svg",
        include_bytes!("../assets/icons/chevron-down.svg"),
    ),
    (
        Icon::Search,
        "icons/search.svg",
        include_bytes!("../assets/icons/search.svg"),
    ),
    (
        Icon::Options,
        "icons/options.svg",
        include_bytes!("../assets/icons/options.svg"),
    ),
    (
        Icon::Filter,
        "icons/filter.svg",
        include_bytes!("../assets/icons/filter.svg"),
    ),
    (
        Icon::Refresh,
        "icons/refresh.svg",
        include_bytes!("../assets/icons/refresh.svg"),
    ),
    (
        Icon::Sidebar,
        "icons/sidebar.svg",
        include_bytes!("../assets/icons/sidebar.svg"),
    ),
    (
        Icon::Files,
        "icons/files.svg",
        include_bytes!("../assets/icons/files.svg"),
    ),
    (
        Icon::Folder,
        "icons/folder.svg",
        include_bytes!("../assets/icons/folder.svg"),
    ),
    (
        Icon::Columns,
        "icons/columns.svg",
        include_bytes!("../assets/icons/columns.svg"),
    ),
    (
        Icon::Cross,
        "icons/cross.svg",
        include_bytes!("../assets/icons/cross.svg"),
    ),
    (
        Icon::Plus,
        "icons/plus.svg",
        include_bytes!("../assets/icons/plus.svg"),
    ),
    (
        Icon::More,
        "icons/more.svg",
        include_bytes!("../assets/icons/more.svg"),
    ),
    (
        Icon::Tick,
        "icons/tick.svg",
        include_bytes!("../assets/icons/tick.svg"),
    ),
    (
        Icon::Text,
        "icons/text.svg",
        include_bytes!("../assets/icons/text.svg"),
    ),
    (
        Icon::Lock,
        "icons/lock.svg",
        include_bytes!("../assets/icons/lock.svg"),
    ),
    (
        Icon::WalkieTalkie,
        "icons/walkie-talkie.svg",
        include_bytes!("../assets/icons/walkie-talkie.svg"),
    ),
    (
        Icon::Question,
        "icons/question.svg",
        include_bytes!("../assets/icons/question.svg"),
    ),
    (
        Icon::HoldsUp,
        "icons/holds-up.svg",
        include_bytes!("../assets/icons/holds-up.svg"),
    ),
    (
        Icon::StandsStill,
        "icons/stands-still.svg",
        include_bytes!("../assets/icons/stands-still.svg"),
    ),
    (
        Icon::CanWait,
        "icons/can-wait.svg",
        include_bytes!("../assets/icons/can-wait.svg"),
    ),
    (
        Icon::Comment,
        "icons/comment.svg",
        include_bytes!("../assets/icons/comment.svg"),
    ),
    (
        Icon::Pushed,
        "icons/pushed.svg",
        include_bytes!("../assets/icons/pushed.svg"),
    ),
    (
        Icon::LeadsOut,
        "icons/leads-out.svg",
        include_bytes!("../assets/icons/leads-out.svg"),
    ),
    (
        Icon::Test,
        "icons/test.svg",
        include_bytes!("../assets/icons/test.svg"),
    ),
    (
        Icon::Keep,
        "icons/keep.svg",
        include_bytes!("../assets/icons/keep.svg"),
    ),
    (
        Icon::Rename,
        "icons/rename.svg",
        include_bytes!("../assets/icons/rename.svg"),
    ),
    (
        Icon::Bad,
        "icons/bad.svg",
        include_bytes!("../assets/icons/bad.svg"),
    ),
    (
        Icon::Overdone,
        "icons/overdone.svg",
        include_bytes!("../assets/icons/overdone.svg"),
    ),
    (
        Icon::Delete,
        "icons/delete.svg",
        include_bytes!("../assets/icons/delete.svg"),
    ),
    (
        Icon::Move,
        "icons/move.svg",
        include_bytes!("../assets/icons/move.svg"),
    ),
    (
        Icon::ProveIt,
        "icons/prove-it.svg",
        include_bytes!("../assets/icons/prove-it.svg"),
    ),
    (
        Icon::TakeOff,
        "icons/take-off.svg",
        include_bytes!("../assets/icons/take-off.svg"),
    ),
    (
        Icon::MyWords,
        "icons/my-words.svg",
        include_bytes!("../assets/icons/my-words.svg"),
    ),
    (
        Icon::Voice,
        "icons/voice.svg",
        include_bytes!("../assets/icons/voice.svg"),
    ),
];

impl Icon {
    fn path(self) -> &'static str {
        ICONS
            .iter()
            .find(|(icon, _, _)| *icon == self)
            .map_or("", |(_, path, _)| path)
    }

    /// The icon at the size of the mockup, 14 pixels, in `colour`.
    pub fn in_colour(self, colour: Hsla) -> Svg {
        svg()
            .path(self.path())
            .size(px(14.))
            .flex_none()
            .text_color(colour)
    }
}

/// The icons, as the source of the app's assets. They are part of the binary.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS
            .iter()
            .find(|(_, known, _)| *known == path)
            .map(|(_, _, drawing)| Cow::Borrowed(*drawing)))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(_, known, _)| known.starts_with(path))
            .map(|(_, known, _)| SharedString::from(*known))
            .collect())
    }
}
