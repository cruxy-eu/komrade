## What it does

The warehouse has no feed, so a client that wants to know when an order is whole asks for it again and again.
This one asks **once a second**, for the orders that are still open, and hands each new parcel to `Order::take`.

- It asks for 50 orders at a time, the oldest first.
- An order that was closed is not asked for any more.
  - Also when the warehouse still lists it.
- A warehouse that does not answer is asked again after 2, 4 and 8 seconds.

## How it was tried

1. Three warehouses that answer late, each with 200 open orders.
2. One that answers with the same parcel twice.
3. One that is gone for a minute.

| Warehouse | Orders | Asked for | Late |
|---|---:|---:|---|
| north | 200 | 812 | 3 |
| south | 200 | 804 | none |
| the one that is gone | 200 | 611 | 200, for a minute |

```rust
let open = orders.iter().filter(|order| order.is_open()).take(50);
for order in open {
    self.warehouse.ask(order.number, order.revision, Duration::from_secs(1)).await?;
}
```

> Can it wait until the feed of the warehouse is there?

It cannot: the feed comes with the next version of the warehouse, and [nobody knows when that is](https://example.com/warehouse/feed).

## What is left

- [x] It stops when the last order is closed.
- [ ] The time between two questions is a setting.
- [ ] The metric for the late answers, see #101.

<img width="600" alt="How long each warehouse took" src="https://example.com/charts/late.png?from=monday&amp;to=friday">
