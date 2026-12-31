# web — Backline in a browser (plan §2j)

The page for reviewing and trying the GUI early. It runs Backline's real core
(`crates/bl-web`, compiled to WebAssembly) and changes the song only through
commands (ADR-0004), the same ones the desktop app and `backline` CLI use.

| File | What it holds |
|---|---|
| `index.html` | The page: one canvas drawn by egui (`crates/bl-webui`), as in the desktop app |
| `classic.html`, `app.js`, `core.js`, `styles.css` | The earlier page built from HTML elements, with its Use and Dev views |
| `test/smoke.mjs` | CI check: the compiled core runs real commands |

It edits songs but doesn't play them yet.

Build (Linux, macOS or WSL): `scripts/build-web.sh`, then
`python3 -m http.server -d dist/web 8080` and open http://localhost:8080.
It can't run from a `file://` path. CI uploads `backline-web` with every run.
