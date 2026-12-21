# Gate

Closes when the sound is quiet, so the gaps go silent. It hides hum, bleed and room noise between notes, and can make drums tighter.

```figure
caption Sound under the threshold is shut out
line faint 2,20 98,20
curve faint 2,6 12,9 20,7 28,42 40,24 50,9 60,7 68,44 80,25 90,9 98,6
curve 20,1 26,30 28,42 40,24 48,8 52,1
curve 60,1 66,30 68,44 80,25 88,8 92,1
label 88,38 open
```

Try: On a snare track with cymbal bleed, raise the threshold until the bleed goes but every soft hit still opens it.

## threshold: Threshold

How loud a sound must be to open the gate. Set it above the noise and below the quietest note you want.

Try: Raise it until notes start going missing, then back off a few dB.

## range: Range

How far down it turns the sound when closed. -80 dB is silence; -10 dB only leans on the noise, which often sounds more natural.

Try: Go from -80 to -12 and listen to the gaps: a little room between hits can sound better than none.

## attack: Attack

How fast it opens. Fast keeps the front of a drum; a little slower avoids a click on bass notes.

Try: On a bass, raise it from 0.05 ms until the click at the start of each note goes.

## hold: Hold

How long it stays open after the sound falls below the threshold. It stops the gate from chattering on a note that wavers as it fades.

Try: If the end of a note flutters, raise this until it doesn't.

## release: Release

How slowly it closes. Short is tight and obvious; long lets the note fade out by itself.

```figure
caption A longer release follows the note's own fade
curve faint 5,4 12,44 35,26 60,14 95,4
curve 5,4 12,44 30,28 38,12 44,1
label 58,30 longer fades naturally
```

Try: On toms, lengthen it until you hear the drum ring instead of being cut.

## sc_hpf: Sidechain HPF

Makes the gate deaf to low sound when it decides to open. Kick rumble in a snare mic then won't open it. What you hear isn't filtered.

Try: Raise it to about 200 Hz on a snare and watch the kick stop opening the gate.
