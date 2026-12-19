# Stripline design rules

Generated from the approved reference catalog (design/catalog/catalog.html). All 35 items approved by AJ, Nov 7, 2026.

Levels: **MUST** hard rule · **SHOULD** default, break only with a written reason · **NEVER** forbidden · **MAY** allowed. Cite rule ids in commits.

## Principles

Three ideas decide every design question.

- **PRI-01** · MUST · Precision first. Curves, grids, spectra and numbers are flat, exact and never decorated.
- **PRI-02** · MUST · Tactile only where hands go: knobs, faders, footswitches and the VU meter.
- **PRI-03** · MUST · Character lives in margins: era plates, capsules, speed lines and the optional skin.
- **PRI-04** · MUST · Every picture has its number next to it.
- **PRI-05** · NEVER · Decoration covering a value, curve, meter or control.

## Color

One accent for what is live; every other color has one meaning.

| Token | Value | Name | Use for |
| --- | --- | --- | --- |
| `color.bg` | #111315 | Base surface | Every screen background |
| `color.panel` | #15181A | Panel | Displays, editor surfaces |
| `color.raise` | #1B1F21 | Raised | Tiles, cards, readouts |
| `color.line` | #262B2E | Hairline | Dividers and panel borders |
| `color.text` | #E6E8E6 | Primary text | Values and labels |
| `color.muted` | #9AA3A0 | Secondary text | Captions, units, hints |
| `color.signal` | #4FD18B | Signal (accent) | Selection, output, live, “on” |
| `color.gr` | #F0A04B | Gain reduction | Anything removed: GR, suppression |
| `color.clip` | #E86A6A | Clip / error | Overs, errors, mute, destructive |
| `color.mod` | #C78BEA | Modulation | Mod depth, band-hosted modules |
| `color.frozen` | #5AA9E6 | Frozen / link | Frozen slots, bracket links, right channel |
| `color.solo` | #D9D36A | Solo / target | Solo, VCA, loudness targets |
| `color.brass` | #B8954F | Brass | Knob collars, tile edges, badges only |
| `color.cream` | #EFE6CF | Meter paper | VU faces and era plates only |
| `color.velvet` | #1F4A34 | Bottle green | The Green Room skin only |
| `band.1` | #E8A33D | EQ band 1 | Band nodes and band-scoped UI |
| `band.2` | #5AA9E6 | EQ band 2 | Band nodes and band-scoped UI |
| `band.3` | #D9D36A | EQ band 3 | Band nodes and band-scoped UI |
| `band.4` | #4FD18B | EQ band 4 | Band nodes and band-scoped UI |
| `band.5` | #C78BEA | EQ band 5 | Band nodes and band-scoped UI |
| `band.6` | #E86A6A | EQ band 6 | Band nodes and band-scoped UI |

- **COL-01** · MUST · Use tokens only; no literal colors in components.
- **COL-02** · MUST · Semantic colors keep their meaning everywhere: amber removed, red clip/error, violet modulation, blue frozen/link, yellow solo/target.
- **COL-03** · MUST · Band colors differ in lightness as well as hue.
- **COL-04** · MUST · Text contrast 4.5:1 minimum, including 11 px labels.
- **COL-05** · NEVER · Brass, cream or velvet on data surfaces.

## Typography

Three voices: interface, values and character.

| Token | Face | Sizes | Use |
| --- | --- | --- | --- |
| `type.display` | Cinzel 600–700 | 14–22 px in UI, larger in docs | Module names, era plates, skin. Never values. |
| `type.ui` | Inter 400–600 | 11 / 12 / 13 / 15 px | Labels, menus, help |
| `type.label` | Inter 600, uppercase, +1 px tracking | 10–12 px | Control and section labels |
| `type.value` | JetBrains Mono 400–600, tabular | 11 / 13 / 15 / 18 px | Every number and unit |

- **TYP-01** · MUST · Every number uses the value face with tabular figures.
- **TYP-02** · MUST · Display face only for module names, era plates and the skin.
- **TYP-03** · SHOULD · Uppercase labels 10–12 px with 1 px tracking.

## Shape & line

Lightweight and aerodynamic: streamlined panels, spline curves and tapering pinstripes.

- **SHP-01** · MUST · Main display panels use the aero radius 30 / 8 / 30 / 8 px (leading and trailing corners rounded).
- **SHP-02** · MUST · Every drawn curve is a Catmull-Rom spline through its points; no straight-segment polylines except grids.
- **SHP-03** · SHOULD · Readout cards use 14 / 4 / 14 / 4 px; era plates 4 / 22 / 4 / 22 px; capsules fully round.
- **SHP-04** · SHOULD · Speed lines: three pinstripes under the header, 1.5 / 1 / 0.75 px, fading to 30%.
- **SHP-05** · MUST · Spacing steps of 4: 4, 8, 12, 16, 24, 32.
- **SHP-06** · NEVER · Drop shadows on data panels; shadows only on dragged items and overlays.

