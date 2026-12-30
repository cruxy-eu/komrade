//! The stores in memory pass what every store of review does.

use komrade_review_conformance::{StoresUnderTest, check};
use komrade_review_memory::MemoryStores;

struct InMemory(MemoryStores);

impl StoresUnderTest for InMemory {
    type Stores = MemoryStores;

    async fn new() -> Self {
        Self(MemoryStores::new())
    }

    fn stores(&self) -> &MemoryStores {
        &self.0
    }
}

#[tokio::test]
async fn the_stores_in_memory_pass() {
    check::<InMemory>().await;
}
