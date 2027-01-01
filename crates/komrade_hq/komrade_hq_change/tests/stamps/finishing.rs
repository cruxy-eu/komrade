//! Finishing a review: the strip under the code, what review is asked, and what goes along.

use komrade_control_api::{Change, Revision};
use komrade_hq_change::finishing::words;
use komrade_hq_change::{
    Agents, Along, Finish, FinishingCommand, FinishingStage, FinishingView, Missing, MovedOn,
    OpensOn,
};
use komrade_kernel::WorkspaceAddress;
use komrade_review_api::{ContentChange, FetchFailure, HeadsNow, LastVerdict, ReadState, Verdict};

use super::*;

const ROW: &str = "worktree:/work/greeting";

fn agents(workspace: Option<&str>) -> ChangeInput {
    ChangeInput::Agents(Agents {
        row: RowId::new(ROW),
        workspace: workspace
            .map(|it| WorkspaceAddress::try_from(it.to_owned()).expect("an address")),
        sessions: Vec::new(),
    })
}

/// Changes with the greeting and the stamps `kinds` on it, in a workspace.
fn with(kinds: &[StampKind]) -> Desktop {
    let mut hq = Desktop::in_one_column();
    hq.takes(agents(Some("widgets/greeting")));
    for (at, kind) in kinds.iter().enumerate() {
        hq.clicks(unified(3 + at, 7));
        let events = hq.run(ChangeCommand::Stamp { kind: *kind });
        hq.answered(events);
    }
    hq.run(ChangeCommand::EndSelection);
    hq
}

fn strip(hq: &Desktop) -> FinishingView {
    hq.change.finishing().expect("the strip is open")
}

fn does(hq: &mut Desktop, command: FinishingCommand) -> Vec<ChangeEvent> {
    hq.run(ChangeCommand::Finishing(command))
}

/// Presses `keys` one after the other, and answers nothing.
pub(super) fn press(hq: &mut Desktop, keys: &[&str]) -> Vec<ChangeEvent> {
    let mut events = Vec::new();
    for key in keys {
        let focus = match hq.change.finishing().map(|it| it.stage) {
            Some(FinishingStage::Writing { .. }) => Focus::TextInPlace,
            _ => Focus::Tab,
        };
        let command = hq.change.first_command_for(key, focus);
        let command = command.or_else(|| hq.change.command_for(key, focus));
        events.extend(hq.run(command.unwrap_or_else(|| panic!("`{key}` does something"))));
    }
    events
}

fn types(hq: &mut Desktop, words: &str) {
    let words = WrittenText::new(words);
    does(hq, FinishingCommand::WordsTyped { words });
}

fn finishes(events: &[ChangeEvent]) -> Vec<Finish> {
    let writes = asked(events).into_iter();
    writes
        .filter_map(|write| match write {
            Write::Finish(finish) => Some((**finish).clone()),
            _ => None,
        })
        .collect()
}

fn refused() -> ChangeInput {
    ChangeInput::Written(Err(NotWritten::Refused(DraftError::NotSaved)))
}

fn not_answered() -> ChangeInput {
    ChangeInput::Written(Err(NotWritten::NotAnswered {
        reason: "The daemon went away.".to_owned(),
    }))
}

/// The first message of the stream of the change with other code, as after a push.
fn pushed() -> ChangeMessage {
    message(&GREETING.replace("goodbye", "farewell"), &[])
}

fn counts_as(hq: &mut Desktop, revision: u64, state: ReadState, last_verdict: Option<LastVerdict>) {
    hq.arrives(StreamMessage::Change(Change {
        revision: Revision::new(revision),
        change: ContentChange::HeadsChanged(HeadsNow {
            state: Some(state),
            last_verdict,
            ..HeadsNow::default()
        }),
    }));
}

/// The text of the new line that a push changes.
fn last_line(hq: &Desktop) -> String {
    let diff = hq.files().code.file().expect("one file");
    let cells = diff.hunks.iter().flat_map(|hunk| &hunk.rows);
    format!("{:?}", cells.last().expect("a row"))
}

