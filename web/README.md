# web — Backline in a browser (plan §2j)

The page for reviewing and trying the GUI early. It runs Backline's real core
(`crates/bl-web`, compiled to WebAssembly) and changes the song only through
commands (ADR-0004), the same ones the desktop app and `backline` CLI use.

| File | What it holds |
|---|---|
| `index.html` | The page: top bar, command bar, tracks, Versions, log |
| `app.js` | Drawing and wiring; every control runs a command |
| `core.js` | Loads the core and moves strings in and out (`crates/bl-web/src/ffi.rs`) |
| `styles.css` | Look, from `design/tokens.json` as CSS variables |
| `test/smoke.mjs` | CI check: the compiled core runs real commands |

**Use** is the working view. **Dev view** shows the desktop app's layout in
concept, built and planned parts, drawn from the same song.

Build (Linux, macOS or WSL): `scripts/build-web.sh`, then
`python3 -m http.server -d dist/web 8080` and open http://localhost:8080.
It can't run from a `file://` path. CI uploads `backline-web` with every run.
