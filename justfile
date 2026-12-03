console_bundle := justfile_directory() / "target/dx/komrade-console/debug/web/public"

# komrade HQ and its features, each with its view
hq_with_views := "--package komrade_hq --package komrade_hq_inbox --package komrade_hq_change --features komrade_hq_inbox/ui,komrade_hq_change/ui"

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
ci: (fmt "--check") checks clippy test

# The rules of docs/specs/architecture/crates.md that the compiler cannot see; name checks to run only those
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
    cargo clippy {{hq_with_views}} --package komrade_hq_theme --all-targets
    cargo test {{hq_with_views}}

# Install komrade with the release console embedded
install: console-release
    cargo install --path komrade --features embed-console

# Install komrade and restart its services on the new binaries: here with the console embedded, or on `host` over ssh without it (`just deploy devbox`)
deploy host="":
    #!/usr/bin/env bash
    set -euo pipefail
    services='
        komrade daemon install
        if [ "$(uname)" = Darwin ]; then
            cargo install --path komrade-menubar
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

# Build the console WASM bundle (debug)
console:
    dx build --package komrade-console --web

# Build the console WASM bundle (release, the one `embed-console` embeds)
console-release:
    dx build --package komrade-console --web --release

# Dev daemon with seeded sessions and an in-memory store, API only
dev-api *args:
    cargo run -p komrade-dev -- {{args}}

# Build the console, then serve it + the dev daemon (default http://127.0.0.1:5667)
dev *args: console
    KOMRADE_ASSETS="{{console_bundle}}" cargo run -p komrade-dev -- {{args}}

# Build the console, then run `komrade daemon` with the console and the orchestrator over your real sessions (default http://127.0.0.1:5667)
run *args: console
    KOMRADE_ASSETS="{{console_bundle}}" cargo run --bin komrade -- daemon --console --orchestrator {{args}}

# Hot-reloading console dev server (UI only — no API; proxies /api to the daemon on :5667)
serve-console:
    dx serve --package komrade-console --web
