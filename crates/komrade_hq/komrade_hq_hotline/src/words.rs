//! What the window says of what waits for me, in words.

use komrade_hq_shell::{Connection, Timestamp};
use komrade_sessions_api::Place;
use komrade_walkie_talkie_api::{Advice, Undoing, Waiting};

use crate::item::{Blocked, Closer, Item, Standing};
use crate::order::Group;
use crate::state::{Left, NoTextYet, NotKnown, RowView};

pub const SILENCE: &str = "Radio silence";
pub const NOTHING_WAITS: &str = "Nothing waits for you, Komrade.";
pub const GO_BACK: &str = "Go back";
pub const NEW_VERSION: &str = "asked anew";
pub const CUT: &str = "There is more in its safehouse.";
pub const TEXT_ON_ITS_WAY: &str = "Its text is on its way.";
pub const NO_TEXT: &str = "The daemon does not say its text here.";

pub fn group(group: Group) -> &'static str {
    match group {
        Group::DecideHere => "Decide here",
        Group::CloserLook => "Need a closer look",
        Group::WentOnWithoutMe => "Went on without you",
        Group::JustCame => "Just came",
    }
}

/// Why a row takes no answer.
pub fn closer(closer: Closer) -> &'static str {
    match closer {
        Closer::Final => "It cannot be undone",
        Closer::NothingToChooseFrom => "It has nothing to choose from",
        Closer::Escalation => "It wants you to act",
        Closer::Permission => "It asks for a permission in its terminal",
        Closer::NotUnderstood => "It says more than this version shows",
    }
}

/// Where the session is that asks for a permission.
pub fn who_is_blocked(blocked: &Blocked) -> String {
    match &blocked.place {
        Place::Workspace { workspace } => format!("{}@{workspace}", blocked.name),
        Place::Home { komrade } => komrade.to_string(),
        Place::Free => blocked.name.clone(),
    }
}

/// The question of `item`, on one line.
pub fn title(item: &Item) -> String {
    match item.question() {
        Some(question) => {
            let subject = question.subject.as_ref();
            on_one_line(subject.unwrap_or(&question.body).as_str())
        }
        None => "It waits for a permission".to_owned(),
    }
}

/// What the question says next to its title, on one line, or none when that is all.
pub fn text(question: &Waiting) -> Option<String> {
    question.subject.as_ref()?;
    let text = on_one_line(question.body.as_str());
    (!text.is_empty()).then_some(text)
}

/// Whether there is more of its text than the row has.
pub fn more(row: &RowView) -> Option<&'static str> {
    match row.lacks {
        Some(NoTextYet::OnItsWay) => Some(TEXT_ON_ITS_WAY),
        Some(NoTextYet::NobodyHasIt) => Some(NO_TEXT),
        None => row.item.question()?.cut.map(|_| CUT),
    }
}

/// That nobody can say that nothing waits, and what would come of it.
pub fn not_known(what: NotKnown) -> (&'static str, &'static str) {
    match what {
        NotKnown::Mail => ("Asking what waits for you…", ""),
        NotKnown::Sessions => (
            "Nobody says what the sessions do now.",
            "One of them may wait for a permission.",
        ),
    }
}

/// What it says of undoing the answer, when it does not say that it can be undone. That it cannot is why it is not
/// decided on its row, which says so.
pub fn undoing(item: &Item) -> Option<&'static str> {
    let question = item.question()?;
    let asks = question.asks.as_ref().filter(|it| !it.options.is_empty())?;
    match asks.undoing {
        None => Some("It does not say whether that can be undone."),
        Some(Undoing::CanBeUndone | Undoing::Final | Undoing::Unknown) => None,
    }
}

/// Why it recommends nothing, or that it does not say.
pub fn recommends_nothing(advice: Option<&Advice>) -> Option<String> {
    match advice {
        Some(Advice::Recommends { .. }) => None,
        Some(Advice::NoPreference { why }) => {
            Some(komrade_hq_shell::words::recommends_nothing(why.as_str()))
        }
        Some(Advice::Unknown) | None => Some("It does not say what it recommends.".to_owned()),
    }
}

pub fn holds_up(what: &str) -> String {
    format!("Waits for it: {}", on_one_line(what))
}

/// What its agent went on with.
pub fn went_on_with(with: &str) -> String {
    format!("It went on with: {}", on_one_line(with))
}

/// What the one who asks does, at `now`, or nothing when nobody knows.
pub fn standing(standing: Standing, now: Timestamp) -> Option<String> {
    match standing {
        Standing::StandsStill { since } => {
            Some(format!("stands still {}", for_so_long(since, now)))
        }
        Standing::WorksOn => Some("works on".to_owned()),
        Standing::NotKnown => None,
    }
}

/// Why `row` is over.
pub fn left(left: Left) -> &'static str {
    match left {
        Left::Read => "you read it",
        Left::WaitsNoMore => "waits no more",
        Left::NotKnown => "nobody says whether it waits still",
    }
}

/// How long `row` waits at `now`.
pub fn waits(row: &RowView, now: Timestamp) -> String {
    format!("asked {} ago", span(row.since(), now))
}

fn for_so_long(since: Timestamp, now: Timestamp) -> String {
    format!("for {}", span(since, now))
}

fn span(since: Timestamp, now: Timestamp) -> String {
    let minutes = (now - since).num_minutes().max(0);
    match minutes {
        0 => "a moment".to_owned(),
        1..60 => format!("{minutes} min"),
        60..1440 => format!("{} h", minutes / 60),
        _ => format!("{} d", minutes / 1440),
    }
}

/// How many came since nothing waited any more.
pub fn came(so_many: usize) -> String {
    match so_many {
        1 => "1 question came meanwhile".to_owned(),
        _ => format!("{so_many} questions came meanwhile"),
    }
}

/// What the button shows that lists them.
pub fn show(so_many: usize) -> &'static str {
    match so_many {
        1 => "Show it",
        _ => "Show them",
    }
}

/// What the place says over what waits while the stream of my mailbox is not live. `as_of` is when it last was.
pub fn notice(connection: Connection, as_of: Option<&str>) -> Option<String> {
    let why = match connection {
        // Over a daemon that does not serve it, the place says so itself.
        Connection::Live | Connection::NotServed | Connection::NotKnown => return None,
        Connection::Connecting => "Connecting to the daemon.",
        Connection::NoDaemon => "The daemon cannot be asked what waits for you now.",
    };
    Some(match as_of {
        Some(as_of) => format!("{why} What waits is as of {as_of}."),
        None => why.to_owned(),
    })
}

/// `text` on one line.
fn on_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
