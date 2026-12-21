#!/usr/bin/env bash
# D706: a commit message passes Vale with the Plain rules, like all prose of
# the project (D12). Comment lines and the trailer lines `Refs:` and
# `Signed-off-by:` are not prose, so the check leaves them out. So is the
# Conventional Commits prefix `type(scope):` of the first line.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
if [ ! -f "$root/vale/styles/Plain/Vocabulary.yml" ]; then
    echo "the vale submodule is missing: git submodule update --init"
    exit 1
fi
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
grep -vE '^(#|Refs:|Signed-off-by:)' "$1" |
    sed -E '1s/^[a-z]+(\([^)]*\))?!?: //' > "$tmp/commit-message.md" || true
cd "$root"
vale --config .vale.ini "$tmp/commit-message.md"
