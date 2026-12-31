#!/usr/bin/env bash
# For a Mac that's only at hand now and then: one line, then leave it alone.
#   scripts/check-mac.sh            about an hour the first time, then minutes
# It fetches what's new, builds, runs what CI can't tell us on a Mac (the C++
# tests with a real window server, the app itself, the sanitizers) and leaves
# one page to send: target/mac-report.txt. It goes on after a failure, changes
# nothing in the checkout but moving it on to the newest main, and sends
# nothing anywhere. Runs on Linux too, to try it out (--here: don't fetch).
set -uo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
report=target/mac-report.txt
mkdir -p target/tmp
out=$(mktemp -d "$PWD/target/tmp/mac.XXXXXX")
trap 'rm -r -- "${out:?}"' EXIT

for tool in git cargo cmake ninja; do
  command -v "$tool" > /dev/null && continue
  echo "$tool is missing. On a Mac: xcode-select --install, https://rustup.rs, then: brew install cmake ninja"
  exit 2
done
if [ "${1:-}" != --here ]; then
  git pull --ff-only --recurse-submodules --quiet || { echo "Couldn't move on to the newest main; see above."; exit 2; }
fi

{
  echo "Backline $(git log -1 --format='%h, %cs')$([ -z "$(git status --porcelain)" ] || echo ', with changes of its own')"
  if [ "$(uname)" = Darwin ]; then
    echo "macOS $(sw_vers -productVersion), $(sysctl -n machdep.cpu.brand_string), $(($(sysctl -n hw.memsize) / 1073741824)) GB"
  else
    uname -srm
  fi
} | tee "$report"

# <name> <command ...>: a line in the report, and of a failure what matters.
part() {
  local name=$1 began=$SECONDS rc
  shift
  echo "… $name" >&2
  "$@" > "$out/log" 2>&1
  rc=$?
  if [ $rc -eq 0 ]; then
    echo "ok    $name ($((SECONDS - began)) s)" | tee -a "$report"
  else
    echo "FAILS $name (exit $rc, $((SECONDS - began)) s)" | tee -a "$report"
    grep -aE "error[:\[]|panicked at|FAIL|found something|crashed in|assertion|^ +(left|right):" "$out/log" |
      awk '!seen[$0]++' | sed "s#$HOME#~#g" | cut -c1-240 | head -25 | sed 's/^/      /' | tee -a "$report"
  fi
  return $rc
}

part "Rust tests" cargo test -q --workspace --no-fail-fast
if part "app builds" bash -c 'cmake -S . -B build -G Ninja -DCMAKE_BUILD_TYPE=Debug && cmake --build build'; then
  part "C++ tests" env BL_ALL=1 scripts/cpp-tests.sh
  app=build/app/Backline_artefacts/Debug/Backline
  [ -d "$app.app" ] && app="$app.app/Contents/MacOS/Backline"
  part "the app, by itself" scripts/smoke.sh "$app"
fi
part "waiting on the audio thread" scripts/sanitize.sh realtime
echo
echo "Done. The page to send: $PWD/$report"
