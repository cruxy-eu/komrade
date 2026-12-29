//! The fixtures, taken in as the app takes in what a daemon says.

use komrade_hq_mail::{Contact, MailEvent, MailInput, MailState, Shown, fixtures};

#[test]
fn the_fixtures_have_mail_for_the_place_and_for_a_workspace() {
    let now = fixtures::as_of();
    let mut mail = MailState::new();
    let said = mail.handle(MailInput::Mine(fixtures::mine_at(now)), now);
    assert!(matches!(said.as_slice(), [MailEvent::WaitsForMe(waits)] if waits.len() == 1));

    mail.handle(MailInput::InSight(Some(Shown::Place)), now);
    let place = mail.view().list.as_ref().unwrap();
    assert_eq!(place.filters.map(|it| it.count), [2, 1, 4]);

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
