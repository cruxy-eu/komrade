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

dimitri *args:
    cargo run --bin dimitri -- {{args}}

boris *args:
    cargo run --bin boris -- {{args}}

# Build the console WASM bundle (debug)
console:
    dx build --package komrade-console --web

# Build the console, then run the real server serving it at http://127.0.0.1:8080
run: console
    KOMRADE_ASSETS="{{console_bundle}}" cargo run --bin boris

# Same, but with the seeded dev server (fake sessions, no komrade-core)
run-dev: console
    KOMRADE_ASSETS="{{console_bundle}}" cargo run --bin dimitri

# Hot-reloading console dev server (UI only — no API; use `just run` for the full app)
serve-console:
    dx serve --package komrade-console --web
