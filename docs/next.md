# Next: the desktop alpha, piece 3 (a damaged song opens and is mended)

**What it's for:** the alpha is a whole DAW that other people can install and make a song with. After this piece a damaged song still opens: whatever can be read is there, and what can't is listed in plain words with a way to mend it beside it. Nobody who tests Backline loses their work to a bad disk or a power cut. After it comes "Why can't I hear this?", which finds the reason for a silent track and fixes it with a tap.

**Model and effort:** Opus 5.6, high.

**First:** main's CI, after the push of piece 2.

**State:** pieces 1 and 2 are done. A plugin that screams is silent within 3 ms, named and muted; LISTEN in the bar turns down what you hear and nothing else. On AJ's computer one frame budget was over before and after piece 2 (1,000 joined clips, 4.3 to 4.6 ms, budget 4): look at what CI says of it.

**Read**
```gw
section docs/milestones/alpha.md Decided here
section docs/milestones/alpha.md 3. A song
section docs/milestones/alpha-risks.md 1. Losing work
```

**Where:** `bl-project` has the autosaves, the recovery after a crash and `doctor`. Finding out what's wrong and planning the repair are pure rules; the files are handed in. The list with its fixes is a window of its own, and every fix is a command.

**Watch out for:** songs here are made by seed, never AJ's own. The original folder isn't touched until the person says so, not even its lock or its cache. A repair is a step that Undo takes back. Every byte in a song's folder is hostile: sizes and names too. Never run anything beside the app check: its recording tests are in real time.

**Ask AJ:** how LISTEN feels, and whether four levels are the right ones. How the themes, the headers and Arrange feel in use. Did the Windows app take the typing delay away, and does its window resize? From January 3: is the song still on their iPhone ("Song", "Here before")? Into ADR-0019.

**Done when:** piece 3's exit test in `alpha.md`. The report says how many damaged songs were tried, and what of them came back.
