#!/usr/bin/env bash
# Prints what a change touches, so checks can skip the rest. Changed files are
# everything that differs from BASE (default: the merge base with origin/main),
# committed or not, plus untracked files. Output, one per line:
#   crate <name>   a workspace crate that changed or depends on one that did
#   all-rust       the workspace manifest, lockfile or cargo config changed
#   app            C++, CMake, third_party or design tokens changed
#   web            the web page or its crates changed
# Usage: scripts/affected.sh [BASE]
set -euo pipefail
cd "$(dirname "$0")/.."

base=${1:-$(git merge-base HEAD origin/main 2>/dev/null || echo HEAD)}
files=$( { git diff --name-only "$base"; git ls-files --others --exclude-standard; } | sort -u)
[ -z "$files" ] && exit 0

affected() {
crates=()
while IFS= read -r f; do
  case "$f" in
    Cargo.toml|Cargo.lock|.cargo/*|rust-toolchain*|deny.toml) echo all-rust ;;
    content/explainers/*) crates+=(bl-explain) ;; # built into it
    crates/*) crates+=("$(echo "$f" | cut -d/ -f2)") ;;
  esac
  case "$f" in
    engine/*|app/*|tests/cpp/*|tests/golden/*|cmake/*|CMakeLists.txt|third_party/*|design/*|crates/bl-bridge/*|crates/bl-canvas/*) echo app ;;
  esac
  case "$f" in
    web/*|crates/bl-web/*|crates/bl-webui/*|scripts/build-web.sh|design/*) echo web ;;
  esac
done <<< "$files"

[ ${#crates[@]} -eq 0 ] && return 0
# A crate's change reaches everything that depends on it, directly or not.
cargo metadata --format-version 1 --no-deps --offline 2>/dev/null | python3 -c '
import json, sys
meta = json.load(sys.stdin)
dirs = {p["manifest_path"].split("/")[-2]: p["name"] for p in meta["packages"]}
users = {}
for p in meta["packages"]:
    for d in p["dependencies"]:
        if d.get("path"):
            users.setdefault(d["name"], set()).add(p["name"])
todo = [dirs[c] for c in sys.argv[1:] if c in dirs]
seen = set()
while todo:
    c = todo.pop()
    if c not in seen:
        seen.add(c)
        todo += users.get(c, ())
for c in sorted(seen):
    print("crate", c)
# The app links the bridge, and the page is built from bl-web and bl-webui.
if "bl-bridge" in seen:
    print("app")
if seen & {"bl-web", "bl-webui"}:
    print("web")
' "${crates[@]}"
}

affected | sort -u
