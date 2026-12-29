# The crates of the Walkie Talkie

In `crates/komrade_walkie_talkie/`.
See [the Walkie Talkie](../../domains/walkie-talkie.md).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_walkie_talkie` | Mail between addresses as a state machine: [messages](../../domains/walkie-talkie.md#message) with their types, mailboxes, [safehouses](../../domains/walkie-talkie.md#safehouse), read state, questions and their answers. Given what a recipient is doing, how a message reaches it and when: now, at a tool boundary, when its turn ends, or later. What is still owed to another machine, and what that machine has confirmed. A request that arrives twice changes nothing. It declares its store, `MailStore`, and asks who can be written to by its contract `Addresses`. It states its [events](../events.md). Behind its feature `memory`, that store in memory. [What is built](../../domains/walkie-talkie.md#what-is-built) says how much of this there is. | `komrade_kernel` |
| `komrade_walkie_talkie_api` | What the Walkie Talkie says over the control plane: the feature `walkie-talkie`, its operations (send, reply, check, ask and wait, hand over from another machine), the mailbox of an address as live state, and where the newest message of a scope is as a subject. Its tests fix the JSON. | `komrade_control_api`, `komrade_kernel` |
| `komrade_walkie_talkie_server` | The one task that owns the mail of a daemon: of the factories it is the hub of, and of the Komrades that live on it. It keeps mail in the store it is handed before anything else, hands it to other machines until they confirm, and mounts the feature. This crate does IO. | `komrade_walkie_talkie`, `komrade_walkie_talkie_api`, `komrade_control_server`, `komrade_control_api`, `komrade_kernel` |
| `komrade_walkie_talkie_client` | A typed facade over `komrade_control_client` for mail. The CLI and `komrade hook` use it. This crate does IO. | `komrade_walkie_talkie_api`, `komrade_control_client`, `komrade_control_api` |
| `komrade_walkie_talkie_listening` | [Listening](../../domains/walkie-talkie.md#listening): going through the messages of a scope as they are sent, and missing none. It says what to show, what to say and what to ask for next, and whoever holds it asks. It is a crate of its own because the CLI and the app both use it, and because the app depends on no client. | `komrade_walkie_talkie_api` |
| `komrade_walkie_talkie_conformance` | What every store of mail does, as one check. This crate is test support. This crate does IO. | `komrade_walkie_talkie`, `komrade_kernel` |
