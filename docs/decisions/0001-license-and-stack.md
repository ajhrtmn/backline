# ADR-0001: GPLv3 license and the Tracktion/JUCE stack

- Status: accepted (AJ, Dec 21, 2026)
- Date: 2026-12-19
- Deciders: AJ Hartman

## Context

The Stripline repo's DAW spec had Backline under PolyForm Shield, built on Stripline's Rust engine with vizia, and starting only after Stripline v1. The new brief asks for a copyleft DAW built on Tracktion Engine and JUCE, hosting GPL instruments (Surge XT, Vitalium, Dexed, OB-Xf, Odin 2). Tracktion Engine's open license is GPLv3, so any app linking it must be GPLv3.

## Decision

- Backline is a separate repo licensed **GPLv3**. The sync server is **AGPLv3**, so hosted forks share their changes.
- The stack is Tracktion Engine + JUCE (C++) for the engine, audio I/O and native GUI, with Rust core crates bridged through `cxx`.
- Stripline stays PolyForm Shield in its own repo and is **only loaded as a plugin**. No Stripline code is compiled into Backline.
- Stripline's design system (tokens, screens, rules) is AJ's own work. It is copied into this repo under GPLv3. The fonts keep their OFL license.

### Addendum (M0): JUCE 8 is AGPLv3

Tracktion Engine v3.2 pins JUCE 8.0.6, whose open-source license is **AGPLv3**, not GPLv3. GPLv3 §13 allows combining GPLv3 and AGPLv3 code, so:

- Backline's own source files are **GPL-3.0-or-later**. This keeps the Rust crates reusable, for example in the WASM companion, which doesn't use JUCE.
- The desktop app binary as a whole is distributed under **AGPLv3** terms, because it includes JUCE. `LICENSE` holds the GPLv3 text and `licenses/AGPL-3.0.txt` the AGPLv3 text.
- The sync server is AGPLv3, as planned.

## Consequences

- Backline can start now; it no longer waits for Stripline v1.
- GPL components are allowed: Ableton Link (GPLv2+), Steinberg's ASIO SDK (GPLv3 option), hosted GPL synths. Every dependency must still be GPLv3-compatible and recorded in `THIRD_PARTY.md`.
- "Stripline on every channel" becomes a strip slot that hosts the plugin when installed. Stripline-as-mixer is dropped.
- The GUI is JUCE, not vizia, so the design system is ported to a JUCE LookAndFeel generated from `tokens.json`.
