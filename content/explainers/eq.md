# EQ

Turns parts of the sound up or down by pitch: lows, middles and highs. The two shelves move everything below or above a point; the two bells move the area around one.

```figure
caption A low shelf, a dip in the middle and a lifted top
line faint 2,25 98,25
curve 2,36 14,35 26,27 38,24 48,13 58,24 72,26 84,34 98,36
label 12,42 low shelf
label 48,6 bell
label 86,42 high shelf
```

Try: Boost a narrow bell a lot and sweep it until something sounds ugly. Then cut there, gently.
Try: Cutting what's in the way usually works better than boosting what you miss.

## loFreq, hiFreq: Shelf frequency

Where the shelf begins. The low shelf moves everything below it, the high shelf everything above.

Try: For a voice, start the low shelf at 120 Hz and turn it down to take out rumble without thinning it.

## loGain, hiGain: Shelf gain

How much the lows (or highs) are turned up or down. Right of centre boosts, left cuts.

Try: 2 dB of high shelf is enough to add air. Check it against the original after a break: ears get used to bright.

## loQ, hiQ: Shelf slope

How sharply the shelf steps from unchanged to changed. Higher is steeper, with a slight bump at the corner.

Try: Leave it low unless you want that bump, for instance to firm up a kick.

## midFreq1, midFreq2: Bell frequency

The centre of the area this bell changes.

```figure
caption The bell moves along the pitch range
line faint 2,20 98,20
curve faint 10,20 22,22 32,40 42,22 54,20
curve 44,20 56,22 66,40 76,22 90,20
label 14,8 lower
label 86,8 higher
```

Try: Some places to know: 250 Hz is mud, 800 Hz is boxy, 3 kHz is where words are clear, 7 kHz is where "s" is sharp.

## midGain1, midGain2: Bell gain

How much the area is turned up or down.

Try: Keep moves within 3 or 4 dB at first. If you need more, the recording may be asking for something else.

## midQ1, midQ2: Bell width

How wide an area the bell moves (called Q). Low is broad and musical; high is narrow, for picking out one problem.

```figure
caption Low Q is wide, high Q is narrow
line faint 2,12 98,12
curve 2,13 25,20 50,40 75,20 98,13
curve faint 40,12 46,18 50,40 54,18 60,12
label 84,28 low Q
```

Try: Boost with a low Q, cut with a higher one.

## phaseInvert: Invert

Turns the whole waveform upside down. On its own you hear nothing; next to another mic on the same source it can bring back or remove low end.

Try: Flip it and keep the setting with more body.
