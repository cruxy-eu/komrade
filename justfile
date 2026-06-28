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
    cargo install --path komrade-cli

# Build the console WASM bundle (debug)
console:
    dx build --package komrade-console --web

# Build the console, then serve it + seeded dev sessions at http://127.0.0.1:8080
dimitri: console
    KOMRADE_ASSETS="{{console_bundle}}" cargo run --bin dimitri

# Build the console, then serve it + your real sessions (default http://127.0.0.1:8080)
run port="8080": console
    KOMRADE_ASSETS="{{console_bundle}}" cargo run --bin boris -- --port {{port}}

# Bare API server with your real sessions, no console
boris *args:
    cargo run --bin boris -- {{args}}

# Hot-reloading console dev server (UI only — no API; proxies /api to boris on :8080)
serve-console:
    dx serve --package komrade-console --web
