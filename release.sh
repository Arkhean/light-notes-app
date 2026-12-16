#!/usr/bin/env bash
# Usage: ./release.sh <version>    e.g. ./release.sh 1.2.3
set -euo pipefail

die() { echo "Error: $*" >&2; exit 1; }

[[ $# -eq 1 ]] || die "usage: $0 <version>"
version=$1
tag="v$version"
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$ ]] \
    || die "invalid version: '$version' (expected: X.Y.Z)"

root=$(git rev-parse --show-toplevel 2>/dev/null) || die "not inside a git repository"
cd "$root"
[[ -f Cargo.toml ]] || die "Cargo.toml not found at the repository root"

# Checks, before changing anything
status=$(git status --porcelain)
[[ -z $status ]] || die "there are uncommitted changes:
$status"

branch=$(git symbolic-ref --quiet --short HEAD) || die "detached HEAD"
remote=$(git config "branch.$branch.remote" || echo origin)

git rev-parse -q --verify "refs/tags/$tag" >/dev/null \
    && die "tag $tag already exists locally"
remote_tag=$(git ls-remote --tags "$remote" "refs/tags/$tag") \
    || die "cannot reach '$remote'"
[[ -z $remote_tag ]] || die "tag $tag already exists on '$remote'"

# On failure before the commit, restore the files
tmp=$(mktemp)
committed=0
cleanup() {
    rm -f "$tmp"
    if (( ! committed )); then
        git reset -q HEAD -- . && git checkout -q -- .
    fi
}
trap cleanup EXIT

# Only replace the version in [package] or [workspace.package]
awk -v v="$version" '
    /^[[:space:]]*\[/ { section = ($0 ~ /^[[:space:]]*\[(workspace\.)?package\][[:space:]]*(#.*)?\r?$/) }
    section && !done && /^[[:space:]]*version[[:space:]]*=[[:space:]]*"/ {
        sub(/"[^"]*"/, "\"" v "\""); done = 1
    }
    { print }
    END { exit !done }
' Cargo.toml > "$tmp" || die "version field not found in Cargo.toml"
cat "$tmp" > Cargo.toml   # keeps file permissions

git diff --quiet && die "version is already $version"

# Update Cargo.lock if it is tracked
if git ls-files --error-unmatch Cargo.lock >/dev/null 2>&1; then
    cargo update --workspace --quiet
fi

git add -u
git commit -q -m "chore: release $version"
committed=1
git tag -a "$tag" -m "Version $version"

git push --atomic "$remote" HEAD "refs/tags/$tag" \
    || die "push rejected; the commit and tag remain local"

echo "Version $version released to $remote ($branch)"
