#!/usr/bin/env bash
# Run Backline's checks in Ubuntu (WSL), where all development happens: the
# git checkout is ~/backline itself (from Windows: \\wsl.localhost\Ubuntu\
# home\<you>\backline). Nothing is copied from Windows any more.
#
#   wsl -d Ubuntu -- bash -lc ~/backline/scripts/wsl-check.sh [fast|full|web]
#     fast  fmt, clippy, tests                     (default)
#     full  fast + performance budgets + web build and its test
#     web   web build and its test only
#     app   the C++ app: build, C++ tests, smoke test (headless, under xvfb)
#     watch rebuild on every save: the web page (an open page on
#           localhost reloads itself) and the same GUI as a native window,
#           which opens on the Windows desktop through WSLg
#     ui    just open the native window once
#     test  cargo test with the rest of the arguments, e.g. `test -p bl-edit`
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

mode=${1:-fast}
if [ "$mode" = test ]; then
  shift
  cargo test "$@"
  exit $?
fi
if [ "$mode" = ui ]; then
  cargo run --release -q -p bl-webui --features window --bin backline-ui
  exit 0
fi
if [ "$mode" = watch ]; then
  # /mnt/c has no change events, so poll: anything newer than the last build.
  stamp=$(mktemp)
  win_pid=
  trap '[ -n "$win_pid" ] && kill "$win_pid" 2>/dev/null; exit 0' INT TERM
  while true; do
    touch "$stamp"
    bash "$0" web 2>&1 | grep -E "error|warning: unused|-->|PASS|FAIL|built" || true
    # The native window: rebuild, then swap the old window for the new one.
    if cargo build --release -q -p bl-webui --features window --bin backline-ui; then
      [ -n "$win_pid" ] && kill "$win_pid" 2>/dev/null
      target/release/backline-ui & win_pid=$!
    fi
    echo "watching $ROOT (Ctrl+C to stop)"
    until [ -n "$(find crates web design -newer "$stamp" -type f -print -quit 2>/dev/null)" ]; do
      sleep 1
    done
  done
fi
if [ "$mode" = app ]; then
  cmake -S . -B build -G Ninja -DCMAKE_BUILD_TYPE=Debug > /dev/null
  # 3 jobs: JUCE and Tracktion units are big, and WSL has about 7 GB by default.
  cmake --build build --parallel "${BL_JOBS:-3}"
  build/tests/cpp/BacklineTests
  BL_SCREENSHOT_DIR=${BL_SCREENSHOT_DIR:-$ROOT/screenshots} \
    xvfb-run -a -s "-screen 0 1600x1000x24" build/app/Backline_artefacts/Debug/Backline --smoke-test
  echo "wsl-check app: PASS (screenshots in ${BL_SCREENSHOT_DIR:-$ROOT/screenshots})"
  exit 0
fi

if [ "$mode" != web ]; then
  cargo fmt --all --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace -q
fi
if [ "$mode" = full ]; then
  BL_PERF_SLACK=${BL_PERF_SLACK:-1} cargo test --release -p bl-project --test perf -- --ignored --nocapture
fi
if [ "$mode" = full ] || [ "$mode" = web ]; then
  want=$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | sed -n 's/^version = "\(.*\)"/\1/p')
  [ "$(wasm-bindgen --version 2>/dev/null | awk '{print $2}')" = "$want" ] \
    || cargo install -q wasm-bindgen-cli --version "$want" --locked
  scripts/build-web.sh
  node web/test/smoke.mjs dist/web
fi
echo "wsl-check $mode: PASS"