## Materials

Five finishes, each with a fixed home.

- **MAT-01** · MUST · Machined aluminum with brass collar on every turnable control.
- **MAT-02** · MUST · Meter paper only on VU faces and cream era plates.
- **MAT-03** · MAY · Bakelite and velvet appear only in the Green Room skin.

## Motion

Motion explains state; it never decorates idle screens.

- **MOT-01** · MUST · Meters and analyzers update at display rate (up to 60 fps), never faster than audio delivers.
- **MOT-02** · MUST · UI transitions 120–200 ms, ease-out; drag feedback immediate.
- **MOT-03** · MUST · Ambient animation (flames, moth, dust) runs only while audio plays and the window is visible.
- **MOT-04** · MUST · Respect reduced motion: stop ambient animation, keep meters.
- **MOT-05** · SHOULD · Parameter changes ease the curve between states in 80 ms.

## Components

Every part, its anatomy, states, sizes and rules. Each card is approved separately.

### Knob

- **Anatomy:** Value ring (270°), machined body, brass collar, pointer, label, value
- **States:** Default, hover, dragging, modulated, bipolar, MIDI learn, disabled
- **Sizes:** XL 96 · L 72 · M 56 · S 40 · Mini 28
- Drag vertically; Option/Alt for fine; double-click resets
- Value always printed below in mono
- Modulation shows as a violet outer ring

### Slider

- **Anatomy:** Track, fill, thumb, label, value
- **States:** Default, bipolar, range, balance, disabled
- **Sizes:** Track 6 px, thumb 18 px
- Bipolar fills from center
- Balance sliders use two semantic colors

### Fader

- **Anatomy:** Slim 4 px slot with green fill below the cap, ticks on both sides, aero capsule cap with a green index line, value chip beside the cap
- **States:** Default, touched, automated
- **Sizes:** Mix 150 px, editor 270 px · cap 36 × 22
- 0 dB sits about 20% from the top
- Scale: +6, 0, −6, −12, −24, −48, −∞

### Button

- **Anatomy:** Label, optional icon
- **States:** Primary, secondary, ghost, destructive, disabled
- **Sizes:** Height 40 (34 dense)
- One primary per view
- Labels say exactly what happens

### Toggle & footswitch

- **Anatomy:** LED + switch, or pill switch
- **States:** On, off, solo, mute
- **Sizes:** Footswitch 48 · pill 38×22
- Footswitch only for module bypass
- Solo yellow, mute red, everything else signal

### Segmented control

- **Anatomy:** 2–6 options in one capsule
- **States:** Selected, hover
- **Sizes:** Height 34
- Use for modes; dropdown past 6 options

### Number field & dropdown

- **Anatomy:** Uppercase label; aero field with value (15 px mono), unit (11 px muted), divider and − / + steppers; dropdown matches the field with a chevron and an aero menu
- **States:** Default, focus, invalid
- **Sizes:** Height 36–38
- Typing accepts units: 3k, 3.2kHz, -2dB
- Field and dropdown share height 40, width 190 and the 14/4 radius
- Value and unit are separate weights; the unit never competes with the number

### Module tile

- **Anatomy:** Aero shape, brass hairline, name with status dot, kind, live stat with a spline sparkline
- **States:** Default, selected, bypassed, frozen, CPU heavy, missing file, dragging
- **Sizes:** 132–150 × 68–74
- Every tile shows one live stat and its recent history as a sparkline
- Status dot: green on, gray bypassed, blue frozen, red error
- Frozen hairline turns blue; errors turn red

### EQ band node

- **Anatomy:** Numbered dot in band color
- **States:** Default, hover, selected, dynamic, hosting, solo, bypassed
- **Sizes:** r 8–11 (selected ring r 15)
- Hosting nodes are squares
- Dynamic range drawn dashed

### Meters

- **Anatomy:** Peak bar, RMS core, peak hold, clip LED; GR hangs from top
- **States:** Signal, hot, clip
- **Sizes:** Bars 18–22 wide
- Green → amber at −6 → red at 0
- Numbers always next to bars

### VU meter

- **Anatomy:** Cream face, arc, red zone, needle, engraved VU
- **States:** Live
- **Sizes:** Output panel only
- The only analog meter on precision screens

### Waveform view

- **Anatomy:** Overview, main waveform, sample view
- **States:** Input gray, output green, GR amber, clip red
- **Sizes:** Full width
- Scroll zooms to single samples
- Shared by all dynamics and X-ray

