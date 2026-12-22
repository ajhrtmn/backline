# Song

The song's own settings: how fast it goes, how its beats are counted, and how Backline plays it.

Try: Set the tempo before you record. Everything timed in beats follows it.

## playhead: Playhead

Where the song is playing. BAR counts bars and beats, TIME minutes and seconds.

Click the ruler to move it, or type transport.goto 5.1. Space plays and stops; Enter goes back to the start. It's the thick light line with a round head; the thin one with a triangle is the edit cursor.

Try: Click a lane while the song is stopped, and Space plays from there.

## record: Record

Record on every armed track from the playhead. Press it again to stop and keep the take.

Arm a track with its R button first. If it can't record, it says why.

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

## start: Start page

Begins a new song from a template, or opens one you worked on lately. Each song's Versions open from here too.

Try: Type part of a name, press the down arrow, then Enter.

## patch: Patch

A track's whole setup (instrument, plugins, sends), saved to use in any song. A stack is saved with everything in it.

Try: Get one vocal sounding right, save it as a patch, and start the next song with it.

## strip: Strip

A set of inserts you can put on any track in one go. Backline has a few of its own, and you can save yours.

Try: Apply a strip, then bypass each insert in turn to hear what it does.
