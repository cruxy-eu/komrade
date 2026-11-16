use crate::{Mesh, MeshOpts, NetError};
use exn::Result;
use iroh::tls::CaTlsConfig;
use iroh::{RelayMap, RelayMode, RelayUrl};

/// A relay inside this process, so tests pair machines for real, through a
/// relay, without touching the network.
pub struct Testnet {
    relay_map: RelayMap,
    relay_url: RelayUrl,
    /// The relay; it stops when this is dropped.
    _server: Box<dyn std::any::Any + Send + Sync>,
}

impl Testnet {
    pub async fn run() -> Self {
        let (relay_map, relay_url, server) = iroh::test_utils::run_relay_server()
            .await
            .expect("a relay runs on localhost");
        Self {
            relay_map,
            relay_url,
            _server: Box::new(server),
        }
    }

    pub fn relay_url(&self) -> String {
        self.relay_url.to_string()
    }

    /// Join this testnet: the mesh of `opts`, with this relay and its
    /// self-signed certificate. `opts.relay_url` should be [`Self::relay_url`].
    pub async fn bind(&self, opts: MeshOpts) -> Result<Mesh, NetError> {
        let relay_map = self.relay_map.clone();
        Mesh::bind_with(opts, |builder| {
            builder
                .relay_mode(RelayMode::Custom(relay_map))
                .ca_tls_config(CaTlsConfig::insecure_skip_verify())
        })
        .await
    }
}
