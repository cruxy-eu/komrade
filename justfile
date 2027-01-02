# The crates of komrade HQ that `hq-checks` tests, those that it lints, and the feature that builds their views
hq_tested := "--package komrade_hq --package komrade_hq_questions --package komrade_hq_inbox --package komrade_hq_change --package komrade_hq_code --package komrade_hq_prose --package komrade_hq_journal --package komrade_hq_mail --package komrade_hq_start --package komrade_hq_terminal"
hq_linted := hq_tested + " --package komrade_hq_theme"
hq_views := "--features komrade_hq_inbox/ui,komrade_hq_change/ui,komrade_hq_journal/ui,komrade_hq_mail/ui,komrade_hq_prose/ui,komrade_hq_questions/ui,komrade_hq_start/ui,komrade_hq_terminal/ui"

default:
    @just --list

build:
    cargo build

release:
    cargo build --release

test *args:
    cargo test --workspace --no-fail-fast {{args}}

fmt *args:
    cargo fmt {{args}}

clippy:
    cargo clippy

lint: (fmt "--check") clippy

check: lint checks test

# Everything CI runs, cheapest first; `.github/workflows/ci.yml` runs each of these recipes as a job
ci: lock (fmt "--check") checks clippy test

# It writes nothing and fetches no crate, only the index. Any other cargo command without `--locked` mends the file silently.
# Whether `Cargo.lock` is what the manifests ask for; a release builds with `--locked`, and stops when it is not
lock:
    cargo update --workspace --locked

# The checks of docs/specs/guidelines/checks.md, of what the compiler cannot see; name checks to run only those
checks *names:
    cargo xtask {{names}}

# komrade HQ, the desktop app; `just hq --fixtures` runs it without a daemon
hq *args:
    cargo run --package komrade_hq -- {{args}}

# Draw the window of komrade HQ into an image, headless: no window opens, and nothing shows on the screen or takes the keys.
# `just hq-screenshot /tmp/hq.png --fixtures --keys j j /`
hq-screenshot file *args:
    cargo run --package komrade_hq --features screenshot -- --screenshot {{file}} {{args}}

# Lint and test komrade HQ with the views of its features, which build on macOS alone; CI runs it there
hq-checks:
    cargo clippy {{hq_linted}} {{hq_views}} --all-targets
    cargo test {{hq_tested}} {{hq_views}}

# It prints `true` or `false`, and why on the standard error; CI runs `hq-checks` only when it does not print `false`.
# Whether what HEAD changes since the commit `base` touches something that komrade HQ uses
hq-needed base:
    @cargo run --quiet --release --package komrade_checks -- hq-needed {{quote(base)}} {{hq_linted}}

# Install komrade
install:
    cargo install --path komrade

# Install komrade, on macOS with HQ and the menu bar item, and restart its services on the new binaries: here, or on `host` over ssh (`just deploy devbox`)
deploy host="":
    #!/usr/bin/env bash
    set -euo pipefail
    services='
        komrade daemon install
        if [ "$(uname)" = Darwin ]; then
            cargo install --path komrade_hq
            # Cargo does not replace the binary of a package with another name: this one was `komrade-menubar`.
            cargo install --path komrade_menubar --force
            komrade menubar install
        fi
    '
    if [ -z "{{host}}" ]; then
        just install
        bash -euc "$services"
        exit
    fi
    # The host builds what is committed here: HEAD is pushed to a checkout
    # it keeps.
    src=.cache/komrade/src
    ssh "{{host}}" "git init -q $src"
    git push -q --force "{{host}}:$src" HEAD:refs/deploy/head
    # Through bash, whatever shell the host logs in with.
    ssh "{{host}}" bash -seu <<EOF
        export PATH="\$HOME/.cargo/bin:\$PATH"
        cd $src
        git checkout -q -f --detach refs/deploy/head
        cargo install --path komrade
        $services
    EOF

# Dev daemon with seeded sessions and an in-memory store (default http://127.0.0.1:5667)
dev *args:
    cargo run -p komrade_dev -- {{args}}

# Run `komrade daemon` with the orchestrator over your real sessions (default http://127.0.0.1:5667)
run *args:
    cargo run --bin komrade -- daemon --orchestrator {{args}}

# ── Releasing (no checks: `just ci` does not run these) ──────────────────────

# The dry run of `cargo update` reads the index again, so a crate yanked since the last fetch is seen.
# Supply chain: advisories, licenses, bans and sources (cargo-deny); the release workflow runs it before it builds.
deny:
    cargo update --dry-run --quiet
    cargo deny check advisories bans licenses sources

# Print the version of the workspace, the one a release tags.
version:
    cargo xtask version

# It reads GITHUB_REF, GITHUB_SHA and GITHUB_REPOSITORY; `--report-only` is the dry run.
# The gate of the release workflow: a tag `v<version>` on a commit of `main` on which CI passed.
release-gate *args:
    cargo xtask release-gate {{args}}
