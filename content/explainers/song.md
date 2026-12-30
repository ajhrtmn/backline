# Song

The song's own settings: how fast it goes, how its beats are counted, and how Backline plays it.

Try: Set the tempo before you record. Everything timed in beats follows it.

## playhead: Playhead

Where the song is playing. BAR counts bars and beats, TIME minutes and seconds.

Click the ruler to move it, or type transport.goto 5.1. Space plays and stops; Enter goes back to the start. It's the thick light line with a round head; the thin one with a triangle is the edit cursor.

Try: Click a lane while the song is stopped, and Space plays from there.

## record: Record

Record on every armed track from the playhead. Press it again to stop and keep the take.

Arm a track with its R button first. On a stack, the armed tracks in it record, or the one you picked last. While the song plays, R punches in, and R again punches out. If it can't record, it says why.

Try: Set Count-in to one bar to get your hands in place.

## follow: Follow the playhead

Turn the page when the playhead reaches the edge of the window.

Scroll away while it plays and the view stays where you put it, until the playhead is back in sight.

Try: Turn it off to edit one place while the song plays on.

## tempo: Tempo

How fast the song goes, in beats a minute.

Try: Sing the chorus and tap along. That's usually the right one.

## meter: Meter

How beats are counted into bars. 4/4 is four beats a bar, 3/4 is a waltz.

Try: Clap on every "one". If the claps feel wrong, it's another meter.

## tempochange: Tempo change

A place where the song gets faster or slower. It holds until the next change, or ramps there: a steady slide from one tempo to the other.

```figure
caption A step up, then a ramp down
line 5,15 35,15 35,42 60,42 90,10 96,10
label 18,22 step
label 82,34 ramp
```

Clips keep their bars when the tempo changes. Audio still plays at the speed it was recorded at. Right-click the ruler to change the tempo from there on, or type tempo.add 9.1 140. Once a song has a change, they're all in a row on the ruler: drag one to move it.

Try: Two or three BPM faster in the chorus lifts it without anyone noticing why.

## meterchange: Meter change

A bar where the counting changes, like one bar of 2/4 before a chorus. It holds until the next change.

Right-click the ruler to pick one from that bar on, or type meter.add 9 7/8.

Try: Count out loud across the change. The click counts the new meter from its first bar.

## track: Tracks

A track holds one sound of the song: a voice, a guitar, a synth. Audio tracks are for recordings and sound files, instrument tracks for notes. An aux is for effects that several tracks send to, and a stack puts tracks together under one fader.

+ Track over the track names adds one. Audio files dropped below the last track make tracks of their own.

Try: Drop a folder's worth of recordings on an empty song, and each gets its track.

## section: Section

A part of the song with a name: intro, verse, chorus. They're in a row on top of the ruler.

```figure
caption The chorus goes before the verse, with everything in it
line faint 5,10 90,10
line 5,10 30,10 30,22 5,22 5,10
line 33,10 58,10 58,22 33,22 33,10
line 61,10 90,10 90,22 61,22 61,10
curve 75,26 60,42 45,28
label 8,17 intro
label 36,17 verse
label 64,17 chorus
```

Drag one and everything in it goes along, on every track: clips, takes, automation, tempo and meter changes. The rest closes up behind it. A clip that crosses its edge is cut there, and is whole again when you move it back. Tap one for its name, its colour, its bars, and to copy or delete it. To mark a new one, choose New Section in the Transport menu, or type section.add Verse 1 9.

Try: Put the chorus first and play the song from the top.

## alternates: Alternates and sketches

Versions of the whole song side by side: a radio edit, a longer intro, another mix. Each has its own tracks, edits and undo; they share the song's audio files, so another one takes hardly any room.

```figure
caption One song, two ways on. What you change in one isn't in the other
line 8,38 92,38
curve 30,38 42,38 46,18 58,18
line 58,18 92,18
label 10,48 Main
label 62,12 Radio edit
```

Tap the song's name for the list. Backline saves the one you leave before it opens another, and you can do it while the song plays. A sketch is one to try something in: keep it if it's good, or drop it and you're back where you were. Nothing is lost either way: what you drop or remove is kept in the song's folder, in Old Copies.

A Version is a place in the song's past you can go back to. An Alternate goes on beside it.

Try: Start a sketch, mute half the band, and drop it again.

