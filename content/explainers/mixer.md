# Mixer

Every track has a strip. Sound runs down it: from the input, through the inserts, to the fader and pan, then out to the master. Sends copy some of it to a bus on the way.

```figure
caption Input, inserts, fader, then output, with a send to a bus
line 4,30 18,30
line 18,22 18,38 38,38 38,22 18,22
line 38,30 50,30
line 50,22 50,38 68,38 68,22 50,22
line 68,30 96,30
line faint 74,30 74,8 96,8
label 28,44 inserts
label 59,44 fader
label 90,36 out
label 88,14 send
```

Try: Start with every fader down, bring up the most important part, then add the others around it.

## fader: Fader

How loud the track is in the mix. 0 dB leaves it as it is; up is louder, down is quieter.

Try: Turn the whole mix down until it's nearly silent. Whatever you still hear is what's too loud, or just right.

## pan: Pan

Where the track sits between left and right. Things in different places are easier to tell apart.

```figure
caption Parts spread from left to right
curve faint 4,8 26,36 50,42 74,36 96,8
line 50,4 50,34
line 24,6 24,24
line 76,6 76,24
label 50,46 voice
label 14,30 guitar
label 87,30 keys
```

Try: Keep kick, bass and voice in the middle, and move everything else out in pairs.

## panmode: Pan mode

How the knob places a stereo track. Balance turns one side down. Stereo moves the whole picture. Dual places left and right separately. Binaural places it around your head, for headphones.

Try: Use Dual to tuck a wide piano into one half of the picture.

## mute: Mute

Silences the track. It keeps playing along, so you can bring it back at any moment.

Try: Mute parts one by one in the chorus. If you don't miss one, the song may not need it.

## solo: Solo

Plays only this track, and any others you solo.

Try: Solo to find a problem, then fix it with everything playing. Nobody will hear the track alone.

## arm: Record arm

Gets the track ready to record. Press record and only armed tracks take sound in.

Try: Arm it and play the loudest part before you record. The meter should stay well under 0.

## monitor: Hear it while recording

You hear the track through Backline while it records, with its plugins. Off records just the same but in silence. A stack's switch is for every track in it.

Try: Switch it off if your interface already plays you back, or you'll hear yourself twice.

## power: Track on or off

Switches the whole track off, plugins and all, so it costs the computer nothing. Mute only silences it.

Try: Switch off old ideas instead of deleting them.

## mono: Mono

Adds left and right together into one. Good for bass, kick and anything that should be solid in the middle.

Try: If a sound gets thinner in mono, its two sides are cancelling each other.

## inserts: Inserts

Plugins the track's sound passes through, top to bottom. The order matters: each one works on what the one before it made.

```figure
caption Sound passes through each plugin in turn
line 50,48 50,40
line 26,40 26,30 74,30 74,40 26,40
line 50,30 50,24
line 26,24 26,14 74,14 74,24 26,24
line 50,14 50,4
```

Try: Swap an EQ and a compressor. EQ first, and the compressor reacts to your changes.

## bypass: Bypass

Lets the sound pass the plugin untouched, so you can compare. The settings are kept.

Try: Close your eyes, click it a few times until you lose count, and pick the one you like.

## blend: Blend

How much of the plugin you hear beside the sound that goes into it. 100% is the plugin alone, 0% is as if it weren't there.

```figure
caption Two paths into one: the sound as it was, and the plugin's
line 4,25 26,25
line faint 26,25 26,42 74,42 74,25
line 26,25 26,10 38,10
line 38,4 38,16 62,16 62,4 38,4
line 62,10 74,10 74,25
line 74,25 96,25
label 50,24 plugin
label 50,48 as it was
```

Blending squashed drums with the drums as they were is called parallel compression. On an EQ or a filter the knob changes the shape of the curve and not only how strong it is, because the two paths are shifted against each other. If a blend sounds hollow, the plugin has told Backline the wrong delay; use it at 100%.

Try: Squash a drum bus hard with a compressor, then bring the blend up from 0% until it's fat but still snaps.

## gainmatch: Gain match

Trims the plugin's output to be as loud as its input. Louder nearly always seems better; this takes that trick away.

Try: Turn it on, then bypass and compare. Now you hear what the plugin does.

## delta: Delta

Plays only what the plugin changes: the difference between what goes in and what comes out.

```figure
caption Out minus in leaves the change
wave faint 4,34 96,34 4 10
wave 4,34 96,34 4 14
wave 4,8 96,8 4 5
label 50,20 only the difference
```

Try: On a compressor you hear what it takes away. If the tune is in there, it's working too hard.

## sidechain: Sidechain

Lets another track control this plugin. The usual one: the kick drum turns the bass down for a moment, so both fit.

