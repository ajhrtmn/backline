# ADR-0016: Sharing without a server: direct first, a simple mailbox when you want one

- Status: proposed (the direction is AJ's, Dec 24, 2026; the open points below are settled by a spike before M8b)
- Date: 2026-12-24

## Context

AJ wants sharing a song to be as close to one click as possible, free or nearly
so, private, and "as relayless as possible", with a host of your own as an
option on whatever people already have: plain PHP on Apache or nginx,
WordPress, serverless functions, or a small program.

What's there already (checked in the code): the song keeps its whole history
and can export and merge changes (`export_updates` and `import` in `bl-model`),
and every audio file is known by a hash of its content (BLAKE3, `bl-assets`).
Merging happens on each computer, so nothing in the middle has to understand a
song. What's missing is finding each other and moving bytes.

Three facts shape the rest:

- Most home routers block incoming connections. Two computers need something
  both can reach to swap addresses once. After that most can talk directly;
  some strict networks (schools, offices, mobile data) never can.
- PHP hosts and most serverless functions can't hold a connection open or speak
  UDP, so they can't be a live relay. They can all store and hand back files.
- A browser page can't open plain sockets. WebRTC is its way to talk directly.

## Decision

1. **No relay in the design.** Two computers try, in order: the same network, a
   direct connection over the internet, the mailbox. If none works, Backline
   says so in plain words and offers a change file.
2. **One small protocol, the mailbox.** It stores and returns sealed packets by
   name over HTTPS: put, get, list since, delete. It does two jobs: passing
   the notes that let two computers connect directly, and holding changes and
   audio for someone who is offline or can't connect directly. It never sees a
   title, a name, a file name or a sound.
3. **Many hosts, one test suite.** The protocol is written down
   (`mailbox/PROTOCOL.md`) with tests any host must pass, so each host stays
   small and none is special. See the table in plan §2, "Sharing a song".
4. **Guests set up nothing.** The invite link carries the mailbox's address and
   the song's key. Only the person who wants a mailbox of their own sets one up.
5. **The song's key is in the link after the `#`,** which browsers don't send to
   the web server. Everything is sealed before it leaves the computer. Each
   device has its own key, and signs its changes; a change with no valid
   signature from someone allowed to make it is refused on arrival.
6. **A mailbox is not trusted.** At worst it can lose, delay or repeat packets.
   Repeats merge to nothing, losses are noticed (each device's changes are
   numbered) and asked for again from whoever has them.

## Consequences

- With no host at all, sharing works on the same network and by change file.
  For the internet something must pass the first hello: a mailbox, or a public
  one (open point 2).
- Through a mailbox, changes arrive in seconds, not instantly. Two people
  editing at once is fine; watching each other's playhead isn't.
- Packets are at most 1 MB, because simple PHP hosts refuse large uploads. A
  recording is many packets, so it resumes where it stopped.
- The mailbox's owner sees internet addresses, times and sizes. The other
  person in a direct connection sees your address, too. Both are said in the
  app, and "only through my mailbox" is a setting.
- Taking someone off a song stops future changes (a new key for everyone else).
  It can't take back what they have.
- If every device with the key is lost, so is the copy in the mailbox. The song
  on disk isn't sealed, so nobody loses a song they still have.
- More hosts, more to keep working: the shared tests run against each in CI.

## Open points, for the spike

1. **WebRTC or iroh for the direct connection.** WebRTC leads: browsers have it,
   and its hello is two short notes, which a mailbox can carry by polling.
   Candidates: `str0m`, `webrtc-rs`, `libdatachannel`. iroh (1.0 in June 2026)
   does more by itself, including file transfer, but leans on relays that must
   hold connections open, which PHP can't, and its browser support wasn't
   confirmed. Measure on real networks how often each connects directly, how
   fast a 1 GB song goes, and from a browser. Check every licence.
2. **The first hello when nobody has a mailbox.** Suggested: the project runs one
   small public mailbox on a free tier that takes hellos only: a few hundred
   bytes, gone after an hour, never song data. Anyone can point Backline
   elsewhere or turn it off. The way without it: the invited person's Backline
   gives them a short reply to send back, one paste each way.
3. **Finding your own public address** needs a STUN server. Free public ones
   exist and see only your address. The Rust host can be one, too.
4. **Licences for the hosts.** ADR-0001 made the sync server AGPLv3. That still
   suits the Rust host; the PHP file and the WordPress plugin should be GPLv2 or
   later, as WordPress is.

## Alternatives

- **A central server:** simplest to build, but it costs more as people come, and
  everything stops if it does.
- **A relay as a requirement (iroh as it comes):** live everywhere, but needs a
  real server with a public address, which most people can't set up.
- **A blockchain:** solves agreement between strangers. Here everyone is
  invited, and signed changes give the same proof of who did what. It's slow,
  permanent, costs money and can't hold audio.
- **The project folder in Dropbox or Drive:** two people saving at once makes
  "conflicted copies" and half-written files. As a place for sealed mailbox
  packets, a shared folder works, and is one of the hosts.