## compare: Compare

What's different between two Versions or Alternates, or between one of them and the song as it is: in words in the list, and drawn over the tracks.

```figure
caption New, moved and gone
line 6,12 28,12
line 28,12 28,28 6,28 6,12
label 14,23 +
line faint 36,12 50,12 50,28 36,28 36,12
line 52,20 64,20
line 60,16 64,20 60,24
line 66,12 80,12 80,28 66,28 66,12
line faint 86,12 97,12 97,28 86,28 86,12
line faint 86,28 97,12
label 10,42 new
label 48,42 moved
label 84,42 gone
```

Tap the song's name, then Compare beside a Version or an Alternate. Tap a line to go to its place. Swap looks at it the other way round. You can go on working: the list follows what you do.

A mixer or a plugin setting has no place in time, so it's only in the list.

Try: Compare this morning's Version with now before you send a mix. It's the list of what you did today.

## hear: Hear A, B or the difference

Plays one of the two songs you compare in place of the song, from the very same spot, so you can flip between them while it plays.

Difference plays only what isn't the same in both: silence means nothing changed. With Same loudness on, the louder of the two is turned down, because louder nearly always sounds better, also when it isn't. The difference is never matched: a change of level is a change.

The first time takes a moment while both are rendered. You hear the song until they're there, and next time it's at once. Your song isn't touched, and nothing of this is in an export.

Try: Tap A and B in turn on the loudest bar of the chorus. If you can't say which is which, go with the simpler one.

## history: History

The song's whole life in a lane above the ruler: a row for each Alternate, and a mark for each Version you saved (a dot), bounce (a square) and export (a triangle). Small dots are ones Backline kept by itself.

Drag along the marks, or tap one, and the tracks show the song as it was then. Press Play and you hear it too. Nothing can be changed while you look, and Now takes you back. What was new in it is said beside its name.

```figure
caption Going back along the marks
line faint 6,14 94,14
line faint 6,28 94,28
label 14,10 Main
label 14,24 Edit
line 40,12 44,12 44,16 40,16 40,12
line 58,12 62,12 62,16 58,16 58,12
line 74,26 78,26 78,30 74,30 74,26
line 60,6 60,34
```

Try: Go back to the first Version you saved and press Play. Then step forward to hear how it became this.

## comping: Comp sections

Puts a song together from the best parts of each Alternate, the way you comp takes. Every row is an Alternate and every column a section: tap the one you want, or swipe along several.

It becomes an Alternate of its own, called Comp, so the songs it's from stay as they are. Choose again as often as you like: only what you've changed yourself since is kept, as a take. A section that's longer or shorter there moves what comes after.

```figure
caption A verse from one, a chorus from another
line faint 6,10 34,10 34,18 6,18 6,10
line 38,10 66,10 66,18 38,18 38,10
line faint 70,10 98,10 98,18 70,18 70,10
line 6,24 34,24 34,32 6,32 6,24
line faint 38,24 66,24 66,32 38,32 38,24
line 70,24 98,24 98,32 70,32 70,24
label 20,16 Verse
label 52,16 Chorus
label 84,16 Outro
```

Try: Make an Alternate with another chorus, then comp the two and flip that chorus back and forth.

## bring: Bring over

Takes a part of another Version or Alternate into the song as it is: a section, a track, a whole stack, or the time you've selected. It plays here just as it did there.

What it takes the place of isn't lost. A recording becomes a take, so you can hear both and choose. Notes stay on the track, muted. The song from before is kept as a Version too, and one Undo takes all of it back.

The tempo stays this song's: what comes over lies on its bars. A track you don't have yet comes with its plugins, and with the bus it goes to.

Try: Sketch another chorus, go back to the song, and bring only that section over.

## key: Key

The note and scale the song is built on. Backline uses it to help you stay in tune.

Try: The last bass note of the song is a good guess.

## click: Click

A metronome: off, only while recording, or always.

Try: Turn it off to listen back. A click hides timing problems as well as causing none.

## countin: Count-in

Bars of click before recording starts, so you can get ready.

Try: One bar is enough for most. Two gives a singer time to breathe.

## lowlatency: Low latency

Cuts the delay between playing and hearing yourself, by switching off plugins that add delay on the tracks you're recording.

