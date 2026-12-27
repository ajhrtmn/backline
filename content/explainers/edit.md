# Editing

Tools decide what the pointer does to a clip. Modes decide where things land when you let go. Nothing here changes the recording itself: trims and fades can always be undone or pulled back out.

Try: Stay on the Smart tool. It does most jobs, depending on where you point.

## smart: Smart tool

Picks the right tool by where you point in a clip. The right edge loops at the top and trims at the bottom, the left edge trims, the small handles along the top fade, the line sets gain, the top half selects and the bottom half moves. Point at a clip and its handles show.

```figure
caption The right edge loops above and trims below; fades sit just inside
line 6,4 6,46 94,46 94,4 6,4
line faint 18,4 18,46
line faint 80,4 80,46
line faint 18,25 94,25
line faint 18,33 32,33 32,46
line faint 80,33 66,33 66,46
label 49,30 select
label 49,14 move
label 25,39 fade
label 73,39 fade
label 87,35 loop
label 87,14 trim
label 12,25 trim
```

Try: Move slowly over a clip and watch the pointer change.

## trim: Trim tool

Moves the start or end of a clip, to hide or show more of the recording. The hidden part isn't lost.

```figure
caption Pulling an edge hides sound without deleting it
line faint 6,10 6,40 94,40 94,10 6,10
line 26,10 26,40 74,40 74,10 26,10
wave 28,25 72,25 6 9
wave faint 8,25 24,25 2 9
wave faint 76,25 92,25 2 9
```

Try: Trim to just before the first note, then add a tiny fade so the edge doesn't click.

## stretch: Stretch a clip

Makes a recording longer or shorter without cutting it. Hold Alt (Option on a Mac) and pull an edge: all of it still plays, slower or faster, at the same pitch, and the number beside the edge says how many times as long it is. A rougher copy plays at once, and a better one takes over when it's ready.

```figure
caption Pulled to the right, the same waves take longer
line faint 6,10 6,40 50,40 50,10 6,10
wave faint 8,18 48,18 4 6
line 6,10 6,40 94,40 94,10 6,10
wave 8,31 92,31 4 6
```

Try: Stretch a drum fill so it ends right on the next bar. Small changes sound cleanest, so past about 1.5 times listen closely.

## loop: Loop a clip

Repeats a clip for as long as you drag. Take the top of its right edge and pull; a notch marks each time round, and it lands on whole repeats when you're close. Drag back to the first notch to play it once. Fades and the gain line belong to the whole length, not to each repeat.

```figure
caption One bar, dragged out to four
line 6,10 6,40 94,40 94,10 6,10
line faint 28,10 28,40
line faint 50,10 50,40
line faint 72,10 72,40
wave 8,25 26,25 1 9
wave faint 30,25 48,25 1 9
wave faint 52,25 70,25 1 9
wave faint 74,25 92,25 1 9
```

Try: Loop a drum bar four times, then split the last repeat and change its ending.

## select: Select tool

Marks a stretch of time, to cut, copy, delete or loop it.

Try: Mark one bar and press the key for split or delete.

## range: Time selection

A stretch of time across tracks, dragged with the Select tool or over an empty lane.

Delete clears it, D copies it to right after, X cuts at both ends and Z zooms to it, on every track it covers. A stack brings its tracks. In grid mode its ends land on the grid; Shift frees them. Escape lets go of it.

Try: Select four bars across the drums and press D twice.

## cursor: Edit cursor

Where split, trim to cursor and capture act: the thin line with a triangle.

Click a lane to put it there. The song needn't be playing, and it isn't the playhead.

Try: Click where a breath starts and press X.

## gain: Gain tool

Turns the clip itself up or down, before any plugins. The waveform grows or shrinks to match.

Try: Even out loud and quiet phrases here first. The compressor then has much less to do.

## pencil: Pencil tool

Draws: gain points in audio clips, notes in MIDI clips, and lines, curves or stairs in automation lanes. Zoom in until the wave is a line, and it draws on the wave itself, to take out a click.

"On a wave" in the toolbar says what a stroke does there. Draw over: the clip plays the line you draw. Smooth: swipe over the click, and it's filled in from the sound on both sides. Put back: the recording plays there again. A line along the clip's foot shows where something was drawn. Your recording's file is never changed.

Try: Smooth a click a lip or a cable made, and listen to the word it was in.

## scissors: Scissors tool

Cuts a clip in two where you click. Nothing sounds different until you move or delete a part.

A line shows where the cut will land. In Grid mode that's the nearest grid line; hold Shift, or use Slip mode, to cut exactly where you point. Click inside a time selection to cut every selected track at once. "All tracks" in the toolbar cuts them all, and so does holding Alt/Option. On a touch screen, slide the line into place before you let go.

Try: Cut before and after one wrong word, then delete it.

## join: Join clips

Makes one clip of several on a track, exactly as they sound now: fades, gain, stretching and crossfades included. Gaps become silence.

