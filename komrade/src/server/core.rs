use komrade_api_server::ServerOps;
use komrade_core::{Client, DefaultContext};

/// Production `ServerOps` adapter holding a live core client.
///
/// `client` is unused until the first data endpoint lands; it is held here
/// so real `ServerOps` methods can call core's blocking use cases via
/// `tokio::task::spawn_blocking(move || self.client. …)`.
pub struct CoreServer {
    #[allow(dead_code)]
    client: Client<DefaultContext>,
}

impl CoreServer {
    pub fn new(client: Client<DefaultContext>) -> Self {
        Self { client }
    }
}

impl ServerOps for CoreServer {}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send<T: Send>() {}
    fn assert_sync<T: Sync>() {}

    #[test]
    fn core_server_is_send_and_sync() {
        assert_send::<CoreServer>();
        assert_sync::<CoreServer>();
    }
}
