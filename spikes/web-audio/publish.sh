#!/usr/bin/env bash
# Puts out/ on the gh-pages branch, which GitHub Pages serves: those files and
# nothing else. Run ./build.sh first; it checks what's in there.
set -euo pipefail
cd "$(dirname "$0")"
export GIT_INDEX_FILE=$(mktemp -u)
add() { git update-index --add --cacheinfo "100644,$1,$2"; }
for f in out/*; do add "$(git hash-object -w "$f")" "$(basename "$f")"; done
add "$(git hash-object -w --stdin </dev/null)" .nojekyll
tree=$(git write-tree)
unset GIT_INDEX_FILE
git fetch -q origin gh-pages
commit=$(git commit-tree "$tree" -p FETCH_HEAD -m "The sound test page (M6b piece 1): a test, not the studio

Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>")
git push -q origin "$commit:refs/heads/gh-pages"
git ls-tree --full-tree -r --name-only "$tree" | xargs echo "published:"
