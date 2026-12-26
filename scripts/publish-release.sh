#!/usr/bin/env bash
# Publishes the GitHub release v$VERSION from DIST (the 3 archives): writes SHA256SUMS.txt, then
#   no release                       creates it;
#   the 4 files already published    changes nothing (a re-run rebuilds archives that differ from the published ones);
#   some files missing               removes the published ones first, then uploads this whole set, SHA256SUMS.txt last,
#                                    so that archives and checksums never come from two builds.
# Delete the GitHub release before pushing a moved tag again: a complete release is never replaced.
# Env: VERSION, PRERELEASE (true|false), GH_TOKEN, GH_REPO. Offline tests: scripts/test-publish-release.sh.
set -euo pipefail

dist=${1:?usage: publish-release.sh DIST NOTES_FILE}
notes=$(cd "$(dirname "${2:?usage: publish-release.sh DIST NOTES_FILE}")" && pwd)/$(basename "$2")
: "${VERSION:?}" "${PRERELEASE:?}"
tag="v$VERSION"
cd "$dist"

archives=("emu-rust-$VERSION-linux-x86_64.tar.gz" "emu-rust-$VERSION-macos-x86_64.zip" "emu-rust-$VERSION-windows-x86_64.zip")
sums=SHA256SUMS.txt

# Exactly the 3 archives: nothing else may be published.
shopt -s nullglob
files=(emu-rust-*)
[[ ${#files[@]} -eq 3 ]] || { echo "::error::expected 3 archives, got ${#files[@]}"; exit 1; }
for f in "${archives[@]}"; do [[ -f $f ]] || { echo "::error::missing $f"; exit 1; }; done
sha256sum -- "${archives[@]}" > "$sums"
cat "$sums"

err=$(mktemp)
trap 'rm -f "$err"' EXIT
if ! release=$(gh release view "$tag" --json assets,isDraft 2> "$err"); then
    # Only a clear "not found" may create: any other error stops here.
    grep -q 'release not found' "$err" || { cat "$err" >&2; exit 1; }
    flags=()
    [[ $PRERELEASE == true ]] && flags+=(--prerelease)
    gh release create "$tag" "${archives[@]}" "$sums" --verify-tag --title "emu-rust $VERSION" \
        --notes-file "$notes" ${flags[@]+"${flags[@]}"}
    exit 0
fi

uploaded=$(jq -r '.assets[] | select(.state == "uploaded") | .name' <<< "$release")
present=$(jq -r '.assets[].name' <<< "$release")
draft=$(jq -r '.isDraft' <<< "$release")
missing=()
for f in "${archives[@]}" "$sums"; do
    grep -qxF -- "$f" <<< "$uploaded" || missing+=("$f")
done

if [[ ${#missing[@]} -eq 0 ]]; then
    echo "::notice::$tag already has its 3 archives and $sums: nothing is replaced."
    # A warning only: rebuilt archives are expected to differ, a moved tag would too.
    if ! published=$(gh release download "$tag" --pattern "$sums" --output - 2> "$err"); then
        echo "::warning::published $sums of $tag could not be read: not compared with this build."
    elif [[ $published != "$(cat "$sums")" ]]; then
        echo "::warning::published checksums of $tag differ from this build. If the tag was moved, delete the GitHub release before pushing the tag again."
    fi
else
    echo "::warning::$tag is incomplete (${missing[*]}): publishing the whole set of this build."
    for f in "$sums" "${archives[@]}"; do
        if grep -qxF -- "$f" <<< "$present"; then gh release delete-asset "$tag" "$f" --yes; fi
    done
    gh release upload "$tag" "${archives[@]}"
    gh release upload "$tag" "$sums"
fi
# A draft left by an interrupted creation is published once its files are complete.
if [[ $draft == true ]]; then gh release edit "$tag" --draft=false; fi
