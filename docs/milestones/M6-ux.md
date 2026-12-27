# M6 — opening UX pass (Dec 21, 2026)

Walked: the page's Tracks and Mixer views at 1500 × 900 and 1211 × 908 with
the demo song (a separate copy on its own port), and the desktop app's own
pictures from the last smoke test. Screenshots: `docs/images/m6-ux/` (1 the
play key refused, 2 the song at 60 BPM, 3 the mixer, 4 the app's window as it
opens, 5 its Versions window, 6 the canvas in the app). Statements about the
desktop app beyond those pictures come from reading its code; it wasn't
driven by hand.

The pieces, budgets and tests are in `docs/milestones/M6.md`.

## What's there today

- **The canvas can't play.** It has no play, stop or record button, no time or
  bar readout and no moving playhead. Space answers "playback and recording
  run in the desktop app" (picture 1), and the same code answers in the
  desktop app's canvas too. Playing and recording live in the classic window.
- **The app opens in the classic window** (picture 4). The canvas, where
  everything since M2 was built, opens beside it only with `--canvas`.
- **The ruler does one thing:** a click moves the edit cursor. Dragging along
  it does nothing. Nothing is drawn there but bar numbers.
- **One tempo, one meter.** Going from 120 to 60 BPM leaves every clip at the
  same second, so the vocal that sat at bar 3 is now at bar 2 (picture 2).
  Notes inside a MIDI clip do follow the tempo; the clip they're in doesn't.
- **Versions** can be saved, listed and restored: in the classic window
  (picture 5), by command, and on the start page. The canvas's Tracks and
  Mixer views have no Versions control. No screen mentions Alternates.
- **Takes** are numbered files placed on top of each other as clips. The top
  one plays, the others can't be seen.
- **Automation** doesn't exist. The master row draws its fader's level as a
  flat line that can't be edited.
- **No time selection.** You can select one clip, or the clips of a folded
  stack. Comping, bouncing a range, punching and Bring over all need a range
  across tracks.

## Decide first

Each has a recommendation; the questions for AJ are collected in `M6.md`.

1. **The canvas becomes the app.** Everything M6 adds is drawn in the canvas,
   and none of it can be tried without play and record there. Give it a
   transport and open it by default; keep the classic window behind
   `--classic` until M6 closes, then remove it (ADR-0005 already says so).
2. **One ruler, in rows.** From the top: sections, tempo and meter, bars with
   the cycle and punch ranges. Each row has its own height and can be hidden;
   bars always show. An empty tempo row isn't drawn, so a simple song looks
   as it does now.
3. **A time range is a selection of its own,** made with the Select tool
   across one or more tracks, drawn as a band with brackets at both ends.
   Commands take it as `--from`, `--to` and tracks. The cycle is a different
   thing: another shape, another row, and a key to copy one to the other
   (plan §2o).
4. **What a tempo change does to clips.** They stay on their bars, and audio
   is stretched to fit. A clip told to keep its own time stays at its second.
   The clip says which with a word and a symbol, not only a colour
   (BL-ENC-01). ADR-0011.
5. **Lanes under a track share one rule.** Takes and automation both open
   under their track, fold with one arrow, and have a small header with a
   name and one button. Takes come first, then automation. A track that is
   folded shows a count ("5 takes", "3 lanes").
6. ✓ (piece 11: the menu; piece 12: Compare) **Where Versions and Alternates live.** The song's name in the top bar
   gets the Alternate's name beside it ("Demo Song · Radio edit") and opens a
   menu: switch, new, Sketch, save a Version. The History lane is a row above
   the ruler, off until asked for. Compare is a mode of the edit window with
   its list in the right pane, not a window of its own.
7. ✓ (piece 12) **What counts as "changed" in words.** Compare's list is made of sentences
   ("Vox Lead: clip moved from bar 3 to bar 5"), grouped by track, and each
   one is a link to its place. The same sentences fill a Version's automatic
   summary.
8. **Red means recording.** Record and armed tracks already use `clip` red
   (BL-MON-02). Punch points and automation being written need a shape and a
   letter of their own, or a screen full of red says nothing.

## Fix in M6

9. ✓ (piece 1) **Space and R work in the canvas** wherever there is an engine. The page
   keeps its message, since it has no audio.
