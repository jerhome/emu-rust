#!/usr/bin/env bash
# Full workspace check (Definition of done): fmt, clippy Linux, clippy Windows (gnu), tests, window tests.
#   scripts/check.sh                 all steps, stops at the first failure
#   scripts/check.sh clippy test     only the named steps (fmt | clippy | clippy-win | test | window), in the given order
#   scripts/check.sh --keep-going    run every selected step even after a failure
# Exit code: 0 if every selected step passed, 1 if a step failed, 2 for a usage or environment error.
# window (ignored tests that need a window) is skipped, and reported, if a tool or library it needs is missing.
# Same on jeju and OVH: loads ~/.local/udev/env.sh (jeju) or ~/.local/sysroot/env.sh (OVH) when present.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"   # worktree root (OVH copies have no .git)
ALL_STEPS=(fmt clippy clippy-win test window)
MIN_FREE_GB="${CHECK_MIN_FREE_GB:-15}"

usage() { sed -n '2,7p' "$0" | sed 's/^# \{0,1\}//'; }
die() { echo "check.sh: $*" >&2; exit 2; }

keep_going=0 steps=()
while [ $# -gt 0 ]; do
    case "$1" in
        -h|--help) usage; exit 0 ;;
        -k|--keep-going) keep_going=1 ;;
        fmt|clippy|clippy-win|test|window) steps+=("$1") ;;
        *) usage >&2; die "unknown argument: $1" ;;
    esac
    shift
done
[ ${#steps[@]} -gt 0 ] || steps=("${ALL_STEPS[@]}")

# Environment files are not ours: they may read unset variables.
set +u
for f in "$HOME/.local/udev/env.sh" "$HOME/.local/sysroot/env.sh"; do
    if [ -f "$f" ]; then . "$f"; echo "check.sh: environment $f"; break; fi
done
set -u
export CARGO_INCREMENTAL=0
export CARGO_TARGET_DIR="$ROOT/target"
cd "$ROOT"

command -v cargo >/dev/null || die "cargo not found"
needs_build=0
for s in "${steps[@]}"; do [ "$s" = fmt ] || needs_build=1; done
if [ "$needs_build" = 1 ]; then
    # libudev-sys fails late and obscurely without it: fail early instead.
    pkg-config --exists libudev 2>/dev/null || die "libudev.pc not found (no ~/.local/udev/env.sh or sysroot here?): build impossible on this machine"
    mkdir -p "$CARGO_TARGET_DIR"
    free_gb="$(df -Pk "$CARGO_TARGET_DIR" | awk 'NR==2 {print int($4 / 1048576)}')"
    [ "$free_gb" -ge "$MIN_FREE_GB" ] || die "only ${free_gb} GB free under $CARGO_TARGET_DIR (< ${MIN_FREE_GB} GB): build not started"
fi

# Names what the window tests lack on this machine (empty: nothing).
window_missing() {
    local missing=() t lib
    for t in xvfb-run python3; do command -v "$t" >/dev/null || missing+=("$t"); done
    # dlopen, as the tests do: honours LD_LIBRARY_PATH (not checked without python3).
    if command -v python3 >/dev/null; then
        for lib in libXtst.so.6 libxkbcommon-x11.so.0; do
            python3 -I -c 'import ctypes, sys; ctypes.CDLL(sys.argv[1])' "$lib" 2>/dev/null || missing+=("$lib")
        done
    fi
    echo "${missing[*]}"
}

# A step that cannot run here sets skip_reason and returns 0.
run_step() {
    case "$1" in
        fmt) cargo fmt --all -- --check ;;
        clippy) cargo clippy --locked --workspace --all-targets -- -D warnings ;;
        clippy-win)
            rustup target list --installed 2>/dev/null | grep -qx x86_64-pc-windows-gnu \
                || { echo "check.sh: target x86_64-pc-windows-gnu not installed (rustup target add x86_64-pc-windows-gnu)" >&2; return 1; }
            cargo clippy --locked --workspace --all-targets --features emu-app/cli-bin \
                --target x86_64-pc-windows-gnu -- -D warnings ;;
        test)
            # Some tests open an X display (as in CI): use Xvfb when there is no display.
            if [ -z "${DISPLAY:-}" ] && command -v xvfb-run >/dev/null; then
                xvfb-run -a cargo test --locked --workspace --no-fail-fast
            else
                cargo test --locked --workspace --no-fail-fast
            fi ;;
        window)
            local missing
            missing="$(window_missing)"
            if [ -n "$missing" ]; then
                skip_reason="$missing missing"
                echo "check.sh: window SKIPPED, $skip_reason" >&2
                return 0
            fi
            # Always under Xvfb: these tests send key presses to the display.
            xvfb-run -a cargo test --locked -p emu-app --test launch_7z --test shutdown --test launch_witness \
                -- --ignored --test-threads=1 ;;
    esac
}

failed=() passed=() skipped=()
for s in "${steps[@]}"; do
    echo "check.sh: == $s"
    t0=$SECONDS skip_reason=
    if run_step "$s"; then
        if [ -n "$skip_reason" ]; then
            skipped+=("$s ($skip_reason)")
        else
            passed+=("$s ($((SECONDS - t0)) s)")
        fi
    else
        failed+=("$s")
        echo "check.sh: $s FAILED" >&2
        [ "$keep_going" = 1 ] || break
    fi
done

echo "check.sh: passed: ${passed[*]:-none}"
[ ${#skipped[@]} -eq 0 ] || echo "check.sh: skipped: ${skipped[*]}" >&2
if [ ${#failed[@]} -gt 0 ]; then
    echo "check.sh: FAILED: ${failed[*]}" >&2
    exit 1
fi
echo "check.sh: OK"
