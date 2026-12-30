# Next: the desktop alpha, piece 5 (told before it's too late)

**What it's for:** the alpha is a whole DAW that other people can install and make a song with. The worst thing it could do is lose a take somebody can't sing again. After this piece Backline says so while there's still time: how many minutes of recording are left on the disk, that nothing is coming in, that a take clipped or has a gap; and when an interface is unplugged or the computer sleeps, what was recorded is kept and it goes on from there. After it come plugins that misbehave.

**Model and effort:** Opus 5.6, high.

**First:** the nightly. It now has a hunt of its own (random hands in the window, leaks, code nothing uses), and its issue says what fell and how to play it again. Mend that first.

**State:** pieces 1 to 4 are done. "Why can't I hear this?" and "No sound?" have their rules in `bl-play/src/silence.rs` and `bl-commands/src/why.rs`. After a crash, an unfinished recording is kept, asked about again, or deleted.

**Read**
```gw
section docs/milestones/alpha.md Decided here
section docs/milestones/alpha.md 5. Told
section docs/milestones/alpha-risks.md 2. Recording goes wrong
section docs/milestones/alpha-risks.md 5. The computer
section docs/notes.md Recording
```

**Where:** `engine/src/Recorder.cpp`, `bl-record` (journal, tape), `app/sounding.rs` for a window that says and mends. What's said, and when, is a pure rule over what the device and the disk report; the shell only reports. "No sound?" can show the same rows.

**Watch out for:** a warning in the middle of a take must never stop it or cover Record. Silence at the start of a take is normal: only say so when nothing at all comes in. Nothing runs beside the app check: it records in real time.

**Ask AJ:** which rows of `docs/milestones/mixers.md` (what great mixers would miss) to build, and when. How "Why can't I hear this?", No Sound and Standard View feel. How the mending window, Clean Up, LISTEN, the themes, headers and Arrange feel. Did the Windows app take the typing delay away, and does its window resize? From January 3: is the song still on their iPhone ("Song", "Here before")? Into ADR-0019. Has the microphone guide (Stripline, `docs/mic-modelling`) been sent?

**Done when:** piece 5's exit test in `alpha.md`. The report says which troubles were caused on purpose, on which systems, and has the list AJ goes through by hand.
