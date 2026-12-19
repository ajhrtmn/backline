# ADR-0002: Loro as the project model CRDT

- Status: accepted
- Date: 2026-12-19

## Context

Backline's whole project state (scopes, tracks, clips, mixer, markers, lyrics, comments) lives in one CRDT document. It has to:

- merge concurrent edits
- support nested scopes that can be moved
- keep full history for Versions (fork an alternate, check out an old version, compare)
- load fast
- compile to WASM for the web companion

## Spike

The code is in `spikes/crdt` (`cargo run --release`), run on AJ's Windows PC on 2026-12-19. The test project has 8 summing stacks × 8 tracks × 50 clips (64 tracks, 3,200 clips), then 10,000 fader edits on one track.

| Measure | Loro 1.21 | Automerge 0.13 |
|---|---|---|
| Build project | 14.8 ms | 223.0 ms |
| 10,000 fader edits | 5.6 ms | 125.5 ms |
| Saved size, full history | 186 KiB | 19.6 KiB |
| Saved size, no history | 133 KiB | n/a |
| Load | 0.4 ms | 17.9 ms |
| Fork an alternate at an old version | 2.3 ms | 47.3 ms |
| Merge the alternate back | 11.7 ms | 0.1 ms |
| Concurrent moves (A puts stack 0 in stack 1, B puts stack 1 in stack 0) | Resolved by the movable tree, no cycle | **Cycle**; the app must detect and repair it |
| Read a value at an old version | 0.1 ms (checkout) | 0.4 ms (`get_at`) |

## Decision

Use **Loro** (MIT). Its movable tree (`LoroTree`) is the scope tree. Each tree node's metadata map holds the scope or track properties, and clip lists sit inside it.

## Consequences

- Concurrent scope moves can never create cycles, so the app needs no repair code.
- Loading, editing and forking are 15–45× faster, which matters for Versions, Compare and History-lane scrubbing.
- Loro's files are about 10× larger than Automerge's on this test, but still small (under 200 KiB for a 64-track song). Audio never goes in the document. If needed, the saved file can be compressed with zstd.
- Automerge stays a fallback; `bl-model` hides the CRDT behind its own API.
