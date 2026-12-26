#!/usr/bin/env bash
# Gate of ci.yml on a push to main: writes skip=true to $GITHUB_OUTPUT only if the git tree of the pushed commit is the
# tree of a commit whose whole CI succeeded on a wip-* branch of this repository. Any doubt (API error, no such run,
# different tree, a job that did not succeed, a run older than 7 days or with an unreadable date) writes skip=false.
# Always exits 0.
# Env: GITHUB_EVENT_NAME, GITHUB_REF, GITHUB_REPOSITORY, GITHUB_SHA, GH_TOKEN (actions: read).
# Offline tests: scripts/test-ci-already-validated.sh.
set -euo pipefail
cd "$(dirname "$0")/.."

WORKFLOW=ci.yml
# An older run proves nothing: stable Rust and the runner image may have changed since.
MAX_AGE_DAYS=7
# Name of the gate job in ci.yml: the only job allowed to be skipped in the run that validated the tree.
GATE_JOB='Already validated on a wip branch?'

decide() {
    echo "skip=$1" >> "${GITHUB_OUTPUT:-/dev/stdout}"
    echo "::notice title=CI gate::$2"
    [[ -z ${GITHUB_STEP_SUMMARY:-} ]] || echo "$2" >> "$GITHUB_STEP_SUMMARY"
    exit 0
}
run_all() { decide false "Full CI runs: $1."; }

[[ ${GITHUB_EVENT_NAME:-} == push && ${GITHUB_REF:-} == refs/heads/main ]] || run_all "not a push to main"
repo=${GITHUB_REPOSITORY:-}
[[ $repo =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] || run_all "unexpected repository name"
tree=$(git rev-parse --verify --quiet "${GITHUB_SHA:-HEAD}^{tree}") || run_all "tree of the pushed commit unknown"

runs=$(gh api "repos/$repo/actions/workflows/$WORKFLOW/runs?event=push&status=success&per_page=100") \
    || run_all "the list of runs could not be read"
# The tree of each run's head commit comes from the API: the pushed commit is compared with it, never "the last run".
candidates=$(jq -r --arg tree "$tree" --arg repo "$repo" --argjson days "$MAX_AGE_DAYS" '
    .workflow_runs[]
    | select(.event == "push" and .status == "completed" and .conclusion == "success")
    | select(.repository.full_name == $repo and .head_repository.full_name == $repo)
    | select((.head_branch // "") | startswith("wip-"))
    | select(.head_commit.tree_id == $tree)
    | select((now - (.created_at | fromdateiso8601)) <= $days * 86400)
    | .id | numbers' <<< "$runs") || run_all "unreadable list of runs"

for id in $candidates; do
    jobs=$(gh api "repos/$repo/actions/runs/$id/jobs?filter=latest&per_page=100") || continue
    jq -e --arg gate "$GATE_JOB" '
        .total_count == (.jobs | length)
        and any(.jobs[]; .conclusion == "success")
        and all(.jobs[]; .conclusion == "success" or (.name == $gate and .conclusion == "skipped"))' \
        <<< "$jobs" > /dev/null || continue
    decide true "Tree $tree already passed the whole CI on a wip branch (run ${GITHUB_SERVER_URL:-https://github.com}/$repo/actions/runs/$id): tests are not run again."
done

run_all "no fully successful wip-* run of the last $MAX_AGE_DAYS days for tree $tree"
