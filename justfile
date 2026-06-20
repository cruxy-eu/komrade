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
