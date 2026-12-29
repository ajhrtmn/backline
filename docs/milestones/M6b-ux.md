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
