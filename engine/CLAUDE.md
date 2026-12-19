# engine/ — agent notes

- **Audio thread**: no allocation, locks, logging, I/O or exceptions. Report
  through `bl::rt_*` bridge calls only. Wrap new audio-thread code in
  `bl::rt::ScopedNoAlloc` so debug and RelWithDebInfo builds trap mistakes.
- **Never write project state into the Tracktion Edit.** Change the Rust
  document; `EditBinder::rebuild` mirrors it. The binder's output is pinned by
  the golden test (`tests/golden/demo_edit.txt`); refresh it with
  `BacklineTests --update-golden` and review the diff.
- Files written for people use LF line endings (`replaceWithText(..., false,
  false, "\n")`).
- This can't be built on AJ's Windows PC (Smart App Control); CI builds it on
  four platforms. Push and read the CI log, including the golden diff.