10. ✓ (piece 1) **METER can't be clicked,** though KEY and TEMPO beside it can (M5 opened
    those two).
11. ✓ (piece 1) **The R button is cut in half on mixer strips** (picture 3): power, S, M
    and R don't fit a strip's width. M6 adds an automation mode to that
    strip, so its button rows need laying out again first.
12. ✓ (piece 11) **"Before restoring …" Versions** land in the same list as the ones you
    named (picture 5). Mark them as automatic and let the list hide them.
13. ✓ (piece 1) **The bar at the top is nearly full at 1211 px.** Transport, position and
    the Alternate's name have to fit. Move Low latency, Click, Count-in and
    Master mono into one group that folds first.
14. ✓ (piece 1) **The toolbar wraps onto a second line** at 1211 px (Keys, 1-key, `?`,
    cursor). The cursor readout moves up to the transport, which gives the
    room back.
15. ✓ (piece 12, for Compare) **Compare and the History lane need room for old and new together.** At
    32 px a clip's ghost and outline can't both be read; Compare gives tracks
    that changed a taller row while it is on.

## Not in M6 from this walk

- Marked M5 elsewhere and still open: windows of their own for the edit view
  and mixer (§2r), the free plugin browser (§2k), the rest of Settings (§2s),
  macros (§2r).
- Who changed this, comments and roles: M8b.
- "When did it change?" (the binary search through Versions): a stretch goal
  in §2, not planned here.
- Audio in the web page: after v1 (§2j). Compare's list and picture work
  there; A/B and null listen don't.
- Fonts for Chinese and Arabic names: still waiting for AJ (M5).

# M6 — closing UX pass (Dec 27, 2026)

Looked at as somebody new would: every picture of tours 1 to 17 (36 of them,
from 420 to 1600 points wide), taken anew from the app, then the code behind
what looked wrong. The items above are all closed. Tests for what was mended:
`crates/bl-webui/src/app/newcomer_tests.rs` and `shown_tests.rs`. Pictures:
`docs/images/m6-17/`, from `scripts/showcase/tour-18.txt`.

## Mended

1. **There was no way on screen to add a track.** Only the system's menu bar
   and the command line could, so the web page had none, and an empty song
   said to type `track.add audio Vox`. Now "+ Track" stands over the track
   names and in the middle of an empty song. The new track is selected and
   scrolled to, however long the song is.
2. **Close up, the ruler was empty** (picture 37 of piece 16): with less than a
   bar in view nothing said where you are, just where clicks are drawn out.
   It numbers beats once there's room, and says the time when even a beat is
   wider than half the window (`bl-edit/src/ruler.rs`).
3. **The song's name didn't look like a menu,** and Versions, Alternates,
   Compare and History are all in it. It has the arrow every other menu has.
4. **Comping sections was only found inside the History lane.** Both are in
   the View menu now, and Comp Sections says what it needs first.
5. **Compare's A and B** were named under other buttons, away from the two that
   play them. The names stand right above them.
6. **Show Actions on Screen** was only in the classic window. It's in the
   canvas now, so in the web page too: each command as it could be typed, with
   tracks and clips by name, its key beside it, and gone after seven seconds.
7. **By touch** (BL-TCH-01): the Pencil's "On a wave" and its menu, the History
   lane's marks and comping sections were only tried with a pointer that
   hovers. Each has a test with a finger now. All three worked.

## Not mended, and why

- **Tracks change colour when one is added, moved or bounced above them**
  (picture 23): a track's colour is its place in the list. It needs a colour
  of its own, kept with the song. M7b colours many tracks at once (plan §2y)
  and should begin with that.
- **A switch in a menu looks like the row that's chosen** ("Show Automatic Ones"
  beside the open Alternate): both are filled. A tick would tell them apart,
  in every menu at once.
- **New Alternate, Rename and Save a Version** put the start of a command in the
  command bar to finish. It works, also by touch, but a field with a name in
  it would be kinder, as saving a strip has.
- **Small targets:** the zoom controls and "+ Track" over the headers are 18 and
  20 points high. Each has a bigger way to the same thing. The touch pass
  (plan §2v, end) goes through all of them.
- **The web page's older DOM version** (`classic.html`) is still served beside
  the canvas. It isn't the classic window, and M6b decides what the page is.
