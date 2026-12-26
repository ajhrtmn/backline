# app/ — agent notes

- Design values come only from `bl/Tokens.h`. Match `design/screens/` and the
  rules in `docs/design/design-rules.md`.
- GUI code edits the song only through the bridge (`bl::Project`), then calls
  `rebind`/refresh; it never edits the Tracktion Edit for project state.
- Add every new feature to the smoke test in `Main.cpp`, with a
  `screenshot("N-name", component)` so CI shows it.
- `Main.cpp` is too big; new features go in their own files (see the
  structure notes in docs/ways-of-building.md). Don't add more to it than wiring.
- Can't be built locally on AJ's Windows PC; CI builds and screenshots it.
