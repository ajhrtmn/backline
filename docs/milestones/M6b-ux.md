# M6b — opening UX pass (Dec 27, 2026)

Walked: the web page as built from M6's last commit, on a port of its own, at
1366 × 768 (a common Chromebook), 820 × 1180 (a tablet) and 375 × 812 (a phone),
in Chromium on AJ's PC. Phone and tablet are sizes only: no real one was used,
and nothing was tried by finger. Pictures: `docs/images/m6b-ux/` (1 the play key
refused, 2 a new song refused, 3 to 5 a phone's tracks, mixer and More menu, 6 a
tablet). What's said about the code comes from reading it.

Pieces, budgets and AJ's questions: `docs/milestones/M6b.md`.

## What's there today

**It edits, and that's all.** Clips, mixer, automation, sections, Versions,
Alternates and Compare's list work, by the same commands as the desktop.

1. **No sound, and no play button.** Space answers "playback and recording run in
   the desktop app" (picture 1). Under the loops it says "Click a sound to hear
   it"; a click answers that this page has no audio yet.
2. **You can't start a song.** The start page offers Empty, Songwriter, Band, Beat
   and Voices, and each answers "songs open in the desktop app" (picture 2). So
   everybody is in the demo song, which has two clips and no sound.
3. **One song, in 5 MB.** It's kept as text in `localStorage`. There's no list, no
   file to save or open, and no room for a recording.
4. **It's a big download.** 17.5 MB, 5.3 MB compressed. The older page
   (`classic.html`) has a second copy of the core: 9.9 MB, 2.9 MB compressed.
5. **Nothing makes it an app:** no manifest, nothing kept for offline.

**On a phone** (pictures 3 to 5)

6. **Half the width is track headers.** Hi-Hat and Overheads are named "…".
7. **The song's name, tempo, key and place are all inside More.** Play would be too,
   if there were one.
8. **The mixer shows two and a half strips,** with the master over the third and cut
   off at the right edge.
9. **The band's description runs off the screen** on the start page.
10. **Small targets:** the insert slots, zoom buttons and folding arrows are well
    under the 44 points plan §2z asks for on the web.
11. **The command bar is always there.** On a phone it's the largest thing at the
    bottom, where a thumb expects play and record.

**On a tablet** (picture 6) the desktop's layout holds. What it needs is bigger
targets and a long press.

**What works already:** the bars fold to any width, "+ Track" is found at once,
Undo, and every refusal says why.

## What stands in the way (found in the code)

These change the plan's order; §2z didn't have them.

1. **EQ, reverb, delay, chorus, phaser and pitch are Tracktion's**
   (`bl-dsp/src/hosted.rs`). So are the 186 Airwindows effects. In Rust, and so
   ready for the web: gate, compressor, limiter, multiband, utility, tone, noise,
   the three instruments and the MIDI FX. The default strips use the EQ, and the
   templates' sends the reverb and delay: without them no template sounds right.
2. **What the engine is told to play is made in the bridge to C++**
   (`bl-bridge/src/steps.rs`: `EngineSong`, 1,700 lines, with lanes and modulation
   beside it, in types made for C++). A second engine needs the same answer, so
   it moves to a crate both can use, or there will be two sets of rules.
3. **Sound can't all be in memory.** Sixteen mono tracks of five minutes are 920 MB
   as the engine wants them. A Chromebook has 4 GB, and a phone's page gets less.
   It has to be read from storage as it plays.
4. **The project folder is files and threads** (`bl-project`: import, waveforms,
   stretched copies). A page has neither as Rust knows them. Both have to be handed
   in from outside.
5. **Phones give sound and microphone only to pages served over HTTPS.** AJ's PC
   can't serve one to a phone as it is, so even the spike needs a published page.

## What somebody leaving BandLab would miss

BandLab's own pages refuse automated readers. This is from its App Store page, from
search extracts of its help pages, and from four independent guides, read Dec 27,
2026. Nobody was found who had asked users what they rely on, so the order is ours.