### Graph editors

- **Anatomy:** Grid, curve drawn with Catmull-Rom splines, handles
- **States:** Hover, drag, selected handle
- **Sizes:** Fills display panel
- Every curve is a Catmull-Rom spline through its points
- Handles 7 px, selected 10 px

### Mod matrix row

- **Anatomy:** Source chip → target chip, bipolar depth, on switch
- **States:** On, off
- **Sizes:** Row 44
- Source chip colored by source type

### XY morph & snapshots

- **Anatomy:** Pad with A–D corners, puck, trail; 8 snapshot pads
- **States:** Stored, active, target, empty
- **Sizes:** Pad 220, pads 54 high
- Morph is click-free; puck trail fades

### Macro

- **Anatomy:** Small knob, colored collar, assignment count
- **States:** Assigned, learning
- **Sizes:** 44
- Collar color matches its targets

### Preset row & capture card

- **Anatomy:** Wax-seal color dot, name, meta, CPU
- **States:** Default, selected, favorite
- **Sizes:** Row 48
- Captures show level-matched and CPU tags

### Mix strip

- **Anatomy:** Color bar, name, mode, pan, meter, fader, M/S
- **States:** Muted, soloed, VCA member
- **Sizes:** 86 wide
- Mix window shows one strip per linked instance

### Overlays & messages

- **Anatomy:** Tooltip, menu, dialog, toast, banner, empty, loading
- **States:** Info, success, warning, error, learn
- **Sizes:** Dialog 300–420
- Errors say what happened and how to fix it
- No dialogs for undoable actions

## Era details

Each module borrows one detail from a period of gear. Original finishes only.

| Id | Era | Detail borrowed | Used by |
| --- | --- | --- | --- |
| `console` | 1960s–70s console | Brushed steel, engraved legends | EQ, De-esser, Input |
| `tube` | 1950s tube | Cream enamel, slow release | Compressor |
| `fuzz` | 1960s fuzz box | Hammertone, sagging battery | Saturation |
| `tolex` | 1960s combo | Tolex weave, cream piping | Amp, The Haze |
| `tape` | 1960s tape echo | Cream cabinet, tape path | Delay |
| `speaker` | 1970s cabinet | Felt baffle, cone rings | Cab |
| `phase` | 1970s phaser | Rounded orange box | Modulation |
| `synth` | 1970s modular | Patch points, white legends | Filter bank |
| `studio` | 1979 studio rack | Wood end-cheeks | Gate |
| `drum` | 1980s drum machine | Rubber pads, slider caps | Transient |
| `rack86` | 1980s digital rack | Green LCD | Reverb |
| `sampler` | 1980s sampler | Grey plastic, two-line display | Pitch + granular |
| `rack94` | 1990s rack | Blue LCD | Bass enhancer |
| `lab` | 1950s–60s lab gear | Phosphor on black | Imager, Spectral |
| `digital` | 2000s plugins | Neon segments | Multiband |
| `modern` | 2010s mastering | Quiet graphite | Limiter, Rider, Tamer |

- **ERA-01** · MUST · Era styling appears only in the era plate, the era capsule and the speed-line color.
- **ERA-02** · NEVER · Real brand names, logos, model names, faceplate layouts or trade dress.
- **ERA-03** · SHOULD · Era plate text: era name plus one sentence about the detail borrowed.

## Module register

Every module screen, its era, accent, main display and controls.

