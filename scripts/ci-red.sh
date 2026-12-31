#!/usr/bin/env bash
# What's red on CI, and only that: each failed job with its failed checks and
# tests, a few lines before each. Nothing is left behind.
#   scripts/ci-red.sh [run id ...]   default: the last finished CI run on main and the last nightly
set -euo pipefail
cd "$(dirname "$0")/.."
runs=("$@")
if [ ${#runs[@]} -eq 0 ]; then
  for w in "CI" "Nightly deep tests"; do
    runs+=("$(gh run list --workflow "$w" --branch main --limit 20 --json databaseId,conclusion \
      -q '[.[]|select(.conclusion=="failure" or .conclusion=="success")][0].databaseId // empty')")
  done
fi
mkdir -p target/tmp
out=$(mktemp -d "$PWD/target/tmp/ci-red.XXXXXX")
trap 'rm -r -- "${out:?}"' EXIT
for r in "${runs[@]}"; do
  [ -n "$r" ] || continue
  gh run view "$r" --json displayTitle,conclusion,workflowName -q '"\(.workflowName): \(.conclusion), \(.displayTitle)"'
  gh run view "$r" --json jobs -q '.jobs[]|select(.conclusion=="failure")|"\(.databaseId)\t\(.name)"' > "$out/jobs"
  while IFS=$'\t' read -r id name; do
    echo "== $name"
    gh api --allow-escape-sequences "repos/{owner}/{repo}/actions/jobs/$id/logs" < /dev/null \
      | sed 's/\x1b\[[0-9;]*m//g; s/^[^ ]* //' > "$out/log"
    grep -aE -B2 '^  FAIL |^\[ FAIL|EXCEPTION|smoke test: FAIL|\.\.\. FAILED|^ +FAIL \[|panicked at|^minimal failing|^error(\[|:)|RUSTSEC-.*rustsec' "$out/log" \
      | grep -avE '^--$|Cache miss|^\[  OK|Settings file|Default (Wave|MIDI)' | cut -c1-240 | awk '!seen[$0]++' | head -n 40
  done < "$out/jobs"
done
