# ADR-0006: Installed plugins keep their state and open their windows

- Status: accepted (AJ, Dec 21, 2026); built as written
- Date: 2026-12-21

## Context

Since M4 a song keeps installed plugins (VST3, AU) by a readable id,
`ext:<format>:<name>`, as inserts and instruments. Their own settings are
not kept anywhere. Worse, the binder rebuilds the engine's tracks after
every song change (ADR-0005's canvas calls `rebind()` after each
command), so every edit made a fresh instance at its defaults and closed
its window. A reloaded song also opened every installed plugin at its
defaults.

Backline's own plugins and Tracktion's effects are different: their
settings are named numbers in the song (`insert.set`), so the song is
already the truth for them. An installed plugin's state is an opaque
chunk only the plugin understands, from a few bytes to tens of
megabytes (samplers, impulse responses, wavetables).

## Decision

1. **Across rebuilds, in memory.** Before a rebuild the binder asks each
   installed plugin to write its state (`flushPluginStateToValueTree`),
   copies that tree and notes whether its window is open, keyed by node
   id and slot: `inst`, or the insert's own id. Each insert gets an id
   (`uid`, its document entry's id) when first written and keeps it as
   it moves, so adding or moving plugins never swaps states; songs from
   before ids fall back to "the n-th insert of this kind". After the
   rebuild each new instance with the same key gets its tree back
   (`restorePluginStateFromValueTree`) and its window reopens, unless
   the song now holds a different state than the one in memory (a
   Version restored, a collaborator's save): then the song's wins.
   Nothing is written to the song for this.
2. **In the song, by hash.** On save and autosave the shell asks for
   every installed plugin's state as bytes (the plugin's state tree,
   JUCE binary), and Rust stores each in the project folder,
   `Plugin States/<blake3>.state`, written atomically and once (the same
   state is one file however often it's saved). The slot's entry in the
   document gets `state: <hash>`. A rebuild with nothing in memory (a
   song just opened, a Version restored) loads the slot's file and gives
   it to the plugin.
3. **Not an undo step.** Storing a state hash commits with the origin
   `bl-state`, which the undo manager skips: undo goes back over what
   you did, not over a plugin's memory being saved. Versions keep the
   hash like anything else, so restoring a Version restores the plugin's
   state of that moment.
4. **Merging.** Two people changing one plugin: whole-state,
   last-writer-wins (a chunk can't be merged). Different plugins: both
   kept. A collaborator who doesn't have the plugin keeps the slot and
   its hash untouched (it is never replaced with defaults, since no
   instance exists to ask). State files travel with the project folder
   like audio (and with sync in M8b).
5. **Limits and damage.** A state over 64 MiB isn't kept (logged, and the
   slot keeps the last kept state). A hash that isn't 64 hex characters
   is read as none. A state file that is missing, the wrong size or
   doesn't match its hash is skipped and logged; the plugin opens at its
   defaults and the song is not changed. A state tree of another plugin
   type is ignored.
6. **Windows.** `insert.open <track|master> <slot>` and
   `instrument.open <track>` are window commands (never logged or
   undone). For an installed plugin they open its own window
   (`showWindowExplicitly`); for Backline's and Tracktion's plugins they
   open the settings panel in the inspector. Window position and size are
   the plugin's and Tracktion's, kept per computer, not in the song.

Out of scope: automating an installed plugin's exposed parameters (with
automation, M6), presets of installed plugins (with the library, M5),
and incremental binding that would keep instances alive across edits
(still worth doing; this ADR makes it a speed-up, not a fix).

## Consequences

- Installed plugins survive edits and reloads; a plugin's window stays
  open while you work.
- A rebuild costs a state save and restore per installed plugin; for
  heavy samplers that can be noticeable on every edit until binding is
  incremental. Watch it on the reference machines.
- Project folders gain a `Plugin States` folder; unused states are left
  there (a later "collect and clean" in M8 removes ones no Version uses).
- Tests can't load a real installed plugin in CI, so the keep-and-restore
  path is also run with a Tracktion effect marked as stateful by a test
  hook, and the file, hash and merge rules are tested in Rust.

## Added Dec 24, 2026: settings that aren't there

AJ: assume plugin settings are stored separately from the song. For installed
plugins they are (point 2), and sharing (ADR-0016) builds on it: a song will
often be open while a plugin's settings are missing, late or switched off.

**To fix before that, and a flaw today** (found by reading the code, not yet
reproduced): when a state file is missing or damaged, the plugin opens at its
defaults (point 5), and the next save or autosave asks it for its state like
any other (`keepPluginStates` → `collectPluginStates`) and puts the hash of
those defaults in the slot. The song then no longer names the real settings,
even if the file comes back; only an older Version does.

- A slot whose settings didn't load is marked, and saving leaves its hash alone
  until they load or the person changes the plugin on purpose.
- The slot says so, with "Try again" and "Start from defaults".
- Test first: a missing, a damaged and a late state file, each through an
  autosave; the slot's hash is unchanged, and the settings load once they're there.
- When two people change one plugin (point 4), the settings that lost are kept
  and offered, not only left in the folder.

*Built Dec 27, 2026 (M6 piece 7a), all but the last, which waits for sharing.*
"On purpose" is a control moved while the plugin's own window is open, since
loading moves them all.
