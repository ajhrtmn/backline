#!/usr/bin/env bash
# Runs the app's --smoke-test: under xvfb on Linux, with a time limit.
#   scripts/smoke.sh <path to Backline> [--classic]
# Linux under xvfb sometimes hangs while JUCE opens its windows (X "BadAtom"
# errors, no window manager) or is killed after the test has passed
# (Dec 20, 2026; see docs/testing.md, known gaps). A run that hangs (124) or
# is killed (137) is retried once, out loud. A test that fails is never
# retried: only a stuck or killed process.
set -u
app="$1"
shift
limit="${BL_SMOKE_TIMEOUT:-300}"
# macOS has no timeout(1) unless coreutils is installed (gtimeout).
limiter=()
if command -v timeout >/dev/null; then limiter=(timeout "$limit")
elif command -v gtimeout >/dev/null; then limiter=(gtimeout "$limit"); fi
# "${limiter[@]+...}": macOS's bash 3.2 calls an empty array unbound under
# `set -u`, and the macOS runners have no timeout(1).
run() {
  if [ "$(uname)" = Linux ]; then
    ${limiter[@]+"${limiter[@]}"} xvfb-run -a -s "-screen 0 1600x1000x24" "$app" --smoke-test "$@"
  else
    ${limiter[@]+"${limiter[@]}"} "$app" --smoke-test "$@"
  fi
}
run; rc=$?
if [ $rc -eq 124 ] || [ $rc -eq 137 ]; then
  echo "smoke test: the app hung or was killed (exit $rc); retrying once (known xvfb/X11 flake)"
  run; rc=$?
fi
exit $rc
