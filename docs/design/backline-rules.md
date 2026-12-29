# Backline design rules

Rules that are Backline's own, on top of the shared rules in
[design-rules.md](design-rules.md). Levels and ids work the same way; cite the
ids in commits.

## Accent

Backline's accent is orchid, in four shades from `design/tokens.json`. Another
theme has its own four under the same names (see Themes):

| Token | Value | Use for |
| --- | --- | --- |
| `color.accentDeep` | #3B1240 | Fader rails, the fill behind pressed buttons. Never text. |
| `color.accentDim` | #7E2A8A | The fill below a fader's level, outlines of pressed buttons. Never text. |
| `color.accent` | #E879F9 | Live and selected things, readouts (7.6:1 on `bg`). |
| `color.accentBright` | #F5B8FF | What you grab: fader caps, focus rings, the wordmark, text on pressed buttons (11.7:1 on `bg`, 9.8:1 on `accentDeep`). |

- **BL-ACC-01** · MUST · Text in an accent shade is `accent` or `accentBright` only, so it stays at 7:1 or better (WCAG AAA).
- **BL-ACC-02** · MUST · The thing you grab stands out most from the ground: cap, then fill, then rail, each nearer the ground. On a dark theme that's lighter, on a light one darker.

## Themes

The colours are data: Orchid's in `design/tokens.json`, the others' in
`design/themes.json`. `bl-webui/src/palette.rs` checks these rules for all of them.
Pressed, armed, muted and clipped keep their shape and letter in every theme (BL-ENC-01).

- **BL-THM-01** · MUST · Words are 7:1 or better on every surface they stand on, quiet ones too, and on a pressed button. The accent may be 6.5:1 on the lightest panel. *Dec 29, 2026 (AJ: all eight, Orchid first).*
- **BL-THM-02** · MUST · Signal, clip, solo, frozen and the accent can be told apart by eyes of every kind (normal sight and the three common colour blindnesses, simulated), and each is 4.5:1 or better on every surface; a track's colour is 2.5:1 on the ground.
- **BL-THM-03** · MUST · A track's colour on its controls is a switch, off to begin with. Its shades are made from the colour by rule and keep BL-ACC-01 and BL-ACC-02; record, mute, solo and meters keep the theme's.
- **BL-THM-04** · MUST · A theme or a look is seen on the whole window at once and can be taken back. One that came from somewhere else asks "Keep" or "Put it back" in Orchid's own colours, so it can't hide the question.
- **BL-THM-05** · MUST · A look's file holds looks only. Colours nobody could read are refused; ones that are only hard to read are said.

## Say it more than one way

- **BL-ENC-01** · MUST · No state is shown by colour alone. Every state differs in at least two of: shape, fill (solid or outlined), lightness, hue, weight, a letter or symbol, and position.
- **BL-ENC-02** · MUST · Arm, mute and solo carry their letters (R, M, S); armed is also a filled circle, mute and solo are square, and "on" is filled where "off" is outlined, with heavier text.
- **BL-ENC-03** · MUST · Focus is a thicker outline in `accentBright` and a lift in lightness, never a colour change alone.
- **BL-ENC-04** · MUST · Meters have tick marks and a scale; clipping also changes the shape (a held block at the top), not only the colour.
- **BL-ENC-05** · SHOULD · Check new colours against `signal`, `clip` and `solo` under the common colour-blindness simulations before adding them.

## Monochrome by default

- **BL-MON-01** · MUST · Structure is greys: panels, clips, rails and grid lines use `bg`, `panel`, `raise`, `line`, `muted` and `text`. A colour on screen means something.
- **BL-MON-02** · MUST · Colours keep one meaning each: accent is focus, selection and the thing being adjusted; `clip` (red) is record and overload; `solo` and mute keep their own colours; `signal` is level. Track colour appears as a chip or edge, and as a soft tint of a clip's body (about a quarter strength over a body a little lighter than the lane, so clips stand off the grid); a clip may take one of the six band colours instead (`clip.colour`), and a muted clip is drawn hollow in its colour. *Amended Dec 21, 2026 (AJ): was "never as a filled clip body".*
- **BL-MON-03** · SHOULD · Show a colour by adding it to a grey element (an outline, an edge, a letter), not by replacing the grey.

## Hands: mouse and keyboard first, a finger too

- **BL-TCH-01** · MUST · Mouse and keyboard are the main way in, and keep their shortcuts, hover and right-click. Whatever a held key, a right-click, a double-click or hovering does is also reachable with a plain tap or drag: a button, a mode or a menu on screen. *Added Dec 26, 2026 (AJ).*
- **BL-TCH-02** · SHOULD · A target a finger needs is 24 points or more each way, or has a bigger one that does the same (a send's small dot, and the menu its name opens).
- **BL-TCH-03** · SHOULD · What a drag will do shows beyond the finger (the scissors' line runs down the whole clip), and it happens on letting go, so it can be lined up first.

## Faders

- **BL-FDR-01** · MUST · A fader's cap has one line at the exact level, and hides as little of the scale as it can; the scale is on both its sides. Seven caps and four colours to choose from (`bl-webui/src/cap.rs`); Pointer in the theme's accent is what a new user gets. *Dec 29, 2026 (AJ).*
- **BL-FDR-02** · MUST · Whatever its cap, a fader is taken hold of in the same place, 44 points high, and a cap that's taken hold of doesn't jump. A fader lying down has the same cap.

## Track headers

- **BL-HDR-01** · MUST · What's on the headers, and in which order, is the user's. Wide lies flat, narrow stacks up and grows taller; "more" only where it's too small, and what's folded opens with a tap. The name always stays (`bl-webui/src/header.rs`). *Dec 29, 2026 (AJ).*
- **BL-HDR-02** · MUST · One layout for all tracks of a height, so parts line up down the page.

## Making it your own

- **BL-OWN-01** · MUST · What has a look is changed on the thing itself or on a picture of it, by dragging or a tap, and everything follows at once. Undo and Done are always there; a command and a menu do the same. *Dec 29, 2026 (AJ).*
- **BL-OWN-02** · MUST · Nothing moves away from under a hand that holds something: heights and scroll wait until it lets go.

## Knobs

- **BL-KNB-01** · MUST · Every rotary setting uses the one knob (`bl-webui/src/knob.rs`): vertical drag, Shift for fine, wheel and arrow keys to step, double-click to reset, a readout underneath, one command per gesture.
- **BL-KNB-02** · MUST · A knob is a grey body on a dark ring (`accentDeep`), its value arc in `accentDim`, its pointer `accentBright` (BL-ACC-02). Two-sided values draw the arc from a centre detent.
- **BL-KNB-03** · MUST · Each pan mode is drawn its own way: balance (one pointer from the centre), stereo pan (an arc showing the image's width), dual pan (two lettered pointers, L and R), binaural (a top view with the source around a head). Right-click picks the mode.

## Mono and stereo

- **BL-MON-04** · MUST · Mono and stereo are shown by symbol and word (● Mono, ●● Stereo), on every track and on the master, never by colour alone.
