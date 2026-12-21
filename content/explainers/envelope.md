# Envelope

Moves a knob once each time something sets it off, then brings it back. It shapes how a setting changes over each hit, beat or note.

```figure
caption Up, down to a held level, then back
line faint 4,6 96,6
line 5,6 18,44 36,24 64,24 90,6
label 8,30 attack
label 34,38 decay
label 50,18 sustain
label 88,20 release
```

Try: Drag it onto a synth's Level or Cutoff with a slow attack, and every note swells.

## trigger: Trigger

What sets it off. Sound: the plugin hears something loud. Beat: the song's grid. Notes: a key is pressed, for instruments.

Try: Beat, with a quick attack on a gain turned down, ducks in time even when no kick plays.

## threshold: Threshold

How loud the sound must be to set it off, when Sound is the trigger.

Try: Raise it until only the main hits count.

## length: Length

How often it's set off, when Beat is the trigger.

Try: 1/4 for every beat, 1 bar for one long shape.

## attack: Attack

How long it takes to get all the way there.

Try: Under 5 ms sounds instant.

## decay: Decay

How long it takes to fall back to the sustain level.

Try: With sustain at 0, this is how long the movement lasts.

## sustain: Sustain

How far from the knob it stays for as long as the note or sound goes on.

Try: 0 for a quick flick, 100 to stay all the way out.

## release: Release

How long it takes to return once the note or sound ends.

Try: Longer than the gap between notes, and it never quite gets home. That can sound smooth.
