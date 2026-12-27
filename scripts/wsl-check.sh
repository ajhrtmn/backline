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
#     ui    build and open the full app, with its sound engine (the Start
#           menu shortcut); a song's folder after it opens that song
#     window  just open the native window once: no engine, no sound
#     test  tests with the rest of the arguments, e.g. `test -p bl-edit`
#     changed [BASE]  only what this change touches (against BASE, default
#           the merge base with origin/main, plus uncommitted and new files):
#           fmt, then clippy and tests for the changed crates and every crate
#           that depends on them; the web check if the page or its crates
#           changed; the app if C++, CMake or the bridge's crates changed.
#           `changed HEAD` checks just the uncommitted work.
#
# Tests run under cargo-nextest when it is installed (BL_NEXTEST=0 to use
# cargo test), plus the doc tests, which nextest can't run.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

run_tests() { # cargo test arguments, e.g. --workspace or -p bl-edit
  if [ "${BL_NEXTEST:-1}" != 0 ] && command -v cargo-nextest > /dev/null; then
    cargo nextest run --cargo-quiet --status-level fail --final-status-level fail \
      --no-tests pass "$@"
    cargo test -q --doc "$@"
  else
    cargo test -q "$@"
  fi
}

mode=${1:-fast}
if [ "$mode" = test ]; then
  shift
  run_tests "$@"
  exit $?
fi
if [ "$mode" = changed ]; then
  touched=$(scripts/affected.sh "${2:-}")
  if [ -z "$touched" ]; then
    echo "wsl-check changed: nothing to check"
    exit 0
  fi
  echo "touched: $(echo "$touched" | sed 's/^crate //' | tr '\n' ' ')"
  if grep -qx all-rust <<< "$touched"; then
    pkgs=(--workspace)
  else
    pkgs=()
    for c in $(sed -n 's/^crate //p' <<< "$touched"); do pkgs+=(-p "$c"); done
  fi
  if [ ${#pkgs[@]} -gt 0 ]; then
    cargo fmt --all --check
    cargo clippy -q "${pkgs[@]}" --all-targets -- -D warnings
    run_tests "${pkgs[@]}"
  fi
  if grep -qx web <<< "$touched"; then bash "$0" web; fi
  if grep -qx app <<< "$touched"; then bash "$0" app; fi
  echo "wsl-check changed: PASS"
  exit 0
fi
if [ "$mode" = ui ] || [ "$mode" = window ]; then
  # The launcher the Start menu shortcut runs: say each step, show cargo's
  # own progress bar while it rebuilds, and keep the window open on errors.
  step() { printf '\n\033[1;35m[%s/3]\033[0m \033[1m%s\033[0m\n' "$1" "$2"; }
  hold() { [ -t 0 ] && read -r -p "$1 Press Enter to close. " _; exit 1; }
  step 1 "Checking for changes in $ROOT"
  if [ -n "$(git status --porcelain 2>/dev/null)" ]; then
    echo "  uncommitted work found: this build includes it"
  fi
  echo "  last commit: $(git log -1 --format='%h %s' 2>/dev/null)"
  step 2 "Building Backline (only what changed; a first build takes a few minutes)"
  if [ "$mode" = window ]; then
    cargo build --release --color always -p bl-webui --features window --bin backline-ui \
      || hold "The build failed (the errors are above)."
    step 3 "Opening the window"
    target/release/backline-ui || hold "Backline closed with an error."
    exit 0
  fi
  # Optimised, and apart from build/, which the tests use. The Rust side
  # first, for the reason under `app` below. One launcher builds at a time:
  # two would write the same files.
  mkdir -p build-release
  exec 9> build-release/.launcher.lock
  if ! flock -n 9; then
    echo "  another window is building it; waiting for that one"
    flock 9
  fi
  { cmake -S . -B build-release -G Ninja -DCMAKE_BUILD_TYPE=RelWithDebInfo > /dev/null \
    && cmake --build build-release --parallel "${BL_JOBS:-2}" --target cargo-build_bl_bridge \
    && cmake --build build-release --parallel "${BL_JOBS:-2}" --target Backline; } \
    || hold "The build failed (the errors are above)."
  exec 9>&- # or the lock would last as long as the app is open
  step 3 "Opening Backline"
  build-release/app/Backline_artefacts/RelWithDebInfo/Backline "${@:2}" \
    || hold "Backline closed with an error."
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
  # One job per 2 GB of WSL memory (JUCE and Tracktion units are big): 3 with
  # WSL's default ~7 GB, more if .wslconfig gives it more. BL_JOBS overrides.
  mem_gb=$(awk '/MemTotal/ {print int($2 / 1048576)}' /proc/meminfo)
  jobs=$(( mem_gb / 2 )); [ "$jobs" -lt 1 ] && jobs=1
  [ "$jobs" -gt "$(nproc)" ] && jobs=$(nproc)
  # The Rust side first: it writes the header the C++ side includes, and
  # ninja looks at that header's age before Rust has rewritten it. In one go,
  # C++ that includes it could stay compiled against the old one and crash.
  cmake --build build --parallel "${BL_JOBS:-$jobs}" --target cargo-build_bl_bridge
  cmake --build build --parallel "${BL_JOBS:-$jobs}"
  scripts/cpp-tests.sh
  BL_BUDGET=1 BL_PERF_SLACK=${BL_PERF_SLACK:-10} build/tests/cpp/BacklineTests --only budget
  # Time limit and one retry for a stuck or killed run: scripts/smoke.sh.
  BL_SCREENSHOT_DIR=${BL_SCREENSHOT_DIR:-$ROOT/screenshots} \
    scripts/smoke.sh build/app/Backline_artefacts/Debug/Backline
  # The old window, until M6 closes and it goes.
  scripts/smoke.sh build/app/Backline_artefacts/Debug/Backline --classic
  echo "wsl-check app: PASS (screenshots in ${BL_SCREENSHOT_DIR:-$ROOT/screenshots})"
  exit 0
fi

if [ "$mode" != web ]; then
  cargo fmt --all --check
  cargo clippy --workspace --all-targets -- -D warnings
  run_tests --workspace
fi
if [ "$mode" = full ]; then
  BL_PERF_SLACK=${BL_PERF_SLACK:-1} cargo test --release -p bl-model -p bl-project -p bl-edit -p bl-commands -p bl-library -p bl-dsp -p bl-canvas -p bl-stretch -p bl-web --test perf -- --ignored --nocapture --test-threads=1
fi
if [ "$mode" = full ] || [ "$mode" = web ]; then
  want=$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | sed -n 's/^version = "\(.*\)"/\1/p')
  [ "$(wasm-bindgen --version 2>/dev/null | awk '{print $2}')" = "$want" ] \
    || cargo install -q wasm-bindgen-cli --version "$want" --locked
  scripts/build-web.sh
  node web/test/smoke.mjs dist/web
fi
echo "wsl-check $mode: PASS"
