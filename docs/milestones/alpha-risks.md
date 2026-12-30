# What can go wrong, and what then

AJ, Dec 29, 2026: "Think about any and everything that could go wrong in the DAW, and come up
with good solutions." For the desktop alpha (plan §4). A first list, by what it would cost
somebody; it grows with every report.

**Four rules under all of it**
1. **Work first.** Nothing you recorded or did is ever thrown away to get out of trouble.
2. **One broken piece costs only itself.** The rest opens, plays and saves.
3. **Said in plain words, with what to do** beside it. Never only an error number.
4. **Every way out can be undone,** and the damaged original stays until you say so.

**How to read "today":** *tested* means a test breaks it on purpose (its name, or where it is).
*Not found* means a search on Dec 29 found neither code nor a test: look again before building.
Each row that's built gets a test that causes the trouble.

## 1. Losing work

| What | How it's kept from happening, and the way out | Today |
|---|---|---|
| The app crashes or the power goes | Autosave and a journal of what was done since; the next start puts it back by itself and says so | Tested: `a_crash_at_any_point_loses_nothing_that_was_saved`, `crash_is_detected_and_autosave_recovered_without_loss` |
| A crash while recording | The take is on disk as it's played; the start finds it and makes it whole | Tested: `a_recording_cut_short_by_a_crash_is_found_and_made_whole` |
| The disk fills up | Said early: minutes of recording left, shown while armed. What fitted is kept; room is made from copies first, never from recordings | Tested: `a_full_disk_keeps_every_whole_frame_that_fitted` and others. Not found: a warning beforehand |
| The song's file is damaged | Open what can be read, list what can't, each with its fix: autosave, Version, or without it | Tested: `damaged_songs_open_and_are_mended` (thousands by seed), `a_song_that_cant_be_opened_is_mended_and_opened_with_one_tap` |
| Several autosaves damaged, or a bad edit saved over a good song | Autosaves at growing distances (minutes, hours, days), not only the last 20; each checked after it's written | Tested: `a_weeks_work_leaves_minutes_hours_and_days`; each is read back after it's written |
| A recording is missing, moved or cut off | "Find it" looks in likely places by the sound's own fingerprint, not its name; silence there meanwhile, drawn as missing | Tested: `missing_sounds_are_said_on_opening_and_found_in_a_folder_thats_chosen`; the engine plays them again (smoke test) |
| Deleted by mistake, found out days later | Undo, then Versions; files go to the song's own bin first and are kept 30 days | Undo, Versions, and the bin: `the_bin_is_kept_a_month_whatever_the_clock_says_when_it_went_in` |
| Quit without saving; save fails | It asks, and keeps the song if the save fails | Tested: the song stays in memory when the last save fails |
| The song is open twice, or on two computers through a cloud folder | The second is refused, or opens as a copy. Files a cloud service split into "conflicted copy" are found and put together, side by side | Tested: `a_project_cannot_be_open_twice`, and conflicted copies are put together or kept beside (`mend/tests.rs`). Not found: a word beforehand on what such a folder does to a recording |
| A drive is pulled out (USB) while the song is open | Said at once; recording goes on to the computer's own disk, and is moved when the drive is back | Tested: a take on a drive that's pulled out stops, says so, and comes back whole when the drive does. Not built: going on to the other disk |
| An update breaks something | Songs from every earlier version open (a test per version); the song before its first save in a new version is kept; going back a version is possible | Old songs: a rule, tested. Not found: the copy, and going back |
| A song from a newer Backline | Opens with what's known, keeps what isn't untouched, says so | To check |

## 2. Recording goes wrong

| What | How it's kept from happening, and the way out | Today |
|---|---|---|
| Armed the wrong track, or none; the input is silent | The meter shows before you record; "nothing is coming in" after two seconds of silence, with the likely reason | Tested: `nothing coming in is said after two seconds` (`Troubles.cpp`) |
| Played, but wasn't recording | Capture: the last minute is there to take | For MIDI. For sound: piece 8k |
| Too loud: it clips | The meter holds the mark; a take that clipped carries it; where the device allows it, 32-bit float so nothing is lost | Tested: it's said while you record, and marked on the take (`Troubles.cpp`, `waves.rs`) |
| The interface is unplugged, or another program takes it | What there was is kept, the song stands still and says so; plugged in again it's found and goes on as it was | Tested with a made-up interface: unplugged, with and without word from the system, taken over, back again (`Troubles.cpp`). Real ones: `alpha-by-hand.md` |
| A Bluetooth headset, or the laptop's own microphone picks up the speakers | Named as what makes it late, or as a howl waiting to happen, before the first take | Delay is shown and named; a howl is kept from starting, with a word on headphones |
| Takes land late or early | Placed by the device's own delay; a loop-back test measures it | Tested without a device; real interfaces need people |
| Dropouts while recording | The take's file is written apart from the sound; a gap is marked where it is, not hidden | Tested: said at once and marked on the take |
| Two interfaces at once drift apart: each has its own clock | Said when two are chosen; the second is stretched to the first as it goes, or it's advised against | Not found |
| No permission for the microphone (Mac, Windows) | Asked for when you first arm, with why; if it was refused, the right settings page opens | Built: asked when a track is first armed, and the settings page opens. The words are tested; asking itself only by hand |

