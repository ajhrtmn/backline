# Agent notes (live, shared between chats)

Short-lived notes between Claude chats working on Backline at the same time.
Read this at the start of a task. Add a section for your task while it runs;
when it ends, move anything lasting into the proper doc (`plan.md`,
`architecture.md`, `testing.md`, the milestone report) and delete your
section. Nothing here is a source of truth: the code and the docs are.

Format: `## <task> (<date>, chat: <short name>)`, then bullets: files you're
changing (so others stay out), traps found, results others can use.

## Who's working where

## Common knowledge (prune when no task needs it)

- Tracktion gives plugins MIDI timestamps in **seconds from the block
  start** (its 4OSC treats them as samples; don't copy that). Offline
  renders in the C++ tests run at 44.1 kHz: use `lastRenderRate`.
- A command that makes several model edits wraps them in
  `Project::together`, or each is its own undo.
- Synthetic drags and wheel don't reach the canvas in the browser pane;
  clicks and typing do (test drags with egui events in Rust, as roll.rs does).
- Local `wsl-check.sh app`: the smoke test can hang under xvfb while JUCE
  opens its windows (both tries, 5 min each) after all C++ checks pass;
  that is the documented flake, not a failure of the change.
- Shell: run WSL commands from a script file in the scratchpad
  (`wsl.exe bash -lc "bash /mnt/c/.../x.sh"`); `$(...)` and nested quotes in
  an inline `wsl.exe bash -lc '...'` get expanded by the Windows-side shell
  first and break.
- CI status for HEAD: `gh run list --commit "$(git rev-parse HEAD)"` inside
  a script file, then `gh run view <id> --json jobs`. Job logs need
  `gh api --allow-escape-sequences repos/{owner}/{repo}/actions/jobs/<id>/logs`.
- The Windows and Intel Mac CI runners have no usable OpenGL; the smoke test
  skips its canvas step there (`BL_SMOKE_NO_GL=skip`).
