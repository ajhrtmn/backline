# bl-web — the core in the browser

The song model and command layer compiled to WebAssembly for `web/`.
`Session` (in `lib.rs`) holds one song and runs commands; it's tested
natively. `view.rs` flattens the song into rows for the page (ids as strings,
since a 64-bit peer id doesn't fit a JavaScript number). `ffi.rs` is the
page's door: plain exports, strings as UTF-8 bytes in wasm memory.

Build: `scripts/build-web.sh` (needs `wasm32-unknown-unknown` and
`wasm-bindgen-cli` at the Cargo.lock version; the song engine uses it for
random numbers and the clock).
