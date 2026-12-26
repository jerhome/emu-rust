#!/usr/bin/env bash
# Runs one half of the workspace tests (macOS and Windows jobs of ci.yml).
#   scripts/ci-test.sh ui|rest [cargo test options]
# `rest` is "the whole workspace minus the ui half", so a new crate is tested without editing this file, and a crate of
# the ui half that is renamed or removed makes `-p` fail. emu-ui and emu-app stay together: emu-app turns on
# emu-ui/gamepad, which emu-ui alone would not enable.
set -euo pipefail
cd "$(dirname "$0")/.."

UI_CRATES=(emu-ui emu-app)

half=${1:?usage: ci-test.sh ui|rest [cargo test options]}
shift
select=()
case $half in
    ui) for c in "${UI_CRATES[@]}"; do select+=(-p "$c"); done ;;
    rest)
        select=(--workspace)
        for c in "${UI_CRATES[@]}"; do select+=(--exclude "$c"); done ;;
    *) echo "ci-test.sh: unknown half: $half" >&2; exit 2 ;;
esac

exec cargo test --locked "${select[@]}" --no-fail-fast "$@"
