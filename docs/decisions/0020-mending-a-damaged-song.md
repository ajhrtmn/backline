# ADR-0020: A damaged song is mended by swaps of whole files, each a step back

- Status: accepted (AJ, Dec 29, 2026: the desktop alpha's rules, `alpha-risks.md`)
- Date: 2026-12-29

## Context

A disk goes bad, the power goes in the middle of a write, a cloud folder makes
a "conflicted copy", somebody tidies up in the Finder. Until now a song whose
list of sounds or own document couldn't be read didn't open at all, `doctor`
could only say so, and nothing that was unused was ever let go of.

A Loro document has one checksum over all of it: it's whole or it isn't.
There's no half of one to be had, so "what can still be read" is a matter of
which copies there are: autosaves, Alternates that were made from it, a file
that's there under another name.

## Decision

1. **Finding out changes nothing.** `mend::look` reads a folder, open or not,
   and gives a `Found`; `Found::troubles` (pure, `mend/judge.rs`) turns that
   into sentences with their fixes, the best first. Not even the lock or the
   cache of a damaged song is touched before somebody chooses.
2. **A repair is a set of whole files that take others' places** (`Swap`),
   worked out first and then made in one go (`mend/step.rs`). What was there
   goes into `Project/Mended/<n>/` beside a small note of the step, written
   first. So a power cut at any write is finished or taken back at the next
   opening, Undo is the same move the other way, and the damaged original
   stays until `mend.forget`.
3. **Files are moved, not copied,** wherever they're in the song already. Only
   a sound found outside it is copied in.
4. **A sound is known by what's in it:** its BLAKE3 fingerprint, compared only
   if the length is right, so a search through thousands of files reads few.
5. **Every fix is a command line** (`mend.*`), the same for a song that's open
   and one that can't be (`mend_closed`), for the window, for typing and for
   `backline doctor`. The window draws a `Sheet` and has no rules of its own.
   What reads many files is done on a thread ahead of the line
   (`mend::work_out`, `clean::Search`); the line then goes by it if the song
   is still the same, and looks for itself if not.
6. **The bin is the same thing:** Clean up is a step that moves what nothing
   uses there, kept 30 days and put back by name or by Undo of repairs. Used
   means: mentioned anywhere in any Alternate, any Version of any of them, or
   any second copy of the song in the folder. If one of those can't be read,
   nothing is cleaned up. Exported mixes are never "unused".
7. **What a join or bounce was made of** is one line each in
   `Project/made-from.jsonl`: the new file, the sources with their places, and
   the moment in the song's history. It's written as it happens, read only when
   it's asked for, and never held in memory.

## Consequences

- An autosave is kept when something changed since the last one, read back
  after it's written, and thinned to the last 10, then the first of 5 hours
  and of 5 days: a mistake found the next morning can be undone, in no more
  files than before.
- A song's undo is its own again after a repair takes its document from
  somewhere else; the repair's own Undo is `mend.undo`.
- A second copy is joined by Loro's merge if it's the same song, or kept beside
  it as an Alternate, where Compare and Bring over already work.
- Not yet: an old Version playing the matching stretch of the joined file as a
  stand-in when a source is gone for good (the record for it is kept from now
  on), and cleaning up several songs at once. Both are in the plan.
