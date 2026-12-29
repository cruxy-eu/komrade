# The crates of questions

In `crates/komrade_questions/`.
See [questions](../../domains/questions.md).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_questions` | The [questions](../../domains/questions.md) that agents ask me, as a state machine: which are open and where each can be answered, which answer counts, how one ended, and which agents stand still in their terminals without one. It declares the contract `Askers`, which says whether somebody still asks. No question is lost: what is not known closes none. | `komrade_kernel`, `komrade_text` |