## 3. Your ears and speakers

| What | How it's kept from happening, and the way out | Today |
|---|---|---|
| A plugin or a loop suddenly screams | A guard behind the master, always there and never exported: past a level no music has, or a sound that isn't a number, it fades out in a few ms, says which track it was and mutes that | Tested: `a plugin that screams is gone in 10 ms, named and muted, and the rest plays on` and `ears.rs` (3 ms) |
| Feedback from monitoring | Monitoring through the computer's own speakers starts muted, with a word on headphones | Built, by the devices' names. To try on real laptops |
| Headphones on, a new device begins at full level | A device used for the first time starts 20 dB down | Tested: `a_new_output_starts_quiet_once_and_says_so` |

## 4. Plugins

| What | How it's kept from happening, and the way out | Today |
|---|---|---|
| Crashes while it's scanned | Scanned in a process of its own, and skipped next time | Built |
| Crashes while the song plays | The crash reporter knows whose code it was; the next start opens the song with that one switched off, and offers it back | Built: crash, abort and hang at seven moments, in `tests/cpp/Misbehaving.cpp`. Later: other people's plugins in processes of their own |
| Hangs, or takes a second to answer | A watch on the window's thread says which; Wait, or switch it off | Built |
| Isn't on this computer, or is another version | The sound passes through; its settings stay in the song untouched; the track says so | Tested: settings that are missing or damaged are never replaced by a save |
| A licence window opens behind everything | Plugin windows come to the front; one that asks at start is named | Built; only by hand can it be seen with a real licence window |
| Its delay changes, or is told wrong | Lined up again; a blend takes no harm | Tested |

## 5. The computer

| What | How it's kept from happening, and the way out | Today |
|---|---|---|
| The song is too big for it | Processor and memory are shown, with who takes the most; freeze is offered on that track, one tap, before it stutters | Shown; freeze is there. Offering it: M7's "what's using the processor", bring the simple half forward |
| Memory runs out | Budgets for what's kept; waves and undo give way first; saved before it's tight | Budgets are tested. Not found: what happens at the very end |
| Sleep, a closed lid, a changed display | Playing stops cleanly, a take is ended and kept; all is there on waking | Tested with a made-up clock: the take ends and is kept. Real sleep: `alpha-by-hand.md` |
| Another sample rate, by us or by another program | The song keeps its own; the device is asked back, or converted to, and it's said | Tested: set back once, followed the second time, and never under a playing song |
| No sound at all | One place that walks through it: device, output, master, mutes, with a test tone, and fixes what it finds | Not found. A tester's most likely first message |
| The graphics driver fails | Drawn by the processor instead | Built |
| Virus scanners and Windows' or Apple's gatekeepers | Signed installers; the first run is tried on fresh computers | Signing is planned, not set up |

## 6. Slips of the hand

| What | How it's kept from happening, and the way out | Today |
|---|---|---|
| Something changed and you don't know what | Every action is in the History lane and can be taken back, alone too; the last one is said in words | Built (undo, History, Compare) |
| Everything is silent: a forgotten solo, a fader down, a muted stack | A solo that hides others is visible from anywhere; "Why can't I hear this?" on a track gives the reason and a tap that fixes it | Not found: the question |
| Lost in the window: zoomed away, panes closed, headers odd | "Standard view" puts the window back, and never the song | Heights can be reset. Not found: all of it at once |
| Exported the wrong thing: solo on, a range left set, clipped | Before writing it says what will be heard and what's odd; after it, a listen from inside Backline | "Too loud" is said. Not found: the rest |

## 7. When it happens anyway

- **Report a problem** (plan §4, the logs): one file with what's needed, looked through first,
  sent by hand.
- **Safe start:** hold Shift, or after two failed starts it's offered: no plugins, default
  sound device, default window. The song is opened from there.
- **`backline doctor`** and the repair window share one core, so whatever one can fix the
  other can.
- **The chaos test:** a nightly run that plays, records, edits and saves random songs while it
  fills the disk, takes files and devices away, kills the app and breaks bytes, all by seed.
  Afterwards the song opens and nothing that was saved is missing.

## Where each is built (`alpha.md`)

| Group | Pieces |
|---|---|
| 1. Losing work | 3; the disk and drives in 5; updates in 9 |
| 2. Recording goes wrong | 5 |
| 3. Your ears and speakers | 2 |
| 4. Plugins | 6 |
| 5. The computer | "No sound" in 4; sleep, rates and devices in 5; too big a song in 8; signing in 9 |
| 6. Slips of the hand | 4; exports in 8 |
| 7. When it happens anyway | safe start in 6, reports in 7, the chaos test in 10 |
