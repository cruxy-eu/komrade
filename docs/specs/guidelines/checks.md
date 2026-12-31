# The checks

`cargo xtask` checks the rules of [the crate layout](../architecture/crates.md) and of these guidelines that a machine can decide and the compiler cannot see.
`cargo xtask sans-io` runs one check alone, and `just checks` runs them all.
CI runs each check as a job of its own, so a pull request names the check that failed.

| Check | Fails when |
|---|---|
| `sans-io` | [Sans-IO code](../architecture/crates.md#sans-io-code) is async, or it names a runtime, a socket, the file system, a process, a thread, the system clock, the environment or global randomness, or a feature that does IO is on by default. |
| `dependencies` | A crate has no row in a file of [a group](../architecture/crates.md#the-groups), or two of them, in one file or in two, or one in [the crate layout](../architecture/crates.md) itself. It depends on a workspace crate that its row does not list, or its row lists one that it does not depend on. A listed crate that does not exist yet is a plan, and passes. |
| `boundaries` | A crate of one feature depends on a crate of [another feature](../architecture/crates.md#principles), or a [domain crate](../architecture/crates.md#domain-crates) on a crate that is not below it, or says a domain that is not its own. A feature has no domain crate, or its `_server` does not name its core, or an `_api`, a `_client` or HQ names one that is not open to it. A feature is a directory in `crates/` that holds crates, but for three: the archive, where the features keep things, the control plane, which they are served on, and HQ, the app that shows them. A dependency of its tests alone passes. |
| `marked-roots` | The `save` of a store takes something that is not marked as an [aggregate root](../architecture/crates.md#domain-crates), one of the three roots that a store keeps in parts is not marked, an `impl AggregateRoot` is written by hand, or a marked root derives `Default` or `Deserialize`. |
| `core-owner` | A `pub` method of a [core](sans-io.md#a-core-is-a-state-machine) in a domain crate takes `&mut self` and is not `handle`, or a crate that ships names a core and is not the `_server` of its feature. |
| `workspace-rules` | A crate builds with another edition than 2024, names a dependency without `workspace = true`, or depends on `async-trait`, or a directory under `crates/` holds a crate that is no member of the workspace. |
| `crate-names` | A crate's name does not start with `komrade_` or `kibernetika_` and is not `komrade`, is not in snake case, or is not the name of its directory. A crate lives in the directory of the group its name starts with, or of the group it declares; it may declare only `komrade_sessions` or `komrade_fleet`, the groups that hold crates of other names, and only when its name belongs to no other group. The only crates it lets pass are the 11 hyphenated ones that leave, which it holds as a fixed list. A name on the list that is no crate any more fails too, so the list only shrinks. |
| `wrapped-errors` | An error type holds another error in a field that is not named `error`, its `source()` returns something other than `None`, or it makes another error its source. It also holds the lists of the crates that the error checks let off: see below. |
| `dyn-errors` | Code, a test, a benchmark, an example or an example in a doc comment names `dyn Error`. |
| `exhaustive-errors` | An error type, or a variant of one, is `#[non_exhaustive]`. |
| `error-fields` | An error type has a field without a name, or its field `error` holds something else than an error of a crate of the workspace. |
| `error-messages` | The message of an error leaves out its `error` or its `reason`, or writes it more than once. |
| `error-conversions` | A `From` makes an error type from an error of a library or of the system. |
| `test-support` | A crate that ships builds with a [test-support crate](../architecture/crates.md#test-support-crates), or a crate whose name ends in `_conformance` does not declare itself. |
| `agents-md` | `AGENTS.md` at the root is larger than 12 KB (12,288 bytes), or is not there. What a crate holds belongs in its row, in the file of [its group](../architecture/crates.md#the-groups). |
| `ci-parity` | The CI workflow leaves a check without a job. |

A check reads the names in the code, and not what the code does.
`crate-names` and `test-support` bind every crate of the workspace.
`sans-io` reads every crate: a crate with a row as its row says, and a hyphenated crate as doing IO.
A crate that does IO is read for the modules it declares sans-IO.
`dependencies` covers every crate with a row: the hyphenated crates were written before these rules, and the plan removes them.

The error checks hold every crate but those written before [the error rules](errors.md) that still break them.
`cargo xtask` holds those as two lists that only shrink: the crates that use `exn`, and the older crates that break the rules without it.
A crate that depends on `exn` and is not on the first list fails, and so does a name on either list that is no crate, a crate on the first list that no longer builds with `exn`, and a crate on the second that breaks none of the rules.

`boundaries` knows one crate that [puts operations of several features together](../architecture/crates.md#principles), `komrade_start_api`: it may name the `_api` of each, and no feature may name it.
`boundaries` lets off one dependency, of `komrade_machine` on `komrade_workspaces`, until [step D6](../plan.md#d6-the-old-factory-leaves).
It lets off `komrade_sessions_server` too, which does not name `komrade_session` until it owns the core of [the sessions](../architecture/crates/sessions.md).
Its lists only shrink as well: what is on them and gone fails.

`marked-roots` lets off four roots that a store saves and that are not marked yet, in a list that only shrinks.
A fifth is open, `MailBook`: no `save` takes it itself, so the check does not see it.
What one request writes over several roots, `MailChanges`, is no root, and the check names it as that.

`core-owner` takes a type of a domain crate for a core when it has a `pub fn handle(&mut self, …)`.
It lets off two that change through other methods, `Layouts` of the workspaces and `InboxProjection` of review, and holds that they have one owner all the same.
A new core without a `handle` it does not see.
It lets off `komrade_machine` and `komrade_daemon` too, which name the core of the sessions until `komrade_sessions_server` owns it.
Both lists only shrink.

No other check has an exception for one crate.
Code that needs an async body is not sans-IO, and lives in a crate whose row says so.

The checks live in `xtask/`, which is tooling and not product code.
`cargo xtask --list` prints every check, and CI makes one job of each.

## The macOS job

The window of `komrade_hq` and the views of its features build on macOS alone, so CI lints and tests them in a job of their own, `hq`, on a macOS machine.
GitHub often has no free one, so the job runs only when a change touches something that komrade HQ uses.
`just hq-needed <base>` decides that, on `cargo xtask hq-needed`, in the job on Linux that builds the checks.
It compares a pull request with its base branch, and a push to `main` with the commit before the push.

- What the app uses comes from cargo: the workspace crates that the crates of `just hq-checks` build with, for any system and with any feature, and those that their own tests need.
- A change to `Cargo.lock` counts when a package that the app uses is another one than before.
- A change to the root `Cargo.toml` counts, unless it differs in nothing but its members and its entries for dependencies that no crate of the app names.
- `docs/`, and Markdown outside every crate, do not count.
- Any other file outside the crates counts: the toolchain, a workflow, the justfile.
- The files of `xtask/` that hold this rule count, and the rest of `xtask/` does not.
- When there is no telling, the job runs.

The job `CI`, which branch protection requires, passes when `hq` was skipped for this reason, and fails when `hq` failed or was cancelled.
On `main` it can therefore pass although `hq` did not pass on an earlier push.
So the release workflow runs `just hq-checks` on the tagged commit itself, always, and publishes nothing unless it passes.
A crate of the app that reads a file of `docs/`, or of a crate it does not depend on, would go unseen, so none may.

## Checks to come

| Check | Fails when |
|---|---|
| `mesh-boundary` | A crate other than `komrade_mesh` names iroh. It comes with `komrade_mesh`, in [step F1](../plan.md#f1-one-trust-list). |

A new check joins the list that `cargo xtask --list` prints, from which CI already makes one job for each check.
