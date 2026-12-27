# Next: M6 piece 17, Closing

**What it's for:** M6 is built: tempo, takes, comping, automation, bounce, sections, Alternates, Compare, song comping and drawing out clicks. This piece looks at all of it as somebody new would, mends what's awkward, takes the old window out and says what's true. After it you have a list to try by hand, and M7 can start.

**Model and effort:** Opus 5.6, high. One chat, this piece only.

**State:** M6 pieces 1 to 16, 7a, 8a and 8b are built and pushed.

**First:** the last finished CI and nightly on main. The nightly stays red for `zbus` (RUSTSEC-2026-0724) until accesskit_unix takes zbus 6; ignoring it in `deny.toml` is AJ's to decide. The top bar's test failed on macOS Intel in M6.15 and was mended in 16.

**Read**
```gw
section docs/milestones/M6.md 17.
section docs/milestones/M6.md Exit tests
section docs/milestones/M6.md Risks
section docs/testing.md Known gaps
```

**Where it starts**
- The rules to look against: `docs/design/backline-rules.md`. How the last pass was written down: `docs/milestones/M5-ux.md`.
- Pictures: `scripts/showcase.sh <folder>`, tours 1 to 17.
- The classic window: what still opens it, what only it does, and what the tests need of it, before anything goes.

**Watch out for**
- Everything by a plain tap (BL-TCH-01): the Pencil's "On a wave", the History lane and section comping were only tried with a pointer in tests.
- "Patch" means a saved track on screen; a click that's drawn out is only called one in `clip.patch`.
- Take something out only once a search finds nothing that uses it, one commit for each.

**Open, not part of this:** v0.1's groundwork waits on the local branch `release-0.1` (development first, says AJ); its fix for Windows builds without Microsoft's runtime files is worth having sooner. One silent end of the C++ tests is unexplained (`docs/notes.md`). Nothing in M6 has been tried with a real plugin by hand.

**Done when:** every exit test of M6 passes, the pass is written down with what was mended and what wasn't, the pictures are fresh, the classic window is gone, a long nightly has run, it's pushed, and this file is written anew for M7. The report has AJ's list to try by hand.
