# Backline design rules

Rules that are Backline's own, on top of the shared rules in
[design-rules.md](design-rules.md). Levels and ids work the same way; cite the
ids in commits.

## Accent

Backline's accent is orchid, in four shades from `design/tokens.json`:

| Token | Value | Use for |
| --- | --- | --- |
| `color.accentDeep` | #3B1240 | Fader rails, the fill behind pressed buttons. Never text. |
| `color.accentDim` | #7E2A8A | The fill below a fader's level, outlines of pressed buttons. Never text. |
| `color.accent` | #E879F9 | Live and selected things, readouts (7.6:1 on `bg`). |
| `color.accentBright` | #F5B8FF | What you grab: fader caps, focus rings, the wordmark, text on pressed buttons (11.7:1 on `bg`, 9.8:1 on `accentDeep`). |

- **BL-ACC-01** · MUST · Text in an accent shade is `accent` or `accentBright` only, so it stays at 7:1 or better (WCAG AAA).
- **BL-ACC-02** · MUST · The thing you grab is lighter than what it moves along: cap brighter than fill, fill brighter than rail.

## Say it more than one way

- **BL-ENC-01** · MUST · No state is shown by colour alone. Every state differs in at least two of: shape, fill (solid or outlined), lightness, hue, weight, a letter or symbol, and position.
- **BL-ENC-02** · MUST · Arm, mute and solo carry their letters (R, M, S); armed is also a filled circle, mute and solo are square, and "on" is filled where "off" is outlined, with heavier text.
- **BL-ENC-03** · MUST · Focus is a thicker outline in `accentBright` and a lift in lightness, never a colour change alone.
- **BL-ENC-04** · MUST · Meters have tick marks and a scale; clipping also changes the shape (a held block at the top), not only the colour.
- **BL-ENC-05** · SHOULD · Check new colours against `signal`, `clip` and `solo` under the common colour-blindness simulations before adding them.
