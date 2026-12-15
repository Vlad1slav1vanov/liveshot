#!/usr/bin/env bash
set -euo pipefail

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

if [[ ${1:-} == --help ]]; then
    printf 'Usage: %s OWNER/REPO BRANCH\n' "$0"
    exit 0
fi
[[ $# == 2 ]] || fail "Usage: $0 OWNER/REPO BRANCH"
repository=$1
branch=$2
[[ $repository =~ ^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$ && -n $branch ]] || fail "Specify OWNER/REPO and a branch name."
git check-ref-format "refs/heads/$branch" || fail "Invalid branch: $branch"
command -v gh >/dev/null || fail "Install GitHub CLI and sign in with gh auth login."
command -v python3 >/dev/null || fail "Install Python 3.11 or newer."
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."

requested_repository=$repository
repository=$(gh api --method GET "repos/$requested_repository" --jq '.full_name') ||
    fail "Could not read the GitHub repository $requested_repository."
[[ $repository =~ ^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$ ]] ||
    fail "GitHub returned no repository name for $requested_repository."
revision=$(gh api --method GET "repos/$repository/commits" -f "sha=refs/heads/$branch" -f per_page=1 --jq '.[0].sha') ||
    fail "Could not read $repository:$branch."
[[ $revision =~ ^[0-9a-f]{40}$ ]] || fail "GitHub returned no commit for $repository:$branch."
printf 'Building %s:%s at %s. The workflow uses the GitHub branch.\n' "$repository" "$branch" "$revision"

run_id=$(gh api --method POST -H 'X-GitHub-Api-Version: 2026-03-10' \
    "repos/$repository/actions/workflows/ci.yml/dispatches" -f "ref=$branch" --jq '.workflow_run_id') ||
    fail "Could not start Check Liveshot. Check the branch and your Actions permissions."
[[ $run_id =~ ^[0-9]+$ ]] || fail "GitHub did not return a workflow run ID."
run_url="https://github.com/$repository/actions/runs/$run_id"
printf 'Check Liveshot: %s\n' "$run_url"

run_revision=$(gh run view "$run_id" --repo "$repository" --json headSha --jq '.headSha') ||
    fail "Could not read the workflow revision: $run_url"
[[ $run_revision == "$revision" ]] ||
    fail "Branch moved from $revision to $run_revision before dispatch: $run_url"
gh run watch "$run_id" --repo "$repository" --interval 15 --exit-status ||
    fail "Check Liveshot did not succeed: $run_url"

destination="dist/release-preview/$run_id"
mkdir -p -- dist/release-preview
staging=$(mktemp -d -- 'dist/release-preview/.download-XXXXXXXX')
trap 'rm -rf -- "$staging"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
gh run download "$run_id" --repo "$repository" --name release-preview --dir "$staging/bundle" ||
    fail "Could not download release-preview: $run_url"
for file in Cargo.toml CHANGELOG.md; do
    gh api --method GET "repos/$repository/contents/$file" -f "ref=$revision" \
        -H 'Accept: application/vnd.github.raw+json' > "$staging/$file" ||
        fail "Could not read $file at $revision."
done
python3 scripts/release.py verify-preview "$staging/bundle" "$staging" "$repository" "$revision"
mv --no-clobber --no-target-directory -- "$staging/bundle" "$destination"
[[ ! -e $staging/bundle ]] || fail "Output already exists: $destination"
printf 'Verified packages: %s/%s/assets\n' "$PWD" "$destination"
