#!/usr/bin/env bash
# Build the web version into dist/web: the Rust core as WebAssembly plus the
# glue wasm-bindgen generates, the page, design tokens and fonts. No bundler.
# Needs: rustup target add wasm32-unknown-unknown, and wasm-bindgen-cli at the
# version in Cargo.lock (the script prints the install command if missing).
#   scripts/build-web.sh   then   python3 -m http.server -d dist/web 8080
set -euo pipefail
cd "$(dirname "$0")/.."

want=$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | sed -n 's/^version = "\(.*\)"/\1/p')
have=$(wasm-bindgen --version 2>/dev/null | awk '{print $2}' || true)
if [ "$have" != "$want" ]; then
  echo "need wasm-bindgen $want (have: ${have:-none}):"
  echo "  cargo install wasm-bindgen-cli --version $want --locked"
  exit 1
fi

cargo build --release --target wasm32-unknown-unknown -p bl-web -p bl-webui
out=dist/web
rm -rf "$out" && mkdir -p "$out/fonts"
wasm-bindgen --target web --no-typescript --out-dir "$out" --out-name backline_core \
  target/wasm32-unknown-unknown/release/bl_web.wasm
# The canvas GUI (egui): index.html. The DOM page stays as classic.html.
wasm-bindgen --target web --no-typescript --out-dir "$out" --out-name backline_ui \
  target/wasm32-unknown-unknown/release/bl_webui.wasm
cp web/*.html web/*.js web/*.css "$out/"
cp design/tokens.json "$out/"
# A page served from localhost polls this and reloads when it changes.
date +%s%N > "$out/build.txt"
cp design/fonts/*.ttf design/fonts/LICENSE-*.txt "$out/fonts/"
echo "built $out ($(du -sh "$out" | cut -f1)); core $(du -h "$out/backline_core_bg.wasm" | cut -f1), ui $(du -h "$out/backline_ui_bg.wasm" | cut -f1)"
