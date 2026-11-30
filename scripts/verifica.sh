#!/usr/bin/env bash
# The single quality gate for rooms (stanze): the Claude Code stop hook runs it,
# and it is exactly what CI runs (.github/workflows/ci.yml → `cargo xtask ci`):
# fmt, clippy -D warnings, tests, doctests, assets, workflows, layers, wasm —
# with the same craft-i18n Language data CI checks out (scripts/craft-inputs.sh).
# Arguments are passed through, e.g. `scripts/verifica.sh --lint`.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
# shellcheck source=craft-inputs.sh
source scripts/craft-inputs.sh
craft_i18n
exec cargo xtask ci "$@"
