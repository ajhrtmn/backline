# Plugins

A plugin changes the sound that passes through its slot, or makes one. Backline didn't make this one, so here is what plugins of its kind do.

Try: Bypass it and listen for what goes missing. That's what it's doing.

## off: Plugins that are off

When a plugin crashes or stops answering, Backline opens again without it, so the rest of the song goes on. The sound passes through its slot, and its settings wait in the song.

Try: Press Try it again. If it goes wrong once more, look for a newer version of that plugin from whoever makes it.

## eq: Equaliser

Turns parts of the sound up or down by pitch, to make room for others or bring out what matters.

```figure
caption Some areas up, some down
line faint 2,25 98,25
curve 2,18 16,20 30,34 44,27 56,12 70,24 84,34 98,35
```

Try: Cut first, boost second, and check it against bypass at the same loudness.

## dynamics: Dynamics

Controls the difference between loud and quiet: compressors and limiters hold peaks down, gates and expanders push quiet sound away.

```figure
caption Loud and quiet move closer together
line faint 8,4 92,46
curve 8,4 40,20 52,25 66,28 92,33
```

Try: Push it too far on purpose to hear what it does, then back off to half.

## saturation: Saturation

Bends the waveform gently, or not so gently, to add overtones. It makes sound warmer, thicker or distorted, and quiet parts easier to hear.

```figure
caption The tops of the wave are rounded off
wave faint 4,25 96,25 2 23
curve 4,25 9,36 15,39 21,39 27,25 32,14 38,11 44,11 50,25 55,36 61,39 67,39 73,25 78,14 84,11 90,11 96,25
```

Try: Match the loudness before you judge it: distortion is also louder.

## tape: Console and tape

Copies the small side effects of mixing desks and tape machines: soft peaks, a little colour, and tracks that seem to belong together.

Try: Used lightly on many tracks it adds up. On one track you may hear nothing.

## reverb: Reverb

Puts the sound in a space, with many quick echoes that blur into a tail.

```figure
caption A sound and its tail
line 10,2 10,46
curve faint 14,40 35,22 60,10 95,2
```

Try: Use it on a bus with sends, so several tracks share one room.

## delay: Delay

Repeats the sound after a while, once or many times.

```figure
caption Repeats, each quieter
line 10,2 10,46
line 32,2 32,33
line 54,2 54,23
line 76,2 76,15
```

Try: Time it to the song, so the echoes land between the words.

## modulation: Modulation

Keeps the sound moving: chorus, flanger, phaser, tremolo and vibrato all shift something back and forth.

```figure
caption Something moves back and forth
wave 4,25 96,25 3 14
```

Try: Slow and shallow first. You should miss it when it's gone, not notice it when it's there.

## filter: Filter

Lets some pitches through and takes others away: only the lows, only the highs, or a band between.

```figure
caption Highs fade out above a point
curve 4,34 40,34 54,33 64,24 76,6
```

Try: Move it slowly over a whole section to build up to a chorus.

## stereo: Stereo

Changes how the sound spreads from left to right.

Try: Check it in mono. What disappears there won't be heard on a phone.

## dither: Dither

Adds a whisper of noise when a file is made smaller (to 16 bit), so fades end smoothly instead of crackling.

Try: Use it once, last on the master, and only for the final export.

## instrument: Instrument

Makes sound from notes, from a keyboard or a MIDI clip. It sits first on an instrument track.

Try: Go through its presets with the song playing, not alone.

## utility: Utility

A tool for measuring, testing or fixing, rather than for colour.

Try: If you can't hear it, that may be the point. Look at its readings.

## other: Plugin

Changes the sound that passes through this slot. Its own window or its maker's manual says how.

Try: Turn on Delta to hear only what it changes.
