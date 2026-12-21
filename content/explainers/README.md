# Explainers

What Backline says when you press `?` over a control (or run
`explain compressor ratio`). One Markdown file per topic. To fix or add one,
edit the file: no code to touch. The next build has it, and the tests say
which line is wrong if something is.

    # Compressor

    Turns loud moments down so everything sits at a steadier level.

    ```figure
    caption Louder in than the threshold comes out less loud
    line faint 5,5 90,48
    curve 5,5 50,27 90,34
    label 60,20 threshold
    ```

    Try: Turn the threshold down until the meter moves on every word.

    ## ratio: Ratio

    How hard loud moments are pulled down.

- `#` names the page; the words before the first `##` explain the whole thing.
- `## id: Name` explains one control. For a plugin, `id` is the setting's id
  (`insert.list` shows them). Settings that do the same job can share a
  section: `## low_gain, mid_gain: Band levels`.
- The first sentence is also the tooltip, so make it stand on its own.
- `Try:` starts a listening tip. One thing to do, one thing to listen for.
- A `figure` is drawn on a sheet 100 across and 50 up:
  `line x,y x,y …`, `curve x,y x,y …` (smooth), `wave x,y x,y cycles height`,
  `label x,y words`, and `caption` for screen readers. `line faint …` draws
  quietly: the sound before, or a guide.
- Plain words first, the technical name second. Say what it sounds like.
- Plugins Backline doesn't make are explained by kind in `plugins.md`.

Every setting of every built-in plugin, instrument, MIDI FX and modulator
has to be here: the tests check.
