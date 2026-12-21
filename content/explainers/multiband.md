# Multiband

Three compressors, for the lows, mids and highs, each pulling loud sound down and lifting quiet sound up. All of it at once makes a sound dense, bright and very loud.

```figure
caption Each band is squeezed towards the middle from both sides
line faint 34,2 34,48
line faint 66,2 66,48
curve faint 2,10 18,42 34,22 50,34 66,14 82,20 98,6
curve 2,20 18,32 34,25 50,29 66,24 82,27 98,20
label 18,6 low
label 50,6 mid
label 82,6 high
```

Try: Start with Depth at 0 on a synth or drum bus and bring it up slowly. Stop when it stops getting better.

## depth: Depth

How much of the whole effect is applied. At 0 nothing happens; at 100 both the pulling down and the lifting work fully.

Try: 20 to 40 is often enough to thicken a part without anyone noticing why.

## time: Time

Makes every band react faster (below 1) or slower (above 1). Fast is aggressive and can crackle on bass; slow is smoother.

Try: On a drum loop, compare 0.3 with 3 and listen to the hits soften or poke through.

## down_threshold: Down threshold

The level above which each band is turned down.

Try: Raise it to leave the loud hits alone and only lift what's quiet.

## down_ratio: Down ratio

How hard sound over the down threshold is pulled back. 2:1 is gentle, 10:1 is close to a wall.

Try: Drop it to 2 and hear the hits come forward again.

## up_threshold: Up threshold

The level below which each band is lifted.

```figure
caption Quiet sound comes up, loud sound comes down
line faint 8,4 92,46
curve 8,14 28,20 50,25 70,29 92,33
label 24,30 lifted
label 78,20 pulled down
```

Try: Raise it and hear reverb tails and room sound come up from underneath.

## up_ratio: Up ratio

How strongly quiet sound is lifted towards the up threshold.

Try: High settings bring up hiss as well as detail. Listen in the gaps.

## up_max: Most lift

The most it may turn quiet sound up. It keeps silence and hiss from being pulled right up.

Try: Lower it to 12 if the noise between notes gets loud.

## low_gain, mid_gain, high_gain: Band level

Turns this band up or down after it has been squeezed. Use it to rebalance the tone.

Try: If the result is harsh, bring High down 2 or 3 dB before touching anything else.

## xover_low, xover_high: Band split

Where one band ends and the next begins. The low split sits between lows and mids, the high split between mids and highs.

Try: Move the low split so the kick's weight sits in the low band and the bass guitar's notes in the mids.

## output: Output

The level of the finished sound.

Try: Bring it down until switching the plugin off doesn't change the loudness. Then judge the sound.
