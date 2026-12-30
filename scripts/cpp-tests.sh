#!/usr/bin/env bash
# The C++ tests in parts, all at once, each with an empty HOME of its own (so
# settings from another part, or yours, change nothing). A failure is printed
# the moment it happens, and the other parts stop: fix it, then run them all.
#   scripts/cpp-tests.sh [parts, default 4]
# BL_ALL=1 runs on to the end and shows every failure, as CI does.
set -uo pipefail
cd "$(dirname "$0")/.."
parts=${1:-4}
test=${BL_TESTS:-build/tests/cpp/BacklineTests}
all=${BL_ALL:-${CI:-}}
# The parts share the machine, so a speed limit only means something ten times
# over here, as on CI. Real numbers: one budget by itself, optimised.
export BL_PERF_SLACK=${BL_PERF_SLACK:-10}
# All they write is in one folder on the disk (/tmp may be in memory), and gone
# when they end, whatever way: of a failure only the logs stay.
mkdir -p target/tmp
out=$(mktemp -d "$PWD/target/tmp/cpp-tests.XXXXXX")
pids=()
tidy() {
  local rc=$?
  kill "${pids[@]}" 2>/dev/null
  wait
  if [ "$rc" -eq 0 ]; then rm -r -- "${out:?}"; else rm -r -- "${out:?}"/home* "${out:?}"/tmp*; fi
}
trap tidy EXIT
for i in $(seq "$parts"); do
  mkdir "$out/home$i" "$out/tmp$i"
  HOME="$out/home$i" TMPDIR="$out/tmp$i" "$test" --part "$i/$parts" > "$out/$i.log" 2>&1 &
  pids+=($!)
done
trap 'exit 130' INT TERM

shown=0
show_new() { # failures nobody has seen yet
  local lines
  lines=$(cat "$out"/*.log | grep -cE "^  FAIL|^\[ FAIL|EXCEPTION")
  [ "$lines" -gt "$shown" ] || return 0
  for l in "$out"/*.log; do
    grep -E "^  FAIL|^\[ FAIL|EXCEPTION" "$l" | grep -vxFf "$out/shown" | sed "s/^/part $(basename "$l" .log): /"
    grep -E "^  FAIL|^\[ FAIL|EXCEPTION" "$l" >> "$out/shown"
  done
  shown=$lines
}
: > "$out/shown"

bad=0 left=$parts
while [ "$left" -gt 0 ]; do
  sleep 0.5
  show_new
  for i in $(seq "$parts"); do
    pid=${pids[$((i - 1))]}
    if [ -e "$out/$i.done" ] || kill -0 "$pid" 2>/dev/null; then continue; fi
    # Above 128 it's a signal: 134 an abort, 139 a bad address, 143 somebody's kill.
    wait "$pid"; rc=$?
    : > "$out/$i.done"
    left=$((left - 1))
    show_new
    [ "$rc" -eq 0 ] || { bad=$rc; echo "part $i failed, exit $rc ($out/$i.log):"; }
    grep -E "checks, " "$out/$i.log" || { [ "$bad" -ne 0 ] || bad=1; tail -n 20 "$out/$i.log"; }
  done
  if [ -z "$all" ] && [ "$left" -gt 0 ] && { [ "$shown" -gt 0 ] || [ "$bad" -ne 0 ]; }; then
    sleep 2 # the rest of what that test has to say
    show_new
    kill "${pids[@]}" 2>/dev/null
    wait
    echo "stopped at the first failure (BL_ALL=1 runs them all): $out"
    exit 1
  fi
done
[ "$bad" -eq 0 ] && [ "$shown" -eq 0 ]
