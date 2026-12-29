//! The fixtures, taken in as the app takes in what a daemon says.

use komrade_hq_mail::talk::{self, Part, Talk};
use komrade_hq_mail::{Contact, MailEvent, MailInput, MailState, Shown, fixtures};
use komrade_hq_shell::Names;

#[test]
fn the_fixtures_have_mail_for_the_place_and_for_a_workspace() {
    let now = fixtures::as_of();
    let mut mail = MailState::new();
    let said = mail.handle(MailInput::Mine(fixtures::mine_at(now)), now);
    assert!(matches!(said.as_slice(), [MailEvent::WaitsForMe { waits, .. }] if waits.len() == 1));

    mail.handle(MailInput::InSight(Some(Shown::Place)), now);
    let place = mail.view().list.as_ref().unwrap();
    assert_eq!(place.filters.map(|it| it.count), [2, 4]);

    let workspace: komrade_walkie_talkie_api::WorkspaceAddress =
        "platform/0.19/spike".parse().unwrap();
    let answer = Ok(fixtures::listed_at(&workspace, now));
    mail.handle(
        MailInput::InSight(Some(Shown::Workspace(workspace.clone()))),
        now,
    );
    mail.handle(MailInput::Listed { workspace, answer }, now);
    assert_eq!(mail.view().list.as_ref().unwrap().rows.len(), 2);
}

#[test]
fn every_safehouse_of_the_fixtures_can_be_opened() {
    let now = fixtures::as_of();
    let mut mail = MailState::new();
    mail.handle(MailInput::Mine(fixtures::mine_at(now)), now);
    mail.handle(MailInput::InSight(Some(Shown::Place)), now);
    let open = mail.view().open.clone().unwrap();
    assert_eq!(open.waits.len(), 1);

    let messages = fixtures::messages_at(&open.id, now).unwrap();

    let question = messages
        .messages
        .iter()
        .filter_map(|it| it.message.as_ref());
    let question = question.filter(|it| it.asks.as_ref().is_some_and(|it| !it.options.is_empty()));
    let asked: Vec<_> = question.map(|it| it.id.clone()).collect();
    assert_eq!(
        asked, open.waits,
        "the one that waits has something to choose"
    );
    assert_eq!(open.contact, Contact::Connecting);
}

/// What the look of a talk is judged by.
#[test]
fn a_talk_of_the_fixtures_has_three_sides_a_group_and_a_block_of_code() {
    let safehouse = "sh-7f3a9c-802".parse().unwrap();
    let listed = fixtures::messages_at(&safehouse, fixtures::as_of()).unwrap();
    let messages = listed.messages;
    let me = "dev".parse().unwrap();
    let read = || messages.iter().filter_map(|it| it.message.as_ref());
    let names = Names::new(read().flat_map(|it| [&it.from, &it.to]), Some(&me));
    assert!(!names.are_two());
    let talk = Talk {
        messages: &messages,
        names: &names,
        me: Some(&me),
        waited: &Default::default(),
        now: fixtures::as_of(),
        zone: chrono::FixedOffset::east_opt(0).unwrap(),
    };
    let lines = (0..messages.len()).filter_map(|at| talk.line(at));
    let goes_on = lines.filter(|it| it.head.is_none());
    assert_eq!(goes_on.count(), 2, "three in a row have one head");
    let has_code = |body: &str| {
        talk::parts(body)
            .iter()
            .any(|it| matches!(it, Part::Code(_)))
    };
    assert!(read().any(|it| has_code(it.body.as_str())));
}
