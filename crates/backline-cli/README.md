# backline-cli — the `backline` command

Work on a song without opening the app, using the same commands it uses.

```text
backline new "Night Drive.backline"
backline run "Night Drive.backline" track.add audio "Lead Vox"
backline script "Night Drive.backline" mix.txt      # or - for stdin
backline info "Night Drive.backline"
backline doctor "Night Drive.backline" [--clear-cache]
backline help [command]
```

- `run` and `script` open the project, run, save if anything changed, and
  close. They refuse a song that's open in Backline, and one holding work from
  a crash that hasn't been recovered (unless `--force`), so the CLI can never
  overwrite work the app would have offered to recover.
- A script stops at its first error and saves nothing.
- `doctor` checks the folder, the asset list's safety, the lock, crash
  leftovers, that the song loads, every file and every clip, and changes
  nothing (except the cache with `--clear-cache`). Exit code 1 means it found
  something.

Everything is in `lib.rs` as `main_with(args, stdin, out, err, now)`, so
`tests/cli.rs` drives it in-process; `main.rs` only connects it to the
terminal. Build: `cargo build --release -p backline-cli` →
`target/release/backline`.
