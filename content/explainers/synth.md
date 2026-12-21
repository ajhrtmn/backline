# Synth

Builds a sound from scratch. Two oscillators make a raw, bright tone, a filter takes the brightness away, and two envelopes shape how each note starts and ends.

```figure
caption Oscillators go into a filter, then a volume envelope
line 4,14 4,36 24,36 24,14 4,14
line 38,14 38,36 60,36 60,14 38,14
line 74,14 74,36 96,36 96,14 74,14
line 24,25 38,25
line 60,25 74,25
line faint 7,19 12,31 12,19 17,31 17,19 22,31
curve faint 41,30 49,30 54,24 58,17
line faint 77,17 80,32 84,26 90,26 94,17
label 14,42 oscillators
label 49,42 filter
label 85,42 envelope
```

Try: Hold one low note and move only the cutoff. Most of what people call a synth's character is that one knob.

## osc1, osc2: Oscillator shape

The raw sound. Saw is bright and buzzy, square is hollow, triangle is soft, and sine is a pure, flute-like tone.

```figure
caption Saw, square, triangle and sine
line 3,15 13,37 13,15 23,37 23,15
line 28,15 28,37 38,37 38,15 48,15 48,37
line 53,26 58,37 68,15 73,26
wave 78,26 97,26 1 11
label 13,45 saw
label 38,45 square
label 63,45 triangle
label 88,45 sine
```

Try: Saw for strings and basses, square for hollow leads, sine an octave down for weight.

## semis: Osc 2 pitch

Moves the second oscillator up or down in semitones. 12 is an octave, 7 a fifth.

Try: -12 thickens a lead. 7 makes every key a power chord.

## detune: Osc 2 detune

Puts the second oscillator very slightly out of tune with the first. The two beat against each other, which sounds wide and alive.

```figure
caption Two nearly equal waves swell and fade as they drift apart
wave faint 4,25 96,25 9 6
curve 4,32 20,45 38,29 50,26 62,29 80,45 96,32
label 50,8 slow beating
```

Try: 5 to 10 cents is lush, 25 is a honky-tonk piano.

## mix: Osc mix

The balance between the two oscillators. 0 is only the first, 100 only the second.

Try: Go to each end first to hear what they are, then find the middle.

## cutoff: Cutoff

Where the filter starts taking away highs. Low is dark and muffled, high is bright and open.

```figure
caption Everything above the cutoff fades away
curve 4,34 40,34 54,33 64,24 76,6
line faint 60,3 60,44
label 60,47 cutoff
label 86,16 taken away
```

Try: Put an LFO on this knob, one bar long, and you have a filter sweep.

## reso: Resonance

Boosts the sound right at the cutoff, so the filter whistles and squelches.

```figure
caption A peak grows at the cutoff
curve faint 4,28 40,28 56,27 66,18 78,4
curve 4,26 38,26 52,30 58,45 65,24 78,4
label 72,42 peak
```

Try: Turn it up and sweep the cutoff: that's the acid bass sound.

## envamt: Filter env

How far the filter opens on each note, in semitones. Below zero it closes instead.

Try: Low cutoff, high amount and a short filter decay make a pluck.

## fattack: Filter attack

How slowly the filter opens when a note starts.

Try: A long one makes a brass swell or a pad that blooms.

## fdecay: Filter decay

How quickly the filter falls back after opening. Short is plucky, long is a slow close.

Try: Shorten it to 150 ms on a bass and hear it start to bounce.

## fsustain: Filter sustain

How open the filter stays while you hold the note.

Try: At 0 a held note ends dark; at 100 it stays as bright as it began.

## attack: Attack

How slowly the note gets loud.

```figure
caption Attack, decay, sustain and release over one note
line 5,4 22,44 38,26 68,26 92,4
label 9,30 attack
label 36,40 decay
label 54,20 sustain
label 88,22 release
```

Try: 2 ms is a hit, 500 ms is a swell.

## decay: Decay

How long the note takes to settle from its peak to the sustain level.

Try: With sustain at 0 this is the whole length of the sound.

## sustain: Sustain

How loud the note stays for as long as you hold it.

Try: 0 for plucks and bells, 100 for organs.

## release: Release

How long the note lingers after you let go.

Try: Too long and chords smear together. Shorten it until changes are clean.

## level: Level

How loud the instrument is, before its inserts and the fader.

Try: Set it so the meter sits near -18 dB, and leave the fader for mixing.
