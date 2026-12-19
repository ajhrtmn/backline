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
set -euo pipefail
WIN=${BACKLINE_WIN:-/mnt/c/Sites/Backline-DAW}
cd ~/backline

# Copy the Windows checkout's files (tracked and new, not ignored) over the
# Linux copy. Builds stay in ~/backline/target, on the fast Linux disk.
(cd "$WIN" && git ls-files -z --cached --others --exclude-standard | tar --null -T - -cf -) | tar -xf -
echo "synced from $WIN ($(git -C "$WIN" rev-parse --short HEAD) + local changes)"

mode=${1:-fast}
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
