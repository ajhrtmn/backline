# Agent notes (live, shared between chats)

Short-lived notes between Claude chats working on Backline at the same time.
Read this at the start of a task. Add a section for your task while it runs;
when it ends, move anything lasting into the proper doc (`plan.md`,
`architecture.md`, `testing.md`, the milestone report) and delete your
section. Nothing here is a source of truth: the code and the docs are.

Format: `## <task> (<date>, chat: <short name>)`, then bullets: files you're
changing (so others stay out), traps found, results others can use.

## Who's working where

- Nothing claimed.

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
