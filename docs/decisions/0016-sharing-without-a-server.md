# ADR-0016: Sharing without a server: direct first, a simple mailbox when you want one

- Status: proposed (the direction is AJ's, Dec 24, 2026; the open points below are settled by a spike before M8b)
- Date: 2026-12-24

## Context

AJ wants sharing a song to be as close to one click as possible, free or nearly
so, private, and "as relayless as possible", with a host of your own as an
option on whatever people already have: plain PHP on Apache or nginx,
WordPress, serverless functions, or a small program. And: "I don't want to host
anything. Let people host it themselves, just make it easy to." And above all of
it: "I want safety and security and privacy to come first" (plan §0).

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
4. **Guests set up nothing.** The invite link carries the mailbox's address and a
   ticket. Only the person who wants a mailbox of their own sets one up. A
   mailbox holds public keys only, and checks signatures to decide who may write.
5. **The song's key is never in a link.** An invite holds a one-time ticket, good
   for a week, and the inviter's public key. The guest's device answers with its
   own public key; after Allow, with words to compare against someone in the
   middle, the song's key is sealed for that device. A listen link does hold a
   key, after the `#`, which browsers don't send to the web server: it opens one
   mixdown and nothing else.
   Everything is sealed before it leaves the computer. Each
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
9. **The project hosts nothing.** No mailbox, relay, directory or accounts. Only
   plain files on GitHub: downloads, the hosts' code and a static page.
10. **Finding each other without a mailbox** uses the public BitTorrent directory
    (Mainline DHT): each computer leaves a small signed, sealed note under a key
    made from the song's secret (for an invite, from its ticket), saying where it can be reached now. Notes hold up
    to 1,000 bytes and fade within hours, so they're renewed while Backline runs.
    On the same network it's found by local discovery instead. The directory is
    off until the person says yes. The key it's filed under changes daily, and
    local discovery calls out a changing number, so neither can be followed.
11. **Sharing starts without the past.** Guests get the song as it is now, not its
    history, unless the owner ticks it.
12. **A song from someone else loads no plugins** until the person says yes.
    Installed plugins' settings are already apart from the song, by hash
    (ADR-0006). They're a kind of packet of their own, listed before sharing and
    fetched when a plugin is turned on. They're opaque, so personal traces inside
    them can't be removed, only pointed out.

## Consequences

- With no host at all, sharing works on the same network and by change file.
  For the internet the public directory passes the hello, for desktops only: a
  browser can't use it. So guests with nothing installed need a song with a home.
- Without a home, both must be on at once, and strict networks can't connect.
  Backline says which it is, and offers a home or a change file.
- Using the directory shows your internet address to strangers' computers, as
  any BitTorrent program does, though not the song or your name. So it's asked
  first, and a home does without it. Some schools and offices block it.
- Stand-ins are about a twelfth of the full recordings, so a small free host goes
  a long way, and a change file with a take fits in an email.
- A lossy copy is on people's screens for a while. It's marked, and exports
  wait for the originals. Analysis that must be exact (loudness, null listen)
  waits, too, and stretched copies are made again when the original arrives.
- Someone has to press Allow before a new person can open the song, so an invite
  can wait. That's the price of a link that's harmless when it leaks; a listen
  link is there for hearing it at once.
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
2. **Leaving the past out.** Loro can make a copy without old history (a shallow
   snapshot), but refuses changes that build on what was left out. Check that it
   really holds nothing deleted, and what happens to work done before the share
   on another device of the owner's.
3. **Keys for a group,** with people joining and leaving: MLS (RFC 9420; `openmls`)
   before anything put together by hand. Check that it suits people who are
   offline for weeks, and its licence.
4. **The public directory:** how fast a note is found, how often both computers get
   through from ordinary home routers with nothing else helping, and whether it
   tells each one its own public address, which would save asking a STUN server.
   `mainline` and `pkarr` are the Rust crates to try; check their licences.
5. **If a STUN server is needed,** use public ones run by others, several, and let
   people name their own. It sees your address, so the same question covers it. The Rust host can be one, too.
6. **Licences for the hosts.** ADR-0001 made the sync server AGPLv3. That still
   suits the Rust host; the PHP file and the WordPress plugin should be GPLv2 or
   later, as WordPress is.
7. **The encoder for stand-ins.** Opus (libopus, BSD) is the first candidate:
   check its licence for `deny.toml`, that a stand-in lines up to the sample at
   44.1, 48 and 96 kHz, its speed on the Intel Mac mini, and that it runs in
   the browser. Listen to it on voices, cymbals and bass at 64, 96 and 128 kbps.

## Alternatives

- **A central server, or a small free mailbox run by the project:** the easiest
  start for guests, but it costs more as people come, needs looking after, and
  AJ doesn't want to host anything.
- **A relay as a requirement (iroh as it comes):** live everywhere, but needs a
  real server with a public address, which most people can't set up.
- **Full recordings only:** simpler, but the first listen takes minutes, email is
  too small for one take, and a home would fill twelve times as fast.
- **Lossless compression only (FLAC):** often about half the size, not a twelfth.
  Worth using for the full recordings on their way.
- **A blockchain:** solves agreement between strangers. Here everyone is
  invited, and signed changes give the same proof of who did what. It's slow,
  permanent, costs money and can't hold audio.
- **The project folder in Dropbox or Drive:** two people saving at once makes
  "conflicted copies" and half-written files. As a place for sealed mailbox
  packets, a shared folder works, and is one of the hosts.