```figure
caption When the kick hits, the bass dips
line 10,28 10,48
line 40,28 40,48
line 70,28 70,48
curve 4,18 9,18 12,4 22,14 36,18 40,18 43,4 53,14 66,18 70,18 73,4 83,14 96,18
label 25,42 kick
label 25,23 bass
```

Try: Compressor on the bass, keyed from the kick, 3 or 4 dB of reduction, quick release.

## sends: Sends

Copies some of this track to a bus, such as a shared reverb. The knob sets how much; its name opens everything else it can do.

Try: Send several tracks to one reverb in different amounts. They'll sound like one room, some nearer than others.

## sendon: Send on or off

Stops a send without losing its level. The dot is lit while it sends.

Try: Turn a reverb send off for the verse and on again for the chorus.

## prepost: Pre or post

Where the send takes the sound. POST is after the fader, so the send follows it down. PRE is before, so it doesn't.

Try: POST for effects. PRE for a headphone mix that mustn't change when you move faders.

## input: Input

What this track records: one of your interface's inputs, or a pair for stereo.

Try: One microphone is one input. Stereo is for two mics or a keyboard's left and right.

## output: Output

Where the track goes. Main is the master; a bus lets you treat several tracks as one.

Try: Send all the drums to one bus and put a gentle compressor on it.

## meter: Meter

How loud the track is right now, with a line that holds the highest peak. Use it to spot trouble, and your ears for the rest.

Try: Aim for peaks around -10 on each track, and the master will have room.

## meterpoint: Meter point

Where the meter listens: before the fader (PRE) or after it (POST).

Try: PRE for recording, to see what really comes in. POST for mixing.

## readout: Readout

The number under the fader. Click it to change what it shows: peak hold, true peak, or loudness over a moment, a few seconds or the whole song.

Try: Peaks tell you about clipping, loudness (LUFS) about how loud it feels.

## loudness: Loudness

How loud the song feels, in LUFS. M is right now, S the last few seconds, I the whole song since you pressed Reset, LRA how much it varies.

Try: Press Reset, play the song from start to end, and read I.

## truepeak: True peak

The highest level a speaker will really reach, which can be above the highest number in the file. Over -1 dBTP can distort once the song becomes an MP3.

```figure
caption The real curve goes higher than the measured points
line faint 4,38 96,38
curve 10,8 30,34 50,45 70,34 90,8
line faint 30,4 30,34
line faint 70,4 70,34
label 50,49 true peak
```

Try: If it says OVER, lower the limiter's ceiling rather than the fader.

## target: Loudness target

The loudness you're aiming for. The number after it is how far the song is from it so far.

Try: Most streaming services play everything at about -14 LUFS, so louder than that gains nothing.

## mastermono: Master mono

Plays the whole mix in mono, as a phone or a club might.

Try: Anything that vanishes needs less width.

## stack: Track stack

Several tracks in one place, folded or open. A summing stack is also a bus, so one fader and one set of plugins works on all of them.

Try: Make a stack of the backing voices and balance them once.

## freeze: Freeze

Turns a track or a whole stack into finished audio, so its plugins stop using the computer. The fader, pan and sends still work, and unfreezing brings everything back.

Try: Freeze heavy instruments when the computer starts to struggle.

## bounce: Bounce in place

Makes clips, a stretch of time, a track or a stack into plain audio on a new track that sounds the same. The old one is only switched off and hidden, and the song as it was is kept as a Version.

Try: Bounce a synth line, then cut it up like any recording.

## silence: Why can't I hear this?

Every reason in the song that this track is silent where the playhead is, each with a button that puts it right: a mute, a solo somewhere else, a fader or a send that's down, automation, something switched off, a clip that's muted, a missing sound, no input. If there are several, all of them are there, and it's heard once the last is gone.

If nothing in the song keeps it quiet, a plugin may: leave them out one at a time. After that it's the speakers, and "No sound?" walks there.

Try: Solo a track, then ask another one why you can't hear it.

## hide: Hidden tracks

A hidden track isn't in the window, but it sounds as it did. What you select across it leaves it alone.

Try: Hide what's finished, and tap the count above the track names to see it all again.

## modulators: Modulators

Something that turns a plugin's knobs for you: an LFO goes back and forth, an envelope moves on each hit, a follower listens to the loudness.

```figure
caption A violet ring shows how far the knob is moved
curve faint 34,10 24,25 34,40 50,46 66,40 76,25 66,10
curve 40,33 50,38 60,33
line 50,25 60,37
label 50,4 the ring shows how far
```

Try: Drag a modulator's name onto a knob. The ring is how far it goes, the dot is where it is now.
