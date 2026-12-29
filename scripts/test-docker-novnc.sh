#!/usr/bin/env bash
# Checks the runtime image in noVNC mode, from the outside: the keyboard (real VNC key events) in a game and in the
# library, then ten `docker stop` / `docker start` and one start after `docker kill`.
#   scripts/test-docker-novnc.sh <image>
# The game is the mock core (tests/mock-core), built in the pinned build image of docker/runtime/Dockerfile.
# Env: RESTARTS (default 10).
# Publishes no port, and the containers get no network where the image is under test. The build image is pulled if the
# daemon does not have it (buildx keeps its own copy elsewhere).
# Exit code: 0 if every check passed, 1 if one failed, 2 if the check could not run (usage, build image).
# Runs with bash 3.2 (macOS) too.
set -euo pipefail

image=${1:-}
[[ -n $image ]] || { echo "usage: test-docker-novnc.sh <image>" >&2; exit 2; }
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
name="emu-novnc-test-$$"
restarts=${RESTARTS:-10}
cc_image=$(sed -n 's/^FROM \(rust@sha256:[0-9a-f]*\) AS build$/\1/p' "$root/docker/runtime/Dockerfile")
[[ -n $cc_image ]] || { echo "no build image found in docker/runtime/Dockerfile" >&2; exit 2; }
tmp="$(mktemp -d)"
failures=0

cleanup() {
    local c
    for c in game library; do
        docker rm -f -v "$name-$c" >/dev/null 2>&1 || true
        docker volume rm -f "$name-$c" >/dev/null 2>&1 || true
    done
    rm -rf "$tmp"
}
trap cleanup EXIT
trap 'exit 130' INT TERM

fail() { # container message
    failures=$((failures + 1))
    echo "FAIL: $2" >&2
    echo "--- last lines of docker logs $1" >&2
    docker logs --tail 8 "$1" 2>&1 | sed 's/^/    /' >&2 || true
}

running() { [[ $(docker inspect -f '{{.State.Running}}' "$1") == true ]]; }

probe() { # container args...
    local c=$1
    shift
    docker exec -i "$c" python3 -I - "$@" <"$root/scripts/rfb-probe.py"
}

create() { # container emu-rust args...
    local c=$1
    shift
    docker create --name "$c" --network none -e EMU_DISPLAY=novnc -v "$c:/data" "$image" "$@" >/dev/null
}

# F2 in a game writes a save state: press it until the file shows up.
check_game() { # label
    local c="$name-game" end=$((SECONDS + 20))
    if running "$c"; then
        docker exec "$c" find /data/states -mindepth 1 -delete 2>/dev/null || true
    fi
    while ((SECONDS < end)); do
        if ! running "$c"; then
            fail "$c" "$1: the container stopped (emu-rust did not stay up)"
            return 0
        fi
        probe "$c" key 0xffbf >/dev/null 2>&1 || true # F2
        if docker exec "$c" sh -c 'find /data/states -type f | grep -q .' 2>/dev/null; then
            echo "ok: $1: F2 saved a state"
            return 0
        fi
        sleep 0.5
    done
    fail "$c" "$1: F2 saved no state in 20 s (the keyboard does not reach emu-rust)"
}

echo "== mock core ($cc_image)"
# A passing failure of Docker Hub must not block a release.
if ! docker image inspect "$cc_image" >/dev/null 2>&1; then
    for wait in 5 15 30 0; do
        docker pull -q "$cc_image" && break
        if ((wait == 0)); then
            echo "CANNOT RUN THE CHECK: the build image $cc_image could not be pulled (4 attempts)." >&2
            echo "The image under test was not checked." >&2
            exit 2
        fi
        echo "pull failed, retrying in $wait s" >&2
        sleep "$wait"
    done
fi
docker run --rm -i "$cc_image" sh -c 'cat >/tmp/mock.c &&
    cc -shared -fPIC -O1 -std=c99 -o /tmp/mock.so /tmp/mock.c && cat /tmp/mock.so' \
    <"$root/tests/mock-core/mock_core.c" >"$tmp/mock_core.so"
printf 'mock content' >"$tmp/mock.bin"
chmod 644 "$tmp/mock_core.so" "$tmp/mock.bin"

echo "== library"
create "$name-library"
# No first-run wizard. Written from inside, so that the file belongs to the image's user.
docker run --rm --network none -v "$name-library:/data" --entrypoint sh "$image" \
    -c 'printf "[ui]\nwizard_done = true\n" >/data/config.toml'
docker start "$name-library" >/dev/null
if out=$(probe "$name-library" search 2>&1); then
    echo "ok: library: typing shows in the search field"
else
    fail "$name-library" "library: ${out##*$'\n'}"
fi
docker rm -f -v "$name-library" >/dev/null

echo "== game"
create "$name-game" --core /data/cores/mock_core.so --rom /data/roms/mock.bin
docker cp "$tmp/mock_core.so" "$name-game:/data/cores/mock_core.so"
docker cp "$tmp/mock.bin" "$name-game:/data/roms/mock.bin"
docker start "$name-game" >/dev/null
check_game "first start"

for ((i = 1; i <= restarts; i++)); do
    docker stop "$name-game" >/dev/null
    docker start "$name-game" >/dev/null
    check_game "stop/start $i/$restarts"
done

docker kill "$name-game" >/dev/null 2>&1 || true # it may already have stopped by itself
docker start "$name-game" >/dev/null
check_game "start after docker kill"

if ((failures > 0)); then
    echo "== $failures check(s) failed on $image (${SECONDS} s)" >&2
    exit 1
fi
echo "== all checks passed on $image (${SECONDS} s)"
