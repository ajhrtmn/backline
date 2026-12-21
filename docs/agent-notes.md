# Agent notes (live, shared between chats)

Short-lived notes between Claude chats working on Backline at the same time.
Read this at the start of a task. Add a section for your task while it runs;
when it ends, move anything lasting into the proper doc (`plan.md`,
`architecture.md`, `testing.md`, the milestone report) and delete your
section. Nothing here is a source of truth: the code and the docs are.

Format: `## <task> (<date>, chat: <short name>)`, then bullets: files you're
changing (so others stay out), traps found, results others can use.

## Who's working where

## M4 lead (Dec 20, 2026, chat: m4-lead)

- Claimed: `crates/bl-model/src/notes.rs` (new), `crates/bl-model/src/clips.rs`
  and `lib.rs` (MIDI clips), `crates/bl-commands/src/notes.rs` (new),
  `crates/bl-dsp/src/instrument.rs` (new, the `Instrument` trait),
  `engine/src/EditBinder.cpp`, `docs/milestones/M4*.md`.
- Decisions proposed in `docs/milestones/M4-ux.md` ("Decide first").
- Results others can use: notes are `bl_model::Note` on `Clip::notes` (ticks,
  960/quarter, from the clip's content origin); `bl_dsp::Instrument` +
  `NoteEvent`; stock `Synth` (kind `synth`); commands `clip.new`, `note.*`,
  `instrument.*`. Engine: `InstrumentPlugin` first on instrument tracks.
- Trap: Tracktion gives plugins MIDI timestamps in **seconds from the block
  start** (its 4OSC treats them as samples; don't copy that). Offline renders
  in the C++ tests run at 44.1 kHz: use `lastRenderRate`, not 48,000.

## Next in M4 (done one at a time in m4-lead, per AJ; claim before starting elsewhere)

- Done (Dec 20): step input (`step.input`, `note.step`; `bl-edit/src/step.rs`),
  capture (`capture`, `clip.capture`; `bl-edit/src/capture.rs`), piano roll
  (`roll`; `bl-edit/src/roll.rs` rules, `bl-webui/src/roll.rs` widget; in place
  on tracks >= 112 pt, `edit::ROLL_IN_PLACE`). A command that makes several
  model edits must wrap them in `Project::together`, or each is its own undo.
- Next, in order: MIDI FX and chord pads; hosted synths and a MIDI device
  setting; gain-match for third-party plugins (§2l); UX fixes 7-12 in
  M4-ux.md; more stock instruments (§2k, `crates/bl-dsp/src/synth*.rs`);
  the stuck-note fuzz exit test.
- Synthetic drags and wheel don't reach the canvas in the browser pane;
  clicks and typing do (test drags with egui events in Rust, as roll.rs does).
- Local `wsl-check.sh app`: the smoke test can hang under xvfb while JUCE
  opens its windows (both tries, 5 min each) after all C++ checks pass;
  that is the documented flake, not a failure of the change.
- **Stuck-note fuzz harness** (`crates/bl-dsp/tests/stuck_notes.rs` or a new
  test crate): one hour of simulated song time, seeded.

## Common knowledge (prune when no task needs it)

- Shell: run WSL commands from a script file in the scratchpad
  (`wsl.exe bash -lc "bash /mnt/c/.../x.sh"`); `$(...)` and nested quotes in
  an inline `wsl.exe bash -lc '...'` get expanded by the Windows-side shell
  first and break.
- CI status for HEAD: `gh run list --commit "$(git rev-parse HEAD)"` inside
  a script file, then `gh run view <id> --json jobs`. Job logs need
  `gh api --allow-escape-sequences repos/{owner}/{repo}/actions/jobs/<id>/logs`.
- The Windows and Intel Mac CI runners have no usable OpenGL; the smoke test
  skips its canvas step there (`BL_SMOKE_NO_GL=skip`).