**What happens.** From January 22, 2027 recording, editing and mixing in Studio need
a membership, on web, iOS and Android; region by region, and in Japan since November
18 ([We Are The Music Makers](https://wearethemusicmakers.co/news/2026/12/bandlab-ends-free-studio-22-january-2027)).
Prices differ by source: one guide has $14.99 a month. Library, publishing and downloads
of mixes and stems stay free. MIDI comes out only through Studio, so only before that
date.

| They have | Backline Web after M6b | Not in M6b |
|---|---|---|
| Record on a phone or computer, 16 tracks | Yes, as many as the machine plays | |
| 385 instruments, 300 effect presets | Three instruments, 11 effects | **The biggest gap.** More presets are cheap; more instruments come with M7 |
| Drum machine | The step sequencer | |
| Loops | Your own files | A set of our own, once licences are checked |
| AutoPitch | | After v1, by rule |
| Sampler, looper | | M7 |
| Mastering in one tap | The master's limiter and templates | M7b |
| Songs on every device, working together | A file you can move | M8b |
| Publishing, followers | | Never: it isn't what Backline is |
| Song starters, stem splitting, voice changer | | Never: generative or models |

**What they can bring:** a folder of stems as WAV, plus the tempo and key written down
by hand. No source says whether stems all start at 0:00, only to check. Effects are
printed into them. So the import lines them up, shows them, and asks for the tempo.

**The other free places,** by the same guides: Soundtrap asks money for WAV, Amped
Studio gives only MP3 and has ads, Audiotool is for computers, GarageBand is Apple's
only. **openDAW** ([source](https://github.com/andremichelle/openDAW)) is the nearest
to what we want: open source, songs in the browser, no account. Its engine is Rust in
WebAssembly, so the way we've chosen works. It's AGPL: we can learn from how it
behaves, but not take code, since our engine has to be free for app stores (ADR-0018).

**So, what to be best at:** free with no account and no limit but the machine's; WAV out
at full quality; takes and comping; and the
same song in a real desktop app.

## Decide first

Mine to decide, and decided; AJ's are in `M6b.md`.

1. **Play and record are always on screen,** at the bottom on a phone, where the command
   bar is now. The command bar opens from a button there.
2. **One view at a time on a phone:** Tracks, Mixer, Instrument, Lyrics. Track headers
   shrink to a colour, a name and one button; a tap opens the rest.
3. **The first visit starts on the start page,** not in the demo. The demo is one of the
   songs, and it makes a sound.
4. **What isn't on the web says so where you meet it,** with "Open in the app": never a
   button that only refuses.
5. **The page always says where the song is kept:** "Only in this browser", with "Save a
   copy" beside it, until there is a copy.
6. **"Desktop app" goes from every message** the page can now do itself (a dozen or so, in
   `bl-webui` and `bl-web`).

## Wanted: a fader cap that says precision (AJ, Dec 29, 2026)

"kinda big and clunky looking and that doesnt scream precision to me... I want it to be
easy to grab and use sure, but I want to make sure everything fits well and looks well
balanced, well thought out and designed to be clean and obvious."

- **What's wrong:** the cap (36 × 22, ridged) covers the scale and the slot just where the
  level is read, and nothing on it says which line of it counts.
- **Try:** a slimmer cap with one crisp line at the exact level. What a finger or a mouse
  can grab stays as big as it is, unseen. Weigh it against the scale, the meter beside it
  and the small faders in the track headers, so they're one family.
- **It's a design decision:** `faderCap` in `design/tokens.json` and the Fader rule change
  with it. Two or three versions as pictures, before and after, for AJ to choose from
  before anything is built. A piece by itself, with the M6b screens (piece 7 at the latest).

## Wanted: it asks to be touched, and feels like home to everyone (AJ, Dec 29, 2026)

"How this whole thing looks and feels to use is wildly important - I dont need like fluffy
transition animations and such (though if it moves, it should look good while moving) - but
it needs to entice people and not look cumbersome. Inviting and asking to be touched and
used. Intuitive for logic, tools, ableton, reason, bitwig, mpc, reaper, studio one/fender
studio, cuebase, bandlab, and garageband alike. All of them share things, and I like my
metaphors, but want to be inclusive - this includes a pro tools like way of showing inserts
and such like pro tools would on the track headers themselves - the header should be quite
customizable really for what is there and positioning."

- **For every screen from here on:** looked at as somebody would who came from each of
  those. What they all share comes first and under its usual name; a metaphor of our own
  helps and never stands in the way. Motion only where it says something, and then well made.
- **Track headers you arrange yourself,** a design piece by itself: what's on them (meter,
  fader, pan, M/S/R, input and output, inserts and sends as short lists on the track, as Pro
  Tools users expect), where, and how big, for all tracks or one. It folds away by itself on
  a low or narrow track, and what's folded is one tap away (nothing only by hover).
- **Ready-made sets** to start from, named for how you work and not for a brand, so nobody
  has to arrange anything before it feels like home. A set is saved, shared and undone like
  anything else, and each change is a command.
- **How it starts:** a few header layouts as pictures, low, middle and tall, for AJ to pick
  from, together with the fader cap above. Our own layouts: no copied faceplates.

**What AJ said to the first pictures** (Dec 29): "I'd like a few more fader options, and let
people select their own. I was thinking more of a stacked view for the track headers, but
maybe its responsive, so it can go out wide horizontal, but collapses when shrunk?"

**So** ([the board](https://claude.ai/artifact/5DDVyKYrhqd3stFGQrYSjs), AJ's own, private; its
`arrange` and `flow` are the rule in code):

- **The cap is a setting.** Seven to choose from: Needle, Window, Grip, Line, Console, Round,
  Pointer; and a colour: orchid, silver, cream, or the track's. The same choice lies down in
  the track headers. All are grabbed in the same finger-sized place, unseen, and all have one
  line at the exact level. **A new user gets Pointer** (AJ, Dec 29), in orchid.
- **Wide lies flat, narrow stacks up and grows taller** (AJ, Dec 29: "the collapse would be
  more from like horizontal to vertical and the track could get taller"). By default a track
  is as high as its header needs at that width: with Mix as you go 56 points at 660 wide, 106
  at 340, 222 at 142, and all of it is there. Wider is never taller.
- **It fills the room there is,** both ways: the level and the lists take the width, lists
  show more and taller rows as the height allows.
- **"More" only when it's too small:** a height set by hand, or a header under about 140. First
  shorter lists ("+2 more", then "4 inserts"), then as little as possible is folded away, the
  least missed first: in and out, pan, sends, inserts, level, switches. The name always stays,
  with "+3" beside it, which opens the rest.
- Parts go in the order you chose: under each other while the height lasts, then in the next
  column. The knob and the switches share a line where there's room; a knob never stands
  alone at the top of a column.
- **One layout for all tracks of a height,** so parts line up down the page.
- **Sets to start from:** Clean, Mix as you go, Studio. Tapping parts makes your own. A new song
  starts with Mix as you go (AJ: "probably").

**Inserts copy with Option** (AJ, Dec 29: "I also like the option click and drag to copy and
duplicate inserts to other slots"): Option-drag (Alt on Windows and Linux) copies an insert
with its settings, blend, matching and modulators to the slot it's dropped on, on its own
track or another; without the key it moves, as it does today. By touch: "Copy to…" in the
slot's menu. In the mixer, the inspector and the track headers alike.

## Wanted: customizing is something you see and grab (AJ, Dec 29, 2026)

"Make customizing GUI stuff as "wizard" as possible, in like that it should be like drag and
dropish... like a visual way of customizing stuff - idc and idk really how it should look and
work, i mean obvi i care a bit, but I dont want to dictate something dumb - it should just be
easy to use, easy on the eyes, and intuitive... good UX"

- **For every setting of the window that has a look:** you change it on the thing itself, or
  on a picture of it, and see it happen everywhere at once. Menus and commands do the same,
  for those who want them; nobody needs them.
- **Arrange, for track headers:** the parts of a real header lift. Drag one where you want
  it, drag it off to take it away, pull another in from a small tray. All tracks follow while
  you drag. Undo takes back a step, Done ends it. A tap does what a drag does.
- **Fader caps are picked from pictures,** in the same tray; the ready-made sets are one tap.
- **Later the same way:** the mixer's strips, the bar at the top, the panes (plan §2r).
- **And everything you organize or make your own** (AJ: "Same type of wizard mentality for
  like doing the custom controls for plugins and for organizing files and plugins and
  everything"): quick controls (§2w) are made by dragging the knobs you care about off the
  plugin onto a panel of your own and arranging them there; plugins (§2x) and sounds (§2g)
  are sorted by dragging them into folders, favourites and groups you can see. A tap or a
  menu does the same, every step can be undone, and nothing on disk moves unless you say so.

## Wanted: colours, themes, and controls in the track's colour (AJ, Dec 29, 2026)

"I like the idea of choosing colors and themes, and having controls tinted the track color as
well."

- **Controls in the track's colour:** as the fader caps can be already, also its knobs, level,
  sends and buttons that are on, in the header, the strip and the inspector. A switch, off to
  begin with, picked beside the caps.
- **Themes are picked from pictures** that change the whole window as you tap. Each is a set
  of tokens and no code (plan §2r). Every one is checked by a test: text at 7:1, what you grab
  lighter than what it moves along (BL-ACC-02), and record, mute, solo and overload told apart
  in all of them, for colour-blind eyes too (BL-ENC-05).
- **Easy to pass on** (AJ: "Should be easy to import/export these themes and such to share
  them as well..."): a theme, a header layout and a fader choice are saved as one small file,
  by name; dropping it on the window shows it at once, with "Keep" and "Put it back". On a
  phone, the share sheet. The file holds looks only (colours, parts, sizes, a cap), nothing
  that runs. It comes from outside, so it's read as hostile: a size limit, known fields,
  numbers in range, colours that pass the readability test or are said to fail it, and what
  a newer Backline added is skipped and said.
- **A piece by itself,** after the headers and Arrange. Pictures first, for AJ to choose from.

## Wanted: several at once, and a right-click that has it all (AJ, Dec 29, 2026)

"Select multiple tracks and right click to make a stack from them. select regions and ctrl m to
mute and unmute, the right click context menu should feel like logic in a lot of ways... bounce
in place... change colors and other valuable things like that..."

- **There today:** Ctrl/Cmd+M mutes the selected clip; a clip's right-click has mute, bounce in
  place, colour, fades, normalize, join, repeat, follow. A track's has bounce, freeze, on/off,
  automate and the headers' look.
- **What's missing under it:** only one clip and one track are selected at a time
  (`EditState::selected_clip`, `selected_track`); no command makes a stack from tracks; a track's
  colour is its place in the list (`Theme::track_colour`), so it can't be chosen, and changes
  when the track is moved.
- **Several at once:** Shift takes all in between, Ctrl/Cmd one more; a box dragged round clips;
  a Select button for a finger (BL-TCH-01). Mute, solo, arm, faders, colour, delete, move,
  duplicate and bounce then do them all, as one step to undo. Mixed ones go the same way: with
  any still sounding, Ctrl/Cmd+M mutes all.
- **A track's menu:** Make a stack from these (summing or folder), take out of the stack, colour,
  rename, duplicate with or without its clips, bounce in place, freeze, on/off, hide, save as a
  patch, delete. The headers' look stays, last.
- **A clip's menu:** what it has, and cut, copy, paste, split at the cursor, rename, loop, select
  all after it or on its track, a new track from these. Grouped the same in both: what's done
  most is on top, its key beside it. Order and words our own.
- **Cmd/Ctrl+D duplicates the selected tracks** (AJ: "cmd/ctrl D to duplicate tracks like
  logic"): a new one below each, with its instrument, plugins, sends and settings, and no
  clips. What was clicked last decides: with a clip or a stretch of time selected it duplicates
  that. There's no `track.duplicate` command yet, and
  Cmd/Ctrl+D is Duplicate in one of the key sets only (`bl-edit/src/keys.rs`): all of them get it.
- **Colour** is a grid of swatches, for tracks and clips; it's kept in the song.

## Wanted: a tuner, and recording that's set up at a glance (AJ, Dec 29, 2026)

"Easy tuner like logic, and easy count in and pre-post rolling for looped takes and such like a
tools and logic blend"; "Smart punch ins like pro tools"

- **There today** (M6 piece 5, tested to the sample): count-in of 0 to 2 bars, pre-roll and
  post-roll of 0 to 16, a cycle whose every pass is a take, a punch range, and punch on the fly:
  R while an armed track plays drops in and out, nothing missing at either end, and what was
  played around it is kept in the file.
- **What's missing is seeing it.** Pre-roll and post-roll are in the ruler's right-click menu;
  nothing says that R drops in; the click "while recording" is silent for a punch by hand;
  pre-roll has no place in a cycle that begins at the song's start.
- **One small panel by the Record button:** count-in, pre-roll, post-roll, click, cycle as takes,
  punch; each a tap, and what Record will do now in one line ("2 bars before, takes from bar 9
  to 13, 1 bar after"). The rolls are flags on the ruler too, dragged like the cycle.
- **With looped takes:** the count-in or pre-roll plays once, before the first pass; the
  post-roll once, after the last.
- **Smart punches:** Record drops in and out while it plays (the button too, for a finger); the
  punched clip's edges drag out to uncover what was played before and after; short crossfades at
  both ends; several tracks at once; a second punch over the first is a take of its own.
- **A tuner:** one tap on an audio track or by the bar at the top, big enough to read with a
  guitar in your hands: note, cents, a needle; reference pitch; mutes the track while it's open
  if you like. Listens before the inserts, adds nothing to the sound. No pitch finder in the
  code yet: look in Groundwork and open source first.

## Wanted: the bar at the top, your way (AJ, Dec 29, 2026)

"The top "control bar" should probably be customizable to for order and visibility and such too"

- **The same hands as the track headers** (BL-OWN-01): in Arrange its parts lift; drag one to its
  place, drag it off to hide it, pull others in from the tray. Ready-made sets are one tap, and a
  command and the right-click menu do the same.
- **There today:** `app/bar.rs` draws groups in a fixed order (`Group`), and folds what doesn't
  fit under "More". That stays: what you hide is under "More" too, so nothing is ever lost, and
  Play and Record always stay on the bar.
- **Parts that aren't on it to begin with,** in the tray: the listening level, count-in and rolls,
  the tuner, Save a Version, Undo and Redo.
- **It goes in the look's file** (`bl-webui/src/look.rs`, a field `bar`): an older Backline skips
  it and says so. Order and moving are `header.rs`'s; make them a part both use.

## Wanted: windows of their own (AJ, Dec 29, 2026)

"I also think they will want break out windows for editor vs mixer vs piano roll and plugins and
stuff that arent locked to the main window..."

- **Any of them can be pulled out:** the mixer, the tracks, the piano roll, the browser and our
  own plugins' settings. Drag its tab off the window, or tap a button on it; a command and the
  menu do the same. Closing the window puts it back where it was.
- **Free of the main one:** on any screen, in front or behind, any size. Each remembers its
  place and its screen, and comes back there next time; a screen that's gone brings its
  windows onto one that's there.
- **One song, one app:** the same selection, playhead, undo, keys and look in all of them.
  A key works whichever window is in front.
- **There today:** hosted plugins have windows of their own (`EditBinder::openPluginWindow`).
  The canvas is one window: `CanvasWindow` runs one `App` for one size. Each window needs its
  own place, size and egui input, over the one `App` and song; what's under it (waveforms,
  fonts) is shared, and a window that's hidden costs nothing.
- **On a phone, a tablet and the page** there's one window: there it's a full screen that
  swipes, or a split.

## Wanted: backwards, twice and half as fast, and a choice of stretching (AJ, Dec 29, 2026)

"right click menu option on regions/clips to reverse and quick 2x and .5 speed stretches (I like
how ableton lets you pick different stretch algorithms and how some shift pitch with speed, and
some that maintain pitch and formant) I would also love a formant shift plugin..."

- **There today:** `clip.stretch <clip> 2x` at the same pitch, one way of stretching (Rubber
  Band's finer engine, ADR-0012). `2x` means twice as long. Nothing plays a clip backwards.
- **Right-click a clip:** Reverse, Twice as fast, Half as fast, Speed as recorded; on one or
  many, one step to undo, each a command. In words, so nobody has to know which way "2x" goes.
- **Reverse** plays what the clip shows, backwards: the same place and length, fades and gain
  lines turned with it, and twice is exactly as before. The recording isn't touched. MIDI clips
  too: the notes are mirrored.
- **How it's stretched** is picked per clip, by what it's for, with a sound to compare on the
  clip itself:
  - *Like tape:* faster is higher, slower is lower. No stretching at all, so nothing is smeared.
  - *Keep the pitch* (today's, what a new clip gets), and one for drums, whose hits stay sharp.
  - *Voice:* pitch and formants are kept apart, so a voice moved up is the same person.
- **A formant plugin:** formants up and down in semitones without the pitch, pitch without the
  formants, and a mix; on a track, played live. Rubber Band has both for a file; live it's the
  delay that decides, so measure that first. Our own DSP in `bl-dsp` if it's too long.

## Wanted: a clip knows its key, and can be put in another (AJ, Dec 29, 2026)

"Also some sort of auto key detection for a clip and a "re-key/transpose" feature that isn't just
straight +/- steps, it intelligently changes the key of the clip..."

- **There today:** a song has a key (`song.rs`), the scale lock knows its notes (`scale.rs`), a
  clip can be moved by whole semitones (`clip_transpose`). A finder of keys, from
  the pitches heard, works in the loop library (`bl-loops/src/analyse.rs`); start there.
- **A clip shows the key it hears,** with how sure it is, and up to two others it could be. It's
  worked out off the audio thread, once per recording, and kept. You can say it's another.
  Drums, and what has no key, say nothing.
- **Change key…** in the clip's right-click, first choice the song's key. You hear it before you
  take it. Rules only, no model:
  - Every note keeps its place in the scale: the third of A minor becomes the third of C major.
    A note outside the scale keeps its distance to the step under it.
  - The nearest way there, up or down, so a part stays in its range; "Only shift it" is beside
    it, for straight semitones.
  - MIDI is exact and can be undone to the note. One voice at a time (singing, bass, a lead) has
    each note found and moved by itself, slides and vibrato kept, formants kept (8e's Voice).
- **Recorded chords come after the alpha** (AJ: "chords can be post-alpha"): their notes have to be pulled apart first. A spike says
  what's good enough to offer; until then such a clip says so and offers the straight shift.

## Wanted: everything done to a clip, in one list (AJ, Dec 29, 2026)

"Logics clip inspector is a good feature - shows all things done that are "soft-mutations" like
gain, transposition, fades and such"

- **Select a clip and the Inspector says what's been done to it:** gain and its line, fades and
  crossfades, repairs drawn on its wave, stretch and how, transpose, loop, mute, tempo, colour,
  what it was bounced from; later reverse (8e) and key (8g). None of it touches the recording.
- **Only what was done stands out.** What's as recorded is one quiet line, "+ Change something",
  that opens the rest; so a clip that's untouched is a short list.
- **Each is changed right there,** with a knob, a number or a switch, and has "as recorded" to
  put it back by itself; "All as recorded" is one step to undo. The same commands as by hand.
- **Several clips:** what's the same in all is shown, what differs says "mixed", and a change
  goes to all of them, gain and transpose by the same amount.
- **A clip with something done to it shows that on itself** where there's room (gain, x2, +3), so
  you know to look. A tap on it opens that line.
- **Where:** in the Inspector on the left, there as soon as a clip is selected on the grid, like
  Logic's region inspector (AJ: "In logic its on the left when you select a region on the grid").
  It folds, and stays as you left it; the track's inserts and fader are under it. With no clip
  selected it's gone. In a narrow window it's where the Inspector is.