#[test]
fn an_approval_is_three_keys_and_asks_for_no_word() {
    let mut hq = with(&[]);
    let events = press(&mut hq, &["shift-r"]);
    assert!(events.contains(&ChangeEvent::ReviewOpened));
    assert_eq!(
        strip(&hq).stage,
        FinishingStage::Choosing {
            chosen: None,
            refused: None
        }
    );

    let events = press(&mut hq, &["a"]);
    assert!(
        events.contains(&ChangeEvent::FieldOpened),
        "the cursor is there"
    );
    let events = press(&mut hq, &["enter"]);
    assert!(
        events.contains(&ChangeEvent::FieldLeft),
        "nothing is typed now"
    );
    let [finish] = &finishes(&events)[..] else {
        panic!("one review, and not {events:?}");
    };
    assert_eq!((finish.verdict, &finish.words), (Verdict::Approve, &None));
    assert_eq!(finish.change, change_of());
    let approve = Verdict::Approve;
    assert_eq!(
        strip(&hq).stage,
        FinishingStage::OnItsWay { verdict: approve }
    );

    assert!(
        finishes(&press(&mut hq, &["enter", "r"])).is_empty(),
        "once"
    );
    hq.answered(events);
    assert_eq!(hq.change.finishing(), None);
}

#[test]
fn the_letters_are_the_verdicts_also_on_a_marked_line_and_the_other_keys_stay() {
    let mut hq = with(&[]);
    hq.clicks(unified(3, 7));
    press(&mut hq, &["shift-r"]);
    let why = ChangeCommand::Stamp {
        kind: StampKind::Why,
    };
    assert_eq!(hq.change.first_command_for("w", Focus::Tab), Some(why));
    for (key, verdict) in [
        ("a", Verdict::Approve),
        ("r", Verdict::RequestChanges),
        ("c", Verdict::Comment),
    ] {
        press(&mut hq, &[key]);
        assert_eq!(strip(&hq).stage.verdict(), Some(verdict));
        press(&mut hq, &["escape"]);
    }
    press(&mut hq, &["escape"]);
    assert_eq!(hq.change.finishing(), None);
    let rename = ChangeCommand::Stamp {
        kind: StampKind::Rename,
    };
    assert_eq!(hq.change.first_command_for("r", Focus::Tab), Some(rename));
}

#[test]
fn my_words_are_there_when_it_opens_again_and_the_verdict_is_not() {
    let mut hq = with(&[]);
    press(&mut hq, &["shift-r", "r"]);
    types(&mut hq, "The name first, please.");
    press(&mut hq, &["escape", "escape"]);
    assert_eq!(hq.change.finishing(), None);

    press(&mut hq, &["shift-r"]);
    assert_eq!(strip(&hq).words.as_str(), "The name first, please.");
    assert_eq!(strip(&hq).stage.verdict(), None);
    assert!(finishes(&press(&mut hq, &["enter"])).is_empty());

    let [finish] = &finishes(&press(&mut hq, &["c", "enter"]))[..] else {
        panic!("one review");
    };
    let words = finish.words.as_ref().expect("my words go with it");
    assert_eq!(words.text.as_str(), "The name first, please.");
    let logged = format!("{finish:?}");
    assert!(!logged.contains("please"), "no log has them");
}

#[test]
fn my_stamps_go_along_once_the_review_is_kept_and_not_before() {
    let mut hq = with(&[StampKind::Rename, StampKind::Keep]);
    press(&mut hq, &["shift-r", "r"]);
    let to = strip(&hq).along;
    let Along::Stamps { count: 2, to } = to else {
        panic!("two go along, and not {to:?}");
    };
    assert_eq!(to.to_string(), "widgets/greeting");

    let events = press(&mut hq, &["enter"]);
    assert!(
        matches!(asked(&events)[..], [Write::Finish(_)]),
        "nothing else is asked yet"
    );
    let events = hq.answered(events);
    let asked = asked(&events);
    assert!(
        matches!(
            asked[..],
            [
                Write::Finish(_),
                Write::Take(_),
                Write::Mail(_),
                Write::End(_)
            ]
        ),
        "{asked:?}"
    );
    assert_eq!(said(&events), None);
}

#[test]
fn a_review_that_is_not_kept_sends_nothing() {
    let mut hq = with(&[StampKind::Rename]);
    press(&mut hq, &["shift-r", "r", "enter"]);
    let events = hq.takes(refused());
    assert!(asked(&events).is_empty());
    assert_eq!(said(&events), None, "the strip says it");
    let FinishingStage::Choosing {
        chosen: Some(Verdict::RequestChanges),
        refused: Some(reason),
    } = strip(&hq).stage
    else {
        panic!("I can finish it again");
    };
    assert_eq!(reason, "It could not be kept, so it was not done.");

    let [again] = &finishes(&press(&mut hq, &["enter"]))[..] else {
        panic!("one review");
    };
    assert_eq!(again.request, 2, "nothing was made with the first one");
}

