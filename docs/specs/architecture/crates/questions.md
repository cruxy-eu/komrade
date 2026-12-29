# The crates of questions

In `crates/komrade_questions/`.
See [questions](../../domains/questions.md).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_questions` | The [questions](../../domains/questions.md) that agents ask me, as a state machine: which are open and where each can be answered, which answer counts, how one ended, and which agents stand still in their terminals without one. It declares the contract `Askers`, which says whether somebody still asks and what a question refers to, `Couriers`, who brings my answer to an agent that no command waits for, and `QuestionStore`, where each is kept from the moment it is asked, and for good once it is over. No question is lost: what is not known closes none. A store in memory is behind the feature `memory`. | `komrade_kernel`, `komrade_text` |
| `komrade_questions_conformance` | What every store of the questions has to do, as one check that the store in memory and the one in the archive both pass. This crate is test support. This crate does IO. | `komrade_questions`, `komrade_kernel` |
| `komrade_questions_api` | What the questions are over the control plane: the feature `questions`, the whole list as live state, the parts of the decision log, and what a session and I ask for. `LeftDialog` is the same as the hooks leave it on disk, until the decision log has how a dialog ended. It also counts what of the list waits for me, so that the menu bar and HQ show the same number. Whatever a client does not know reads as `Unknown`. No `Debug` says what somebody asked or answered. Its tests fix the JSON. | `komrade_control_api`, `komrade_kernel` |
| `komrade_questions_server` | The questions of a daemon: one task asks the sessions whether those who asked still do, whoever waits for an answer waits here, another task saves each question as it is asked, answered and over, and the feature is mounted from it. This crate does IO. | `komrade_questions`, `komrade_questions_api`, `komrade_control_server`, `komrade_control_api`, `komrade_kernel` |
| `komrade_questions_client` | The list, my answer, the decision log, and what a hook or `komrade ask` asks and waits for, for the CLI, the hooks, the menu bar and HQ. This crate does IO. | `komrade_questions_api`, `komrade_control_client`, `komrade_kernel` |
