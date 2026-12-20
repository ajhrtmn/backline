#!/usr/bin/env bash
# Run Backline's Rust checks and the web build inside WSL (Ubuntu), where
# Smart App Control doesn't apply. Copies the Windows checkout
# (C:\Sites\Backline-DAW), uncommitted work included, into ~/backline first.
# A file deleted on Windows stays in the Linux copy until you delete it there.
#
#   wsl -d Ubuntu -- bash -lc ~/backline/scripts/wsl-check.sh [fast|full|web]
#     fast  fmt, clippy, tests                     (default)
#     full  fast + performance budgets + web build and its test
#     web   web build and its test only
#     app   the C++ app: build, C++ tests, smoke test (headless, under xvfb)
#     watch rebuild on every save on Windows: the web page (an open page on
#           localhost reloads itself) and the same GUI as a native window,
#           which opens on the Windows desktop through WSLg
#     ui    just open the native window once
#     test  cargo test with the rest of the arguments, e.g. `test -p bl-edit`
set -euo pipefail
WIN=${BACKLINE_WIN:-/mnt/c/Sites/Backline-DAW}
cd ~/backline

# Copy the Windows checkout's files (tracked and new, not ignored) over the
# Linux copy. Builds stay in ~/backline/target, on the fast Linux disk.
# third_party (Tracktion, JUCE, Corrosion) is copied once, then skipped: it's
# big and only changes when a submodule is bumped (then delete it here and rerun).
# Only files whose contents changed are copied, and they get the time of the
# copy, not Windows' time: a build that ran while a file was being edited must
# never look newer than the edit (cargo would think the old build is fresh).
filter=(cat)
[ -d third_party/tracktion_engine/modules/juce/modules ] && filter=(grep -zv '^third_party/')
(cd "$WIN" && git ls-files -z --cached --others --exclude-standard) | "${filter[@]}" |
  rsync -r --checksum --from0 --files-from=- "$WIN"/ ./
echo "synced from $WIN ($(git -C "$WIN" rev-parse --short HEAD) + local changes)"

mode=${1:-fast}
if [ "$mode" = test ]; then
  shift
  cargo test "$@"
  exit $?
fi
if [ "$mode" = ui ]; then
  cargo run --release -q -p bl-webui --bin backline-ui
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
    if cargo build --release -q -p bl-webui --bin backline-ui; then
      [ -n "$win_pid" ] && kill "$win_pid" 2>/dev/null
      target/release/backline-ui & win_pid=$!
    fi
    echo "watching $WIN (Ctrl+C to stop)"
    until [ -n "$(find "$WIN/crates" "$WIN/web" "$WIN/design" -newer "$stamp" -type f -print -quit 2>/dev/null)" ]; do
      sleep 1
    done
  done
fi
if [ "$mode" = app ]; then
  cmake -S . -B build -G Ninja -DCMAKE_BUILD_TYPE=Debug > /dev/null
  # 3 jobs: JUCE and Tracktion units are big, and WSL has about 7 GB by default.
  cmake --build build --parallel "${BL_JOBS:-3}"
  build/tests/cpp/BacklineTests
  BL_SCREENSHOT_DIR=${BL_SCREENSHOT_DIR:-$WIN/screenshots} \
    xvfb-run -a -s "-screen 0 1600x1000x24" build/app/Backline_artefacts/Debug/Backline --smoke-test
  echo "wsl-check app: PASS (screenshots in ${BL_SCREENSHOT_DIR:-$WIN/screenshots})"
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
