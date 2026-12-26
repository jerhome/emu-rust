#!/usr/bin/env bash
# Offline tests of publish-release.sh with a fake `gh` that records the calls. Needs jq and sha256sum.
set -euo pipefail
cd "$(dirname "$0")/.."
script=$PWD/scripts/publish-release.sh

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/bin"
cat > "$tmp/bin/gh" <<'EOF'
#!/usr/bin/env bash
if [[ $2 == view ]]; then
    [[ -z ${VIEW_ERROR:-} ]] || { echo "$VIEW_ERROR" >&2; exit 1; }
    cat "$ASSETS"
elif [[ $2 == download ]]; then
    [[ -f $PUBLISHED ]] && cat "$PUBLISHED"
else
    echo "$*" >> "$CALLS"
    [[ -z ${FAIL_ON:-} || "$*" != ${FAIL_ON}* ]]
fi
EOF
chmod +x "$tmp/bin/gh"

V=1.2.3
L=emu-rust-$V-linux-x86_64.tar.gz M=emu-rust-$V-macos-x86_64.zip W=emu-rust-$V-windows-x86_64.zip S=SHA256SUMS.txt
all=("$L" "$M" "$W" "$S")
failures=0

# assets DRAFT NAME[:STATE]...
assets() {
    local draft=$1 n
    shift
    for n in "$@"; do
        if [[ $n == *:* ]]; then echo "${n%:*} ${n#*:}"; else echo "$n uploaded"; fi
    done | jq -R -s --argjson d "$draft" \
        '{isDraft: $d, assets: [split("\n")[] | select(. != "") | split(" ") | {name: .[0], state: .[1]}]}' \
        > "$tmp/assets.json"
}

# run [PRERELEASE] [VIEW_ERROR]: status in $rc, calls in $tmp/calls.
run() {
    rm -rf "$tmp/dist"; mkdir "$tmp/dist"
    for f in $L $M $W; do echo "$f" > "$tmp/dist/$f"; done
    echo notes > "$tmp/notes.md"
    : > "$tmp/calls"
    rc=0
    PATH="$tmp/bin:$PATH" PUBLISHED=$tmp/published FAIL_ON=${FAIL_ON:-} ASSETS=$tmp/assets.json CALLS=$tmp/calls VIEW_ERROR=${2:-} VERSION=$V \
        PRERELEASE=${1:-true} "$script" "$tmp/dist" "$tmp/notes.md" > "$tmp/log" 2>&1 || rc=$?
}

# expect NAME RC EXPECTED_CALLS
expect() {
    if [[ $rc == "$2" && $(cat "$tmp/calls") == "$3" ]]; then echo "ok   $1"
    else echo "FAIL $1: rc=$rc"; cat "$tmp/calls" "$tmp/log"; failures=1; fi
}

created="release create v$V ${all[*]} --verify-tag --title emu-rust $V --notes-file $tmp/notes.md"
reupload="release upload v$V $L $M $W
release upload v$V $S"
del() { local n; for n in "$@"; do echo "release delete-asset v$V $n --yes"; done; }

run true 'release not found'; expect "no release, pre-release" 0 "$created --prerelease"
run false 'release not found'; expect "no release, final" 0 "$created"
run true 'HTTP 502'; expect "view error: nothing done" 1 ""
# warned PATTERN NAME: the log of the last run has (or, with "!", has not) a warning matching PATTERN.
warned() {
    local want=0 got=0
    [[ $1 == '!' ]] && { want=1; shift; }
    grep -q "::warning::.*$1" "$tmp/log" || got=1
    if [[ $got == "$want" ]]; then echo "ok   $2"; else echo "FAIL $2"; cat "$tmp/log"; failures=1; fi
}

(cd "$tmp" && for f in "$L" "$M" "$W"; do echo "$f" > "$f"; done && sha256sum "$L" "$M" "$W" > published)
assets false "${all[@]}"; run; expect "4 files published: nothing replaced" 0 ""
warned ! . "same checksums: no warning"
echo "0000  $L" > "$tmp/published"
run; expect "4 files published, other checksums: nothing replaced" 0 ""
warned differ "other checksums: warning"
rm "$tmp/published"
run; expect "published checksums unreadable: nothing replaced" 0 ""
warned 'could not be read' "unreadable checksums: warning"
assets false; run; expect "no file published" 0 "$reupload"
assets false $L $S; run; expect "partial: published files removed, whole set uploaded" 0 "$(del $S $L)
$reupload"
assets false $L $M $W; run; expect "checksums missing" 0 "$(del $L $M $W)
$reupload"
assets false $L $M "$W:starter" $S; run; expect "half-uploaded file" 0 "$(del $S $L $M $W)
$reupload"
assets true "${all[@]}"; run; expect "complete draft is published" 0 "release edit v$V --draft=false"
assets true "$L" "$S"; run; expect "incomplete draft: removed, uploaded, published" 0 "$(del "$S" "$L")
$reupload
release edit v$V --draft=false"
assets true "$L"; FAIL_ON="release upload v$V $L" run; expect "failed upload: error, draft not published" 1 "$(del "$L")
release upload v$V $L $M $W"

exit "$failures"
