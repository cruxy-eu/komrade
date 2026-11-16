console_bundle := justfile_directory() / "target/dx/komrade-console/debug/web/public"

default:
    @just --list

build:
    cargo build

release:
    cargo build --release

test *args:
    cargo test {{args}}

fmt *args:
    cargo fmt {{args}}

clippy:
    cargo clippy

lint: (fmt "--check") clippy

check: lint test

# Install komrade with the release console embedded
install: console-release
    cargo install --path komrade --features embed-console

# Install komrade and restart its services on the new binaries: here, or on `host` over ssh (`just deploy devbox`)
deploy host="": console-release
    #!/usr/bin/env bash
    set -euo pipefail
    install='
        cargo install --path komrade --features embed-console
        komrade daemon install
        if [ "$(uname)" = Darwin ]; then
            cargo install --path komrade-menubar
            komrade menubar install
        fi
    '
    if [ -z "{{host}}" ]; then
        bash -euc "$install"
        exit
    fi
    # The host builds what is committed here: HEAD is pushed to a checkout it
    # keeps, the console bundle is copied along, as it is built here only.
    src=.cache/komrade/src
    bundle=target/dx/komrade-console/release/web
    ssh "{{host}}" "git init -q $src"
    git push -q --force "{{host}}:$src" HEAD:refs/deploy/head
    tar -C "$bundle" -cf - public | ssh "{{host}}" "mkdir -p $src/$bundle && rm -rf $src/$bundle/public && tar -C $src/$bundle -xf -"
    # Through bash, whatever shell the host logs in with.
    ssh "{{host}}" bash -seu <<EOF
        export PATH="\$HOME/.cargo/bin:\$PATH"
        cd $src
        git checkout -q -f --detach refs/deploy/head
        $install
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

# Build the console, then serve it + the dev daemon (default http://127.0.0.1:8080)
dev *args: console
    KOMRADE_ASSETS="{{console_bundle}}" cargo run -p komrade-dev -- {{args}}

# Build the console, then run `komrade daemon` with the console and the orchestrator over your real sessions (default http://127.0.0.1:8080)
run *args: console
    KOMRADE_ASSETS="{{console_bundle}}" cargo run --bin komrade -- daemon --console --orchestrator {{args}}

# Hot-reloading console dev server (UI only — no API; proxies /api to the daemon on :8080)
serve-console:
    dx serve --package komrade-console --web
