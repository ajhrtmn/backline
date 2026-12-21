# Compressor

Turns loud moments down so a part sits at a steadier level. Everything over the threshold is pulled back, then the whole part can come up, so quiet words are heard and loud ones don't jump out.

```figure
caption Sound over the threshold comes out less loud than it went in
line faint 8,4 92,46
curve 8,4 40,20 52,25 66,28 92,33
line faint 46,2 46,23
label 60,6 threshold
label 80,24 quieter
```

Try: On a vocal, lower the threshold until the reduction meter moves on most words, then bypass it and compare.
Try: Listen to the quiet ends of words. They should come forward; if breaths jump out too, ease off.

## threshold: Threshold

How loud the sound has to be before it's turned down. Lower means more of the performance is caught.

```figure
caption Only the peaks above the line are turned down
line faint 2,34 98,34
curve 2,6 12,44 22,14 34,30 46,10 58,48 70,18 82,31 98,6
label 86,39 threshold
```

Try: Set it so only the loudest notes trigger the meter, then lower it until it moves all the time. Hear the part go from controlled to squeezed.

## ratio: Ratio

How hard loud moments are pulled down. At 4:1, a peak 4 dB over the threshold comes out only 1 dB over it. 2:1 is gentle, 8:1 is firm, 20:1 is nearly a wall.

```figure
caption The higher the ratio, the flatter the line above the threshold
line faint 8,4 92,46
line 8,4 46,23 92,34
line 8,4 46,23 92,26
label 80,38 2:1
label 80,20 10:1
```

Try: Push it to 20 and hear the part stop breathing, then come back until it feels alive again.

## knee: Knee

How gradually it starts working around the threshold. A wide knee eases in, so it's harder to hear; a knee of 0 switches at once.

```figure
caption A soft knee bends slowly, a hard one has a corner
line faint 8,8 50,28 92,34
curve 8,8 32,19 50,26 68,30 92,34
label 50,38 knee
```

Try: On a voice use a wide knee. On a snare try 0 and listen for a firmer grab.

## attack: Attack

How fast it reacts once the sound gets loud. A slow attack lets the front of each hit through, so drums keep their punch; a fast one softens it.

```figure
caption A slow attack lets the first part of the hit through
line faint 5,5 12,46 60,30 95,5
curve 5,5 12,46 24,28 60,20 95,5
label 34,42 punch gets through
```

Try: On drums, go from 0.1 ms to 30 ms and listen to the click of the stick come back.

## release: Release

How fast it lets go once the sound is quiet again. Too fast can pump or sound rough; too slow and it never lets go between notes.

```figure
caption After the loud part, the level climbs back over the release time
line 5,40 25,40
curve 25,40 27,16 45,16 60,28 75,37 95,40
label 72,22 release
```

Try: Set it so the reduction meter returns to zero just before the next beat. The part should seem to move with the song.

## makeup: Make-up

Turns the result up (or down) after compressing. Peaks were pulled down, so there's room to raise everything.

Try: Match the level with it bypassed. Louder always seems better, so a fair comparison needs equal loudness.

## auto: Auto make-up

Raises the level by itself, about as much as the threshold and ratio took off. Make-up then trims from there.

Try: Switch it off to hear how much quieter the compressing alone makes the part.
