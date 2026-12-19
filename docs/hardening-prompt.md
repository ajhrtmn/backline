# Hardening prompt (paste into any Claude Code session)

Copy everything below the line into a new Claude Code chat opened in the
project's folder. It works for any language or stack. Claude looks at the
project first and adapts each step.

---

Set this project up for serious testing, debugging and CI, make the codebase self-describing, and make it a standing rule for every future change. Work in the order below. Commit after each numbered step and report what you did and what you couldn't do. Ask me before anything outward-facing (making a repo public, creating accounts, adding secrets, paid services) and before changing any security setting on my machine.

**0. Look first.** Find the languages, build systems, package managers, test frameworks, entry points and where untrusted input comes in (files the app opens, uploads, network, CLI arguments, environment, IPC/FFI boundaries, plugins). Read existing CLAUDE.md, README, CI and tests. Then post a short plan: what exists, what's missing, which tools you'll use per language (e.g. proptest/cargo-fuzz for Rust, Hypothesis/Atheris for Python, fast-check for JS/TS, go test -fuzz for Go, libFuzzer/RapidCheck for C/C++, jqwik for Java/Kotlin, SwiftCheck or XCTest for Swift). Keep to what the project already uses where possible; add as few new dependencies as you can.

**1. Standing rule.** Add a "Hardening checklist (every feature, every time)" section to CLAUDE.md, and save it to memory, so every future change in this project must pass:
- *Untrusted input*: anything read from files, the network, users or other processes is hostile until checked. Paths stay inside their root (no `..`, absolute paths, drive letters or links out), sizes and counts are bounded before allocating, numbers are finite and clamped, recursion is bounded or iterative, text is length-limited and stripped of control and invisible bidi characters where it becomes a name.
- *Fuzz it*: a property test that throws random and mutated input at each new parser, loader or command, asserting it never crashes or hangs and either works or returns an error. Round-trip properties (save/load, encode/decode, undo/redo) where they apply.
- *Edge cases*: empty, one, many, huge; zero/negative/NaN/infinity; Unicode, emoji, reserved names (CON, NUL…), very long names; the same thing twice; concurrent use; undo straight after.
- *Failure injection*: missing, read-only, locked or corrupt files; disk full; network down or slow; a crash between write and rename; the same file/project opened twice. Never silently lose data; fail loudly and keep the last good state (atomic writes: temp file, flush, rename).
- *No crashes across boundaries*: no panics/uncaught exceptions across FFI, IPC or thread boundaries; return errors.
- *Performance budget*: state one per feature (e.g. "load of 10k items < 50 ms") and test it in release/optimized mode. Hot paths don't allocate, lock or do I/O where that matters (audio, rendering, request handlers).
- *Report coverage*: each change's summary says what was tested and what couldn't be, and why.

**2. Audit now.** Apply that checklist to the existing code, starting with the untrusted-input paths you found in step 0. Fix real holes with a test for each (write the failing test first). List anything you found but didn't fix.

**3. Test suite.** Make sure the project has, using its own tools:
- unit tests for core logic;
- property/fuzz tests for every parser, loader, serializer and public API taking outside data, with the case count settable by an environment variable (low on each push, high nightly);
- golden/snapshot tests for outputs that must not drift (print the actual output to the log when they fail, so CI shows it);
- failure-injection and edge-case tests;
- performance budget tests (release mode, with headroom for slow CI machines);
- a smoke test that launches the real app or service headless, exercises the main flows, and exits non-zero on any problem.
One command runs everything locally (a Makefile, `justfile`, `xtask`, npm script — whatever fits).

**4. Debug tools.** Add what fits the project: structured logging with levels and rotating log files (never logging secrets or personal data); a crash/exception handler that writes a report (stack, recent log, versions) locally and never sends anything without consent; a diagnostics/health view or `--diagnose`/`doctor` command that checks the app's data and environment and explains problems in plain words; a way to bundle logs and state for a bug report.

**5. Command layer and CLI (where it fits).** If the app has a UI or an API, route user-visible actions through named commands with typed, validated arguments that the UI, a CLI, scripts and tests all call (like Rhino's command line). Each command is one undo step where undo exists, never crashes, and returns a readable error. Then fuzz random command sequences, checking invariants after each (state is valid, save/load round-trips, undo restores exactly). Add a small CLI exposing them, plus `doctor`/`info`-style subcommands. Write an ADR (step 7) before a big refactor, and ask me if it's a big change.

**6. GitHub CI.** Using GitHub Actions (create `.github/workflows/`; if there's no GitHub remote yet, set it up locally and ask me before creating or pushing a repo):
- *On every push and PR*: format check, lint with warnings as errors, build, all tests, dependency license and vulnerability audit (cargo-deny, pip-audit, npm audit, govulncheck, OWASP etc.), on every OS the project targets (Linux, macOS arm64 and Intel, Windows as relevant), with build caching and `concurrency` to cancel superseded runs.
- *Smoke test in CI* with a virtual display where needed (xvfb on Linux), saving screenshots of the app's main screens as artifacts so I can see the app without building it myself, and uploading logs on failure.
- *Nightly job*: fuzz/property tests with many more cases, sanitizers where the language has them (ASan/UBSan/TSan, Miri, -race), longer soak or performance runs. Open an issue or fail visibly on regressions.
- *Release workflow* on version tags producing downloadable builds; note any code-signing steps needed for each OS and the free options (e.g. SignPath Foundation for open source) without signing up for anything.
- Pin action versions, use least-privilege `permissions:`, never echo secrets, and keep untrusted PR input out of `run:` shell interpolation.
After pushing, watch the first run, fix what fails, and show me the screenshots.

**7. Docs.** A short `docs/testing.md` (how to run everything, what each layer covers, how to raise fuzz cases); ADRs in `docs/decisions/` for big choices; a CHANGELOG entry; README badges for CI.

**8. A self-describing codebase.** Make the repo easy for a newcomer (person or agent) to land in anywhere:
- *READMEs at every level where they help*: a top-level README (what it is, a screenshot, how to build, run and test, project status, license, how to contribute) and a short README in each major folder, package or crate: what it's for, how it fits with its neighbours, the key files to read first, and its rules (e.g. "no I/O here", "audio thread only calls `rt_*`"). Keep them short and accurate; link rather than repeat.
- *Conventions in CLAUDE.md*: naming (files, types, functions, tests named as sentences that state the behaviour), one clear responsibility per file and type, where new code goes, error-handling style, comment style (explain why, not what), and the words to use (a glossary if the domain has one).
- *Structure cleanup*: find files and types that have grown muddled (too long, mixed responsibilities, vague names like `utils`/`helpers`/`manager`) and propose splits or renames. Do the low-risk ones with tests passing before and after; list the bigger ones for me to approve.
- *Agent context stores*: a CLAUDE.md (and an AGENTS.md pointing to it, for other tools) at the root, plus small ones in folders with their own rules, giving an agent what it needs in that spot: purpose, invariants, how to test just that part, gotchas, and links to the ADRs that shaped it. Keep them current as part of every change.
- *Module-level doc comments* at the top of every source file saying what it holds and why, and doc comments on public items.

**9. Keep it up.** From now on, apply the checklist to every feature without being asked, extend the fuzzers when you add an input path, keep READMEs and agent context files current, and say in each report what was and wasn't covered.

Don't fake results: if a tool can't run here (OS security blocking local binaries, missing hardware, no network), say so and move that check to CI instead of skipping it.
