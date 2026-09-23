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

install:
    cargo install --path komrade

# Build the console WASM bundle (debug)
console:
    dx build --package komrade-console --web

# Bare API server with seeded dev sessions, no console
dimitri *args:
    cargo run --bin dimitri -- {{args}}

# Bare API server with your real sessions, no console
boris *args:
    cargo run --bin komrade -- daemon {{args}}

# Build the console, then serve it + seeded dev sessions (default http://127.0.0.1:8080)
dev *args: console
    KOMRADE_ASSETS="{{console_bundle}}" cargo run --bin dimitri -- {{args}}

# Build the console, then serve it + your real sessions (default http://127.0.0.1:8080)
run *args: console
    KOMRADE_ASSETS="{{console_bundle}}" cargo run --bin komrade -- daemon {{args}}

# Hot-reloading console dev server (UI only — no API; proxies /api to the daemon on :8080)
serve-console:
    dx serve --package komrade-console --web
