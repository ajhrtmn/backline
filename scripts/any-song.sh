#!/usr/bin/env bash
# Random songs through one C++ test, split over several processes, each with
# an empty HOME of its own, and what they found added up. Fails if any did.
#   scripts/any-song.sh "as Tracktion does" [songs, 60] [first seed, 1] [processes, 6]
# BL_BUILD picks the build folder (build-release).
set -uo pipefail
cd "$(dirname "$0")/.."
name=${1:?which test, by a part of its name}
songs=${2:-60} first=${3:-1} parts=${4:-6}
test=${BL_BUILD:-build-release}/tests/cpp/BacklineTests
mkdir -p target/tmp
out=$(mktemp -d "$PWD/target/tmp/any-song.XXXXXX")
trap 'rm -r -- "${out:?}"/home* "${out:?}"/tmp*' EXIT # the logs stay
pids=()
for i in $(seq 0 $((parts - 1))); do
  # The first ones get what doesn't divide evenly.
  from=$((first + songs * i / parts)) to=$((first + songs * (i + 1) / parts))
  mkdir "$out/home$i" "$out/tmp$i"
  HOME="$out/home$i" TMPDIR="$out/tmp$i" BL_SEED=$from BL_SONGS=$((to - from)) "$test" --only "$name" > "$out/$i.log" 2>&1 &
  pids+=($!)
done
bad=0
for i in $(seq 0 $((parts - 1))); do
  wait "${pids[$i]}" || bad=1
  grep -q "^[0-9]* checks" "$out/$i.log" || { bad=1; echo "part $i didn't finish:"; tail -n 3 "$out/$i.log"; }
done
# What each part says of its songs, together: numbers added up, the worst kept.
cat "$out"/*.log | awk '
  / songs, .* silent; / { songs += $1; sound += $3; silent += $7; refused += $11; lines += $13 }
  /^  the worst/ { if (worst == "" || $3 + 0 > worst + 0) worst = $3; wrong += $6 }
  /^  Tracktion took/ { theirs += $3; playing += $5; ours += $10; own += $12; slower += $16; whole += $24 }
  END {
    if (songs) printf "%d songs (%d silent), %.0f s of sound, %d of %d lines refused; the worst %s dB apart, %d wrong\n", songs, silent, sound, refused, lines, worst, wrong
    if (theirs) printf "Tracktion %.0f ms, %.0f of them playing; ours %.0f ms, %.0f of them playing; %d songs took ours longer than Tracktion played, %d longer than its whole render\n", theirs, playing, ours, own, slower, whole
  }'
grep -hE "^  seed [0-9]+, |EXCEPTION" "$out"/*.log | awk 'length > 700 { $0 = substr($0, 1, 700) "…" } { print }' | head -n "${BL_WRONG:-8}"
echo "logs: $out"
[ "$bad" -eq 0 ] && echo "PASS"
exit "$bad"
