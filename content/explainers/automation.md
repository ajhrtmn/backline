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

## modes: Automation modes

What moving a control does to its lane while the song plays. Read plays the lanes and writes nothing. Touch writes while you hold a control, then goes back to the lane. Latch goes on from where you let go until you stop. Write writes over every lane from play to stop. Trim pushes the lane up or down by as much as you move.

A cut corner means the track writes, and it fills while the song plays. One undo takes back the whole pass.

```figure
caption In Touch the line is yours while you hold on, then the lane's again
line faint 6,36 94,36
line 6,36 30,36 40,14 60,20 66,36 94,36
```

Try: Put a vocal in Touch, press play, and ride its fader through one line.

## stretch: A stretch of a lane

Drag along an empty part of a lane to choose a stretch. The box round its points has handles: the middle pushes them all up or down, or carries them along the song (with Ctrl, or Cmd on a Mac, it leaves a copy). The top and bottom make what they do larger or smaller, and the sides tilt it.

Cut, copy, paste, duplicate and split work as they do on clips, with the same keys. A stretch can be pasted on another track or into another setting: it goes as far along that control as it did along its own.

```figure
caption The same moves, twice as large
line faint 6,36 30,28 50,36 70,28 94,36
line 6,36 30,20 50,36 70,20 94,36
```

Try: Choose a chorus in a vocal's fader lane and lift the middle a little.

## snapshot: Snapshots

Writes where controls stand into their lanes, without playing. Move what you like, then take one: it goes into the time selection, or from the playhead up to each lane's next point. What's before and after stays as it was.

Try: Select a bridge, find a level, a pan and a reverb send that suit it, and press Shift+W.

## follow: Lanes follow clips

When a clip is moved, copied or cut, the automation under it goes with it, in the same undo step. Turn this off to move clips and leave the lanes where they are.

If a clip goes to a track without the same plugin or send, that lane stays behind, and Backline says so.

Try: Move a clip that has a fade drawn on its fader, then undo and do it with the switch off.
