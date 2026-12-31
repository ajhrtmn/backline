# Recording troubles, by hand (alpha piece 5)

Each of these is caused in the tests with a made-up interface (`tests/cpp/Troubles.cpp`). Real
drivers have their own ideas, so go through it once on Windows, on a Mac and on Linux. About
fifteen minutes each. Use a new song and a track you don't mind losing.

Before you start: an interface, headphones, one track with its input chosen, armed, monitor on.

| # | Do | It should | Windows | Mac | Linux |
|---|---|---|---|---|---|
| 1 | Rest on Record without pressing it | Say how much recording still fits on the disk | | | |
| 2 | *Mac, first start only:* arm a track | Backline says why, then the Mac asks. After Allow, "The microphone is on" and the meter moves | – | | – |
| 3 | Switch Backline's microphone off in the system's settings, then record | After two seconds: "this computer doesn't let Backline hear the microphone", with a button that opens the right page. Switch it on again afterwards | | | – |
| 4 | Turn the gain all the way down, record 5 seconds | After two seconds: "Nothing is coming in". Turn it up: the words go | | | |
| 5 | Shout into it, or turn the gain up until it's too loud | "Too loud on ..."; afterwards the take has a mark along its top there | | | |
| 6 | Unplug the interface in the middle of a take | Recording stops, the take is kept, it says which device you're on now | | | |
| 7 | Plug it in again | "... is back and in use" within a few seconds, nothing pressed. Record: you hear yourself as before | | | |
| 8 | Unplug it while the song plays, and plug it in again | The song plays on through the computer's own output, and goes back to the interface when you press Stop | | | |
| 9 | Change the sample rate in another program (Audio MIDI Setup on a Mac; the driver's own panel on Windows) while Backline stands still | It's set back once, and said. Do it again within a minute: Backline follows, and says so | | | |
| 10 | Close the lid, or put the computer to sleep, in the middle of a take; wake it | "The computer went to sleep", the take up to there is kept, the next one works | | | |
| 11 | The song on a USB drive: pull it out in the middle of a take, plug it in, open the song again | "The song's drive went away"; on opening, the recording is offered and is all there up to the pull | | | |
| 12 | *Mac:* `sudo killall coreaudiod` in Terminal while the song plays | A short silence, then it plays on from there | – | | – |

In none of them may Record be covered, a dialog come up in the middle of a take, or the song change
by itself. Write what happened in the empty cells, or tell the next chat.

# Plugins that misbehave, by hand (alpha piece 6)

The tests do this with a made-up plugin. Real ones, with their own windows and licences, only a person can see.

| # | Do | It should | Windows | Mac | Linux |
|---|---|---|---|---|---|
| 1 | Open the window of a plugin you own (its slot, then Open) | It comes up in front of Backline, stays there while you click in Backline, and lets other programs in front | | | |
| 2 | Add a plugin whose licence isn't active yet | Its question is in front, and Backline says which plugin is asking | | | |
| 3 | With a plugin's window open, end Backline by force (Task Manager, Force Quit) and start it again | The song is back. No plugin is switched off: none was hanging | | | |
| 4 | Hold Shift while Backline starts | "This is a safe start": no plugins, the standard device and window. Close it, start it as usual: all is as it was | | | |
| 5 | `plugin.off <name>` in the command bar, then "Try it again" on its slot | Its window closes and the sound passes through; then it's back with the settings it had | | | |
| 6 | If you know a plugin that crashes: let it | Backline opens again without it and says so; the song is whole | | | |

# Recording notes, and Capture, by hand (alpha 8k)

About five minutes. A new song, one instrument track, one audio track with a microphone or a guitar.

| # | Do | It should | Windows | Mac | Linux |
|---|---|---|---|---|---|
| 1 | Select the instrument track, press Record, play the letters A to K, press Space | The keys come up, the notes are drawn as you play, and a clip with them is left where you played | | | |
| 2 | The same with a MIDI keyboard | The same, and in time with the click: tell the next chat if it's early or late | | | |
| 3 | Arm the audio track, record a few seconds | The waveform grows behind the playhead | | | |
| 4 | Armed, Record off: press Play and play along, stop, press Capture | It's said once that it isn't being recorded; Capture puts the take where you played it | | | |
| 5 | Armed, the song standing still: play something, press Capture | The take is at the cursor, without the silence around it | | | |
| 6 | Settings, how far back: 10 minutes, then off | The cost is shown. Off, nothing is kept | | | |
