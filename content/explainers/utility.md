# Utility

Simple jobs with no colour of their own: level, polarity, stereo width, swapping sides and removing a constant offset.

## gain: Gain

Turns the sound up or down, cleanly. Handy before a compressor or an amp, where how hard you push matters.

Try: Put it before a compressor and raise it 6 dB. The compressor works harder though none of its own settings moved.

## flip_l, flip_r: Polarity

Turns this side's waveform upside down. Alone it sounds the same, but two mics on one source can cancel each other, and flipping one brings the body back.

```figure
caption Two opposite waves cancel; flip one and they add up
wave 5,34 95,34 3 10
wave faint 5,14 95,14 3 10
label 50,2 flipped, it lines up
```

Try: On the second mic of a snare or guitar, flip both sides and keep whichever setting has more low end.

## width: Width

How wide the stereo image is. 0 is mono, 100 is as it came in, 200 pushes the sides out.

```figure
caption From one point in the middle to wide on both sides
line 50,8 50,42
curve faint 35,8 28,25 35,42
curve faint 65,8 72,25 65,42
curve 20,8 8,25 20,42
curve 80,8 92,25 80,42
label 50,46 mono
```

Try: Widen a pad to 150, then press the master's mono check. If it nearly vanishes, it was too wide.

## swap: Swap L/R

Puts the left side on the right and the right on the left.

Try: Useful when overheads were plugged in the wrong way round: the hi-hat should be on the same side as in the other mics.

## ms: Mid/side

Encode turns left and right into middle and sides, so the next plugin can treat them apart; Decode turns them back. Use them as a pair, with the plugin between.

Try: Encode, then an EQ, then Decode.

## dc: DC filter

Removes a constant offset you can't hear but which wastes headroom and can click at edits.

Try: Switch it on if a waveform sits above or below its centre line.