#[test]
fn stamps_that_nobody_gets_or_that_ask_for_nothing_stay_and_nothing_is_said_of_them() {
    let mut keep = with(&[StampKind::Keep]);
    let mut nobody = with(&[StampKind::Rename]);
    nobody.takes(agents(None));
    for (hq, along) in [
        (&mut keep, Along::Nothing),
        (&mut nobody, Along::Nobody { count: 1 }),
    ] {
        press(hq, &["shift-r", "a"]);
        assert_eq!(strip(hq).along, along);
        let events = press(hq, &["enter"]);
        let events = hq.answered(events);
        assert!(matches!(asked(&events)[..], [Write::Finish(_)]));
        assert_eq!(said(&events), None);
    }
}

#[test]
fn a_stamp_that_i_set_just_before_is_of_the_review() {
    let mut hq = with(&[]);
    hq.clicks(unified(3, 7));
    let stamp = hq.run(ChangeCommand::Stamp {
        kind: StampKind::Bad,
    });
    assert!(finishes(&press(&mut hq, &["shift-r", "r", "enter"])).is_empty());
    let events = hq.answered(stamp);
    assert!(
        matches!(
            asked(&events)[..],
            [
                Write::Add(_),
                Write::Finish(_),
                Write::Take(_),
                Write::Mail(_),
                Write::End(_)
            ]
        ),
        "{events:?}"
    );
}

#[test]
fn what_nobody_answered_is_asked_again_as_it_was() {
    let mut hq = with(&[]);
    press(&mut hq, &["shift-r", "r"]);
    types(&mut hq, "The name first.");
    let first = finishes(&press(&mut hq, &["enter"]));
    hq.takes(not_answered());
    let FinishingStage::NotKnown { reason, head, .. } = strip(&hq).stage else {
        panic!("nobody knows");
    };
    assert_eq!(head, first[0].head);
    assert_eq!(reason, "The daemon went away.");

    // Another verdict or other words could make a second review.
    assert!(finishes(&press(&mut hq, &["a"])).is_empty());
    types(&mut hq, "Something else.");
    hq.arrives(pushed());
    press(&mut hq, &["escape", "shift-r"]);
    let hint = words::hint(&strip(&hq));
    let which = format!("⏎ asks once more for the one of {}.", &head[..7]);
    assert!(
        hint.ends_with(&which),
        "newer code is on the screen: {hint}"
    );
    let again = press(&mut hq, &["enter"]);
    assert_eq!(finishes(&again), first);
    hq.answered(again);
    assert_eq!(hq.change.finishing(), None);
}

#[test]
fn a_toast_says_that_it_was_not_finished_when_the_strip_is_closed_by_then() {
    let mut hq = with(&[]);
    press(&mut hq, &["shift-r", "r"]);
    types(&mut hq, "The name first.");
    press(&mut hq, &["enter", "escape"]);
    assert_eq!(hq.change.finishing(), None);
    let events = hq.takes(refused());
    let toast = said(&events).expect("I am told");
    assert_eq!(toast.title, "The review was not finished");
    assert_eq!(toast.tone, ToastTone::Failed);
    press(&mut hq, &["shift-r"]);
    assert_eq!(strip(&hq).words.as_str(), "The name first.");
}

#[test]
fn the_code_stays_while_the_strip_is_open_and_the_review_is_of_what_i_see() {
    let mut hq = with(&[]);
    counts_as(&mut hq, 100, ReadState::Read, None);
    press(&mut hq, &["shift-r", "r"]);
    types(&mut hq, "The name first.");
    let was = last_line(&hq);
    assert_eq!(strip(&hq).moved_on, None);

    counts_as(&mut hq, 101, ReadState::Unread { new: Some(2) }, None);
    assert_eq!(strip(&hq).moved_on, None, "its code is still to come");
    let StreamMessage::Snapshot(snapshot) = pushed() else {
        panic!("a snapshot");
    };
    let ChangeFiles::Ready(files) = &snapshot.state.files else {
        panic!("it has files");
    };
    let newer = files.head.clone();
    hq.arrives(StreamMessage::Change(Change {
        revision: Revision::new(102),
        change: ContentChange::FilesChanged(snapshot.state.files.clone()),
    }));
    assert_eq!(strip(&hq).moved_on, Some(MovedOn::Commits { count: 2 }));
    assert_eq!(last_line(&hq), was);

    let finish = finishes(&press(&mut hq, &["enter"])).remove(0);
    assert_ne!(finish.head, newer);
    hq.takes(refused());
    does(&mut hq, FinishingCommand::ShowNewer);
    assert_ne!(last_line(&hq), was);
    assert_eq!(strip(&hq).moved_on, None);
    assert_eq!(strip(&hq).words.as_str(), "The name first.");
    let finish = finishes(&does(&mut hq, FinishingCommand::Finish)).remove(0);
    assert_eq!(finish.head, newer);
}

