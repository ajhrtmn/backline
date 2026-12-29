# Next: the desktop alpha, piece 4 ("No sound" and "Why can't I hear this?")

**What it's for:** the alpha is a whole DAW that other people can install and make a song with. A silent track stops a beginner first. After this piece you tap a track, ask why it can't be heard, read the reason in plain words and mend it with a tap; when nothing at all is heard, one place walks from the device to the speaker with a test tone and finds where it stops. After it comes being told before it's too late: minutes left on the disk, nothing coming in, a take that clipped.

**Model and effort:** Opus 5.6, high.

**First:** main's CI and the nightly, after the push of piece 3. What was red before it is only proven mended at home: Windows' tests, Linux' engine budgets, the nightly's time on Windows.

**State:** pieces 1 to 3 are done. A damaged song opens, says what's wrong and is mended (ADR-0020); Clean Up has a bin. Two follow-ups are in the plan (§2, "Clean up"): stand-ins for sources that are gone, and several songs at once.

**Read**
```gw
section docs/milestones/alpha.md Decided here
section docs/milestones/alpha.md 4. "No sound"
```

**Where:** `bl-play/src/ways.rs` knows who is heard and what a mute silences. The reasons, and the fix for each, are a pure rule over the song and what the device says; every fix is a command line, the window only draws them. `bl-commands/src/mend.rs` (`Sheet`, `Row`, `Fix`) and `app/mending.rs` in `bl-webui` have the same shape: share it if it fits. The test tone is `audio --tone`; the guard and LISTEN can silence a song too.

**Watch out for:** several reasons at once: fixing one must not say "you'll hear it now" while another is left. Automation decides at the playhead, not only the fader. "Standard view" never touches the song. Nothing runs beside the app check: it records in real time.

**Ask AJ:** how the mending window and Clean Up feel. How LISTEN feels, and whether four levels are the right ones. How the themes, the headers and Arrange feel in use. Did the Windows app take the typing delay away, and does its window resize? From January 3: is the song still on their iPhone ("Song", "Here before")? Into ADR-0019.

**Done when:** piece 4's exit test in `alpha.md`. The report says how many reasons there are, and how many of the 300 songs' silent tracks were named right.
