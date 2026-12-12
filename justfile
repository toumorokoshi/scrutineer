# Scrutineer task runner

default:
    @just --list

build:
    cargo build --workspace

test:
    cargo test --workspace

lint:
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings

format:
    cargo fmt --all

fix:
    cargo fmt --all
    cargo clippy --workspace --all-targets --fix --allow-dirty --allow-staged --allow-no-vcs

setup-toolchain:
    cd toolchain && npm install

install:
    cargo install --path crates/scrutineer-cli
    scrutineer compile
