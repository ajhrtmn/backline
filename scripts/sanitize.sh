#!/usr/bin/env bash
# The compiler's own hunters, on the code where a mistake is hardest to see:
# what the audio thread runs, and what two threads share. Only failures are
# printed, each with the first of our own lines in it.
#   scripts/sanitize.sh [realtime|thread|address ...]   all three without a word
#
#   realtime  RealtimeSanitizer: anything a function marked `nonblocking` does
#             that may wait (memory, locks, files, the system), on stable Rust
#   thread    ThreadSanitizer: two threads at the same memory with no order
#             between them (needs `rustup toolchain install nightly --component rust-src`)
#   address   AddressSanitizer: memory read or written that isn't ours, or was
#             given back (the same)
# Each has a build folder of its own under target/, so your builds stay warm.
set -uo pipefail
cd "$(dirname "$0")/.."
kinds=("$@")
[ ${#kinds[@]} -gt 0 ] || kinds=(realtime thread address)
host=$(rustc -vV | sed -n 's/^host: //p')
# Crates with an audio thread's half, or `unsafe` shared by threads. No bridge:
# its C++ isn't built this way, and would be blamed for what it can't show.
crates=(-p bl-record -p bl-metrics -p bl-engine)
mkdir -p target/tmp
out=$(mktemp -d "$PWD/target/tmp/sanitize.XXXXXX")
trap 'rm -r -- "${out:?}"' EXIT
export TMPDIR=$out PROPTEST_CASES=${PROPTEST_CASES:-16} BL_PERF_SLACK=${BL_PERF_SLACK:-50} BL_SONGS=${BL_SONGS:-5}
# Without LLVM's own symbolizer a finding is only an address: binutils can name it.
command -v llvm-symbolizer > /dev/null || export ASAN_OPTIONS=${ASAN_OPTIONS:-allow_addr2line=1} LSAN_OPTIONS=${LSAN_OPTIONS:-allow_addr2line=1}
bad=0
for kind in "${kinds[@]}"; do
  case $kind in
    realtime)
      RTSAN_ENABLE=1 CARGO_TARGET_DIR=target/sanitize-realtime \
        cargo test -q -p bl-record --features rtsan --lib --no-fail-fast > "$out/log" 2>&1 ;;
    thread | address)
      # ThreadSanitizer can't follow a standard library it hasn't seen built.
      RUSTFLAGS="-Zsanitizer=$kind" RUSTDOCFLAGS="-Zsanitizer=$kind" CARGO_TARGET_DIR=target/sanitize-$kind \
        cargo +nightly test -q -Zbuild-std --target "$host" "${crates[@]}" --lib --tests --no-fail-fast > "$out/log" 2>&1 ;;
    *) echo "unknown: $kind (realtime, thread, address)"; exit 2 ;;
  esac
  rc=$?
  if [ "$rc" -eq 0 ]; then
    echo "$kind: nothing"
  else
    bad=1
    echo "$kind: found something (exit $rc)"
    grep -aE "ERROR: |WARNING: ThreadSanitizer|SUMMARY|panicked at|^error|--- FAILED|^ +#[0-9]+ .*(bl_|/crates/)" "$out/log" | awk '!seen[$0]++' | cut -c1-240 | head -40
  fi
done
exit $bad
