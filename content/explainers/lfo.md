# LFO

Turns a knob back and forth for you, over and over, in time with the song or at its own speed. It makes wobbles, sweeps, tremolo and slow drift.

```figure
caption A setting moves up and down around where its knob stands
line faint 4,25 96,25
wave 4,25 96,25 3 16
label 84,46 how deep
label 14,8 the knob
```

Try: Drag it onto a synth's Cutoff, set the length to 1/2 and the depth to 30 %.

## shape: Shape

The path it takes. Sine and triangle glide, saws ramp and jump back, square switches between two places, Random picks a new place each cycle, and Drift wanders smoothly.

```figure
caption Sine, saw, square and random
wave 3,26 22,26 1 11
line 28,15 38,37 38,15 48,37 48,15
line 54,15 54,37 63,37 63,15 72,15 72,37
line 78,20 83,20 83,34 88,34 88,16 93,16 93,28 98,28
label 13,45 sine
label 38,45 saw
label 63,45 square
label 88,45 random
```

Try: Saw down on a gain, one beat long, gives the pumping of a dance track without a sidechain.

## sync: Sync

On, it follows the song's tempo and starts from the same place in every bar. Off, it runs at its own rate.

Try: Sync for anything rhythmic. Off for vibrato, chorus-like movement and drift.

## length: Length

How long one cycle takes, in notes or bars.

Try: Long lengths (4 bars) feel like someone slowly turning the knob.

## rate: Rate

How many cycles a second, when it isn't synced.

Try: 5 or 6 Hz is a singer's vibrato. Below 0.2 Hz you feel it without noticing it.

## phase: Phase

Where in the cycle it starts. 180° starts halfway, so it moves the opposite way.

```figure
caption The same wave, started later
wave faint 4,25 96,25 2 14
curve 4,11 15,25 27,39 38,25 50,11 61,25 73,39 84,25 96,11
```

Try: Two tracks with the same LFO, one at 180°, take turns.

## way: Way

Both ways swings either side of where the knob stands. One way only moves away from it and comes back.

Try: Use One way when the knob is already as low as it should go.
