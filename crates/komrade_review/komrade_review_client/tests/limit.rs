//! How long the client waits for a daemon that is silent.

use komrade_control_client::{ControlClient, ControlClientConfiguration, SendError};
use komrade_kernel::ItemNumber;
use komrade_review_client::{ReadItemText, ReviewClient};
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::time::Instant;

#[tokio::test(start_paused = true)]
async fn an_agent_waits_a_little_longer_for_a_text_than_the_forge_gets_and_no_longer() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    // It is connected to, and never answers.
    let _silent = UnixListener::bind(&socket).unwrap();
    let configuration = ControlClientConfiguration::new(socket);
    assert!(configuration.request_timeout > ReviewClient::READ_ITEM_TEXT_LIMIT);
    let review = ReviewClient::new(ControlClient::new(configuration).unwrap());
    let read = ReadItemText {
        repository: "example.com/acme/widgets".parse().unwrap(),
        number: ItemNumber::new(88).unwrap(),
    };

    let asked = Instant::now();
    let error = review.read_item_text(read).await.unwrap_err();

    assert!(matches!(*error, SendError::Unanswered { .. }), "{error:?}");
    // The clock of tokio counts in milliseconds.
    let waited = asked.elapsed().as_secs();
    assert_eq!(waited, ReviewClient::READ_ITEM_TEXT_LIMIT.as_secs());
}