| Module | Kind | Era | Accent | Display | Main controls |
| --- | --- | --- | --- | --- | --- |
| The Lens | EQ · 24 bands | console | #4FD18B | Curve over spectrum | Freq, Gain, Q, Thresh, Range, Mix |
| The Vise | Compressor | tube | #F0A04B | Transfer curve + GR history | Thresh, Ratio, Attack, Release, Knee, Mix |
| The Squeeze | Multiband up/down | digital | #5AA9E6 | Split spectrum | Depth, Time, Up, Down, Crossovers |
| The Ceiling | Clipper + limiter | modern | #E86A6A | Three-level waveform | Push, Ceiling, Character, Clip/Limit |
| The Furnace | Saturation | fuzz | #F0A04B | Transfer + harmonics | Heat, Bias, Tone, Sag, Output, Mix |
| Amp | NAM capture + tone stack | tolex | #EFE6CF | Tone stack response | Gain, Bass, Mid, Treble, Presence, Master |
| Cab | IR loader | speaker | #B8954F | Impulse + mic on cone | Mic X, Angle, Distance, Room, Cuts |
| The Tide | Modulation | phase | #C78BEA | L/R waveforms | Rate, Depth, Feedback, Spread, Tone, Mix |
| The Echo | Delay | tape | #5AA9E6 | Repeats + tape path | Time, Feedback, Wow, Flutter, Tone, Mix |
| The Cathedral | Reverb | rack86 | #4FD18B | Decay by band | Size, Decay, Pre-delay, Damping, Mod, Mix |
| The Haze | Lo-fi echo + spring / plate | tolex | #EFE6CF | Blurred repeats + spring tail | Time, Feedback, Saturate, Length, Wear, Mix |
| The Undertow | Bass enhancer | rack94 | #5AA9E6 | Fundamental vs harmonics | Freq, Amount, Original, Odd/Even |
| The Usher | Level rider | modern | #D9D36A | Waveform + ride line | Target, Range, Speed, Breath |
| The Doorman | Gate / expander | studio | #E86A6A | Signal + open regions | Open, Close, Attack, Hold, Release, Range |
| The Hush | De-esser | console | #E86A6A | Sibilance band + dip | Freq, Width, Thresh, Range, Speed |
| The Snap | Transient shaper | drum | #4FD18B | Envelope before/after | Attack, Sustain, Speed, Lookahead, Clip |
| The Mirror | Stereo imager | lab | #5AA9E6 | Width per band | Band widths, Mono below, Balance |
| The Sieve | Filter bank | synth | #C78BEA | Resonant response | Cutoff, Res, Vowel, Env, LFO, Drive |
| The Kaleidoscope | Pitch + granular | sampler | #C78BEA | Grain cloud | Pitch, Grain, Density, Spray, Reverse |
| The Prism | Spectral tools | lab | #4FD18B | Mirrored spectra | Blur, Gate, Shift, Smear, Morph |
| The Tamer | Resonance suppressor | modern | #F0A04B | Spectrum + suppression | Depth, Sharp, Select, Speed, Focus |
| Input | Channel utility | console | #4FD18B | Alignment view | Trim, Delay, Pan, Width, Low cut |

- **MOD-01** · MUST · All module screens share one frame: header, display, readouts, era plate, mode selector, knob row.
- **MOD-02** · MUST · Six knobs maximum in the main row; extras behind an Advanced expander.
- **MOD-03** · MUST · Every display has a one-line hint in its footer.

## System screens

The five screens outside the modules. Each card is approved separately; designs are on the canvas page System screens.

### Mix window

- **Job:** See and adjust every linked instance at once
- **Parts:** VCA chips, session loudness, one strip per instance: color bar, name, context mode, chain chips, meter + GR, fader, mute, solo
- One strip per linked instance, in DAW track order
- Master strip outlined in signal green
- Gain-stage all is the only primary action

### Library

- **Job:** Find, audition and load presets, chains, captures and mods
- **Parts:** Search, filter chips (type, context, sound, source), result rows with wax-seal dot, preview panel with chain chips, tonal signature, description, Load and Audition in B
- Audition loads into slot B without touching A
- Every row shows CPU and loudness
- Descriptions say what it sounds like, not how it is built

### Workbench

- **Job:** Swap parts inside an amp or pedal and hear the difference
- **Parts:** Circuit drawn with spline wires, selectable part labels, swap selector, plain-language effect, before/after curve, list of mods, Back to stock, Save as mod preset
- Every swap says what it does in one sentence
- Stock is always one click away
- Curves compare stock (dashed) and modded (solid)

### Rig

- **Job:** Play live or practice with the standalone app
- **Parts:** Live chain, large tuner, circular looper, practice settings, setlist, six footswitch assignments, round-trip latency
- Latency always visible
- Current song highlighted; footswitch LEDs mirror module state
- Tuner mutes output while open

### Settings

- **Job:** Choose the look and set global quality and behavior
- **Parts:** Section list, skin cards (Precision, The Green Room, Studio mode), quality, oversampling cap, CPU warning, meter refresh, scale, reduce motion, license line
- Settings apply to every instance
- Skin choice never changes layout or values
- License line always shown on About

- **SYS-01** · MUST · System screens use the same header, speed lines and aero panels as module screens.
- **SYS-02** · MUST · One primary action per screen.

## The Green Room skin

An optional decorative layer: tarot-card pedals on velvet, tape labels, candle meters, a talking-board morph.

- **SKN-01** · MUST · Same controls, same values and same layout logic as the precision view.
- **SKN-02** · MUST · Studio mode removes all skin decoration in one click.

## Glossary

Use these words in the UI, the docs and the code.

See docs/glossary.md.

- **WRD-01** · MUST · UI copy uses glossary terms exactly.
- **WRD-02** · SHOULD · Buttons say what happens; toasts confirm in past tense.

## Tokens export

The source of truth for code. Copy into the design-tokens file.

See design/tokens.json.
