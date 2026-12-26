#!/usr/bin/env bash
# Offline tests of ci-already-validated.sh: `gh` is replaced by a script serving canned API answers. Needs git and jq.
set -euo pipefail
cd "$(dirname "$0")/.."

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/bin"
cat > "$tmp/bin/gh" <<'EOF'
#!/usr/bin/env bash
case $2 in
    */workflows/ci.yml/runs*) f=$FIXTURES/runs.json ;;
    */jobs*) f=$FIXTURES/jobs.json ;;
    *) exit 1 ;;
esac
[[ -f $f ]] && cat "$f"
EOF
chmod +x "$tmp/bin/gh"

tree=$(git rev-parse 'HEAD^{tree}')
gate='Already validated on a wip branch?'
failures=0

# run JSON_OVERRIDES: one successful wip run of the current tree, merged with the given jq object.
runs() {
    jq -n --arg tree "$tree" "{workflow_runs: [{id: 1, created_at: (now - 86400 | todate), event: \"push\", status: \"completed\", conclusion: \"success\",
        head_branch: \"wip-x\", head_commit: {tree_id: \$tree}, repository: {full_name: \"o/r\"},
        head_repository: {full_name: \"o/r\"}} * $1]}" > "$tmp/runs.json"
}
jobs() {
    jq -n --arg gate "$gate" --arg c "$1" \
        '{total_count: 2, jobs: [{name: $gate, conclusion: "skipped"}, {name: "linux", conclusion: $c}]}' > "$tmp/jobs.json"
}

# expect SKIP NAME [REF]
expect() {
    local got
    : > "$tmp/out"
    PATH="$tmp/bin:$PATH" FIXTURES=$tmp GITHUB_OUTPUT=$tmp/out GITHUB_STEP_SUMMARY='' GITHUB_EVENT_NAME=push \
        GITHUB_REF=${3:-refs/heads/main} GITHUB_REPOSITORY=o/r GITHUB_SHA='' \
        scripts/ci-already-validated.sh > /dev/null 2>&1 || { echo "FAIL $2: non-zero exit"; failures=1; return; }
    got=$(cat "$tmp/out")
    if [[ $got == "skip=$1" ]]; then echo "ok   $2"; else echo "FAIL $2: $got"; failures=1; fi
}

runs '{}'; jobs success; expect true "identical tree"
expect false "wip branch push" refs/heads/wip-x
runs "{created_at: \"$(jq -nr 'now - 6 * 86400 | todate')\"}"; expect true "run of 6 days ago"
runs "{created_at: \"$(jq -nr 'now - 8 * 86400 | todate')\"}"; expect false "run of 8 days ago"
runs '{created_at: "yesterday"}'; expect false "unreadable date"
runs '{created_at: null}'; expect false "missing date"
runs '{head_commit: {tree_id: "0000"}}'; expect false "different tree"
runs '{conclusion: "failure"}'; expect false "failed run"
runs '{conclusion: "cancelled"}'; expect false "cancelled run"
runs '{status: "in_progress", conclusion: null}'; expect false "run in progress"
runs '{head_branch: "main"}'; expect false "run of another branch"
runs '{event: "pull_request"}'; expect false "pull request run"
runs '{head_repository: {full_name: "fork/r"}}'; expect false "fork"
runs '{}'; jobs failure; expect false "a failed job"
jobs skipped; expect false "a skipped job other than the gate"
rm "$tmp/jobs.json"; expect false "API error on jobs"
jobs success; echo '{"message":"Bad credentials"}' > "$tmp/runs.json"; expect false "API error body"
echo 'not json' > "$tmp/runs.json"; expect false "unreadable answer"
rm "$tmp/runs.json"; expect false "API error on runs"
echo '{"workflow_runs":[]}' > "$tmp/runs.json"; expect false "no run"

exit "$failures"
