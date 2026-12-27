#!/usr/bin/env bash
# The C++ tests in parts, all at once, each with an empty HOME of its own (so
# settings from another part, or yours, change nothing). Prints what failed.
#   scripts/cpp-tests.sh [parts, default 4]
set -uo pipefail
cd "$(dirname "$0")/.."
parts=${1:-4}
# The parts share the machine, so a speed limit only means something ten times
# over here, as on CI. Real numbers: one budget by itself, optimised.
export BL_PERF_SLACK=${BL_PERF_SLACK:-10}
out=$(mktemp -d)
pids=()
for i in $(seq "$parts"); do
  mkdir "$out/home$i"
  HOME="$out/home$i" build/tests/cpp/BacklineTests --part "$i/$parts" > "$out/$i.log" 2>&1 &
  pids+=($!)
done
bad=0
for i in $(seq "$parts"); do
  # Above 128 it's a signal: 134 an abort, 139 a bad address, 143 somebody's kill.
  wait "${pids[$((i - 1))]}" || { bad=$?; echo "part $i failed, [ "$bad" -eq 0 ] ($out/$i.log):"; }
  grep -E "^  FAIL|^\[ FAIL|EXCEPTION|checks, " "$out/$i.log" || { bad=1; tail -n 20 "$out/$i.log"; }
done
[ "$bad" -eq 0 ]
