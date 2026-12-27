# ADR-0015: An Alternate is its own document; Compare works on snapshots

- Status: accepted (AJ, Dec 22, 2026)
- Date: 2026-12-21

## Context

`bl-model` can fork a song at a Version (`fork_alternate`), read it as it was
(`snapshot_at`) and merge updates (`import`). Nothing outside its tests uses
the fork: an Alternate has no name, no file and no way to switch to it.

Measured on a song with 1,024 tracks, 10,240 clips and 10,000 edits after the
Version (AJ's PC, WSL, release): fork 149 ms, read an old Version 247 ms,
load and first snapshot 109 ms, saved size 1.3 MB.

## Decision

1. **One Loro document per Alternate,** forked from the song and saved as
   `Project/Alternates/<id>.loro`, with a small readable `alternates.json`
   (name, colour, where it forked, which one is open). Audio is shared through
   the one manifest. A song with no Alternates keeps today's `song.loro` and
   nothing else.
2. **Every fork gets a new peer id.** Two copies that go on editing under the
   same id would make different edits with the same number, and merging them
   later would corrupt the song. The loader refuses it and a test tries it.
3. **Undo belongs to each Alternate.** Switching keeps both undo histories
   for as long as the app is open.
4. **Sketch is an Alternate marked as throwaway,** with three ways out: keep,
   bring parts over, drop. Dropped ones go to `Old Copies/`, not away.
5. **Compare is a pure function:** two `ProjectSnapshot`s in, a list of changes
   out. Ids are the same on both sides of a fork, so it can tell "moved" from
   "deleted and added". It never reads Loro's own diff, whose terms are maps
   and lists rather than clips and faders. Every field is taken apart by
   name, so adding a field to a clip or track without teaching Compare about
   it doesn't compile.
6. **Bring over is a plan made from a comparison,** applied as one undo step of
   ordinary edits. It doesn't merge documents, because a merge brings
   everything. Where both sides changed the same clip, the other side's comes
   in as a take (ADR-0013).
7. **A/B and null listen play renders,** not two live engines. Each side's mix
   is rendered to the cache, the part around the playhead first; a deck plays
   A, B or A minus B from the same frame, matched in loudness. Renders are
   kept by a fingerprint of the song's sound, so comparing again is instant.
8. **"Hear the difference"** is the same thing for one setting: the track
   rendered with it and without it.

## Built (points 1 to 4, M6 piece 11, Dec 27, 2026)

As decided, but for this:
- No colour yet: nothing shows one until the History lane (piece 14).
- A document carries a mark of the Alternate it was forked for, in its own
  history. A peer id in `alternates.json` alone isn't enough to tell: that file
  can be wrong too, and a random test found a list that kept a good song shut.
- What was made of an Alternate's stretched sounds may be cleared from the
  cache while it hasn't been opened since Backline started. It's made again
  when it is. Recordings are never cleared.
- "Bring parts over" from a sketch waits for piece 14.

## Built (points 5, 7 and 8, M6 pieces 12 and 13, Dec 27, 2026)

As decided, but for this:
- The difference isn't matched in loudness: a change of level is a change.
- While one side is rendered again, the other plays on.
- A side can be any render, so a reference (plan §2y) can be one later.

## Built (point 6, M6 piece 14, Dec 27, 2026)

As decided, but for this:
- Every clip that isn't theirs is kept, not only one both sides changed: two
  Versions of one Alternate have no "both sides". What's the same stays.
- Only recordings become takes. Notes stay where they are, muted.
- The song before is kept as a Version, for the settings and plugins.
- It isn't made from Compare's list. That says what differs between two
  songs; a stretch cuts through clips that differ and some that don't.
- The marks need no list of their own: reading an Alternate's takes 1 ms.

## Built (Song comping, M6 piece 15, Dec 27, 2026)

- The comp is a new Alternate; sections remember what they were chosen from,
  as an Alternate and a moment of it, in the document, so Undo and copies of
  the song know it too.
- What an earlier choice brought isn't yours and becomes no take. What you
  changed since is, and does.

## Consequences

- Each Alternate costs its history again on disk: a megabyte or so for a big
  song, no audio.
- Versions saved in one Alternate live in its document. The History lane
  reads them all; the list of what each one holds is cached so opening
  the lane doesn't load every document.
- A/B isn't instant the first time on a long song. It says how far it is.
- Plugins with randomness never null. The list names the ones we know of.
- M8b syncs each Alternate as its own document.

## Alternatives

- **All Alternates in one document, switching by checkout:** the list of
  Alternates would itself be different in each one, Loro 1.21 needs another
  peer id to edit an old state, and its undo asks for one that stays.
- **Two live engines for A/B:** every plugin twice, and the null depends on
  both running in step.