```figure
caption Less time between playing and hearing
line 10,4 10,44
line faint 70,4 70,34
line 28,4 28,34
label 10,48 play
label 28,40 hear
label 74,40 before
```

Try: Turn it on if your playing feels like it's dragging, and off again to mix.

## budget: Computer load

How much of what this computer can play live the song needs. Near the limit, sound may crackle.

Try: Freeze the heaviest tracks first.

## listening: Listening level

How loud you hear everything, on this computer. The mix, its meters and every export stay exactly as they are, so turn it down whenever your ears want a rest.

Click the number for a fader. The four buttons are levels of your own: click one to go there, hold it to keep the level you hear now on it. Alt+1 to Alt+4 do the same, and Alt+D goes back and forth between the last two. A sound output you use for the first time starts 20 dB down.

If a plugin suddenly screams, or makes something that isn't sound, Backline silences it within a few thousandths of a second, mutes its track and says which one it was. The computer's own speakers next to an open microphone would howl, so there you don't hear yourself while you record: use headphones, or switch it on in Settings.

Try: Mix quietly for a while, then press Alt+D to check it loud.

## nosound: No sound?

The whole way from your speakers to the song, one step at a time: the sound output, the LISTEN level, a test tone, the song at the playhead, and whether it plays. What's fine says OK; what's in the way has a button that mends it.

Only you can tell whether the test tone is heard. If it isn't, the trouble is after Backline: the computer's own volume, a cable, the speakers' switch, or another output than the one you're listening to.

Try: Play the tone with your headphones on, then choose another output.

## usage: Processor and memory

How hard the computer is working on the song. CPU is the share of the time there is that playing takes; the bright line is its highest in the last ten seconds. MEM is Backline's memory, out of what the computer has.

At 100% there's no time left, and the sound gets a gap: a dropout. A mark with a count stays until you click it, so you know even if you missed it. If it happens during a take, listen to that place again. LOW means the computer is running short of memory, whoever uses it.

Try: Freeze the track with the most plugins and watch CPU go down.

## start: Start page

Begins a new song from a template, or opens one you worked on lately. Each song's Versions open from here too.

Try: Type part of a name, press the down arrow, then Enter.

## patch: Patch

A track's whole setup (instrument, plugins, sends), saved to use in any song. A stack is saved with everything in it.

Try: Get one vocal sounding right, save it as a patch, and start the next song with it.

## strip: Strip

A set of inserts you can put on any track in one go. Backline has a few of its own, and you can save yours.

Try: Apply a strip, then bypass each insert in turn to hear what it does.

## cycle: Cycle

A stretch of the song that plays round and round, with no gap where it starts again.

```figure
caption Plays to the end of the range, then from its start
line 20,14 80,14
line 80,14 80,38 20,38 20,14
line faint 5,14 20,14
line faint 80,14 95,14
label 34,32 round again
```

Drag along the ruler to set it, drag an end to move it, and press C to switch it on or off. Or type cycle.set --from 5.1 --to 9.1. Record while it's on and every time round is a take of its own.

Try: Cycle eight bars and sing the line six times without stopping. The last one plays, and the others wait underneath.

## punch: Punch range

Record only between two places, so the good part of a take on either side is safe.

```figure
caption Only the middle is recorded
line 5,30 35,30
line faint 35,30 65,30
line 65,30 95,30
line 35,14 65,14
label 40,12 recorded
label 8,44 old take
label 70,44 old take
```

Type punch.set --from 5.1 --to 7.1, or select the time first and right-click the ruler. The whole pass is kept in the file, so either end can be pulled open afterwards.

You can also punch by hand: arm a track, play, press R to punch in and R again to punch out.

Try: Punch in on a breath or just before a word. An edit hides best where something new begins.

## preroll: Pre-roll and post-roll

Bars of the song that play before recording starts, and after it punches out. Pre-roll is played instead of the count-in, so you hear the band and come in with it.

Post-roll plays on for a few bars after the punch range, then stops, so you hear whether the end joins up. With none, the song plays on.

Try: Two bars of pre-roll is usually enough to find the feel.

## takes: Takes

Everything recorded on a track, one for each time round. The newest plays; the others are kept, whole, and so is whatever it covered.

Undo takes back a whole recording at once. The takes stay with the track when it's moved, and their files count as used when a song is cleaned up.

Try: Keep the first take. It's often the one with the most life in it.