#[test]
fn newer_code_comes_with_its_stamps_when_the_strip_closes() {
    let mut hq = with(&[]);
    press(&mut hq, &["shift-r"]);
    let was = last_line(&hq);
    let place = new(lines(5, 1));
    let of_newer = thread(1, StampKind::Bad, place, Stands::NotSent);
    let patch = GREETING.replace("goodbye", "farewell");
    hq.arrives(message(&patch, &[of_newer]));
    assert_eq!(strip(&hq).moved_on, Some(MovedOn::Somehow));
    assert_eq!((last_line(&hq), hq.stamps().len()), (was.clone(), 0));
    press(&mut hq, &["escape"]);
    assert_ne!(last_line(&hq), was);
    assert_eq!(hq.stamps().len(), 1);
}

#[test]
fn it_closes_when_the_code_is_no_longer_in_front_and_keeps_my_words() {
    let mut hq = with(&[]);
    press(&mut hq, &["shift-r", "c"]);
    types(&mut hq, "Later.");
    hq.run(ChangeCommand::ToggleOverview);
    assert_eq!(hq.change.finishing(), None);
    assert!(!hq.change.can_be_reviewed());
    hq.run(ChangeCommand::ToggleOverview);
    assert_eq!(hq.change.finishing(), None);
    press(&mut hq, &["shift-r"]);
    assert_eq!(strip(&hq).words.as_str(), "Later.");

    let another = ChangeRef {
        branch: "feature/other".to_owned(),
        ..change_of()
    };
    hq.run(ChangeCommand::OpenChangesOn {
        opens_on: OpensOn::AllFiles,
    });
    hq.takes(ChangeInput::Show {
        subject: Subject::one(RowId::new("worktree:/work/other"), another),
        by: SelectedBy::Me,
    });
    assert_eq!(hq.change.finishing(), None);
}

#[test]
fn my_verdict_from_before_is_said_and_this_one_takes_its_place() {
    let mut hq = with(&[]);
    let before = LastVerdict {
        verdict: Verdict::RequestChanges,
        head: "1".repeat(40),
        at: Timestamp::UNIX_EPOCH,
        since: komrade_review_api::SinceVerdict::Nothing,
    };
    counts_as(&mut hq, 100, ReadState::Read, Some(before.clone()));
    press(&mut hq, &["shift-r"]);
    assert_eq!(strip(&hq).before.as_ref(), Some(&before));
    let now = Timestamp::UNIX_EPOCH + std::time::Duration::from_secs(20 * 60);
    assert_eq!(
        words::before(&before, now),
        "You requested changes 20 minutes ago. What you finish now takes its place."
    );
}

#[test]
fn a_refusal_of_words_alone_leaves_them_to_be_sent_again() {
    let mut hq = with(&[]);
    let events = press(&mut hq, &["shift-r", "c", "enter"]);
    hq.answered(events);
    let hint = words::hint(&strip(&hq));
    assert_eq!(
        hint,
        "The review was not finished. Only an approval says enough without a word. Write one, or put a stamp on the code."
    );
}

#[test]
fn what_was_said_of_my_stamps_is_kept_when_the_change_goes_back_to_what_i_see() {
    let mut hq = with(&[]);
    press(&mut hq, &["shift-r"]);
    let files = |message: ChangeMessage| match message {
        StreamMessage::Snapshot(snapshot) => ContentChange::FilesChanged(snapshot.state.files),
        other => panic!("a snapshot, and not {other:?}"),
    };
    let stamp = thread(1, StampKind::Bad, new(lines(5, 1)), Stands::NotSent);
    let said = [
        files(pushed()),
        ContentChange::ThreadsChanged {
            threads: Threads::Ready {
                threads: vec![stamp],
            },
        },
        files(message(GREETING, &[])),
    ];
    for (at, change) in said.into_iter().enumerate() {
        hq.arrives(StreamMessage::Change(Change {
            revision: Revision::new(100 + at as u64),
            change,
        }));
    }
    assert_eq!(strip(&hq).moved_on, None);
    assert_eq!(hq.stamps().len(), 1);
}

