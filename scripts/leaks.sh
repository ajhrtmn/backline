#!/usr/bin/env bash
# Memory that's never given back, everywhere: C++ through the compiler's own
# leak finder (all of its tests, nothing rebuilt), Rust by counting bytes.
#   scripts/leaks.sh [rust|cpp]     both without a word
# One line for each place that leaks, biggest first; nothing else. Linux only.
set -uo pipefail
cd "$(dirname "$0")/.."
which=${1:-both}
bad=0

if [ "$which" != cpp ]; then
  # Optimised: in debug egui keeps the name of every id.
  cargo test -q --release -p bl-webui --lib -- memory leaves_nothing leave_nothing < /dev/null > /tmp/bl-leaks-rust.log 2>&1 \
    || { bad=1; grep -E "bytes|^error" /tmp/bl-leaks-rust.log; }
fi

if [ "$which" != rust ]; then
  found=$(ls /usr/lib/gcc/*/*/liblsan.so 2> /dev/null | tail -1)
  [ -n "$found" ] || { echo "no liblsan here: it comes with gcc"; exit 1; }
  out=$(mktemp -d)
  cat > "$out/tests" <<END
#!/usr/bin/env bash
LD_PRELOAD=$found LSAN_OPTIONS="suppressions=$PWD/scripts/leaks.allow:print_suppressions=0:exitcode=0:log_path=$out/leak" exec $PWD/build/tests/cpp/BacklineTests "\$@"
END
  chmod +x "$out/tests"
  BL_TESTS="$out/tests" scripts/cpp-tests.sh > "$out/tests.log" 2>&1 || { bad=1; tail -5 "$out/tests.log"; }
  # Each leak's size and the first of our own functions that led to it.
  cat "$out"/leak.* 2> /dev/null | awk '
    /leak of [0-9]+ byte/ { size = $4; where = ""; next }
    /^ *#[0-9]+ / && size && !where && / bl::|bl_|\/crates\/|Backline/ { $1 = $2 = $3 = ""; where = $0 }
    /^$/ && size { sum[where ? where : " (only in libraries)"] += size; size = 0 }
    END { for (w in sum) print sum[w] " bytes:" w }' | sort -rn > "$out/found"
  if [ -s "$out/found" ]; then bad=1; cut -c1-200 "$out/found" | head -40; echo "all of it: $out"; else rm -r "$out"; fi
fi
[ "$bad" -eq 0 ] && echo "leaks: none"
exit "$bad"
