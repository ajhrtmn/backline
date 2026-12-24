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

1. **No relay in the design.** Two computers use the same network, a direct
   connection over the internet and the mailbox, whichever are open. If none
   is, Backline says so in plain words and offers a change file.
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
7. **One packet format for every way of carrying it.** The same sealed, signed
   packet goes over the network, sits in a mailbox or lies in a change file, so
   ways can be mixed freely and are tested as one. All that are open are used at
   once, not one after the other.
8. **Stand-ins.** Each recording also gets a compressed copy (Opus, around
   96 kbps a channel), named by its own hash and tied to the original's, made
   by the device that recorded it. It lines up to the sample, so edits made on
   it hold when the original comes. It's used like the converted copies of
   ADR-0003: a stand-in for playing, never part of the song, never exported
   without asking.
   A packet says what kind of file it stands in for, and a file may have more
   than one stand-in, so video's proxies (plan §2h) need no new format.
9. **Free from the start.** The project runs one mailbox with limits, for
   hellos, edits and stand-ins, never full recordings. AJ asked for the easiest
   free start and left the way open (Dec 24, 2026). It can be switched off or
   pointed elsewhere, and nothing depends on it for good.

## Consequences

- With no host at all, sharing works on the same network and by change file.
  For the internet something must pass the first hello: the project's mailbox,
  or one of your own.
- What waits in a mailbox is about a twelfth of the full recordings, which is
  what makes a free one affordable. A change file with a take fits in an email.
- A lossy copy is on people's screens for a while. It's marked, and exports
  wait for the originals. Analysis that must be exact (loudness, null listen)
  waits, too, and stretched copies are made again when the original arrives.
- The project looks after a public service, however small: a spending cap, limits
  against abuse, a privacy note and an address for complaints. It can't look
  inside a packet, only remove it.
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
- A host can show songs (the viewer, plan §2) without being able to read them:
  the page unlocks them in the browser. That's only as safe as the site that
  serves the page, so the viewer inside Backline is the one for secret work.
  Publishing a mix unsealed is its own step, never a side effect of syncing.
- More hosts, more to keep working: the shared tests run against each in CI.

## Open points, for the spike

1. **WebRTC or iroh for the direct connection.** WebRTC leads: browsers have it,
   and its hello is two short notes, which a mailbox can carry by polling.
   Candidates: `str0m`, `webrtc-rs`, `libdatachannel`. iroh (1.0 in June 2026)
   does more by itself, including file transfer, but leans on relays that must
   hold connections open, which PHP can't, and its browser support wasn't
   confirmed. Measure on real networks how often each connects directly, how
   fast a 1 GB song goes, and from a browser. Check every licence.
2. **Limits of the project's mailbox:** size per song, days kept, and how to
   tell real devices from a flood without accounts. Measure requests, not only
   storage. Who holds the hosting account is AJ's to decide.
3. **Finding your own public address** needs a STUN server. Free public ones
   exist and see only your address. The Rust host can be one, too.
4. **Licences for the hosts.** ADR-0001 made the sync server AGPLv3. That still
   suits the Rust host; the PHP file and the WordPress plugin should be GPLv2 or
   later, as WordPress is.
5. **The encoder for stand-ins.** Opus (libopus, BSD) is the first candidate:
   check its licence for `deny.toml`, that a stand-in lines up to the sample at
   44.1, 48 and 96 kHz, its speed on the Intel Mac mini, and that it runs in
   the browser. Listen to it on voices, cymbals and bass at 64, 96 and 128 kbps.

## Alternatives

- **A central server:** simplest to build, but it costs more as people come, and
  everything stops if it does.
- **A relay as a requirement (iroh as it comes):** live everywhere, but needs a
  real server with a public address, which most people can't set up.
- **Full recordings only:** simpler, but the first listen takes minutes, email is
  too small for one take, and a free mailbox would cost twelve times as much.
- **Lossless compression only (FLAC):** often about half the size, not a twelfth.
  Worth using for the full recordings on their way.
- **A blockchain:** solves agreement between strangers. Here everyone is
  invited, and signed changes give the same proof of who did what. It's slow,
  permanent, costs money and can't hold audio.
- **The project folder in Dropbox or Drive:** two people saving at once makes
  "conflicted copies" and half-written files. As a place for sealed mailbox
  packets, a shared folder works, and is one of the hosts.
