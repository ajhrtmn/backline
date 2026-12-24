# Automation

A lane under the track that moves one setting for you as the song plays: the fader, pan, mute, a send, or any setting of a plugin.

Try: Right-click a fader, choose Automate, then click in the lane that opens to put in a few points.

Shift+A opens and closes a track's lanes. When they're open, the last one is for whatever you moved last: click in it and the lane is made.

## lanes: Automation lanes

Each lane moves one setting. Click the line to add a point, drag a point to move it, and double-click it to take it out. What a lane says wins over the knob or fader while the lane is on.

Drag over an empty part to choose a stretch; Delete takes its points out. Right-click a lane's name for more: turning it off, removing it, or a lane for another setting.

```figure
caption The level drops for a verse, then comes back up
line faint 6,42 94,42
line 6,12 30,12 40,32 64,32 74,12 94,12
```

Try: Put two points a beat apart just before a chorus and pull the second one up.

## shapes: The line between two points

Right-click a stretch of the line to choose how it gets from one point to the next. Straight goes there evenly. Fast does most of the way early, slow does it late, like a fade. S-curve is gentle at both ends. Hold stays put and jumps at the next point, and stairs climb there in even steps.

```figure
caption Straight, slow, s-curve and stairs
line 4,42 22,8
line 28,42 34,40 39,34 43,24 46,8
line 52,42 57,40 61,25 65,10 70,8
line 76,42 81,42 81,33 86,33 86,25 91,25 91,16 96,16 96,8
```

Try: Set a stretch on a filter's cutoff to stairs, with one step to a beat.

## draw: Drawing

With the pencil, drag along a lane to draw freely; it keeps only the points the line needs. The "Draws" menu beside the tools gives it a shape instead: straight, a curve, or stairs that follow the grid. Hold Alt (Option on a Mac) and drag a stretch of the line to bend it.

Try: Draw a slow wave on a pan lane and listen to the part move.

## on: Turning a lane off

Off, a lane keeps its points but lets go of the setting, which goes back to where its knob or fader stands. A quick way to compare.

Try: Turn a lane off while the song plays, and on again.
