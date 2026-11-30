#!/usr/bin/env bash
# Runs once when a room's container is created: the craft-i18n data CI uses,
# the locked dependencies (into the shared Cargo cache) and xtask, so the first
# `cargo xtask ci` is faster.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
# shellcheck source=craft-inputs.sh
source scripts/craft-inputs.sh
craft_i18n
rustup target add wasm32-unknown-unknown >/dev/null 2>&1 || true
cargo fetch --locked
cargo build --quiet --package xtask
