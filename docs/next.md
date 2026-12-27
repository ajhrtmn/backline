# Next: M6 piece 13, Compare by ear

**What it's for:** piece 12 shows what's different between two Versions; this one lets you hear it. Play the song and flip between this morning's mix and now without losing your place, at the same loudness, so the louder one doesn't win by being louder. Or hear only the difference: silence means nothing changed. After it: the History lane and bringing parts over (14).

**Model and effort:** Opus 5.6, high. One chat, this piece only; stop and report when it's done.

**State:** M6 pieces 1 to 12, 7a, 8a and 8b are built and pushed. All M6 decisions and ADRs 0009 to 0018 are accepted; don't reopen them.

**First:** look at the last finished CI and nightly on main. Red comes first. The advisory for `zbus` (RUSTSEC-2026-0724) keeps the nightly red until accesskit_unix has a release with zbus 6: it's only in the Linux development window (`backline-ui`), not in the app, the page or the command line. Look whether there's one; ignoring it in `deny.toml` is AJ's to decide.

**Read**
```gw
section docs/milestones/M6.md 13.
section docs/decisions/0015-alternates-and-compare.md decision
section docs/architecture.md compare
section docs/notes.md export
section docs/notes.md playing
```
Before the speed tests, the subject `speed` of `docs/notes.md`.

**Where it starts**
- `app/comparing.rs` in `bl-webui` holds the two sides (`Side`, `ProjectSnapshot`) and its pane has room for A, B and the difference at the top.
- `bl-commands/src/compare.rs`: `side` and `read` turn a name into a snapshot. The shell needs the same for its renders.
- Bounces and freezes render a `ProjectSnapshot` off the audio thread already (piece 9: `bl-model/src/bounce`, `engine/src/`), with progress, stopping and a cache. `freeze::is_fresh` has a fingerprint of a track's sound to begin from.
- Loudness by BS.1770 is in `bl-meters`; the browser's preview has a deck that plays a file beside the song.

**Watch out for**
- Renders, not two engines (ADR-0015, point 7). The part around the playhead comes first.
- Switching is on the audio thread: no allocation, no lock, and a fade so short that it's no click.
- A comparison is of one moment: an edit while it renders makes "now" another.
- The web page has no sound (until M6b): there the buttons say so.
- New controls follow BL-TCH-01: also by a plain tap.

**Open, not part of this:** a muted or switched-off bus silences what the tracks routed to it send elsewhere, too (a reverb send, say); whether it should is a question for live mixing. 1,000 stereo waveforms in tall rows take 4.2 ms a frame (plan 2q). Touch in the whole desktop window (plan 2v, end); sound under WSLg is about 4 dB too quiet; small jumps at a tempo change; pop-out windows (plan 2r); JUCE assertions from `tracktion_AudioFileCache.cpp:1015` in tests that pass; 7a and 11 not yet tried with a real installed plugin.

**Done when:** the exit test and all tests here pass, it's pushed, CHANGELOG, architecture, M6, testing and notes are true, and this file is written anew for piece 14. The report has measured numbers, what existing work was looked at and why it was used or not, and what AJ can try.
