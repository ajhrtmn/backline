# What great producers and mixers would miss

AJ, Dec 30, 2026: "think like great producers and mixers... determine what more we are missing
or could tweak for use optimizations". Nothing here is built yet; AJ picked the order
("Decided", below). It rests on ways of
working that are widely known (mixing loud and quiet, everything patched in before the song
arrives, committing early, parallel busses), not on asking anyone. No names of people go in the app.

**What they have in common:** they decide fast, by ear, and never lose the balance. So each row is
judged by how many steps lie between hearing something and having changed it.

## Already here

Listening quietly at the press of a key (LISTEN), two mixes as loud as each other (`compare.match`),
what a plugin changes and nothing else (delta listen), gain-matched plugins, ready-made reverb and
delay returns, trim on top of automation, freeze and bounce in place, Alternates for a mad idea,
saved strips, "Why can't I hear this?".

## Ranked: most music for the least work first

| # | What | The moment it's for | Now | Size |
|---|---|---|---|---|
| 1 | **Your own strips:** a few big knobs you name, each moving one or several settings, over any plugins on the track. Made by hand, saved with a saved strip, used on any track | "More bite, less boom", without opening four windows | A saved strip brings the plugins back, never the knobs that matter. Plan §2w has knobs for one plugin at a time, in M7 | A piece |
| 2 | **Hear it as others will:** one button each for mono, a small speaker and one ear, behind the mix like LISTEN, never in an export | Does the bass survive a phone? | `master.mono` changes the song itself, and can be left on in an export | Half a piece |
| 3 | **A finished song beside yours,** as loud as yours, one key back and forth, past the master's plugins | "Is it too dark?" answered in a second | Planned (plan §2y); Compare has the loudness part | Half a piece |
| 4 | **Crushed underneath:** a parallel compressor beside the ready-made reverbs, on any tracks | Drums or a voice that need weight without losing their snap | Three steps by hand | Small |
| 5 | **Move several faders as one** without a stack: a group you make by touching them | "All the guitars down a hair" | Stacks only (a VCA track can be added, and does nothing yet); planned for M7b, plan §2y | Half a piece |
| 6 | **Start with it all patched in:** a template whose busses, returns and strips take new tracks by their names | The first ten minutes of every mix | Templates are there; nothing goes to its place by itself | A piece |
| 7 | **Commit while recording:** the sound with its plugins on disk, the plain one kept beside it | Deciding the sound at the microphone | Planned for the hardware page only (`M3.md`) | Half a piece |
| 8 | **The whole song slower or lower while you record,** back to normal after | A part that's too fast, a voice with another colour | Planned for M7b (plan §2y); tape-like clips come sooner, with piece 8e | A piece |
| 9 | **Capture a microphone:** Backline plays the sweep, says where to stand, records and names each take. For the microphone module in Stripline, and for anyone's room or pedal | Making the measurements without a mistake | By hand, from the guide | Half a piece |
| 10 | **The microphone module** (Stripline's, not Backline's): its curve by distance and angle, how it gives when it's loud | A voice through a microphone you don't own here | Waits for the measurements | Several pieces |

## Decided (AJ, Dec 30, 2026)

| Rows | When |
|---|---|
| 2 and 4 | In the alpha, piece 8i |
| 1 | In the alpha, piece 8j, right after 8a, whose selection it uses |
| 9, then 10 | When the measuring of microphones begins; not tied to a milestone. 10 is Stripline's and needs what 9 records |
| 3, 5 and 8 | Where they already are: M7b |
| 6 and 7 | Later, not placed yet |

## Your own strips, a first look

A saved strip already holds the plugins, their order and settings (`bl-templates`). A face would be a
small list beside it: a knob's name, and for each setting it moves the plugin, the setting, where it
starts and ends. Turning it is one command and one step to undo; its settings can still be moved by
hand. Modulators already move a setting by a depth, so the way there exists. To settle first: what
the knob shows after somebody has moved a setting under it, and how a lane records it.