Recordings are joined into a new file; the old ones stay in the song's folder, and Undo brings the clips back.

Try: Drag along the pieces of a finished take and press J, so it moves as one.

## slip: Slip mode

Clips land exactly where you drop them, with no snapping.

Try: Nudge a late snare hit until it feels right rather than looks right.

## grid: Grid mode

Clips jump to the nearest grid line, so they stay in time.

```figure
caption A clip lands on the nearest line
line faint 10,2 10,48
line faint 30,2 30,48
line faint 50,2 50,48
line faint 70,2 70,48
line faint 90,2 90,48
line faint 36,30 36,42 74,42 74,30 36,30
line 30,8 30,20 68,20 68,8 30,8
```

Try: Use it for loops and beats. Switch to Slip for played parts, or you'll iron out the feel.

## shuffle: Shuffle mode

Keeps clips end to end. Take one out and the rest close the gap; put one in and they move along.

```figure
caption Remove the middle clip and the next one moves up
line 6,30 6,44 30,44 30,30 6,30
line faint 32,30 32,44 56,44 56,30 32,30
line 58,30 58,44 82,44 82,30 58,30
line 6,6 6,20 30,20 30,6 6,6
line 32,6 32,20 56,20 56,6 32,6
```

Try: Great for cutting a pause out of speech. Take care in music: everything after it moves.

## spot: Spot mode

Asks for the exact time to put the clip, instead of dragging.

Try: Use it when someone gives you a time for a sound effect.

## division: Grid size

How far apart the grid lines are, in notes or bars.

Try: 1/16 for drums, 1 bar for moving whole sections.

## follow: Follow the tempo

Whether a clip keeps its bars when the song's tempo changes. A clip that keeps its own time stays at its minutes and seconds instead, and says so on its label.

Try: Let the music follow, and give speech or a sound effect its own time.

## fades: Fades

Brings a clip in from silence at its start, or out at its end. A few milliseconds stop clicks; seconds make an ending.

```figure
caption Quiet at both ends
curve 4,4 18,30 30,42 70,42 82,30 96,4
wave faint 4,12 96,12 14 6
```

Try: Put a very short fade on every cut. You won't hear it, and you won't hear a click either.

## fadeshape: Fade shape

How the fade moves. Linear is steady, convex rises fast then levels off, concave starts slowly, and an S-curve is slow at both ends.

```figure
caption Four ways from quiet to loud
line faint 10,5 90,45
curve 10,5 30,27 55,40 90,45
curve 10,5 45,10 70,23 90,45
curve 10,5 28,9 50,25 72,41 90,45
label 34,40 convex
label 70,10 concave
```

Try: Concave often sounds most natural at the end of a song.

## zoom: Zoom and track height

Shows more of the song, or more of its detail. Above the track names are two controls: the first zooms time, the second makes every track higher or lower. Drag one, click its - or +, or double-click its middle to fit everything in the window. Tracks and lanes you sized by hand grow in proportion.

To size one track or one lane, drag the bottom edge of its header. It snaps to standard heights; double-click the edge to set it back.

```figure
caption The same track, low and high
line faint 6,8 6,18 94,18 94,8 6,8
wave faint 8,13 92,13 9 3
line 6,24 6,46 94,46 94,24 6,24
wave 8,35 92,35 9 9
```

Try: Drag along a verse on two tracks, then zoom to the selection. The verse fills the window both ways.

## order: Move a track

Drag a track by its name, or by its strip in the mixer. A line shows where it lands. Over the middle of a stack the whole stack lights up, and the track goes in it. Drag to the left of a stack's last track to go out below the stack. Escape puts it back.

```figure
caption Between two tracks it lands there; on a stack it goes in
line 6,8 94,8
label 20,4 Drums
line faint 14,18 94,18
label 26,13 Kick
line 14,28 94,28
line faint 14,38 94,38
label 26,33 Snare
```

Try: Put the tracks you're working on next to each other. It changes nothing you hear, unless a track goes into or out of a stack that has plugins or a level of its own.

## crossfade: Crossfade

Fades one clip out while the next fades in, so the join can't be heard.

```figure
caption One goes down as the other comes up
curve 4,42 36,42 50,33 64,4
curve 36,4 50,33 64,42 96,42
```

Try: Put it on a breath or a drum hit, where a small change goes unnoticed.

## clipgain: Clip gain

How much louder or quieter this clip plays, before the track's plugins.

Try: Match two takes here, so both hit the compressor equally hard.

## normalize: Normalise

Sets the clip's gain so its loudest sample reaches -1 dBFS. It changes the level only, not the sound.

Try: It matches peaks, not how loud things feel, so check by ear.

## singlekey: Single-key mode

Lets plain letters run commands: no Ctrl or Cmd needed. Press ? with the pointer over nothing to see them all.

Try: Learn trim, split and fade first. Editing becomes much quicker.
