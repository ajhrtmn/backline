# Limiter

Stops the sound from ever going over a ceiling. It looks slightly ahead and turns peaks down before they arrive, so you can raise the level without clipping.

```figure
caption Peaks are held under the ceiling
line faint 2,34 98,34
curve faint 2,6 14,46 26,10 40,30 52,8 64,49 78,12 88,28 98,6
curve 2,6 10,28 14,33 19,28 26,10 40,30 52,8 60,29 64,33 69,29 78,12 88,28 98,6
label 86,39 ceiling
```

Try: Raise the input gain until the meter shows 2 or 3 dB of reduction on the loudest parts. More than that and drums start to lose their snap.

## ceiling: Ceiling

The highest level it lets out, as true peak (what a speaker really receives, not only the numbers in the file). -1 dBTP is safe for streaming.

Try: Leave this at -1 for anything that will become an MP3 or a stream.

## gain: Input gain

How hard the sound is pushed into the ceiling. This is what makes it louder.

Try: Turn on Gain match in the plugin and push it. If it sounds worse at the same loudness, that's what the extra level costs.

## release: Release

How quickly it lets go after a peak. Short is louder but can turn gritty on bass; long is smoother.

Try: With heavy limiting on a bassy mix, go from 1 ms to 100 ms and listen to the low end clear up.