#[test]
fn enter_finishes_also_from_the_verdicts_once_i_chose_one() {
    let mut hq = with(&[]);
    let events = press(&mut hq, &["shift-r", "a", "escape", "enter"]);
    assert_eq!(finishes(&events).len(), 1);
}

#[test]
fn a_stamp_that_i_set_while_the_review_is_on_its_way_waits_until_the_others_went() {
    let mut hq = with(&[StampKind::Rename]);
    let finish = press(&mut hq, &["shift-r", "r", "enter"]);
    let before = strip(&hq).along;
    hq.clicks(unified(4, 7));
    press(&mut hq, &["b"]);
    assert_eq!(strip(&hq).along, before, "it is of the next review");
    let events = hq.answered(finish);
    assert!(
        matches!(
            asked(&events)[..],
            [
                Write::Finish(_),
                Write::Take(_),
                Write::Mail(_),
                Write::End(_),
                Write::Add(_)
            ]
        ),
        "{events:?}"
    );
}

#[test]
fn a_stamp_of_another_hq_on_newer_code_goes_along_and_is_counted() {
    let mut hq = with(&[]);
    press(&mut hq, &["shift-r", "a"]);
    let theirs = thread(1, StampKind::Bad, new(lines(5, 1)), Stands::NotSent);
    let patch = GREETING.replace("goodbye", "farewell");
    hq.arrives(message(&patch, &[theirs]));
    let along = strip(&hq).along;
    assert!(matches!(along, Along::Stamps { count: 1, .. }), "{along:?}");
    let events = press(&mut hq, &["enter"]);
    let events = hq.answered(events);
    assert!(
        matches!(asked(&events)[..], [Write::Finish(_), Write::Take(_), ..]),
        "{events:?}"
    );
}

#[test]
fn a_stamp_that_review_has_not_answered_is_not_counted_as_none() {
    let mut hq = with(&[]);
    hq.clicks(unified(3, 7));
    let kind = StampKind::Bad;
    let stamp = hq.run(ChangeCommand::Stamp { kind });
    press(&mut hq, &["shift-r"]);
    assert_eq!(strip(&hq).along, Along::NotKnownYet);
    hq.answered(stamp);
    let along = strip(&hq).along;
    assert!(matches!(along, Along::Stamps { count: 1, .. }), "{along:?}");
}

#[test]
fn code_that_cannot_be_read_any_more_is_not_said_to_have_moved_on() {
    let mut hq = with(&[]);
    press(&mut hq, &["shift-r"]);
    let was = last_line(&hq);
    let reason = FetchFailure::HeadNotFound;
    let files = ChangeFiles::Unavailable {
        head: "1".repeat(40),
        reason,
    };
    hq.arrives(StreamMessage::Change(Change {
        revision: Revision::new(100),
        change: ContentChange::FilesChanged(files),
    }));
    let why = Missing::Unavailable(reason);
    assert_eq!(strip(&hq).moved_on, Some(MovedOn::CannotBeShown { why }));
    assert_eq!(last_line(&hq), was);
    let (says, shows) = words::moved_on(MovedOn::CannotBeShown { why });
    assert!(says.starts_with("Its commits cannot be fetched"), "{says}");
    assert_eq!(shows, None, "nothing is there to show");
}

#[test]
fn the_strip_says_when_a_verdict_needs_words_or_a_stamp() {
    let mut hq = with(&[]);
    press(&mut hq, &["shift-r"]);
    for (key, starts) in [
        ("a", "⏎ finishes, "),
        ("r", "⏎ finishes with words or a new stamp, "),
        ("c", "⏎ finishes with words or a new stamp, "),
    ] {
        press(&mut hq, &[key]);
        for _ in ["in the words", "at the verdicts"] {
            let hint = words::hint(&strip(&hq));
            assert!(hint.starts_with(starts), "{hint}");
            if let FinishingStage::Writing { .. } = strip(&hq).stage {
                press(&mut hq, &["escape"]);
            }
        }
    }
    press(&mut hq, &["c"]);
    types(&mut hq, "Later.");
    assert!(words::hint(&strip(&hq)).starts_with("⏎ finishes, "));
}
