#!/usr/bin/env bash
# Builds the page into out/: the engine with and without SIMD, the page, the
# colours. Then: python3 test/serve.py 8091 
set -euo pipefail
cd "$(dirname "$0")"
# Without this machine's folders in it: it goes public.
plain="--remap-path-prefix=$(cd ../.. && pwd)=backline --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo"
wasm() { RUSTFLAGS="$plain $2" cargo build -q --release --lib --target wasm32-unknown-unknown --target-dir "target/$1"; }
wasm plain "" & a=$!
wasm simd "-C target-feature=+simd128" & b=$!
wait "$a"; wait "$b"
mkdir -p out
cp page/* ../../design/tokens.json out/
cp target/simd/wasm32-unknown-unknown/release/web_audio_spike.wasm out/engine.wasm
cp target/plain/wasm32-unknown-unknown/release/web_audio_spike.wasm out/engine-plain.wasm
v=$(cat out/*.js out/*.wasm out/style.css | sha256sum | cut -c1-8)
sed -i "s|\"page.js\"|\"page.js?$v\"|; s|\"style.css\"|\"style.css?$v\"|" out/index.html
# What goes public is exactly this and nothing more.
want="disk.js engine-plain.wasm engine.wasm index.html page.js sound.js style.css sw.js tokens.json"
have=$(cd out && find . -type f | sed 's|^\./||' | LC_ALL=C sort | xargs)
[ "$have" = "$want" ] || { echo "out/ holds something else: $have"; exit 1; }
if grep -aqF "$HOME" out/*; then echo "out/ names a folder of this machine"; exit 1; fi
kb=$(du -sk --apparent-size out | cut -f1)
echo "built out/: $kb KB"
[ "$kb" -lt 1024 ] || { echo "over its budget of 1 MB"; exit 1; }
