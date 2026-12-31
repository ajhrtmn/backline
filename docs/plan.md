# Backline — merged plan (brief + existing DAW spec)

Dec 19, 2026, and added to since. What's being built now: `docs/milestones/alpha.md`; the next piece: `docs/next.md`.

## Where to look

Section numbers stay as they are (code and other documents point at them), so this is by subject.

| Subject | Sections |
|---|---|
| Order of work, and the bar | "The order from here" (before §3), §4 milestones |
| Principles | §0 safety and privacy, §1 what comes from where, §2a design goals, §2e, §2i |
| History and working together | §2 Versions and sharing |
| Recording, editing, mixing | §2l to §2q, §2v, §2y |
| Instruments, players, plugins | §2k, §2u, §2w, §2x, §2ac |
| Learning, finding, settings | §2b, §2d, §2g, §2r, §2s, §2t |
| Other places it runs | §2f, §2j, §2z |
| Video, whole projects, surround | §2h, §2aa, §2ab |
| Tools and layout | §2c, §3 |

This plan folds together two sources:

- **The brief:** "Build Backline — a Logic × Pro Tools DAW". It brings the GPLv3 Tracktion/JUCE stack, CRDT collaboration, the readable project folder, the Mix Export wizard and DAWproject.
- **The DAW spec:** `Backline/docs/daw-spec.md` in the Stripline repo. It brings nested scopes, micro strips, low-latency mode, render-ahead, The Riser, Changes/Counterpart/Lyrics, the MPC One+ table, the keymap and its done-when tests.

When they conflict, the stack and license come from the brief. The product and UX detail comes from the spec, wherever the spec is more specific.

## 0. Safety, security and privacy come first

AJ, Dec 24, 2026: "I want safety and security and privacy to come first." When this
plan has to choose, the order is: **your work is safe, your work is private, then
easy, fast and cheap.** An easier way that's less safe can be offered, never as the
default, and it says what it gives up in one plain sentence.

- **Nothing leaves the computer until you say so.** No tracking, no accounts, no
  network use in the background. Each feature that goes online says so and asks
  once, update checks included.
- **Share the least that does the job,** and show what will be sent before it goes.
- **Private from the start.** Whatever is shared is sealed on your computer, for
  named people. Whoever stores or carries it can't open it.
- **Nothing from outside is trusted:** songs, presets, plugin settings, packets and
  hosts (the hardening checklist in `CLAUDE.md`). Opening a song never runs anything
  it brought along.
- **Your work can't be lost by a mistake, ours or yours:** the last copy is never
  deleted, and a failed sync, merge or update leaves the song as it was.
- **No home-made cryptography.** Known methods from reviewed libraries.
- **Honest about limits.** What a feature can't protect is said in the app.

## 1. What changes from each source

| Topic | Decision | Source |
|---|---|---|
| License | Backline app: **GPLv3**. Mailbox hosts for sharing: **AGPLv3** for the Rust one; PHP and WordPress to settle (ADR-0016). Stripline stays PolyForm Shield in its own repo | Brief (ADR-0001) |
| Engine | Tracktion Engine v3.2 + JUCE (GPLv3 option), with Rust core crates bridged through `cxx` | Brief |
| GUI | Native JUCE, GPU-accelerated for arrange, edit, piano roll and mixer. JUCE WebView only for browser, inspectors and settings | Brief |
| Look | **Stripline design system** ported to JUCE: `tokens.json` → a generated C++ token header, the three OFL fonts, Catmull-Rom curves (SHP-02), flat precision surfaces (PRI-01/02), the DAW screens `daw-*.png` as targets | Spec (AJ owns it; copied in under GPLv3, fonts stay OFL) |
| Stripline | Loaded **as a plugin** in a first-class "channel strip slot" on every track, stack, bus and master, if installed. Otherwise a built-in default strip built from open effects | Brief, with spec's "on every channel" intent |
| Stripline mix window as mixer | Dropped. Backline has its own mixer. Later: an optional plugin extension so Stripline can show its scope/track context | Brief wins (plugin boundary) |
| Track model | **Nested scopes**: summing stack, folder stack, track; any depth; mute/solo/VCA inherited; Shift+D, B on a scope | Spec + brief agree |
| Edit window | Pro Tools smart tool, clip gain spline, shaped fades, slip/grid/shuffle/spot, nudge, sample zoom with the spec's done-when tests | Both |
| Keys | Three keymap presets: **Backline** (the spec's table), **Pro Tools**, **Logic**. Single-key mode can be toggled. `?` opens the cheat sheet. Next: AJ's one-key set, and keys changed by eye (`alpha.md`, 8p) | Both |
| Mini device views | **Micro strips** in track headers (slim/medium/tall) plus compact insert views in the mixer, expandable to the full UI | Spec's micro strips = brief's mini device views |
| Low latency | Spec's version: Alt+L, optional auto on arm, badge listing what changed and the latency before and after. For third-party plugins: bypass or swap any plugin above a latency threshold | Both |
| Render-ahead | Kept as a goal. ADR in M3 on how to build it on Tracktion's graph (pre-render non-live tracks on worker threads) | Spec |
| Instruments, v1 | **Hosted** Surge XT, Vitalium, Dexed, OB-Xf, Odin 2 (allowed now that Backline is GPL), sfizz sampler | Brief |
| Circuits (own synths) | After v1, optional. Built later if the hosted synths leave gaps | Spec, moved later |
| Effects | NAM, Airwindows, ChowTape/BYOD, an OTT-style multiband, our own nih-plug effects where needed | Brief |
| The Riser | Drum kit builder on sfizz: pads, layers, choke groups, per-pad FX, kit = summing stack, step sequencer, MPC .xpm in/out | Spec (fuller than the brief) |
| Writing tools | **Changes** (progression finder + style lenses), **Counterpart** (counter ideas), **drummer and bass players**, **Lyrics pad** with syllables, rhymes and prompter. All deterministic, seeded, no ML | Spec (fills in the brief's chord tools) |
| Musical typing | The spec's layout, scale lock, chord pads, guitar view, capture recording (Shift+R) | Spec |
| Pitch | ARA2 + Melodyne in v1. **Contour** native editor after v1 | Both |
| Project format | **Loro CRDT** document (decided by spike in M0) + the readable folder (BWF audio, mirrored .mid, Song.mid, Lyrics & Notes). Replaces the spec's `session.json` | Brief |
| Collaboration | Invites, roles, presence, comments, history, offline sync, frozen plugin proxies, E2E encryption, web companion | Brief |
| Export | Mix Export wizard, DAWproject in/out, collect all files, AAF as a stretch goal | Brief |
| Ableton Link | **Now possible** (GPLv2+ is compatible with GPLv3). Ships with the MPC work in M8 | New, unlocked by GPL |
| Sample rates | One processing rate per project (the mix bus can only run at one). Files keep their native rate on disk and in exports; files at another rate get a high-quality converted copy cached in the background, never resampled live during playback. Per-track rates rejected: live resampling costs CPU, adds latency and phase shift, and complicates PDC. ADR in M1 | Spec, confirmed with AJ |
| ASIO | **Now possible** through Steinberg's GPLv3 ASIO SDK option. Ships in the Windows build | New, unlocked by GPL |
| No generative AI | Kept word for word. A CI check fails the build if a model-inference dependency enters the musical crates | Both |
| Timing | Starts **now**, alongside Stripline. Backline no longer embeds Stripline's engine, so it doesn't wait for Stripline v1 | Consequence of the plugin boundary |
| Platforms | macOS x86_64 + arm64, Windows x64, Linux x64 in CI. Reference machines: 2018 Intel Mac mini, modest Windows PC | Both |

## 2. Versions: git-style version control for songs

Git's ideas, mapped onto the timeline instead of text files. Because the Loro document records every edit, the full history is already there; this feature adds names, branches and tools on top of it. The UI uses musical words, with the git term in each tooltip for people who know git.

| Git | Backline | How it works on the timeline |
|---|---|---|
| commit | **Version** | A named point in history ("Bridge rewrite") with an auto summary of what changed ("moved Chorus 2, +3 takes on Vox Lead, EQ on Bass"). Autosave keeps unnamed checkpoints between versions |
| branch | **Alternate** | A parallel version of the whole song: "Radio edit", "Mix B", "Acoustic bridge". Switching is instant, and audio files are shared, so it costs almost no disk |
| log / graph | **History lane** | A lane above the arrange, shaped like a take folder. Each alternate is a row; versions are marks along it. Scrub it to hear the song as it was |
| diff | **Compare** | Overlay two versions on the arrange: added clips outlined, removed ones as ghosts, moved ones with an arrow, changed mixer and plugin settings listed per track. **A/B playback** switches between them at the playhead, loudness-matched. **Null listen** plays only the difference |
| merge / cherry-pick | **Bring over** | Pick a section, a time range, a track or a scope from another alternate and bring it into this one. CRDT merges never conflict in data; where both sides changed the same clip, both versions come over as takes so nothing is lost |
| — | **Song comping** | The linear part of the idea: with arrangement sections as the grid, swipe across the History lane to build the song from the best section of each alternate, the way you comp takes |
| blame | **Who changed this** | Hover any clip, fader or plugin setting to see who changed it and in which version; click to jump there |
| tag | **Marks** | Exports tag themselves ("Sent to mix engineer, Jan 4"), so you always know exactly which state produced a bounce or stem package |
| stash | **Sketch** | Try an idea in a throwaway alternate; keep it, bring parts over, or drop it |
| bisect | **When did it change?** | Stretch goal: Backline plays versions in a binary search and you say "good" or "bad" until it finds where a sound changed |
| push / pull | Collaboration sync | Already part of M8b; alternates and versions sync like everything else |
| gc | **Clean up** | Shows every file by size, use and age, and removes what no version references, or whole versions and alternates you pick; it says what will go and asks first |

Rules:
- Undo stays per-user and linear for the current session; Versions are the persistent history across sessions and collaborators.
- Restoring an old version never deletes anything: it creates a new version on top of the current one.
- Bounces and frozen proxies are tied to the version that made them, so Compare can play them without re-rendering.
- Compare and Song comping are computed in `bl-model` (Rust), so the web companion gets them too.

### Sharing a song (Dec 24, 2026, AJ; M8b; ADR-0016)

"BitTorrent meets git": files go straight between people, and Backline does the
reconciling locally. "As easy, as performant, as foolproof and as cheap or free
as possible." AJ left the how open, with one rule: **"I don't want to host
anything. Let people host it themselves, just make it easy to."** So the project
runs no service of any kind, now or later: no mailbox, relay, accounts or cloud.

**Three ideas carry it**
1. **One sealed packet, many ways to carry it.** Edits, audio and Versions all
   travel as the same small encrypted packets, whether over Wi-Fi, directly over
   the internet, through a mailbox or in a file. Backline uses every way it has,
   at once; a packet that comes twice changes nothing. People never choose.
2. **Stand-ins first, full quality after.** Every recording gets a small compressed
   copy, about a twelfth of the size (a 3-minute mono take: 2 MB, not 26). Stand-ins
   go first, so a new take can be heard and edited in seconds; the full recording
   takes its place by itself, on the same sample, with every edit kept. Thirty
   3-minute tracks are 65 MB to pass on instead of 780. Video later works the same
   way: its proxies are stand-ins (§2h).
3. **Everyone has the song.** Work goes on offline as long as you like. The history
   is the ledger, and each entry is signed by the device that made it.

**Two ways to share. Neither needs anything from the project.**

| | What you get | Set up | Cost |
|---|---|---|---|
| **1. Straight between computers** | Edits, stand-ins and full recordings, whenever both are on. They find each other on the same Wi-Fi, or anywhere, if you say yes, through the public directory BitTorrent uses, which nobody has to host. Change files for the rest | One question, the first time | Free |
| **2. A home for the song** (the best one) | The same, and it works when you're not on together, on strict networks, without the public directory, and from a browser if you allow it. Full recordings and every Version kept: a backup, too | One person, once, a few minutes; nobody else does anything | Free on what you have: a shared folder, your website, WordPress. Or your own cloud storage: about 10 GB free, then around 1.5 cents a GB a month, paid to them |

**Asked once, at the first Share:** "Where should this song live?" with *Just between
our computers* first, then the homes, each with what it costs and how long it takes,
and any home you already have ticked. It's remembered, and a song can move later.
**A home can be lent:** whoever has one can give bandmates room in it, with a limit.
One person in a band, class or studio setting it up is enough for everybody.

**Backline suggests a home only when it would have helped:** "Sam
waited two days for the full recordings. Keep them in your Dropbox?"

**What people see**
- **You:** Share → pick "Invite someone" or "Listen link", and it's copied. When an
  invited person opens theirs: "Sam wants to join", three words to match, and one
  Allow button, for editing or only looking. Anyone you've trusted to invite can
  press it, so it needn't be you.
- **They:** click the link. A listen link plays at once, in Backline or in the
  browser if the song has a home (M6b). An invite opens the song in Backline once
  it's allowed; a plain page says how to get Backline if they don't have it. The
  whole song opens in a browser only if you ticked that for this song, since a page
  is only as safe as the site it comes from. They type a name, once ever. No account.
- **They hear it in seconds:** a mixdown first, then the edits, then stand-ins
  from the playhead on, then the full recordings.
- **One word of status:** "Up to date", "Syncing", "Waiting for Sam". How it's
  connected is one click away for the curious, never a question.

**Change files are a feature of their own,** for handing over and for places
nothing gets through:
- **Send changes** opens the computer's own share menu (Messages, Mail, AirDrop)
  with one sealed file. A double-click opens the song, merges it and shows
  what's new, with **Send mine back** beside it.
- It leaves out what they have. Too big for the way it's sent? It goes with
  stand-ins, and says the full recordings will follow.

**Foolproof means**
- **A recording is never on one computer without saying so.** Until a second place
  has the full file, its clip carries a mark: "only on Sam's computer". Clean up
  refuses to delete the last known copy.
- **A stand-in can't slip into a finished song.** Clips playing one are marked, and
  an export waits for the full recordings or asks, naming what's missing.
- **After time apart,** Backline saves a Version, merges, and shows what came in
  ("Sam: 3 vocal takes, moved Chorus 2") with before and after to listen to. A
  clean merge can still sound wrong; only ears can tell.
- **Nothing to lose:** keys live in the system's password store, a second device
  joins by scanning a code, and a recovery sheet can be printed. The song on
  your disk opens without any key.
- **A link that got out** is cancelled in one click, and a new one made. An invite
  that's been used is already worthless.

**Safe and private means** (§0)
- **An invite is for one person.** The link is a ticket, not the key: it works once,
  for a week. Allow shows a name and three words that must match on both screens;
  only then is the song's key sealed for that person's device. A forwarded or leaked
  ticket opens nothing by itself.
- **A listen link is a different thing:** it opens one mixdown, never the song, for as
  long as you choose. Anyone who has it can listen, and it says so when you make it.
- **The past stays home.** Sharing starts from the song as it is now: no old Versions,
  deleted takes, undo or removed comments. Before the first share you see what goes,
  with unused takes and muted clips listed (talk between takes is the usual surprise)
  and unticked. The whole history is a separate tick.
- **Your internet address is yours.** The public directory is off until you say yes to
  "Strangers' computers will see your internet address, not your name or your song".
  Direct connections are only made with people you've let in, who then see your
  address; "only through the song's home" turns those off, too.
- **Plugins in someone else's song stay off until you turn them on.** It opens and
  plays from the audio that came with it. "Sam's song uses 4 plugins you have. Turn
  them on?" is asked per person. Backline never fetches or installs a plugin for a
  song, and scripts never travel in one. A plugin isn't sandboxed, so settings made
  to attack one are a real risk: that's why it's a question. This holds for any song
  from someone else, however it came, so it's built with the plugin manager (M7).
- **Plugin settings are kept apart from the song** (AJ, Dec 24, 2026; ADR-0006). The
  song says which plugin sits where and the fingerprint of its settings; the
  settings are a file of their own that only the plugin can read. So:
  - A song opens, plays and merges without them, and they're never handed to a
    plugin before you've turned it on.
  - They travel as their own packets, fetched when someone turns that plugin on.
    Until they're there the slot says "Waiting for Sam's settings" and plays the
    audio that came with the song, not the plugin at its defaults.
  - They have their own line in what's about to be shared ("Settings for 4 plugins,
    12 MB") and can be unticked. Backline can't look inside them, so it can't take
    out a name, a folder path or a sample a plugin put there, and says so.
  - Two people changing one plugin can't be merged: the later one plays, the other
    is kept, and the slot offers "Use Sam's" or "Use yours".
  - Settings that are missing, late, damaged or switched off are never replaced by
    a plugin's defaults when the song is saved.
  Backline's own plugins are different: their settings are plain numbers in the
  song, checked and limited like everything else in it.
- **Personal traces are taken out** of what's shared, published or exported: computer
  and user names, folder paths, and the origin stamps in audio files.
- **Taking someone off** gives everyone else a new key at once. They keep what they
  already had, and Backline says so.
- **Checked by someone else.** A written threat model comes before the code, and a
  security review from outside the project before M8b is called done. Until then,
  sharing is marked as a preview.

**Fast means**
- Edits first, then stand-ins, then full recordings, what's under the playhead
  before the rest; audio comes from anyone in the song who has it, in pieces
  that resume.
- Syncing never touches the audio thread, slows down while you record, and is
  gentle on metered connections (stand-ins only, unless you say otherwise).
- An opt-in helper goes on syncing after the window is closed.

**Homes.** One small protocol, so anything that can store a file
can be a mailbox:

| Host | Setting it up | Good for |
|---|---|---|
| **A shared folder** (Dropbox, Drive, iCloud, a school's network drive) | Pick the folder | Bands who already share one. Everyone needs the folder |
| **Your own cloud storage** through a serverless function | A "Deploy" button, then "Connect Backline" | The best of them: always on, nothing to look after, nearly free |
| **One PHP file** on Apache or nginx | Backline saves `mailbox.php` with your *public* key already in it, so the file gives nothing away; upload it anywhere on your site. No database, no settings | Ordinary web hosting |
| **WordPress plugin** | Install, activate, press "Connect Backline" | Anyone with a WordPress site. Comes with the song viewer, below |
| **One small program** (Rust; also a container) | Run it. It pushes changes at once instead of being asked | A home server, studio or school |

- **Guests never set anything up:** the invite link carries the mailbox's address.
- **What a home's owner can see:** internet addresses, times and rough sizes. Never
  titles, names or sounds. Packets are padded, so sizes say little.
- **Easy means Backline does it with you.** Each home has a guide in the app that
  makes the file or opens the right page, waits, then tests it for real (writes,
  reads and deletes a packet) and says in plain words what's wrong and how to fix
  it: "your site isn't on HTTPS", "uploads stop at 512 KB, so I'll send smaller
  pieces". Later it says when a home is full, offline or needs an update.
- **Order to build:** packets, change files and the same Wi-Fi; stand-ins; direct
  connections; the mailbox protocol with its tests, and the shared folder; the
  PHP file, then WordPress around it; serverless; the Rust program. Each step is
  useful alone.
- **Kept small and safe:** only songs the owner adds are taken; packets of at most
  1 MB; a size limit per song and a date each packet goes; old packets are
  cleared as new ones come, so no scheduled job is needed. Random names, HTTPS
  only.
- **Moving house:** change the mailbox at any time; Backline copies what's waiting
  and tells the others.

**What the project does put out** are plain files on GitHub, which cost nothing and
hold nobody's data: the downloads, the hosts themselves, and a static page an
invite link can open. If even that went away, links, homes and songs would go on
working in every Backline already installed.

**Exit test:** someone who has never seen Backline goes from a link in a message
to hearing the song in two clicks and under 20 seconds with a listen link, from a
home, with the owner's computer off, and from an invite to editing in one more
click after Allow. With no home, two computers on different home networks that
were both restarted find each other again by themselves in under 30 seconds. The
same scripted session ends in the same song by every way of
carrying it and any mix of them, with the connection cut at random and packets
lost, repeated and out of order. A full recording replaces its stand-in while
playing, on the same sample, with no click. The PHP file is set up on ordinary
shared hosting in under two minutes.
**Budget:** a stand-in for a 3-minute take is made in under a second, in the
background; a day apart (5,000 edits each side) merges in under a second; an edit
arrives in under 200 ms directly and 5 s through a mailbox.
**Private, tested:** a search of everything sent, stored and exported finds no
title, name, path or computer name, and nothing deleted before the first share. A
used, expired or cancelled invite opens nothing. With everything online switched
off, a day's session makes no network request. A song with a plugin in it loads
none before the question is answered. With its settings held back, saved a
hundred times and sent on, it still names the same settings, and they load when
they come.
**Hostile:** a mailbox that lies, fills up or vanishes; a guest who sends broken or
huge changes, or edits with a listen-only link; a stand-in that isn't the
recording it claims to be; a link that got out; a removed person coming back;
two devices with one key; a clock that's wrong by years.

### The song viewer: every song, Version and sound (Dec 24, 2026, AJ; M6b, then M8b)

"A repo and version graph and media library viewer": "if we have to serve, then
let's serve something useful", and "even if that tool is just local too, it feels
necessary". One viewer, built once from the web core (`bl-web`), that opens
without starting a session and works the same everywhere it runs.

**What it shows**
- **Songs:** all of them, with length, key, tempo, who's in them, when they last
  changed and whether everything is backed up. Search across the lot.
- **The Version graph:** Alternates as rows and Versions as marks along them, as in
  the History lane, but the whole song's life on one page: who, when and what
  changed, exports ("Sent to mix engineer, Jan 4") and where parts were brought
  over. Pick two to compare: the list and the picture (M6 piece 12).
- **Listen to any Version.** Each named Version keeps a small mixdown (about 4 MB
  for 3 minutes), made in the background when it's saved. Switch between two at the
  same place, loudness-matched. Comments sit at a time in the song.
- **The media library:** every recording, sample and bounce, with waveform, length,
  rate, who recorded it and where it's used: in the song now, in an old Version, in
  a take, or nowhere. Filter by those, find doubles (same content hash), see what
  takes up space and what's on one computer only. Listen, tag, download.
- **Mostly for looking.** It adds comments, tags, names for Versions and links.
  Everything that changes the song ("Bring over", restore, Clean up) opens Backline
  at that place, so there's one way to edit a song.

**Where it runs**

| Place | How | Reads |
|---|---|---|
| **In Backline** | "All songs" on the start page, and a song's own History and Media pages | Your folders, no server and no internet |
| **From a terminal** | `backline view`, opens it in your browser from this computer only | The same |
| **WordPress** | The mailbox's plugin (below) | Songs kept there |
| **Any other mailbox host** | A page beside the mailbox, as plain files | Songs kept there |

**The WordPress plugin** is a mailbox and the viewer in one:
- **Install, activate, "Connect Backline".** Then a Backline menu in the dashboard:
  songs, Version graph, media library, who has access, space used, links to cancel.
- **Songs stay sealed on the site.** WordPress can't read them. The viewer unlocks
  them in your browser, with a key it gets when you connect it from Backline once
  per browser. WordPress users see a song only if they have its key, too, whatever
  their role.
- **Publishing is a separate, deliberate step.** "Publish this Version" puts an
  ordinary, unsealed mix in WordPress's own media library, with title, artwork and
  credits. It never happens by syncing. Taking it down removes the file.
- **Blocks for your pages:** a player for a published Version; "from demo to
  master", which plays chosen Versions at the same place; stems to download, if you
  tick it; and a private page for a client or band to listen and comment at a time
  in the song, which come back into Backline.
- **A good guest:** no account elsewhere, no tracking, nothing loaded from other
  sites, nothing on pages that don't use it, plain blocks that follow the theme.
  Removing the plugin asks what to do with the songs, and says what's only there.

**Honest limit:** a page served by a website is only as safe as that website.
Someone who takes over the site could change the viewer and catch a key as it's
used. The viewer in Backline doesn't have that risk, so it's the one to use for
songs that must not leak; the plugin's page says so.

**When.** The local viewer in **M6b**: it needs M6's Alternates, Compare and History
lane and is worth having with no sharing at all. The WordPress plugin and the page
for other hosts in **M8b**, right after the PHP file, which is the plugin's mailbox.

**Exit test:** a song with 5 Alternates, 200 Versions and 2,000 sounds reads the same
in Backline, in the terminal's page and in WordPress. Every sound marked unused is
unused in every Version. On ordinary shared hosting, a new user has the plugin
connected and a Version published on a page in under five minutes, and a search of
the site's files and database finds no title, name or sound that wasn't published.
**Budget:** that song's graph opens in under 500 ms and scrolls in under 4 ms a frame;
100 songs list in under 300 ms; WordPress's memory never holds a whole recording.
**Hostile:** a song folder from a stranger opened to look at; names and comments with
markup in them, in the dashboard and on public pages; a subscriber asking for an
editor's songs; hosts that cut uploads and time short; two sites with one song; the
plugin updated, or removed, half-way through a sync.

### Clean up: what a song's folder holds, and what can go (Dec 27, 2026, AJ; M7b, then M8b)

"If a project starts getting bloated, there would be a view that shows the files
being used in any capacity in the song, and what files are no longer used in any
version or alternate. Or if it is used, how many times and where, and how long ago
it was, so you can delete files and alternatives and versions as needed, at least
and especially locally."

The song viewer's Media page shows it (M6b); Clean up in Backline does it (M7b).

**Built in the alpha's piece 3 (Dec 29, 2026, ADR-0020):** File > Clean Up shows the
sounds nothing uses and those only older Versions do, with names and sizes, and moves the
first to a bin for 30 days (`clean`, `clean.up`, `bin`). From then on every join and bounce
notes what it was made of (`Project/made-from.jsonl`). What's left of this section stays
here for M7b, with two pieces AJ asked for on Dec 29:

- **Old Versions play a stand-in.** A source that's gone for good is played, in the
  Versions from before the join or bounce, from the matching stretch of the file that was
  made of it, marked as a stand-in: other effects or fades may be in it. Found through the
  record, by itself. Then Clean up can offer sources only old Versions use, saying which
  Versions would play a stand-in. The record is read when a sound is missing, never before.
- **Several songs at once.** A list of the songs in a folder, with what each could free;
  one tap for all of them, each into its own bin. The search is there
  (`bl_project::clean::Search` works without a window); a song that's open or damaged is
  skipped, and said.

- **Every file, biggest first:** its size, how many times it's used and where (the
  song now, a take, a muted clip, a freeze, which Versions, which Alternates), and
  when it was last used by any of them. A use is a link to its place. What's used
  nowhere is a group of its own, at the top, with how much it would free.
- **Versions and Alternates by weight:** the space only this one keeps, so what
  freeing it gives is known before it's gone. What's in it that nothing else has is
  told by Compare. Backline's own automatic Versions can go in one step: "older
  than a month, but the last of each day".
- **Also counted:** copies made to be fast (stretched audio, waveforms) are listed
  apart and can always go: they're made again. Old Copies and Autosave too.
- **Deleting takes two steps.** What goes is named with its size, then moves to Old
  Copies with a date, out of every total; emptying that is a second, separate
  choice. Until then it can be put back. A file Undo could still bring back counts
  as used. A file only this computer has says so before anything else.
- **Every part of it is a command** (`files.list`, `files.clean`, `version.remove`),
  as everything is; the list is a pure function of the songs and the folder.
- **On the stored copy** (WordPress or another host, M8b): the same page, with its
  own totals. It keeps everything unless you say otherwise: cleaning up here never
  deletes there, and the other way round. What's only there says so.
- **Exit test:** after any random run of cleaning up, every Version and Alternate
  that's left opens with all its sounds; a power cut at any step loses nothing.
  **Budget:** 2,000 files over 200 Versions listed in under 500 ms, off the window's
  thread. **Watch out for:** two songs that share a file, a folder opened on two
  computers, a Version whose history can't be read (its files are kept).

## 2a. Design goals: three "paradise" targets

Backline should be a full-spectrum tool for audio artists. M3 (mixer), M9 (polish) and every UI review are judged against these three targets. The references below shape workflow and feel only. Every screen is drawn in Backline's own design system: no copied layouts, faceplates, names or trade dress.

**Easy on the first day, deep for a career** (Dec 27, 2026, AJ: "easy for novices to
use but overpowered for professionals and feature complete for them"). There's no
beginner's mode and no pro version: it's one Backline, and every feature passes both
halves before its piece is done.

| The first day | The tenth year |
|---|---|
| A good result on the first tap, with nothing read and nothing set up | Every value can be typed, automated and set for many tracks at once |
| What it did is said in plain words, and undo takes it back | A command, a key and a script for it (§2r); no dialog in the way of someone who knows |
| Its word is explained where it stands (`?`) | Exact: samples, tenths of a dB, and the numbers behind the drawing |
| Seven things on screen, not forty: more opens where you are | It keeps up with 200 tracks and a client in the room; views and keys are yours |
| Nothing tells you you're doing it wrong | Nothing is simplified away: the depth is behind the simple control, not in another tool |

How it's checked: each milestone's look at the screens (`Mx-ux.md`) walks one
newcomer's job and one professional's job through every new feature and counts the
steps. Before Beta both are done by people who have never seen it: a newcomer records,
arranges and sends a song in their first hour with no help; an engineer does a real
session (tracking a band, a 100-track mix, stems and a recall a week later) and
writes down each time they wanted another program. That list is the last milestone's
work.

**A mixer's paradise.** The mixer window draws on Logic's and Pro Tools' mix windows for layout and speed, and on the console feel of a console-style DAW such as UAD Luna:
- Tall, readable channel strips: input/trim, inserts with micro views, sends, I/O, pan, a long-throw fader, meters with peak hold and gain-reduction readout, track name and color.
- Console feel: strips grouped into named sections like a desk (drums, music, vocals, returns, master), a scope or stack opening as its own bank, and the optional console-style default strip (in-line EQ and dynamics) sitting under the inserts.
- Speed: Pro Tools-style narrow/wide strips, show/hide by type, groups and VCAs, spill a VCA or stack to its members, keyboard focus on the mixer, solo-safe, and mix snapshots compared with Versions → Compare.
- Meters you trust: true peak, LUFS on the master, correlation, smooth at 60 fps on the Intel Mac mini.

**A producer's paradise.** Ideas move fast from browser to beat to arrangement:
- In-key, in-tempo browser previews; drag to make tracks.
- The Riser and the step sequencer; musical typing and chord pads.
- Changes, Counterpart and the players for ideas.
- Bounce in place, Alternates for trying things, and everything one key away.

**An audio artist's dream, idea to master.** The whole path in one app, with no dead ends:
- writing (Lyrics pad, chord track)
- tracking (low-latency mode, comping)
- editing (Pro Tools speed)
- mixing (the mixer above)
- finishing (master meters, exports)
- handing off (Mix Export, DAWproject, open files)
- working with others (live collaboration, Versions)
- learning (teaching tools)

## 2b. Teaching: a DAW you can learn production in

Backline should be a good place to learn beat making, mixing, recording and production, alone or in a class (possibly in a music school; details to come). Teaching is built from features Backline already has, not a separate "edu mode".

| Feature | What it is | Built on | Lands in |
|---|---|---|---|
| **What is this doing?** | Hover or press `?` on any built-in plugin control, mixer setting or edit tool for a plain-words explanation, a small diagram and "try this" listening tips. Third-party plugins get the generic category explanation (compressor, EQ, ...) | Stripline's glossary + a content folder of Markdown explainers anyone can edit | M3 (mixer, built-ins, edit tools: done, `explain` and `?`), M9 (full pass) |
| **Hear the difference** | One click from any explainer: Compare before/after, loudness-matched, with null listen to hear exactly what a setting does | Versions → Compare | M6 |
| **Lessons** | A lesson is an ordinary project plus a script of steps pinned to the timeline ("solo the kick, set the attack until the click comes through"). Steps can check themselves (is the high-pass on? is the bass sidechained?) and show hints | Comments + the CRDT document; checks are plain rules in Rust | M9 (format + 3 starter lessons: a beat, a vocal mix, a recording session) |
| **Classroom roles** | **Teacher** and **student** roles on top of collaboration: hand out a lesson as an assignment, each student works on their own alternate, the teacher listens, compares to a reference, and leaves time-pinned comments | Roles, Alternates, Comments, web companion for listening on Chromebooks | M8b |
| **Show your work** | Version history doubles as a process log: a teacher scrubs the History lane to see how a student got to the mix, not just the result | Versions | M6 / M8b |
| **Low barrier** | Free, runs on modest school PCs (the reference machines), works offline, Linux build for lab machines, built-in instruments so nothing needs buying | Existing targets | All |

**Shaped for a music school.** The first target is a music school for kids and teens: private lessons, student bands, and recording/production camps. That shapes the teaching features:

- **Student bands:** a band is a shared project; each member records into their own track or alternate, and the instructor comps and mixes with them. Presence colors and Who changed this make it clear who played what.
- **Camps on shared school machines:** projects open from a class folder or the school's own mailbox (§2, Sharing a song) with no install-time accounts; a "camp mode" sign-in by class code, with work saved to the student's project even when the lab PC is wiped. Runs on modest PCs and Chromebooks (listening and comments through the web companion).
- **Younger students:** an optional **Simple view** that hides advanced panes (routing, automation modes, PDC) behind one switch, bigger targets, and lessons sized for 30–45 minute sessions.
- **Take it home:** students leave with their song: a bounce, the stems and an open project folder, plus a free app they can install at home.
- **Instructor tools:** hand out a starter project to a class, see every student's alternate in one list, play them back one after another, leave time-pinned comments.
- Backline ships with no school's branding; any school-specific setup lives in a class template or config file.

Open questions for AJ: how your location runs camps and bands (group size, ages, session length), what machines the rooms have (Mac, Windows, Chromebook, interfaces), and whether instructors need rosters or grading export or just sharing.

## 2c. Testing and debug tools

Both start in M0 and grow with every milestone; a milestone isn't done until its tests are in CI on all four platforms.

**Test suite**

| Layer | What | Where |
|---|---|---|
| Rust unit tests | Every crate: model rules, merges, per-user undo, Versions, asset hashing, metrics ring | `crates/*/src` (`cargo test`) |
| Property / fuzz tests | Random edit sequences from several peers must converge; random project bytes must never crash the loader (cargo-fuzz from M1, nightly CI) | `crates/*/tests`, `fuzz/` |
| Golden files | Saved projects reload identically; the CRDT → Tracktion binding produces a saved reference track tree; from M1, offline renders compare to reference audio within a tolerance (null test) | `tests/golden/` |
| C++ tests | Engine wrapper, the Rust bridge, binding, device-less rendering | `tests/cpp` (ctest) |
| Real-time safety | Debug builds trap allocation and locks on the audio thread (a scoped allocator guard), so a test fails instead of a glitch shipping | `engine/` + C++ tests |
| UI smoke | Launch the app headless, open the demo project, check every main view builds and the diagnostics panel reports no dropouts; quit cleanly | `--smoke-test` flag, run in CI |
| Performance | Bench scenarios (64-track mix at 256 samples from M3) with a 10% regression gate; numbers go in each `docs/milestones/Mx.md` | `benches/` |
| Exchange | From M8: exported stems, MIDI and DAWproject re-imported and checked for alignment to the sample | `tests/exchange/` |
| Hostile input + edge cases | Every feature, every time (CLAUDE.md hardening checklist): damaged or crafted project files, manifests, WAV/BWF headers and names; empty/huge/odd values; failures mid-write; project open twice | next to each feature, plus `cargo xtask fuzz` |
| Command sequences | From M1 (ADR-0004): random sequences of commands from the command layer, checking invariants after each (snapshot sane, save/load round-trips, undo restores exactly) | `crates/bl-commands/tests`, nightly CI |

**Debug tools in the app**

- **Diagnostics panel** (View ▸ Diagnostics, Ctrl+Alt+D): audio-thread load, dropout (xrun) count and timeline, CPU per track and per plugin, UI frame time, device buffer and round-trip latency, a latency report per plugin (PDC), and a live event log.
- **Event log**: the audio thread pushes fixed-size events into a lock-free ring; a background thread writes them to the log. Nothing on the audio thread allocates, locks or does I/O.
- **Rotating log files** in the user's app-data folder, with a "Reveal logs" button.
- **Crash reporter**: writes a crash report (stack trace, recent log, system info) on a crash and offers to save or attach it on the next launch. Nothing is sent anywhere without the user's say-so.
- **Project inspector** (debug builds): shows the CRDT document as a tree with its Versions and peers, for tracking down sync bugs.
- **Repro bundles** (from M1): one click packs the project, logs and diagnostics into a zip for a bug report.
- **`backline` CLI** (from M1, ADR-0004): `backline doctor <project>` checks and repairs a project without opening the app; `backline run`/`script` drive any command headlessly; a session's command log replays a bug or a lesson step by step.

## 2d. Inspiration map: what each DAW does well, and where it lands

We borrow *how a feature works*, never names, looks or layouts (same rule as
the design system). Each idea is tagged with the milestone it fits; "after v1"
means it waits.

| From | What people love | Backline version | Fits |
|---|---|---|---|
| Bitwig | Modulators: drop an LFO, envelope or follower on any device and drag it onto any knob | **Modulators** on every insert and on macros; per-voice on hosted synths later. Shown in the micro strip | M3 (insert/macro), M4 (instruments). Done for the plugins Backline runs itself (ADR-0008); other plugins with automation (M8), macros and micro strips when they exist |
| Bitwig | The Grid (modular patching) | Fits the Circuits synths idea | after v1 |
| Bitwig | Clip launcher next to a linear timeline, in one window | **Sketch** lanes (already planned) can be launched as clips, then dropped into the arrangement | After v1, or M7 with the step sequencer |
| Studio One | Drag-and-drop everything: plugins onto tracks, tracks onto other tracks, bounces out to the browser | A drag rule for every object; drop targets light up | M2, M3, M5 |
| Studio One | Arranger track: move or duplicate whole sections | Arrangement markers that carry everything (M6 test: moving a section moves everything) | M6 |
| Studio One | Scratch Pads: try a structure without touching the song | **Alternates** and **Sketch** cover this, with Compare and Bring over | M6 |
| Studio One | Mix engine FX on the console, channel-strip workflow | Stripline slot + default strip, micro strips | M3 |
| FL Studio | Step sequencer + piano roll that make a beat in minutes; ghost notes; per-step slides | Step sequencer and piano roll built for speed first; ghost notes from other tracks; patterns as clips | M4, M7 |
| FL Studio | Lifetime free updates; endless patterns | Business note, not code; noted for AJ | — |
| Cubase | Chord track that drives MIDI and audio; expression maps; MIDI logical editor | Chord track and **Changes** (planned); articulation maps; a rule-based MIDI transform editor (no AI) | M4, M7 |
| Cubase | VariAudio-style pitch editing | Contour | after v1 |
| Reaper | Any track can be anything (audio, MIDI, folder, bus); routing matrix; tiny, fast, scriptable | Tracks are already kind-free in the model; routing matrix in the mixer; a scripting API on the Rust core | M3, after v1 (scripts) |
| Reaper | Speed on old machines | The Intel Mac mini target and the 4-hour soak | M9 |
| Ableton Live | Warping that just works; session view; Push-style hardware | Time-stretch (M6) and warp markers (after M6); MPC One+ support | M6, M8 |
| Logic | Drummer, Smart Tempo, Track Stacks, Live Loops | Players, tempo detection (after M6), summing/folder stacks (done in the model), Sketch | M3, M6, M7 |
| Pro Tools | Editing speed, keyboard focus, playlists, Clip Gain | Smart tool, single-key mode, playlists and comping | M2, M6 |
| Luna | Tape-machine feel, summing, everything recorded through | Stripline drive/tape modules on the default strip | M3 |
| Ardour | Open source done properly; session folder you can read | The readable project folder (done) | M1 |
| Renoise / trackers | Keyboard-only pattern entry | A tracker-style keyboard mode for the step sequencer | after v1 |

**What would make it a holy grail:** no other DAW has all three of git-style
**Versions**, real-time **collaboration** on one song, and a **teaching** mode.
Add fast beat making (FL), deep editing (Pro Tools) and any-knob modulation
(Bitwig) on top. Those six together are the pitch.

## 2e. Build it while using it (live dev loop)

Goal: AJ produces, mixes and records in Backline while it is being built, and
a new build never costs work or flow. Four layers, cheapest first.

1. **Warm restart.** The CRDT on disk is the truth, so a restart loses
   nothing. Add a session file (open project, playhead, zoom, scroll, open
   panels, diagnostics) written on every change, and a `--resume` launch that
   puts everything back. A new build is then "quit, relaunch, keep going" in a
   few seconds. A Version is saved automatically before each dev restart.
   Audio stops during the restart; nothing else is lost. *M1.*
2. **Live data, no restart.** Anything that is data reloads while running:
   design tokens (`design/tokens.json`), keymaps, the players' and Changes'
   pattern libraries, Stripline presets, Simple-view layouts. A file watcher in
   dev builds swaps them in on save. *M2 onward, as each arrives.*
3. **Plugin reload in place.** Stripline (and any plugin in development) can
   be reloaded in its slot: save state, unload, load the new binary, restore
   state, all while the transport keeps running on the other tracks. This is
   where most DSP work happens, so it is the biggest win. *M3, with the
   out-of-process scanner.*
4. **Split engine and UI (maybe).** Run the audio engine in its own process
   so the UI can restart with audio still playing. Large change; only if
   layers 1–3 aren't enough. Decide by ADR after M3.

Also in dev builds: a **"Note for dev"** key that saves a Version mark plus the
last 30 s of logs and a screenshot into `Lyrics & Notes/Dev notes/`, so a bug
found mid-mix becomes a reproducible ticket without leaving the song; a
**stable and dev build side by side** (separate app data, same project format,
format version checked on open so a dev build never corrupts a song the stable
build needs).

**Windows catch:** Smart App Control blocks unsigned local builds, so on AJ's
PC the loop runs through CI: push, CI builds and signs (needs a signing
service, see code-signing note), the running app sees the new build and offers
"Restart into new build" with warm restart. About 10–20 minutes per round.
On a Mac, local builds run directly and the loop is under a minute.

### Session builds: batching around the creative flow

With signed CI builds a round takes 10–20 minutes, so builds come in batches
at natural breaks, never as a stream of interruptions.

1. **Capture, don't fix, while making music.** During a session, the "Note for
   dev" key (a quick note, a Version mark at the playhead, the last 30 s of
   logs, a screenshot) files the thought without leaving the song. No build
   happens mid-session unless something is blocking you.
2. **Fix in batches between sessions.** The notes become a work list. Claude
   works through them while you're away from the desk; each fix lands with its
   tests.
3. **Cut a session build when it's ready, not on every push.** Three triggers:
   - **Nightly**, so a fresh build is waiting each morning;
   - **"Build for my next session"**, a button in the app (and a
     `workflow_dispatch` in GitHub), for when you'll sit down in 20 minutes;
   - **Urgent fix**, when something blocks you: one build of just that fix.
   A session build is Windows-only (the other platforms keep running in
   normal CI), uses compiler caches, runs every test and the smoke test, and
   is signed only if all of them pass. A broken build never reaches you.
4. **The app downloads it quietly and asks at a break.** Backline never
   offers a restart while recording, while the transport is running, or in
   the first minutes after an edit. It waits for a stop plus a save, or for
   the next launch, then shows "New build ready: 4 fixes from your notes"
   with the list, and "Restart into it" keeps your place (warm restart).
5. **Roll back in one click.** The previous build stays installed; "Go back
   to the last build" is always there if the new one misbehaves. Project files
   carry a format version, so a newer build never writes something the older
   one can't open without asking first.
6. **Things that don't need a build reload instantly.** Anything that is data
   (design tokens, keymaps, presets, pattern libraries, lesson scripts) lives
   in a dev data folder the signed app watches, so tweaking those is immediate
   even on this PC. Moving more of the app into data is part of the plan for
   that reason.

Target: a session build in under 12 minutes from "go" to "ready", using
sccache and a cached JUCE/Tracktion build.

## 2f. Backline everywhere: browser, tablet, phone

The desktop app is the full studio. Three more ways in, sharing the same song
(the Rust core and its CRDT), so a project moves between them without export:

| Version | What it does | How | When |
|---|---|---|---|
| **Backline Web** (browser) | Open any project; play, mix (faders, pan, mute, solo, sends, built-in effects), sketch and make beats (step sequencer, piano roll, built-in drum kits and instruments), record from the mic, comment, browse and compare Versions. Runs on Chromebooks and school lab machines with nothing to install, and offline once loaded | Rust core compiled to WASM (bl-model, Versions, sync); audio in Web Audio with an AudioWorklet running Rust DSP compiled to WASM; UI in the browser using the same design tokens. Third-party plugins and Stripline stay desktop-only; tracks using them play a frozen proxy | **M6b**, right after M6 (AJ, Dec 24, 2026; §2z). Working together on it comes with sharing, M8b |
| **Tablet** (iPad, Android) | Most of the desktop app with touch editing; AUv3 plugins on iPad | JUCE and Tracktion support iOS and Android; Stripline needs an AUv3 build. App Store licences first (§2z) | the touch web app in M6b; native after v1 |
| **Phone companion** | Capture ideas and voice memos into a project, Lyrics pad, transport and mixer remote, comments, record a take into the song | Shares the web stack (installable web app first, native later if needed) | the touch web app in M6b; the companion's extras after v1 |

Backline Web matters most for teaching: a student's band song is the same
project in class (desktop) and at home (browser).

### Getting it, and getting the best of it (Dec 27, 2026, AJ; with M6b, then M9)

AJ: as easy to install as can be, always the best version for the device and
where it's used, and on the web quick menu items for the native versions, the
WordPress plugin and the like.

- **The web page knows where it is.** It looks at the system and processor the
  browser tells of, and offers the one that suits, by name: "Get Backline for
  Windows". On a phone, a tablet or a Chromebook it's "Install this page",
  since that's the best there is there until the native apps. The others are
  one tap further, never hidden: the browser may be wrong, or the download is
  for another computer.
- **A "Get Backline" menu on the web, always in the same place:** the app for this
  computer; every other system; Install this page; the WordPress plugin and the
  PHP file (a home for your songs, §2); the examples and the source. The same
  items are commands and in the command palette, so they're found by typing.
  The desktop has the ones that make sense there: the page for a phone, the
  WordPress plugin.
- **One file, no questions.** Double-click, and it runs: no account, no choices
  that can wait, no administrator's password where the system allows it. A
  portable copy for school machines. Signed, with its checksum beside it.
  Package managers once there are releases (winget, Homebrew, Flatpak).
- **What fits is chosen, and said.** One download holds what each processor needs
  (Apple silicon and Intel, newer and older instructions). At the first start
  the audio driver, the buffer and the quality are picked by a short
  measurement (§2q), shown in one line, and can be changed.
- **From web to app without losing a thing:** "Open in the app" takes the song
  along; what the web can't do says so where you meet it, with that button.
- **The menu's list is one data file** made by the release, with each file's
  name, size and checksum: the page asks no server who you are, counts nobody,
  and never shows a link that isn't there yet.

**Done when:** on a clean Windows PC, a Mac and a Linux machine, someone who has
never seen it goes from the web page to hearing the demo song in under two
minutes and at most four clicks, not counting the download; the page offers the
right one on each of ten common browsers and devices; every link in the menu is
checked by CI.

## 2g. Sound library: Logic's loops and your own folders

AJ wants the browser to use Logic's sound library where it's installed, plus any folders he picks, with preview that follows the song like Logic's does.

- **Sources.** Backline indexes in place and never copies or moves anything:
  - Logic's (and GarageBand's) loops and sound library, found automatically on a Mac where installed (the standard Apple Loops folders, plus a library moved to another drive, located through Logic's settings);
  - any folders the user adds (sample packs, a Splice folder, old projects' `Audio Files`).

  The index (SQLite, M5) holds path, format, length, and the key, tempo, time signature, beats and tags. These come from the file's own metadata where it has it: Apple Loops carry key, tempo, beat markers and tags, and ACIDized WAVs carry tempo and root note. Otherwise they come from analysis (aubio). The index notices added, moved and deleted files.
- **Preview that follows the song.** Matching loops play in the song's key and tempo, and start on the next bar in time with the transport. Tempo is matched by time-stretching. Key is matched by transposing to the nearest matching key: never more than ±6 semitones, and minor loops follow the relative minor. One-shots and drums aren't transposed (Logic's convention: loops marked as un-pitched stay put). A filter shows only loops that fit, and each result shows how far it was stretched or shifted. Toggles turn key matching and tempo matching off.
- **Dropping it in.** A loop dragged to the arrange view lands as a clip with the same stretch and transpose as the preview. The original file is imported into `Audio Files/` (or referenced, with a "collect all files" option), so the project stays self-contained.
- **Needs:** a song key (`song.key C minor`, also in the top bar, with key changes later on the chord track); the time-stretch engine (M6, Tracktion's stretchers; preview can use a lighter one sooner); and the Apple Loops reader (CAF/AIFF metadata chunks).
- **Licensing.** Apple's loops come with Apple's software, and their license allows using them in your own music. Backline must never ship, bundle or upload them (no copies in a mailbox, no web companion). It only reads files already on the user's Mac. Check the current license text before M5 ships. In collaboration, a clip made from an Apple Loop travels as the rendered audio in the project, as with any audio clip.
- **Not on Windows/Linux:** there, users point Backline at their own folders. A small library of free loops bundled with Backline (CC0 or our own recordings) is a possible later addition.

### Your own samples and loops (Dec 27, 2026, AJ; M7b)

"Sample and loop management features, and an easy way to add clips from any song to
sample and loop libs." M5 built finding, hearing and dropping in; this adds keeping
the library in order and filling it from your own work.

- **Save a clip to the library:** from the clip's menu, by dragging it onto the
  Loops tab, or `library.keep <clip>`. Two kinds: a **loop** (whole bars, with its
  key, tempo and where it repeats) or a **sample** (one sound, with its root note).
  Backline picks by the clip's length and says which; one tap changes it. Several
  clips at once, a time range, or a take work too.
- **As you hear it or as it was recorded:** trims, fades, gain and stretch written
  in, or the untouched stretch of the file; with the track's plugins if you ask
  (that's a bounce). A MIDI clip is kept as notes, with its patch beside it, so it
  drops back in as an instrument track.
- **From any song, open or not.** The song viewer's Media page (M6b) lists every
  recording and clip of every song: hear it, then "Save to library". That song isn't
  changed.
- **Its own folder, plain files.** Kept sounds go to a folder you choose, as ordinary
  WAV and MIDI files with key, tempo and tags written inside, so other programs read
  them too. Copied in, so cleaning up or deleting the song never takes them away. It
  remembers which song they came from.
- **Managing:** rename, tag, set key, tempo, type and root (one or many at a time);
  move between folders; collections ("Drum fills for the EP") that hold sounds from
  anywhere; doubles found by content; files that are gone, with a search for where
  they went; what's biggest, and what no song of yours uses.
- **Editing a sound** ("so you can pick start and end and suchlike valuable things"):
  its waveform, large, in the bottom pane, looping as you drag.
  - *Start and end*, snapping to where it's silent, to the attack or to the beat;
    fades at both; the loop's own start and end with a short crossfade so the seam
    can't be heard; reverse; gain, or as loud as the others.
  - *What it is:* key, root note, tempo and number of beats, each with a guess you can
    correct (half and double tempo are one tap), and where beat one is.
  - *Slice* at the attacks or on the grid: into separate samples, or onto pads.
  - *The file stays as it was.* The edit is a small note beside it that preview and
    drop-in follow; "Save as a new sound" writes a file. One sound can have several
    edits, and a clip already in a song doesn't change when its sound is edited.
- **Files in folders you only pointed at are never changed or moved** unless you say
  so for that folder; their names, tags and corrections are kept beside, in the
  library. Deleting goes to the system's bin.
- **Exit test:** a loop kept from a song at 97 BPM drops into one at 120 on the beat
  and in key; a kept sound still plays when its song is gone; tagging 1,000 sounds is
  one step to undo. **Budget:** keeping a clip under 200 ms, off the window's thread.

## 2h. Video: audio-first picture editing (after v1)

AJ: video editing in the spirit of DaVinci Resolve's open approach, with the hands-on feel of classic Final Cut Pro (the versions before X: track-based timeline, not the magnetic one), but audio-first. Video tracks sit in the same track space as audio, as strips of film you cut, fade, splice, superimpose graphics on and render. All of it is driven by the same commands and the CLI.

- **Same timeline.** Video tracks are just another track kind in the scope tree (`track.add video "Cam A"`), above or among the audio, in stacks like anything else. A video clip is a strip of thumbnails; its own audio arrives linked on audio tracks below it, can be unlinked, and is edited with all of Backline's audio tools. The tempo grid and markers apply to picture too, so cutting to the beat is natural.
- **Editing like a film editor.** Source and record viewers side by side, three-point editing (in, out, place), insert and overwrite, ripple and roll trims, slip and slide, razor, J and L cuts, and keyboard-first operation (JKL shuttle, I/O marks). Clips get dissolves, dips to colour and wipes; opacity and position are automated like any parameter. The layout is our own, original design, taking its cue from that workflow; it doesn't copy Final Cut's look.
- **Compositing and graphics.** Higher video tracks sit over lower ones (superimpose): titles and lower thirds, still images, simple shapes, picture-in-picture, keying later. Graphics are generated clips with editable text and style, rendered from the design tokens.
- **Commands and CLI.** `video.import`, `clip.cut "Cam A" 1:02.5`, `clip.fade`, `title.add "Night Drive" --at 0:05 --for 4s`, `render --to film.mp4 --preset 1080p`. The fuzzer and replayable logs cover picture edits like everything else, and `backline render` makes a film headlessly.
- **Engine.** Tracktion has no video, so this is new: decoding through FFmpeg (LGPL build, dynamically linked), with frames cached and scaled to proxies. Playback is driven by the audio clock (audio is the master; picture drops frames before sound ever glitches). Compositing runs on the GPU (wgpu, which also runs in the browser). Rendering goes through FFmpeg's encoders. Sync is checked by tests that render a flash-and-beep clip and measure the offset to the sample.
- **Project folder.** `Video Files/` and `Graphics/` join the readable folder; proxies go in `Project/Cache/`. Exchange: FCP XML / OTIO import and export so a cut can move to Resolve or Premiere for colour.
- **Proxies are stand-ins** (AJ, Dec 24, 2026; §2, Sharing a song). The small copies that make picture smooth to edit are the same ones that make it possible to share: cut together on proxies, with the camera files staying where they were shot until the render, which asks for them by name. The gain is far larger than for sound: camera files at 100 Mbit/s are 750 MB a minute, a 2 Mbit/s proxy is 15. A proxy keeps every frame's time, also for phones that record at an uneven rate, so a cut lands on the same frame in both. Ten minutes of proxies is still 150 MB, so they go directly between computers, or through a home with room for them.
- **When.** After v1, once the audio engine, mixer and command layer are solid. A spike before then: decode a clip, show its strip on the timeline, play it against audio in sync.

### Where it's going: one place to make things (Dec 27, 2026, AJ; direction, after v1)

The whole of it, across all the tools, is in Groundwork's `docs/vision.md`.

"Think of this as a daw meets ide meets game engine editor, meets video editor,
color correction and animation and Photoshop all in one eventually." This is
where it points, not a promise of a date, and no milestone before v1 waits
for it. What it asks of what's built now is that nothing shuts the door:

- **One shell, many rooms.** Sound, picture, colour, animation, images and scripts
  are ways of looking at one project: the same timeline and tempo, scope tree,
  commands, undo, Versions, Compare, sharing, search, explainers and touch. What you
  learnt in one is true in the next. A room not used takes no memory and no
  download, and somebody who only makes music never meets the others.
- **One kind of thing at the bottom.** A setting over time is one thing: a fader, a
  colour wheel, a puppet's arm and a layer's opacity use the same lanes, curves,
  modulators and quick controls. A chain of effects is one thing: an EQ on a
  track, a colour grade on a clip, an adjustment over an image.
- **From each, what makes it what it is:** the inspector and live scripts from game
  engine editors (§2r); completion, search and errors with their line from an
  IDE; strips and trims from film editing (above); wheels, curves, scopes and
  matched shots from colour work; keyframes, parenting and puppets from
  animation; layers, masks and brushes that never harm the original from image
  editing.
- **Every room earns its place by itself.** Each starts as a small tool that's good
  within a minute, on its own core with no window (Rust, §3), which the library
  (Groundwork) can also use elsewhere. What exists in open source is looked at
  first, as ever: Graphite and Krita, Blender, OpenTimelineIO, FFmpeg, OpenColorIO.
- **The order,** each after the one before is good: sound (v1) → video and titles
  (§2h) → colour → animated graphics on the same lanes → images and layers → a
  stage you can walk through, driven by the song. Scripting comes sooner (M7),
  since it serves them all.
- **What to watch now:** the command layer, lanes, Compare and the canvas must not
  assume that a clip is sound. A cheap check at M6's end: a made-up clip kind goes
  through import, edit, undo, Compare and save without a line changed in them, or
  what stands in the way is written down.

**The animation room, in AJ's words (Dec 27, 2026):** "2d and 3d flash meets simple
better blender and skeleton animation and weights and kinematics and key frames
and layers ... and easy shader design and spatial audio and smart textures and
billboard sprites in a 3d world first mentally", with a code editor that blends
Xcode, VS Code, Visual Studio and Rider. What that comes down to:
- **A 3D world first, and drawing in it feels flat.** Everything has a place in
  space. A drawing is a sheet standing in it, turned to the camera if you like (a
  billboard), so a cartoon, a paper theatre and a 3D scene are the same document.
  Somebody who draws in 2D never sees the third axis until they ask for it.
- **Flash's minute:** draw, press a key for the next frame, press play. A symbol has
  a timeline of its own and can be used again anywhere.
- **Draw and model:** brushes and vector shapes with exact curves; push a shape out
  into 3D, turn it round an axis, cut one with another; every step can be
  changed later.
- **Bones:** put a skeleton in a drawing or a model; weights are worked out and then
  painted; pull a hand and the arm follows (inverse kinematics), with limits;
  poses kept and mixed.
- **Keyframes, curves and layers** are the DAW's lanes and curves, so a beat, a
  fader or a marker can move anything, and a layer of movement goes over another.
- **Looks:** shaders put together from blocks, with the picture beside each and the
  code underneath; textures that know what they're on (edges wear, size follows
  the shape); effects over time on layers, as motion graphics has them.
- **Sound with a place:** a track or a clip sits on an object, and is heard from
  there (§2ab).
- **Scripts on objects, and a real editor for them:** completion, go to where it's
  made, rename everywhere, errors as you type, a debugger that stops the scene
  and shows its values in it, and changes live without starting again.
- **Smart by rules, never generated.** Weights, tweens and textures are worked out by
  known methods that show their settings; no generative AI, as everywhere here.
- **First look at, before building any of it:** Blender's and Godot's ways, Graphite,
  Bevy and wgpu, OpenUSD and glTF, MaterialX, Ruffle for how Flash felt, Tree-sitter
  and language servers for the editor. An ADR for what becomes ours. The names above
  say what it should feel like: the look and layout are our own.
- **The first small tool:** draw on a sheet in a 3D space, bones with keyframes on the
  timeline, play it to the song, render it as a video. Nothing else until that's
  a joy.

**What keeps it from sinking:** one finished thing at a time, the same budgets
(§2q), and no room that makes the sound worse or the start slower.

## 2i. Live-stream friendly

AJ streams himself making music and building Backline. Both should look good on stream and be safe to show.

- **Stream-safe mode** (a toggle in the top bar, also `stream.safe on`): hides full file paths (shows `…/Audio Files/kick.wav`), user and machine names, collaborator emails, and anything from the OS that could leak (file dialogs open at a neutral folder; recent-files lists are hidden). Notifications, crash prompts and "new build" bars wait until it's off, or show as a small, neutral toast. Licence keys, plugin account names and the sync invite links are never drawn while it's on.
- **Action overlay.** An optional strip that shows each command as it happens ("fader.set "Lead Vox" -3.5", "version.save "chorus idea""), from the command log (ADR-0004), with keyboard shortcuts pressed. Viewers learn the moves; it doubles as the teaching mode's step display (§2b). It can also show as its own window or as a browser source for OBS (a local page that updates live), so it can be placed anywhere in the scene.
- **Stream mix.** A dedicated stream bus: the main mix plus anything you choose (talkback mic, a click you hear but they don't, or no click at all), sent to a separate device output or a virtual device for OBS. Metering shows loudness for streaming targets (e.g. −14 LUFS), with a safety limiter on that bus only.
- **Camera layout.** A "presenter" view: larger text and controls, high-contrast meters, and the main window arranged so a facecam fits in a corner without covering anything important. A screen-size preset matches common canvas sizes (1920×1080, vertical 1080×1920 for shorts).
- **Chat hooks (later):** an optional local endpoint that lets a bot read safe things (tempo, key, song title, what's being edited) and, if AJ allows it, run a short list of harmless commands from chat (`!tempo`, `!solo drums` for a few seconds), never anything that deletes or saves over work.
- **Streaming the build.** The dev tools are stream-safe too: logs, the Diagnostics panel, crash reports and the `backline` CLI never print tokens, full home paths or email addresses, and CI output in this public repo carries no secrets. The live dev loop (§2e) restarts into a new build without a jarring flash on screen.
- **When.** Stream-safe mode and the overlay come early (M2–M3), since they're mostly UI over the command log; the stream bus arrives with the mixer (M3); presenter view and chat hooks are polish (M9 or after v1).

## 2j. Web first, for reviewing and testing

**Canvas, Dec 19, 2026.** The web page is now one canvas drawn with egui from Rust (crate `bl-webui`), with AccessKit for screen readers; the DOM page stays as `classic.html` until the canvas one covers it. Rules: [backline-rules.md](design/backline-rules.md).

**Later: light 3D.** egui can hand a panel to custom WebGL/GPU drawing, so a small engine such as `three-d` can draw inside one view without changing the rest. Use it only where depth tells you something (a spectrogram waterfall, a stereo-field view); faders, meters and readouts stay flat and exact (PRI-01).

**Window layout and colour, Dec 20, 2026 (AJ).** Mostly monochrome and pro-looking; colour only where it means something.
- **Colour means something.** Greys and their shades carry the structure (panels, clips, rails). The accent marks focus, selection and the thing you're adjusting. Red means record and clip. The solo and mute colours, track colour chips and meter zones keep their meanings. Track colour shows as a chip or edge, never a filled clip body.
- **Left: an inspector** for the selected track, as Logic users expect: its fader, pan, M/S/R, input and output, plus its plugin slots listed in order the way Pro Tools users expect (a stack of inserts, then sends).
- **Left, a second tab: a plugin browser** in the spirit of Ableton's: a searchable list by kind (stock, Stripline, third-party) that you drag onto a track or a slot.
- **Right: a browser for loops** (§2g sound library) **and lyrics** (the Lyrics pad).
- **Placeholders.** Plugin slots, the plugin browser, loops and lyrics stay empty, labelled sections until plugin hosting (M3/M4), the sound library and the Lyrics pad arrive. The layout is ours: the conventions are shared, the look is original.

**Note editing in the edit window, Dec 20, 2026 (AJ).** The piano roll and the timing and tuning editors follow Logic's layout conventions. Zoom far enough in vertically and the same tools appear right on the track, the way Logic does it, alongside Pro Tools-style waveforms, clip gain lines and automation lanes. One edit window, many depths:
- **Short tracks:** clips, waveforms, fades and the clip gain line (M2).
- **Taller tracks:** automation lanes open beneath the track (with the mixer, M3).
- **Taller still:** MIDI clips show the piano roll in place (with MIDI, M4); audio clips show the timing view (transients and anchors you drag, for quantizing audio) and the tuning view (notes as blobs with pitch curves, from pitch analysis), when those arrive.
- The separate editor windows use the same code, just with more room. Built on `bl-edit`'s timeline, zones and peaks; the look stays original.

GUI ideas are reviewed in a browser first, so AJ can see and try them on any
machine without building or running anything native (and without Smart App
Control in the way). The desktop app (JUCE + Tracktion) stays the real
instrument; the web version is how we look at things early.

- **One core.** `crates/bl-web` compiles the song model and the command layer
  (ADR-0004) to WebAssembly. The page changes the song only by running
  commands, the same ones the app and the `backline` CLI run, so a bug found
  on the web is a bug in the shared core, and a fix lands everywhere.
- **Use view.** Tracks and stacks, mute/solo, faders, Versions, undo/redo, the
  command bar (Ctrl/Cmd+K), the command log, stream-safe mode and the action
  overlay (§2i). The song is kept in the browser's storage. No audio yet:
  sound in the browser comes with the browser version (§2f, M6b).
- **Dev view.** The desktop app's whole layout in concept, drawn from the
  same song: what's built (solid) and what's planned (dashed, with its
  milestone). Each new screen appears here first as a sketch, then becomes
  real in Use, then in the desktop app.
- **Order for new GUI work:** sketch in Dev view → build in Use view (web) →
  review → build in the desktop app, matching it. Each step goes through the
  same commands, so the CLI and tests get it for free.
- **Where it runs:** CI builds it on every push (`scripts/build-web.sh`, then a
  Node test that runs real commands through the compiled core) and keeps it
  as a download; published to GitHub Pages once that's turned on. Locally: in
  WSL (`scripts/build-web.sh`, then `python3 -m http.server -d dist/web`).
- **Not on the web (yet):** project folders on disk, audio import and
  playback, plugins. Those need the browser version's audio and storage work
  (§2f).

## 2k. Stock plugins

Backline ships with good plugins so a new song can be mixed and played
without installing anything. Three tiers:

1. **Built in, drawn by Backline.** Compiled into the engine, so they open
   instantly, never fail a scan, and use Backline's own controls (tokens,
   faders, meters; their numbers always shown, PRI-04).
   - Tracktion's effects: EQ, compressor, reverb, delay, chorus, phaser,
     pitch shift, impulse-response loader, sampler, a 4-oscillator synth.
   - Airwindows (MIT, Chris Johnson): 187 effects, from tape and console
     colour to clean utilities. Switched on with `TRACKTION_AIR_WINDOWS`.
   - Backline's own utilities (M3), in `engine/` like the mono switch:
     **tone generator** (sine at any frequency, 1 kHz and 440 Hz one click
     away, a log sweep) and **noise generator** (white and pink), each with a
     level in dBFS, on/off, and a safety cap so nothing starts louder than
     −18 dBFS. As an insert they replace the track's sound; on a track of
     their own their output goes anywhere a track's can (a bus, a hardware
     output for reamping or calibrating gear, a send). Uses: setting levels,
     checking routing and phase, calibrating monitors and hardware inserts.
   - Backline's own dynamics (M3), with original names and looks: **gate**
     (threshold, range, attack/hold/release, sidechain filter, look-ahead),
     **compressor** (feed-forward, soft knee, auto make-up, sidechain),
     **limiter** (true-peak, look-ahead, ceiling in dBTP), and a **multiband
     upward/downward compressor** (three bands, depth and time controls; the
     loud, dense sound people reach a well-known freeware plugin for, without
     its name or look). All use bl-meters for gain-reduction meters and the
     gain-match system (§2l).
   - Backline's own instruments (M4), original designs with plain
     controls, 16 voices each: **Synth** (two oscillators, resonant
     low-pass, two envelopes), **Keys** (an FM electric piano) and **Drums**
     (a synthesized kit on the usual drum notes). And four **MIDI FX**
     before any instrument: transpose, chord, velocity, arp.
   - **Flavours shelf (AJ, Dec 20, 2026; after M3).** Like Logic's
     compressor and EQ models, each stock processor offers a few
     characters under one panel, plus the colourful tools people reach for
     in beat-making. All original, generic names and looks; no product's
     name, faceplate or curve is copied, the sound is evoked by its
     behaviour only:
     - **Clippers:** soft, hard, and a warm two-stage clipper (saturate,
       then clip), with oversampling, a ceiling, and a mix knob.
     - **Compressor characters:** clean (VCA-like), optical, FET-fast,
       variable-mu, and bus glue, each a model inside the one compressor.
     - **EQ characters:** clean digital, a broad musical console curve, and
       a passive low/high shelf style with its interacting bands.
     - **Brickwall limiters in the classic one-knob style:** threshold,
       ceiling, release and an auto mode, with a heavier "loud" variant and
       a transparent mastering one; true-peak aware.
     - **Multiband upward/downward compression** (already M3, above), with
       a depth knob and time scaling.
     - **Modulation** (chorus, flanger, phaser, ensemble, tremolo,
       vibrato) and **reverbs** (room, hall, plate, spring-style, shimmer).
     Built in bl-dsp, drawn by Backline, hardened and gain-matched like
     every stock plugin. Planned for M4–M5 so M3 can close.
   - AJ's wish (Dec 20, 2026): "lots of free plugins and utilities built in".
     So the utility shelf also gets gain/trim, phase invert, polarity per
     side, M/S encode/decode, width, channel swap, DC filter, and a
     correlation and spectrum view, all drawn by Backline.
2. **Bundled open-source plugins.** Shipped beside the app in a "Stock"
   plugin folder and scanned like any other (out of process). Built in CI
   from source at a pinned tag, never downloaded as someone else's binary,
   and listed in THIRD_PARTY.md with tag, licence and source link (GPL asks
   us to point to the exact source). Candidates, each checked for licence,
   Windows/macOS/Linux builds and maintenance before it goes in:

   | Plugin | What | Licence |
   | --- | --- | --- |
   | Surge XT, Surge XT Effects | Hybrid synth; its effects as a separate plugin | GPLv3 |
   | Dexed | 6-operator FM synth | GPLv3 |
   | Odin 2 | Semi-modular synth | GPLv3 |
   | OB-Xf | Analog-style polysynth | GPLv3 |
   | Vitalium | Wavetable synth (the open build of Vital, under its own name) | GPLv3 |
   | sfizz | SFZ sample player | BSD-2-Clause |
   | Dragonfly Reverb | Hall, room, plate and early-reflection reverbs | GPLv3 |
   | ChowTapeModel, ChowMatrix, ChowCentaur | Tape, delay matrix, drive | GPLv3 / BSD |
   | LSP Plugins | Large set of mixing and mastering tools (where its Windows/macOS builds are ready) | LGPLv3 |

   They keep their own names and interfaces; Backline credits them in About
   and never restyles or renames them. Each gets the same load, fuzz and
   performance checks as everything else (harden everything).
   **Free plugin browser (AJ, Dec 20, 2026; M4–M5).** A curated,
   searchable page in the Plugins tab of good free plugins: what each does,
   its platforms and formats, its licence, and a link to the maker's own
   download page (never a mirror). Once installed, Backline's scan finds
   it and the entry turns into "installed: drag onto a track".
   - Open-source ones whose licence allows it (the table above) are
     built from source in CI and bundled, so they need no download.
   - Closed-source freeware (for example a dynamic EQ or a free
     reverb/delay from a well-known small maker) is never redistributed
     inside Backline unless its maker gives written permission; it stays
     a link to the maker. Third-party plugins keep their own names here,
     as their makers publish them.
   - Each entry's licence is checked before it is listed in either group
     (one AJ asked about, an OTT-style multiband, is still to check).
   - The list is a plain data file in the repo, reviewed like code, with
     no tracking and no network call until you open a link.

3. **Stripline** (AJ's channel strip) is the default strip on every channel
   from M3. It has its own licence (PolyForm Shield), so it ships as a
   separate plugin beside Backline and is never compiled into it.

**When.** Tier 1 effects and Airwindows with the mixer's inserts (M3);
bundled effects at M3 and synths with instrument tracks (M4); Stripline's
slot at M3. Not stock: freeware that isn't open source, anything that can't
be built from source in CI, and anything whose licence would stop Backline
being shared under GPLv3.

## 2l. Meters, gain match, presets and templates (Dec 20, 2026, AJ)

- **Smart meters (M3).** Every meter can show peak, true peak, RMS and LUFS: momentary (400 ms), short-term (3 s) and integrated, per ITU-R BS.1770 / EBU R128. Mono-summed, gated the standard way, with a loudness range readout on the master. Meters follow BL-ENC-04: ticks, a scale, and a held clip shape.
- **Auto gain-match for every plugin (M3 stock, M4 third-party).** With gain-match on, Backline measures loudness (short-term LUFS) before and after each insert while it plays, and trims the insert's output so bypassing it compares at equal loudness. The trim follows slowly and never boosts more than +12 dB or acts on silence. One switch per insert and one per strip; delta listen hears only what the plugin changed. It's a reversible trim stored with the slot, so bypass A/B tests are honest for stock and third-party plugins alike.
- **Presets and templates (M3–M5).** Everything you can set up can be saved and reused, as plain files in a readable library folder:
  - Default channel strips per track kind (audio, instrument, aux, master), with Stripline's default strip as an option.
  - A default master bus (metering, a limiter off by default, loudness target).
  - Preset effect sends: e.g. a plate reverb and a quarter-note delay on aux tracks, wired and named, added in one go.
  - Saved track, strip, stack and whole-session templates, including routing, colours and inserts.
  Presets are versioned like songs, and saving over one asks first.
- **Plugin management in the left pane (M3–M4).** The Plugins tab manages plugins as well as browsing them: scan and rescan (out of process, with the crash list), enable or hide a plugin, favourites, and your own groups and folders by type, maker or tag (stock, Stripline and third-party alike). It's all searchable, and you drag from it onto a track or a slot. *Not built yet; the full manager is §2x (M7).*
- **Every pane collapses.** Left, right, the command bar and each inspector section can be folded away, and stay that way between sessions.
- **Start browser (M5).** Opening Backline shows a browser, as Logic does: templates (yours and stock), recent projects with their artwork and length, and each project's Versions to open directly. Search across all of it. Opening never blocks on a missing plugin; the song opens with that slot marked. *Built in M5, without artwork (songs have none yet); it shows when there is no song to come back to (§2e) and is one click away otherwise.*

## 2m. Clips that follow the song (Dec 20, 2026, AJ)

- **Clips follow the tempo by default.** Every audio clip knows the tempo it was recorded or imported at (from the song at record time, the file's tags, or analysis), and plays at the song's tempo. A take recorded at 60 BPM plays 130/60 ≈ 2.17× as fast when the song moves to 130 BPM, at the same pitch. One switch per clip turns it off (sound effects, dialogue, a one-shot you want untouched). Engine: the Rubber Band stretcher (GPL 2 or later, fine in GPLv3 Backline), run ahead of time into the cache, with our own light stretcher as the stand-in (ADR-0012). **M6**, with the tempo track and time-stretch.
- **Stretch to any length.** Alt/Option-drag a clip's edge to stretch it instead of trimming it: any length, not just bars, with the grid still snapping in grid mode. The stretch ratio shows while you drag. An edit-mode plan like any other, so it's one undo step and a command (`clip.stretch`). Zones in **M2**, sound in **M6**.
- **Looping, out of the way.** The top half of a clip's right edge, corner included, is its loop handle, and the bottom half trims; fades have handles of their own just inside the top corners, so nothing shares a spot (Dec 21, 2026, AJ: the fade corner used to take the drag meant for looping). Drag it right to repeat the clip; each repeat is drawn with a notch, whole repeats pull, and dragging back plays it once. `clip.loop`. *Built in M5, ahead of the M6 clip work: the engine's own loop reader plays it, with no join to hear.*
- **Normalize clips** to a peak level (sample or true peak) or a loudness (integrated LUFS): `clip.normalize --peak -1` or `--lufs -16`. It sets the clip gain (never rewrites audio), so it's undoable and visible on the clip gain line. **M3**, with the smart meters' loudness code.
- **Freeze and bounce in place,** Logic-style: freeze renders a track (or stack) through its plugins to save CPU and keeps it editable as a frozen track; bounce in place writes a new clip and hides and mutes the original (never deletes it). Freeze **M3**, bounce in place **M6**.
- **Draw out clicks and drops (Pro Tools-style).** At sample zoom the Pencil tool redraws the waveform to fix a dropout or click. The original file is never touched: the fix is a small patch of samples stored with the song (capped in size, one undo step, removable), and the engine plays the patched stretch from the project cache. A one-click "smooth this click" beside it interpolates across the selection. Zoom and the Pencil already reach single samples (M2); drawing and the patch land in **M6**.
- **Pre- and post-fader metering** toggles on every strip and in the inspector. **M3**.
- **Mono / stereo switch** on every track and on the master (`mono <track>`, `master.mono`): one click, stored with the song now (M2), summing in the engine with the mixer (**M3**). The master's switch is the quick mono-compatibility check.
- **One knob, many pan modes.** Every rotary setting uses the same knob (BL-KNB-01..03). Pan modes are balance, stereo pan (position and width), dual pan (L and R) and binaural, each drawn its own way and picked with a right-click. The drawings are in now; width, dual and binaural sound come with the mixer (**M3**).
- **Track heights, Logic-style.** Each track has its own height: drag the bottom edge of its header, and it snaps to a set of standard heights (32 to 320 points) so tracks line up again; double-click resets it. Alt+wheel sizes the selected track (every track when none is selected). Alt+F shares the window's height between the tracks you haven't sized by hand; Alt+Shift+F keeps doing that as the window resizes; Alt+0 resets every height. Heights are kept between sessions. Done in M2. Zoom controls on screen for time and height, keys for height, and tracks dragged into another order: done in M6 piece 8a.
- **Clips keep to their kind.** Audio clips move freely between audio tracks, MIDI clips between instrument tracks; the model refuses a move across kinds (or onto a stack, bus or master) with a plain message, so a drag, a command and the fuzzer all meet the same rule. Done in M2.
- **A view engine for any window.** Panes have priorities and fold in a set order as the window narrows (right first, then left; the edit window always keeps room), track heights can follow the window, and narrow windows will switch to compact strips. Your own pane choices always win. The first part is in M2; compact strips and density come with the M3 mixer.
- **Busses and the master in the track view.** Aux and bus tracks show as rows by default, and the master is pinned under the tracks, so each has a lane for automation (lanes **M3**).

**Track on/off and clip mute (AJ's note, Dec 20, 2026; M4).** Both
fit the existing model rather than copying another DAW's:
- **Clip mute** is a clip property, set by `clip.mute [on|off]` and
  Ctrl/Cmd+M on the selected clips. A muted clip stays where it is and
  stays editable, is drawn hollow in the track's colour, and the engine
  skips it. It's one undo step and lives in the document like any other
  clip change. It also works on a folded stack's clips (§2p) and on
  takes.
- **Track on/off** is different from mute: a track that's off keeps its
  clips, routing and inserts in the song, but the engine builds nothing
  for it (no plugins loaded, no CPU, no meter). `track.active <track>
  on|off`, the power switch on the header and strip, and the soft-limit
  notice (§2q) offers it next to freeze. Turning a stack off turns off
  everything in its scope. Off tracks are dimmed everywhere, and a song
  opens with them off, so a heavy template costs nothing until you need
  it.

## 2n. Hardware and routing (Dec 20, 2026, AJ)

Outboard gear should be as easy to use as a plugin.

- **Routing, Logic-style (done in M2 as data and commands).** Every track's input, output and sends are one click in the inspector: inputs list mono channels and stereo pairs, outputs list Main and every bus, and sends list every bus plus "New bus". Commands: `track.input`, `track.output`, `send.set` (level, `--pre`), `send.remove`. A route that would feed a bus back into itself is refused. Summing stacks are busses; aux tracks are busses fed by sends. The audio follows the routing with the mixer (**M3**), when the input list also shows the interface's own channel names.
- **Hardware insert (M3).** An I/O insert that sends the track out to your gear and brings the return back into the same slot: pick the output and input pair, press Ping to measure and correct the round-trip latency, set send and return levels, and blend dry and wet. It works in any insert slot, can be bypassed, and freezes or bounces like a plugin (the render runs in real time and says so). Saved per project, with a gear name ("Hall plate", "Tape"), so the same gear can be reused across songs as a preset.
- **Sends to hardware (M3).** A bus output or a send can go straight to an interface output (for a hardware reverb or a headphone mix), with its return on an aux track.
- **Reamping (M8, with the hardware insert's Ping; moved from M6 on Dec 22, 2026).** Pick a recorded DI clip, choose the output to the amp and the input from the mic, and record: the DI plays out, the return records as a new take on a new or chosen track, lined up by the measured latency, with the DI clip linked to it. Several passes become takes for comping.
- **Tracking with effects printed (M3).** For interfaces with their own DSP console, each track's input can be marked **printed** (what you hear is what goes to disk) or **monitor-only** (effects you hear but don't record). The inspector shows which, by word and symbol, so it's always clear what's being recorded. Backline's own input effects (stock plugins on the input, before the recorder) work the same way, with low-latency monitoring.
- **Gear presets and the hardware page (M3).** One page lists your interface's ins and outs with names you give them ("Tube pre 1", "Plate in"), your outboard gear and its patch points, and remembers it across projects.
- **External instruments (M4).** A MIDI track that plays a hardware synth and records its audio return, with latency compensation, like an external-instrument plugin.
- **Several interfaces at once (Dec 30, 2026, AJ: "like my headrush and apollo at the same time?"; M8, may come sooner).**
  Today one input device is open at a time. Two interfaces each run on a clock of their own, a few
  samples a second apart, so takes from both drift away from each other.
  1. *First, tried and written down:* a Mac's Aggregate Device with drift correction, ASIO4ALL-like
     drivers and PipeWire, and going by cable (the second one's outputs into the first), which has
     no clock trouble at all. Backline says which of these a person's two devices allow.
  2. *Built in:* a second input device beside the first, its sound stretched by a hair to the
     first one's clock as it goes (measured all the time, by the frames each has given), its inputs
     in the same list under its own name. Everything is heard through the first one, which is the
     clock.
  3. *The second one as a send and return* (AJ, Dec 30, 2026: an Apollo Solo has no outputs to
     spare, and the HeadRush is wanted for "additional pedals and effects i have that are
     outboard"): its outputs too, stretched to the clock the same way, for a hardware insert or a
     reamp. Ping measures the way out and back across both, and the return lines up by itself.
  Exit test: a click recorded through both for an hour is within a sample or two at both ends;
  either one unplugged ends only its own takes; a guitar sent out through the second and back
  lands within a sample or two of the original. Any mix of interfaces, and none needs MIDI: only the sound
  each gives is measured. By hand: AJ's HeadRush Core and Apollo Solo, and a small pair such as a
  Scarlett and a Volt.
- **Gear that's steered from the song (Dec 30, 2026, AJ: "controlling the headrush from the DAW? (I know
  there is a web app, but its clunky)"; with the hardware insert, M8).** Built into the insert, not a
  plugin: a panel for a modeler or pedalboard, so that the song remembers which rig goes with which
  track, changes it as it plays, and moves a mapped knob as automation. It's a gear preset with
  a list of its program changes and controllers, made by hand or by Learn, so it does for any
  gear with MIDI; the HeadRush is the first. *To find out first, on AJ's HeadRush
  Core:* what it takes over MIDI, how many channels it sends and receives over USB, and
  whether its maker documents how the web app talks to it. Only then full editing.
- **Capture your own gear (Dec 30, 2026, AJ: "letting people capture their own IRs and gear in various
  easy ways so they can use them in the plugins that let them, with our own hosts for those things
  as well. On top of NAM"; after Ping and reamping, whose way out and back it uses; ADR first).**
  1. *Two loaders of ours,* as built-in effects: one for impulse responses (cabs, rooms, plates,
     springs; WAV and AIFF, any rate and length, with trim, blend and a delay taken off), one
     for NAM captures.
  2. *An impulse response in a minute:* choose what's captured (cab, room, pedal, reverb), Backline
     sets the level, plays a sweep, takes the room's noise and the round trip off, and you hear
     it at once on your track. **Easy ways without special gear:** a phone or any small speaker
     for the sweep, a clap or a balloon for a room, or "make it from two recordings", the dry and
     the wet one, for gear that isn't here any more.
  3. *A capture of an amp or pedal:* the test sound goes out to it and back, checked for level,
     noise and lateness before anything is worked out from it. Making a NAM file is training,
     which takes minutes to hours: looked at first is NAM's own trainer (its licence and size),
     run here on this computer, never online. It's a model of one's own gear and makes no music.
  4. *Yours, as ordinary files* (`.wav`, `.nam`) with a name, notes and a picture, in your own
     library, to open in any plugin that reads them. Sharing is up to the person, and says that
     it's their own gear.

  It's the same sweep and the same judge as "Capture a microphone" (`mixers.md`, row 9): one part.
  Exit test: a filter and a room that are known come back from their capture within 0.5 dB, 40 Hz to
  16 kHz, also with noise and a clock that drifts; a bad recording is refused, with why.
- **A pedalboard to look at and turn (Dec 30, 2026, AJ: 'would be nice to have visual "stripline" like
  interfaces here as well'; HeadRush, Positive Grid, Neural DSP, Kemper and Logic's own boards are
  the bar for sound and feel, never for looks or names).** Stripline's spec has it already: pedals,
  amp, cab and mic on a board, dragged into order, opened up and changed, NAM and IR files loaded
  like built-in ones. It's a plugin with a licence of its own, so none of it can be compiled in here.
  - *In Backline whatever is installed:* any track's inserts shown as a board, in the order the sound
    goes, dragged about, with our drive, the two loaders above and their knobs as gear in our own
    drawing; it's a view of the same inserts, so nothing new is stored but its looks.
  - *Pictures of what it does come first* (AJ: "Dont need 'real looking' exacrtly, so long as there
    are visual ways to showcase what it is actually representing"): the way the sound goes, how
    hard a drive pushes, where the microphone stands on the cab, how long a room rings. Looking
    like real gear is optional.
  - *One library:* what's captured in Backline is found by Stripline, and the other way round, as
    ordinary files in one folder.
  - *For AJ to decide before it's built:* whether Backline has amps and pedals of its own, or stays
    with the loaders and leaves those to Stripline. We'd do the second.
- **Audio over a network (Dec 27, 2026, AJ: "network audio device support?").** Studios, stages, churches and broadcasters carry sound over network cable: **Dante** (Audinate's own, the most common), and the open standards **AES67**, RAVENNA and AVB.
  1. *Through its driver (M8, a day's testing, nothing to build in):* Dante Virtual Soundcard and Dante interfaces show up as ordinary ASIO and Core Audio devices, so they should work today; nobody has tried. Try one: many channels with their names, its extra latency measured by Ping, a device that goes away while recording, two sample rates that disagree. Write down how to set it up. AVB on a Mac is Core Audio too.
  2. *Built in (after M9, ADR first):* AES67 streams as inputs and outputs in the lists, found by themselves, with no extra driver to buy. Looked at on Dec 27, 2026: RAVENNAKIT, a C++ kit for macOS, Windows and Linux under the AGPLv3, which is the licence the desktop app has already; and a Linux daemon under the GPLv3. Dante gear can speak AES67 where its maker allows it and it's switched on. The hard part is the shared clock (PTP) against a sound card's own.
  3. *Not planned:* speaking Dante itself. Its kit is Audinate's and needs their licence, which doesn't fit an open program.
  - Everything on a network is hostile until checked: off until it's turned on, only the network you pick, and packets fuzzed like files.

## 2o. Cycle, punch and takes (Dec 20, 2026, AJ)

"Logic style loop cycling but more pro tools flavor punching and takes."

- **Cycle (Logic-style, M6).** A cycle region in the ruler: drag to set it,
  click to toggle it, and drag it along to move it. Playback loops it with no
  gap. With recording on, each pass becomes a take. Cycle and the edit
  selection are separate, and a key copies one to the other.
- **Punch (Pro Tools-flavoured, M6).** Punch in/out points with pre-roll and
  post-roll in bars or seconds. **Punch on the fly**: while playing an armed
  track, a key starts and stops writing to disk with no gap, since input is
  always captured and only the kept part is written. Punch points snap to the
  grid and are drawn in the ruler with their own colour and shape.
- **Takes and playlists (Pro Tools-flavoured, M6).** Each track has
  playlists. Recording over a clip or cycling makes new takes on the track's
  takes list, not hidden layers. The takes view shows them stacked under the
  track. Comp by selecting a range on a take and pressing a key (or clicking
  it) to promote it to the main playlist. Comps stay editable, take names
  keep the pass number, and nothing is ever deleted by recording.
  Generic names only ("cycle", "punch", "takes", "playlists").

## 2p. Overlaps, folded stacks, control laws and automation (Dec 20, 2026, AJ)

**Overlapping clips and crossfades.** *Gap found Dec 20:* bl-model works
out a crossfade for every overlap, but neither the engine nor the edit
window uses it yet, so both clips play at full level where they overlap.
Fixed at the end of M3, with a null test.
- **The later clip wins.** Where clips overlap on a track, the one placed
  or moved last plays, like a tape splice. The part of the other clip
  under it is hidden, not cut: move the top clip away and it comes back.
  While dragging, the hidden part shows as a ghost outline.
- **A crossfade is its own object, not the whole overlap.** Butting or
  overlapping clips get a short default crossfade at the join (10 ms,
  a preference). Drag the crossfade's top handle to lengthen it as far as
  the clips' hidden media allows. It can sit before, across or after the
  join. Its ends move separately (unlinked) or together (linked).
- **What it looks like.** Two curves cross over the join, in the theme's
  line colour. Both clips' waveforms show faded through the zone, so you
  see what is blending. The zone is tinted, and its shape is named on
  hover. The shapes are equal power (the default, for unrelated material),
  equal gain (for the same material, such as edits within one take) and
  S-curve. The model already checks that equal power stays within 0.1 dB
  (M2 exit test).
- **Batch crossfades:** select across several joins, press a key, and
  each join gets the same length and shape.

**Folded stacks show what's inside (M4).** A folded stack's lane draws its
tracks' clips, as Logic does: thin rows, one per child track, in each
child's colour. You can still see where the song is busy, select the
stack's clips, and move them together (a move applies to every child clip
in the range).

**Control laws: one feel for every control (M3 faders, pan and sends;
M4 clip gain; M6 automation).** Every control maps mouse travel through a
law chosen for what it controls, the way a fader taper or an EQ's log
frequency axis does:
- **Levels** (faders, sends, clip gain, volume automation lanes) use the
  fader taper: most of the travel goes to −24…+6 dB. Clip gain handles
  and volume lanes draw their dB scale with the same marks, so 1 dB is
  the same distance everywhere.
- **Pan** gets more resolution near centre. **Frequency** is
  logarithmic. **Time** (attack, release, delay) is logarithmic.
  **Ratios** follow 1:1…∞ with detents at common values.
- **Small moves are the default, big moves are deliberate.** A slow drag
  is fine-grained and a fast drag covers ground. Shift forces fine moves.
  Unity, centre and 0 dB have a soft detent, so you have to mean it to
  move through them. A drag that would jump more than about 6 dB at once
  (a rail click, say) eases there over 50 ms instead of stepping.
- One shared `ControlLaw` in the GUI (shape, detents, fine ratio) and one
  in the engine for automation, so a lane, a knob and a fader agree.

**Automation (M6): the best of each DAW, easy to read.**
- **Lanes under the track** (Logic): show the parameter you touch last
  (Logic's "touched" lane), add lanes from any knob's menu, and fold them
  like stacks.
- **Draw** with the pencil (freehand, thinned to points) or with line
  and curve tools. **Bend a segment** by Alt-dragging it (Logic). Each
  segment has a **transition curve** (linear, fast, slow, S-curve, hold)
  that you pick from its menu, so blends between values read as shapes.
- **Write modes** (Pro Tools): read, touch, latch, write and trim. Trim
  writes offsets in the same law as the control. **Write to selection** sets
  a range to the current value with the chosen transition at each end.
  A **snapshot** writes every touched parameter at once.
- **Clip-gain-style automation on clips** (Ableton clip envelopes; after M6): any
  parameter can be drawn on a clip, moves with the clip, and multiplies
  or offsets the track's lane, shown as a line inside the clip.
- **Transform a selection of points** (Studio One-style): handles on the
  selection box scale, tilt and offset the shape.
- Every lane uses its parameter's control law for its vertical axis and
  shows the value under the pointer in the parameter's own units.

## 2q. Track and insert limits that fit the machine (Dec 20, 2026, AJ)

"We can cap insert and track counts as reasonable, maybe dynamically based
on processing power and RAM."

- **Hard caps (fixed, every machine):** 4000 tracks and stacks per song
  (in bl-model since M3; under the meter bank's 4096 slots), 32 levels of
  nesting, 8 sends per track, and **12 inserts per strip** (M3). Hard caps
  keep a hostile or runaway project openable; they are refused when set
  and clamped when read.
- **Less is more, by default (AJ, Dec 20):** "more than 12 plugins on any
  one thing is wack, and more than 120–200 tracks is absurd, but
  understandable for video." So:
  - Strips show 5 insert slots and grow to the 12-slot cap only as you
    fill them. Past 8 on one strip, the strip's insert list shows a quiet
    hint: try a stack, a bus or a bounce.
  - Big track counts stay allowed up to the hard cap (film and video
    work), but past 200 a one-time notice suggests stacks, folding and
    bouncing, and templates start small.
  - Neither one is ever a refusal below the hard cap.
- **Soft limits (scaled, warn, never refuse):** at startup Backline
  measures the machine once (cores, RAM, a short DSP benchmark on the
  audio thread's priority) and stores a budget: how many tracks, inserts
  and voices it can play at the current buffer size with headroom. The
  budget is a preference you can override.
  - Going past it shows a calm notice ("this song is near what this
    computer can play live: freeze, bounce or raise the buffer"), with
    those actions as buttons, not a refusal.
  - The live DSP load (already measured per block) adjusts the estimate
    while you work; a song that fits stops warning.
  - Plugins with heavy, known costs (a convolution reverb, a large sampler)
    count more than a gain plugin, using the per-plugin time the engine
    measures.
- **Processor and memory bars** (AJ, Dec 24, 2026: "like Logic"; the bars in
  M6 piece 8a, the window behind them in M7). Two small bars in the transport
  bar, always there unless you hide them, drawn in Backline's own style:
  - **Processor:** how much of the time the audio has to be ready in is used,
    since that's what makes dropouts, not the computer's overall figure. A
    thin mark holds the recent peak. A dropout turns the end red and stays,
    with a count, until you click it.
  - **Memory:** what Backline uses, against what the computer has. It takes the
    warning color when the *computer* runs short, not when Backline is merely
    large.
  - Hover for the numbers in words ("Audio 62%, peak 81%. Memory 3.1 of 16 GB").
    Never color alone: a mark and the words say the same. In a narrow window
    they go into "More" like the rest of the bar, and a dropout still shows.
  - **Click for what's using it:** a window with one bar per processor core, disk
    reading, and tracks and plugins with the heaviest first, each with what helps:
    freeze, turn off, open. The notice above and this window offer the same
    actions. Memory per plugin can't be measured while plugins run inside
    Backline, and the window says so instead of guessing.
  - *Today:* the audio load is measured and only feeds the notice. Memory isn't
    measured. Per-track times have a place in `bl-metrics` (`rt_track_time`) that
    the engine never fills, so the Diagnostics panel's "CPU per track and per
    plugin" and the budget's per-plugin times need that first.
- **The GUI never scales with song size:** the mixer lays out only the
  strips in view (300 strips: 0.4 ms a frame, M3) and the edit window
  only the visible rows.

### Plugin load and delay, over the whole song (Dec 27, 2026, AJ; M7, with what's using the processor)

"Think about plugin load across all tracks in regards to performance and auto latency
compensation." Two questions a big song always comes to: what is it that's too much, and
what is it that's late.

**What there is today:** the engine lines tracks up by the delay plugins report, blend and
gain match keep time with it, and low latency mode takes delaying plugins off
the way to what you play. Nothing measures a plugin's time, and nothing shows where the
delay comes from.

- **Load, where it is.** Every plugin's time per block, measured on the audio thread with
  two clock reads and a counter (no more), shown as its share of the block: average and
  worst. On its slot, for its strip, and for the song.
- **What matters is the longest way through, not the sum.** Tracks play at the same time on
  several cores, but the plugins of one strip, the bus after it and the master wait for each
  other. The window shows that chain, since only shortening it stops a dropout when
  the other cores are idle, and says what helps: freeze this track, move that
  plugin, a bigger buffer.
- **Nobody to hear it, nothing to do.** A plugin on a track with no sound sleeps once its tail
  is over and wakes in the block sound comes back; muted and switched-off strips cost
  nothing. Installed plugins only if they say how long their tail is, and there's a switch
  per plugin for one that gets it wrong.
- **Played ahead.** Tracks nobody is playing or recording don't need the small buffer:
  they're worked out some blocks ahead on the free cores, and only what's live has the short
  way (the spec's render-ahead). Turning a knob is heard at once all the same: what was
  made ahead is thrown away and made again from there.
- **Delay, where it is.** The song's total in samples and milliseconds, and which plugin
  makes it: the one on the longest way is marked, with what the song would have without it. A
  limiter with 20 ms on one track holds every other track back 20 ms, and that's said in words.
- **In time everywhere:** sends, busses, stacks, sidechains, parallel ways that split and
  meet again, automation, modulators, the meters, the click, the picture of the playhead and
  recordings. One test song has all of them, with delays that differ, and nulls against
  the song with the delays taken out.
- **What you play comes first.** On an armed track the way to your ears isn't held back for the
  others. Low latency mode also passes by delaying plugins on the *other* tracks and the
  master, if you say so (open since M6 piece 5), and shows which.
  Beside the armed track stands how late you hear yourself, in milliseconds, all of it: the
  interface in and out, the buffer, and any plugin on the way, with what would make it less.
  That can only be made shorter, never made good, so past 10 ms it says what to do, and an
  interface with monitoring of its own can be used instead (the track's monitor off).
- **A plugin that changes its delay while it plays** is followed with one short fade and no
  gap; one that keeps changing is held at its largest, and it says so. **One that reports it
  wrong** can be measured (a click through a second copy, away from the audio thread) and put
  right by hand; the correction stays with the plugin.
- **Exit test:** the test song above is in time to the sample at 32 to 2,048 frames a block; the
  heaviest plugin put in on purpose is the first one listed; 100 tracks of 5 plugins with 90 of
  them silent cost at most a fifth of what they do all playing. **Budget:** the measuring takes
  under 0.5% of the block. **Hostile:** a plugin that reports a negative, huge or ever-changing delay, one
  that takes longer than the block, one that never ends its tail.

### A small machine loses nothing, a big one is put to work (Dec 27, 2026, AJ)

"Don't punish low powered systems when possible but reward extra power and RAM and
processing and GPU when possible."

**The rule:** a small machine has every feature, every song opens on it, and what it
exports is the same to the last bit. It may draw less finely or take longer, never
sound worse in a file or refuse. A big machine gets something for it without asking.
Each feature's piece says what it does at both ends, and is measured at both.

| | Small (two cores, 4 GB, shared graphics) | Big (many cores, 32 GB and up, a graphics card) |
|---|---|---|
| **Processing** | Tracks that aren't being played or changed freeze by themselves if you allow it; bigger buffers for them than for the one you're recording | Tracks spread over every fast core; smaller buffers held; exports and analysis on all the cores the music leaves free |
| **Memory** | Sounds streamed from disk, outlines kept small, old ones let go first | Whole songs, instruments and neighbouring Alternates kept ready, so opening and switching take no time |
| **Graphics** | Fewer pictures a second while nothing needs more; one column of waveform for two pixels; no glow; the same layout and the same information | As many a second as the screen shows; waveforms and lanes held on the card; the detailed views on more things at once |
| **Quality while playing** | Lighter oversampling and shorter reverb tails live, marked by a word; full quality in every export and freeze | Full quality live |
| **Waiting** | Work in the background goes slower, one thing at a time, and stops while you record | Mixes and stems of several songs at once |

- It's worked out from measuring (the budget above, and how long frames take), not
  from a list of processors, and measured again when it changes: on battery, hot, or
  on another screen. One setting overrules it: Quiet, Automatic, Everything.
- Audio always comes before pictures, and pictures before background work.
- The graphics card draws. Sound stays on the processor unless one day a measured case
  (very long reverbs) is worth the delay it adds: own ADR.
- No download or feature is held back for having the "wrong" computer.
- **First piece of it (M7, with what's using the processor):** three levels of drawing
  and the setting. Known already: 1,000 stereo waveforms in tall rows take 4.2 ms a
  frame on AJ's PC, over the 4 ms meant for them; in short rows, where the two sides
  are drawn as one, 3. Held on the card they'd take next to nothing.
- **Proven in M9** on the 2018 Mac mini and the modest PC, and on a big machine: what it
  does with twice the cores and four times the memory is written down as numbers.

## 2r. Windows, macros and extensions (Dec 20, 2026, AJ)

"Multiple windows for the edit and mixer view as an option for power
users", and "a way to let people easily script their own additions and
macros... let people tailor it to their own liking."

- **Multiple windows (planned for M5, not built yet; no milestone set).**
  Asked for again by AJ on Dec 23, 2026: the mixer and the panels of
  Backline's own plugins should pop out of the main window, onto a second
  screen too. Today they're drawn inside one canvas (ADR-0005) and stop at
  its edge; only installed plugins, the plugin list and Audio Settings have
  windows of their own. Off by default. The edit window and the mixer
  can each open in a window of their own (several of each, for two
  screens), all on the same song and selection. Window layouts are saved
  per user and recalled per screen setup; closing a window never loses
  state. The view engine (§2m) lays out each window on its own.
- **Macros (M5).** Record a run of commands and keys, or write one by
  hand, and bind it to a key, a menu or a button. Macros are plain text
  files of commands (ADR-0004), so they are readable, diffable and
  shareable, and one undo step undoes a whole macro.
- **Process builder (early M7, with macros; moved from M6 on Dec 22, 2026).** A step-by-step builder for repeated jobs
  ("for each selected clip: normalize to -16 LUFS, fade 10 ms, colour
  by take"): pick steps from the command list, fill in their settings,
  preview, run. It saves as a macro.
- **Custom commands, tools and editor extensions (M8d).** Extensions
  add commands, tools, panels and inspector sections in a sandboxed
  scripting runtime (chosen by ADR first; WebAssembly is the lead). They
  act only through the command layer, never on the document or the audio
  thread, and ask for permissions (files, network) the way a phone app
  does, with network off by default. Hardened like everything else: fuzzed
  inputs, time and memory limits, a crash-safe host, and one switch to
  start without extensions. No generative AI in anything musical still
  holds for extensions shipped with Backline.

### Make it your own (Dec 27, 2026, AJ)

"Easy to fork, mod, extend, script", and "anything you can think of to make
those things easier and better". What it stands on is there already: every
action is a command (ADR-0004), `backline` runs them with no window, a
session's commands are kept as text that can be replayed, and explainers are
Markdown files. What's missing is the way in. Five steps, each useful without
the next, none of them needed to make music:

1. **Change a file (M7).** Themes, keys, templates, strips, chord and drum
   patterns, grooves, explainers and translations are plain files in one Mods
   folder. Yours goes over ours, ours stays as it was. Saving the file shows
   it at once; a mistake is said with its line, and the last good one stays
   on. **Show Me the File** on a strip, a theme or a pattern opens a copy
   that's yours to change.
2. **Keep what I just did (M7, with macros).** Pick the last steps from a
   list, name them, done: a script. **Copy as Command** on any control says
   what it does as text, which is how people learn to write one. A script can
   ask for a value, go over what's selected, and stop with a sentence. Before
   it runs for real, **Try It** runs it in a sketch and Compare shows what it
   would change (M6 pieces 11 and 12). One undo takes all of it back.
3. **Write a script (M7).** For what a list of commands can't say: ifs,
   loops, sums. One small language in a sandbox, the same on the desktop and
   in the web page, picked by an ADR from what exists. A console with
   completion, usage and explainers straight from the list of commands. It
   can also wait for something: a recording ends, a song opens, a card moves
   on the board (§2aa).
4. **Reach it from outside (M8).** Other programs, a Stream Deck, a phone or
   a Python script send the same commands and hear what changed. Off until
   it's turned on, this computer only, each program let in by name and shut
   out again with one click.
5. **An extension (M8d).** As above: WebAssembly through the command layer.
   It can add commands, tools, panels, inspector sections, checks for the
   board and for delivery, and ways to read and write other files. `backline
   new-extension` makes one that already runs, with a test. Its interface has
   a version, and an old extension is told apart from a broken one. One that
   takes too long is stopped and named; the song plays on. An effect or an
   instrument of your own is a plugin, not an extension, because the audio
   thread takes no guests: there's a starter for that too.

**Script the window, like Unity and Godot (Dec 27, 2026, AJ; M7 for the first
two, M8d for the rest).** "People should be able to script the editor and
inspector kinda like unity and godot." What makes that easy there is that a
script says *what* there is and the editor draws it. So here:
- **A script's settings are its panel.** Name them with a kind and a range
  ("amount, 0 to 100 %"), and they're drawn as real knobs, menus and fields,
  with keys, touch, undo, automation words and explainers, and no line about
  drawing. The same for a macro.
- **Save, and it's there.** A script changed on disk is in the window at the
  next frame with its values kept; a mistake is shown with its line, and the last
  good one stays.
- **A section in the inspector** for what it's about: a track, a clip, a plugin,
  a marker. It's asked only when that's selected, and can sit above or below
  ours, or fold away.
- **A panel, a tool or a menu item of its own:** rows, lists, buttons, a curve, and
  a plain drawing surface, from our own parts and tokens, so that it looks and
  works like the rest on every screen size, and in the web page. A tool gets
  the pointer in song time and tracks, not pixels, and can draw over the clips.
- **Notes kept with the song** by a script (its own fields on a track or a clip)
  are saved, undone and compared like anything else, and stay when it's gone.
- **It can read all of the song and change it by commands only.** A frame's
  worth of time each; one that takes longer is paused and named. Nothing of it
  is on the audio thread.
- **Ours are made the same way** where that's as fast: two of Backline's own
  inspector sections are written as scripts, which shows that it's enough and
  gives people something to copy. **Show Me the Script** opens them.

**Passing them on (M8d).** A mod is a folder or one file, from a friend or a
Git address: no shop, no account. Before it goes in you see what it wants to
do in plain words; an update that wants more asks again and shows what's
different. A song made with one still opens without it: what it made is
ordinary clips and settings, and what's missing is named, as for plugins
(§2x). One page lists everything that isn't stock, with a switch each, one
switch for all of it, and Take My Setup to Another Computer.

**A fork (M8d, the first three sooner if they're small).**
- One command from a fresh copy to a running app and page on each system. It
  says what's missing and how to get it.
- The name, icon, settings folder and update address are in one file, so a
  fork sits beside Backline without either touching the other's songs.
- CI passes on a fork with none of our keys, and puts its web page online if
  its owner turns that on.
- "Where do I change…": a short map from what you see to where it lives. Add
  a command, a panel and an effect in ten minutes each, as walk-throughs that
  CI follows, so they can't go out of date. The command reference is made
  from the registry for the same reason.
- What the licences ask of a fork and of a mod, in plain words.

**For AJ to decide, at the ADR:** whether a fork may call itself Backline, and
what licence an extension may have. The second needs someone who knows the
GPL, before the interface is promised to anyone.

**Done when** someone who has never seen the code changes the theme, turns
what they just did into a script and gives it to a friend, without reading
documentation; and a developer goes from an empty computer to their own
command in the menu in half an hour. Scripts and extensions are hostile input:
fuzzed, held to time and memory, and can't reach a file or the network that
wasn't given to them.

## 2s. Settings (Dec 20, 2026, AJ)

"App needs a settings menu for like interface selection and other
settings." One Settings window (Ctrl/Cmd+,), drawn by Backline with its
own controls and searchable, in place of JUCE's stock device dialog that
the desktop app's "Audio Settings..." menu opens today.
- **Audio (M3 closing pass, with hardware routing):** interface, input
  and output channels with the names you give them (§2n), sample rate,
  buffer size with the round-trip latency shown, and a test tone (the
  tone generator) per output.
- **MIDI (M4):** devices in and out, with names, and the external
  instruments page.
- **Everything else (M5, with the start browser):** default crossfade
  length, meter options (scale, readout, peak hold), panes and layouts,
  plugin folders and the scan, the machine budget (§2q), library and
  preset folders, the GUI scale, and privacy (crash reports, off by
  default).
Settings are plain files in the user's folder, each change is undoable
in the window, and a damaged settings file opens with defaults and says
so.

## 2t. Score view (Dec 21, 2026, AJ)

Notes as notation, beside the piano roll, for players who read and for
the music school (§2b): lessons, parts for a student band, a lead sheet.
- **Live score in the app:** a MIDI clip or a whole instrument track
  drawn as a staff in the canvas (egui), with the SMuFL standard's
  glyphs from the **Bravura** font (OFL) and its metadata (`smufl`
  crate) for placement. Grand staff for keys, single staves for the
  rest, drum staff for drum parts, chord symbols from the chord track
  (M7), lyrics from the Lyrics pad. Editing in the score is the same
  `note.*` commands as the piano roll: one set of rules, two views.
- **Display, not storage:** the song keeps notes as notes (ticks, pitch,
  velocity). The score is worked out from them: a quantize-for-display
  grid, ties across bars, voices, beaming, spelling from the song key
  and the chord track. Nothing written in the score changes how it plays
  unless it is a note edit.
- **Print and exchange:** parts and full scores to PDF and SVG, and
  MusicXML out (and in, later), through **Verovio** (LGPLv3, fine in
  GPLv3 Backline) from MusicXML or MEI that Backline writes.
- **ADR first:** egui drawing vs Verovio for the live view too, how
  display quantize is chosen and stored per track, and what is out of
  scope (engraving controls past the basics). **M7**, with the chord
  track it reads.

## 2u. The backing band (Dec 21, 2026, AJ)

A full band that plays along with a song, grown from the drummer and
bass players in M7: **drums, bass, keys/pads and rhythm guitar**, each a
player on its own instrument track that writes real MIDI you can edit.
Working name **House Band** (an original name; AJ to confirm).
- **Hand-authored style patterns only.** Each style (rock, pop, funk,
  soul, hip-hop, reggae, country, jazz swing, bossa, ballad and more) is
  a library of patterns written by hand per player and per section kind
  (intro, verse, chorus, bridge, fill, ending), stored as data in the
  repo. No generative AI and no machine-learned models, ever (CLAUDE.md).
- **Seeded variation:** a few controls per player (complexity, energy,
  fills, swing, push/lay back, which pieces of the kit or which voicings)
  pick and vary patterns with deterministic, seeded transforms (the same
  seed always gives byte-identical MIDI, as M7 tests). Players follow the
  chord track (bass roots and approach notes, keys and guitar voicings
  from the chords), the arrangement markers (sections and fills at their
  ends) and the tempo and meter tracks.
- **Plays through any instrument:** the stock Drums, Keys and Synth by
  default, any installed instrument instead; the band's parts are clips,
  so they comp, quantize and edit like anything else, and "regenerate"
  only replaces clips the band wrote and nobody has touched.
- **Pads and electronic drums, set up by hitting them (AJ, Dec 30, 2026: "mpc like gui for setting up
  drum pad controllers or midi drums easily"; with The Riser and M8's Learn wizard).** Sixteen pads
  on screen as on an MPC, in banks. Pick a pad (or "Snare"), hit yours, done: the next one is
  waiting. It learns the note, how hard you hit (a curve from a few soft and hard hits), hi-hat
  pedal, rims, chokes and double triggers, and keeps it for that device, for every kit and song.
  The same map serves our kits, the step sequencer and installed drum plugins (EZdrummer,
  Addictive Drums), whose own note layouts are chosen by name. By finger too.
  *Exit test:* a made-up kit with a layout nobody planned for is playable after one hit a piece.
- **The drummer comes first and goes deepest (AJ, Dec 22, 2026).** AJ loves
  Logic's Drummer and the big drum instruments (EZdrummer, Superior
  Drummer) and wants our own version. To design in M7, nothing here is
  decided yet:
  - *Plays along with other tracks.* Pick one or more tracks to follow. Their
    hits (transients in audio, notes in MIDI) give timing, accents and
    density: the kick can lock to the bass or a guitar riff, fills can land
    in the gaps, and push and lay-back come from how the part was played.
  - *A groove track.* One track sets the feel, and the players, and any other
    track you choose, take their timing from it by an amount you set. It
    never edits the original notes or audio.
  - *Follows the chords too:* the bass, keys and guitar players use the chord
    track, or chords found in a track once we can find them.
  - *A kit worth playing:* choosing and tuning each drum, and a mix of close,
    overhead and room mics. The stock kit is synthesized today, so this needs
    recorded drums we have the rights to, or good support for kits people
    already own. Ties in with The Riser.
    **All of it is ours (AJ, Dec 30, 2026: "I want our own drum shit built in"):** the drummer, the
    pads, the kits and their sounds come with Backline and stand on their own; installed drum
    plugins are an extra for who has them, never what a feature needs. So M7 isn't done until
    several good kits are built in: recorded or made for us, or under a licence that lets
    people do what they like with what they make.
    **Sounds come later (AJ, Dec 22, 2026):** the drummer is built and tested
    on the stock Drums as a temporary kit, and doesn't wait for recordings.
  - *Smart by mixing and matching, not AI (AJ, Dec 22, 2026).* Patterns are
    written by hand in parts (kick, snare, hats or ride, percussion, fills),
    each tagged with style, energy, density, feel and what it goes with. The
    drummer scores the parts against the song (the followed track's hits and
    accents, the section, the settings), picks ones that fit it and each
    other, and joins them by rules: no more hits than two hands and two feet
    can play, fills that lead into the next section, a verse that comes back
    sounding like itself. The seed chooses among the good fits, so "another
    idea" is a new seed. It can say why it picked a part ("kick follows the
    bass").
  - *Listening is analysis only:* transient, tempo and chord detection by
    plain signal processing. What gets played still comes from hand-written
    patterns and seeded rules, and the same tracks, settings and seed give
    the same MIDI. It's worked out ahead when a followed track changes, not
    while playing, and never replaces a part somebody has edited.
  - *Shares its groundwork* with tempo detection (after M6) and the audio
    timing view: one transient analysis per recording, kept with the file.
- **M7**, replacing the drummer and bass players row item; the score view
  (§2t) shows each part for players to read.

## 2v. Blend, sends and quick cuts (Dec 24, 2026, AJ)

"Parallel blend knobs for all plugin slots", "level knob for how much signal
to give to a send", "snip clips partway through at any arbitrary position",
"automation and take lane vertical resizing", "split and copy automation".
All of it is in M6 (decided by AJ, Dec 24, 2026): pieces 8, 8a and 8b.

- **A blend knob on every insert** (M6 piece 8b): 0% is the sound going in,
  100% (the default) is the plugin alone. It works the same on stock,
  Airwindows and installed plugins, beside any mix control of their own.
  - The dry side is delayed by what the plugin reports, so the two line up. A
    plugin that reports it wrongly will sound hollow when blended.
  - An EQ or filter shifts phase, so blending one changes its curve as well as
    its amount; the knob's explainer says so.
  - Order in the slot: plugin, blend, then gain-match (§2l), so a match and
    delta listen judge what the slot really does.
  - At 100% nothing runs and the sound is the same to the bit. Instruments have
    no input, so they have no knob. It can be automated and modulated.
  - `insert.mix <track> <slot> <percent>`.
- **Send levels where you mix** (M6 piece 8b). The inspector has a level knob
  per send (`send.set`) and lanes can ride it (M6 piece 7); the mixer's strips
  show every send with the same knob, pre/post, on/off and "add a send". Pan on a send is in §2y.
- **Cut a clip anywhere** (M6 piece 8b): a scissors tool that cuts where you click, a cut
  at both ends of a time selection, and a cut through every selected track at
  once. Snapping follows the edit mode; a modifier turns it off, down to the
  sample. No click at the cut: the two halves play as the whole did.
- **Lanes have their own heights** (M6 piece 8a). Take lanes and automation
  lanes were one fixed height each until then. Each has the track header's own
  behaviour (§2m): drag its bottom edge, standard heights to snap to,
  double-click to reset, kept between sessions.
- **The inspector scrolls** (M6 piece 8a). A track with many inserts runs off the
  bottom of a short window, and its lower controls couldn't be reached. Done.
- **Split and copy automation** (M6 piece 8). A split adds a point where the
  line already is, so nothing changes until you move it. A range of a lane can
  be cut, copied, pasted, duplicated and moved: along the song, to the same
  setting on another track, or to another setting (by its place on the control
  law, §2p). **Automation follows clips** is a switch: on, moving, copying or
  cutting a clip takes the lanes under it along.
- **Any track or stack, anywhere, any time** is already M6 piece 8a: dragged in
  the track view and the mixer, in and out of stacks, while playing.

### A finger on the desktop window (Dec 26, 2026, AJ)

"UX should consider touch input highly as well", with mouse and keyboard as the
main way in. New controls follow BL-TCH-01 to 03 in
`docs/design/backline-rules.md` since M6 piece 8b. What was there before is a
piece of its own, best before M7's mixer desk adds more controls:

- A long press opens the menu a right-click does, everywhere at once (in the
  shell, not per control). Two fingers scroll, a pinch zooms.
- Go through every control for targets under 24 points, and for anything only a
  hover, a held key or a double-click reaches.
- **Exit test:** record, comp, cut, mix and export a song with touch events only.

## 2w. Quick controls and plugin views (Dec 24, 2026, AJ)

"Customize what knobs exist for the quick controls for the plugin strip, with
easy ways to open the full plugin interface", for third-party plugins too, and
"some sort of parametric EQ skin for plugins like Pro-Q". This is what the
micro strips of §1 and M3 become (they were never built). First piece of M7.

- **Knobs over several plugins come first,** in the alpha (piece 8j, "Your own strips"): the
  same file and rules as here, made by hand. This section is what grows from it.
- **Quick controls.** Every insert shows up to eight knobs or switches in the
  inspector, the mixer's strip and tall track headers. Right-click a control to
  change what it moves, "learn" it by moving something in the plugin's own
  window, drag to reorder, rename it. One click, or a double-click on the slot's
  name, opens the full window.
  - Kept per plugin (every use of it), with a song's own changes on top.
    Plain files in the library folder, so they can be shared.
  - Stock plugins come with a good set. An installed plugin starts with the
    first settings it lists until you choose.
  - Each control is a lane target and takes a modulator, by the paths M6 piece 7
    built. Values are read in the plugin's own words ("3.2 kHz").
- **The quick controls editor** (AJ, Dec 24, 2026: "some sort of editor interface
  for the quick controls on 3rd party plugins"). Right-clicking is enough to swap
  one knob; an installed plugin with hundreds of settings needs a place to work.
  "Edit controls" on any slot opens it beside the plugin's own window, which
  stays live, so every change is heard and seen at once.
  - **Left, everything the plugin has:** a searchable list with each setting's
    name, value now and units. What you touch in the plugin's window jumps to
    the top and lights up, so you never need to know its name. Filters: on the
    strip, touched lately, automated.
  - **Middle, the strip as it will look,** at its real size: drag settings onto
    the eight places, drag to reorder, drag off to remove. "Learn" on a place
    waits for the next thing you move.
  - **Right, the chosen control:** its label, its look (knob, slider, switch or
    list), the range it covers (so a full turn can be 2 to 8 kHz), direction,
    its control law (§2p) with Backline's guess filled in, and where a
    double-click puts it.
  - **One control can move several settings,** each with its own range and
    direction: "Air" lifts the top shelf while it eases a de-esser. All of a
    turn is one undo step.
  - **The view, on a second tab:** none, EQ, dynamics or clipper. For an EQ you
    point out one band's settings and it finds the other bands by their names
    and order, for you to check; the curve draws as you go.
  - **Saving:** for this plugin everywhere, or only in this song, and it says
    which. Several named sets per plugin ("Vocal", "Bus"), back to the start in
    one click, and export and import as one file.
  - The same editor serves stock plugins. It's drawn on the canvas, works by
    keyboard, and edits a copy: closing with Escape leaves the strip as it was.
  - **Exit test:** a new user puts four settings of an installed plugin on the
    strip without reading its list, in under a minute; the sets open again after
    a restart, in another song, and with the plugin's AU instead of its VST3 where
    the settings match.
  - **Budget:** a plugin with 5,000 settings opens in under 100 ms, and its list
    searches and scrolls in under 4 ms a frame.
  - **Hostile:** settings with empty, repeated or very long names; a plugin that
    moves its own settings all the time while learning (they're left out after
    a moment); one that crashes, updates or is removed with the editor open.
- **The mixer as a desk** (AJ, Dec 24, 2026: "almost like an analogue channel
  strip with all the physical controls at your fingertips"). The mixer shows the
  same quick controls as real knobs and switches, so a mix can be made without
  opening a plugin.
  - **Top to bottom, as the sound goes:** input with trim and polarity, each
    insert as a module, sends with their knobs, pan, then the fader and meter.
    A module has its name, on/off, its quick controls, the blend knob (§2v), a
    light for gain reduction or clipping, and its view if there's room.
  - **Three sizes for a module:** name only (as today), small (its first two
    controls), and full (all eight, with the view). Set for the whole mixer, or
    for one strip or one module; kept between sessions.
  - **Two strip widths:** narrow (two knobs across) and wide (four). The selected
    strip can open wide by itself while the others stay narrow.
  - **Rows line up across the desk.** The same kind of plugin sits at the same
    height on every strip where the order of inserts allows it, so you can run
    along the EQs. **One kind across the desk** goes further: show only the EQs,
    or only the compressors or sends, large, on every strip at once.
  - **The fader never moves.** Modules scroll up and down above it; faders,
    meters, names and the master stay put. All strips scroll together, so rows
    stay lined up. The wheel turns a knob only when you moved onto it (M6
    piece 8a).
  - **Several strips at once:** with strips selected, turning a control turns the
    same one on every selected strip that has it, keeping their differences.
    One undo step.
  - **A double-click on a module's name** opens the plugin's own window; "Edit
    controls" is in its menu, so the desk is laid out from the desk.
  - **It must look like Backline.** Console feel comes from order, spacing and
    controls that are always there, not from wood, screws or anyone's faceplate
    (§2a). Knobs are the one knob (BL-KNB-01).
  - **Same controls everywhere:** the inspector, the mixer and tall track headers
    show one layout. A hardware controller (M8) follows it too, so its knobs
    match the strip on screen.
  - **Exit test:** a rough mix of 16 tracks (EQ, compression, sends, pan, levels)
    without opening a plugin window or the inspector. Every control reads the
    same in the mixer, the inspector and the plugin's own window, also while
    automation moves it.
  - **Budget:** 24 strips on screen with eight controls on each of three modules
    (576 controls) under 4 ms a frame on the Intel Mac mini, playing, with
    automation; only strips and modules in view are laid out, and a value is read
    again only when it changed.
  - **Hostile:** 12 inserts on every strip; a window too short for a single
    module; a plugin that fails to load (its module stays, marked, with its
    controls greyed); 300 strips scrolled fast.
- **Views: a picture for what a plugin does,** drawn by Backline above the
  quick controls, our own design. A view never replaces the plugin's window and
  is always optional.
  - **EQ:** the curve with a handle per band, and the spectrum behind it, before
    and after. Drag a handle for frequency and gain, wheel for width. For an
    installed EQ a small **map** says which settings are a band's frequency,
    gain, width, type and on/off; maps are plain files, a few written by us,
    and anyone can make one in the editor.
  - *The curve must be true.* For a stock EQ it's worked out from its own
    filters. For an installed one it's measured, by sending a test sound
    through a second copy of the plugin away from the audio thread, and is
    marked as approximate where the plugin reacts to level (a dynamic EQ).
  - **Dynamics** (compressors, limiters, gates): the waveform scrolling by, going
    in and coming out, with the gain reduction as a line over it. Measured from
    the sound itself, so it works for any plugin.
  - **Clippers and saturation:** input against output as a curve, with the peaks
    that were shaved marked on the waveform.
  - **Reverb and delay:** the decay or the repeats along time (stock ones).
- **Drawing needs no new library.** The canvas draws curves already, and
  Catmull-Rom is in use for clip gain lines and figures. The spectrum is shared
  with the utility shelf's (§2k).
- **Costs nothing when unseen:** a view that isn't on screen measures nothing.
  Budget: 16 views on screen under 4 ms a frame; the audio thread only copies
  samples to a queue.
- **Hostile:** a map or preset file from someone else is untrusted; a plugin
  whose settings change count, names or order between versions keeps the
  controls that still match and marks the rest.
- **ADR first:** how a setting is recognised across plugin versions and formats,
  and how a second copy is measured without upsetting a licence check.

## 2x. The plugin manager (Dec 24, 2026, AJ)

"Better plugin management (hide/show, kinda like Logic's plugin manager, but
better UX)." §2l has the idea; this is the whole of it, in place of JUCE's plugin
list window. Second piece of M7.

- **One searchable list** of everything found: name, maker, kind, formats,
  version, when last used and in how many songs, and how it did in the scan.
- **Hide and show,** one or many at once, by maker or format too. Hidden means
  out of menus and search; songs that use it still open and play. Nothing is
  ever uninstalled or moved.
- **One entry per plugin.** VST3, AU and CLAP copies are one row, with the
  format to prefer chosen once and changeable per plugin.
- **Your own order:** favourites, tags and folders, several per plugin; insert
  menus follow them, with "recent" and "often used" on top. Type to find in
  every menu.
- **Trouble is explained.** A plugin that crashed or hung in the scan says so in
  plain words, with "try again" and "leave it out". One that fails never blocks
  the others or the start.
- **Scanning:** only what's new or changed, in the background, out of process as
  now; extra folders; a full rescan on request.
- **Defaults:** a preset and a set of quick controls (§2w) to start each plugin
  with.
- **Exit test:** 2,000 plugins search in under 50 ms; hiding one that a song
  uses changes nothing in that song's sound.

## 2y. What every professional DAW has (Dec 24, 2026)

AJ asked for the basics he might have missed. Checked against the plan and the
code on Dec 24, 2026; AJ took all four groups. They're milestone **M7b**, one
piece per group, except where the table says otherwise. Any of them can be
pulled forward on its own.

| Group | Feature | Today |
|---|---|---|
| | Reverse a clip | Nothing |
| | Strip silence: threshold, shortest gap, room before and after | Nothing |
| | Ripple edit: delete or insert time and close the gap, on some tracks or all | Shuffle mode, one track at a time |
| | Find hits, slice at them, quantize audio; warp markers and tempo detection | A piece of its own since Dec 30, 2026: "Hits and pitch", below |
| | Half-speed and varispeed recording | Nothing |
| **Mixing** | VCA tracks that move their members, and edit and mix groups | A VCA track can be added and does nothing |
| | Solo safe | §2a names it |
| | Pan on a send, or following the track's | Nothing |
| | Hide tracks, find a track by name, saved views | Hidden tracks come with M6 piece 9 |
| | References on the master: other people's songs beside yours, level-matched, one key to compare, with meters for both ("References", below) | Nothing; Compare's deck (M6 piece 13) is what it plays on |
| | A/B settings per plugin, copy a slot to another track, plugin presets (theirs and yours) | Strip presets only |
| | Input trim and polarity on the strip | In the utility plugin |
| **MIDI and tempo** | Controller lanes: mod wheel, sustain, pitch bend, pressure; recorded, drawn and played | Not stored with the song |
| | MPE: recorded, played and edited per note | Nothing |
| | MIDI file in and out | Planned in the project folder (§1) and M8 |
| | Groove templates, taken from a clip or a player | §2u has the groove track |
| | Tap tempo | Nothing |
| **Everyday basics** | Change any key, with clashes shown; export and share a set | Three fixed sets |
| | Find missing files: search a folder, match by content, fix them all at once | Done in the alpha's piece 3 |
| | Clean up: every file, Version and Alternate by size and use, and safe deleting (§"Clean up") | Unused sounds, with a bin (alpha, piece 3) |
| | Manage samples and loops, and keep any song's clips as yours (§2g) | Finding, hearing, starring and dropping in |
| | Notes on a track and on the song | Lyrics & Notes for the song |
| | Tuner, on any input | Nothing |
| | Export MP3 and FLAC, dither when going to 16 or 24 bits | Export has its wizard in M8 |

- **Controller lanes come first in M7b**: a sustain pedal that isn't recorded is
  the one gap here that loses something the player did.
- **Encoders:** check MP3 and FLAC licences for `deny.toml` before choosing.
- **Surround and Atmos** were left out here; since Dec 27, 2026 they have §2ab.
- **Left out on purpose:** notation beyond §2t, and
  anything that needs generative AI.

### References: your mix beside the records you love (Dec 27, 2026, AJ; M7b)

AJ: "Built in ADPTR Metric AB like features on the master." The idea of such a tool,
in our own design, layout and words, and part of Backline: nothing to buy or to put on the
master, and it can't be left in an export by mistake.

- **First day:** drop a song on the master, press one key, and hear it in place of
  yours, as loud as yours. Press again and you're back, on the same beat.
- **A shelf of references** with every song: up to 16, dragged in from a folder, the
  browser, or another song's Version or bounce ("sound like the last one"). Named,
  put in order, and kept as a set for the next song or for a client (§2aa).
- **Where it plays from,** for each one: in step with your playhead, from where
  you left it, or from a **mark** ("drop", "verse 2"), round and round if you
  like. Marks can be tied to your sections, so your chorus is held against
  theirs. Loud and quiet parts are suggested as marks by measuring, never by a
  model.
- **Matched in loudness** (BS.1770) by the whole song, or by the part you hear.
  The louder one is turned down, never the quieter one up. One tap turns
  matching off, and the difference is always shown.
- **Listen to one part of the sound:** low, low-mid, mid or high alone, middle or
  sides alone, mono. The same filter is on yours and theirs, so it's a fair look.
- **Side by side,** yours and theirs in one picture, and the difference in words
  you can act on ("yours has 3 dB more at 200 Hz, in the sides"):
  - *Spectrum:* both curves, averaged over a time you pick, and the difference.
  - *Landscape* (AJ, Dec 27, 2026): the spectrum over time in 3D, a waterfall. Pitch goes
    across, loudness is height, and time runs back into the distance, so a build,
    a ringing note or a hole in the mix is a shape you see. Yours and theirs side by
    side or one behind the other; turned with a finger, tapped for the time, pitch
    and level at that spot; flat from above it's the spectrogram that Repair paints on. One
    mesh on the graphics card, one new row at a time, with fewer rows on a small machine.
  - *Stereo:* width and correlation by band, so a wide low end shows.
  - *Dynamics:* peak to loudness, short-term over time, loudness range.
  - *Loudness:* integrated, short-term, true peak, against a target (§2l).
  - A match is never made for you: no automatic EQ. You see and hear, then decide.
    An explainer goes with each picture (§2b).
- **Outside the master chain.** A reference comes in after the master's plugins, and is
  never metered as yours, recorded, bounced, frozen or exported. Sharing a song
  leaves references out unless you say so: they're usually somebody else's
  recordings.
- **Built from** what's there: the deck of Compare by ear (two sounds in step, a switch
  without a click, any length of song in fixed memory), `bl-meters` for
  loudness and true peak, the browser's reading of files, and the spectrum the
  EQ's view shares (§2w). New: a place of its own for each side of the deck (today
  both play the song's own frame), the marks, the band filters and
  the averages. So M7b comes after §2w's spectrum.
- **Costs nothing when unused.** Pictures that aren't on screen measure nothing.
- **Exit test:** switching 1,000 times in a minute makes no click and loses no
  sample of the song's place; the two are within 0.1 LU; a song against itself
  shows a flat difference; an export with a reference playing is the same file, byte
  for byte. **Budget:** switching in one block, the pictures under 2 ms a frame, a new
  reference ready to hear in 1 s. **Hostile:** damaged, silent, mono, very long and
  very short files, another sample rate, a file that's gone (said in words, the rest
  goes on).

### Mastering: the last stretch, in the song itself (Dec 27, 2026, AJ; M7b, after References)

AJ likes iZotope's repair and mastering tools (Ozone, as read here). What they do well is
the aim; the design, names and layout are ours, and nothing in it is a trained
model (`deny.toml` keeps it so): it measures, follows rules you can read, and
shows every setting it made.

- **First day:** open **Master** on the song, pick what it's for (streaming, loud,
  vinyl, video), and a chain from a hand-made template is there, with each step said in a
  sentence and a loudness-matched before and after on one key.
- **The chain** is ordinary inserts in one view, in any order, each with its picture (§2w):
  EQ, dynamic EQ, multiband compression, saturation by band, width by band with a mono
  check, and the true-peak limiter last. Any of them, or an installed plugin
  or Stripline, goes in or out. Middle and sides apart, where it makes sense.
  Missing today: dynamic EQ, saturation and width by band, linear phase.
- **A starting point, by measuring:** balance by band, peak to loudness and width, against
  a reference (above) or a hand-made target curve. It says what it found and
  offers small moves with their reason ("2 dB less at 250 Hz: yours has more there than
  all three references"). Each is an edit you accept, change or undo.
- **Hear only what a step does:** delta listen and gain match, as on every insert, and
  Compare by ear between two Versions of the master.
- **An album** gets one view: songs in order, loudness and tone side by side, gaps and
  fades, one chain for all with changes per song (with §2aa's albums, M8c).
- **Out:** dither when going to 16 or 24 bits, checks for clipping between samples
  and after encoding, then the delivery sets of §2aa.
- **Exit test:** a chain with everything at rest nulls against the song below
  -120 dB; the limiter never lets a true peak past its ceiling, on hostile sound too;
  the same song and target always give the same suggestions. **Budget:** the whole chain
  in real time under a tenth of one core on the reference PC.

### Hits and pitch: one listener, four uses (Dec 30, 2026, AJ; M7b, pitch correction after v1)

"vocalign replacement? Audio to midi?", "Transient detection for that and pitch corection, and
sample replacement". All four ask the same two questions of a recording: when does something
start, and which note is it. So one listener is built first (`bl-dsp`, pure: sound in, hits and
pitches out, kept beside the sound's waveform and found once), by rules and measuring, no model.

1. **Hits.** Found, shown on the clip, moved or added by hand. With them: slicing at them, moving
   them onto the beat by as much as you like, a drum kit's tracks all moved together so that the
   microphones stay in step, and the tempo found.
2. **Line up with** (what VocAlign is for): doubles and harmonies follow a lead, in time first, in
   pitch later. Pick the lead, pick the others, how tight; the stretcher's map (ADR-0012) does
   the moving, so nothing is written over and any word can be put back by hand.
3. **Sample replacement:** hits on a track play a sample or an instrument beside or in place of
   what was recorded, following how hard each was hit; bleed is left out by level and by hand.
   What comes of it is MIDI, so it's edited like any other.
4. **Sound to MIDI:** one voice or instrument at a time, with loudness and bends. Chords are much
   harder: said so, and not promised.

Pitch correction is the same pitches with something done to them: AutoPitch and Contour, after v1,
and Melodyne through ARA2 in M8 for who has it.

- **Exit test:** on recordings marked by hand (drums, voices, bass, guitar, with bleed and room):
  hits within 5 ms, at least 95 of 100 found and no more than 5 made up; notes right 95 times in
  100 on a single voice; a double lined up within 15 ms of its lead. A drum kit's tracks stay
  lined up to the sample.
- **Budget:** a four-minute track listened to in 2 s on one core, never on the audio thread.

### An audio editor's dream (Dec 30, 2026, AJ: "I want this to be an audio editors dream"; M7b)

For who edits all day: fifty drum takes, a podcast, a stack of vocals. What counts is keys not
pressed, and never being afraid to cut. Here already: the smart tool, clip gain, shaped fades,
the edit modes, nudge, take lanes. Planned: "Hits and pitch", "Repair", strip silence, ripple
edits, batch crossfades. Searching the plan for the rest on Dec 30 found nothing on these:

1. **From hit to hit.** One key goes to the next hit or edge, another back, with Shift it selects;
   cut, fade and slip from there without the mouse. It uses the one listener ("Hits and pitch").
2. **Edit groups.** Drum microphones or a stack of doubles cut, slip, fade and comp as one, exactly
   together; one key leaves the group for a moment.
3. **A cut you can hear.** Play up to it, over it, from it, or round it in a loop while the edges
   move. The cut's two sides are drawn over each other, to line the waves up by eye.
4. **Glue** clips into one, with the pieces kept inside to take apart again.
5. **A sync point** in a clip (the downbeat, a door's slam) that snaps to the grid, not its start.
6. **Zoom for one look:** a key to the selection, sample-close, and back where you were.
7. **Do it to all of these:** a fade, gain, repair or name on every selected clip at once, and "the
   same again" on the next one. Steps used often become one command of your own, with a key.
8. **Tidy the edit:** finds gaps, clicks at cuts without a fade, doubled clips and breaths cut in
   half, and goes from one to the next. It shows; the person decides.

Everything is a command, never touches the recording, and works by finger.
- **Exit test:** a set job (a drum take of 32 bars cut on the hits and tightened, a vocal comped from
  five takes) is done from the keys alone, counted, in fewer presses than the same job by the
  steps in Pro Tools' own guide. No click at any cut; the group's tracks stay together to the sample.
- **Budget:** a cut on 24 grouped tracks in a song of 10,000 clips is on screen the next frame.
- **To ask somebody who edits for a living** before it's built: what they do a hundred times a day.

### Repair: take out what shouldn't be there (Dec 27, 2026, AJ; after M8, own ADR)

In the spirit of iZotope's RX, by ordinary signal processing. (AJ's message said "ex";
read as RX.)

- **First day:** select a clip, press **Repair**, and hear clicks, hum or noise
  gone, before and after, or only what was taken out.
- **The modules:** clicks and crackle, mouth noise, hum with its harmonics, steady noise
  learnt from a silent stretch, clipped peaks redrawn, plosives, sibilance, breaths
  turned down, room made drier, gaps and dropouts filled from what's around them.
- **A view by frequency** under the clip: time across, pitch up, loudness as brightness,
  or tilted into the 3D landscape (References, §2y) to look at, with the same data behind both.
  Select by box, brush, or a sound with its harmonics, and turn down, remove, or
  fill from around it. It works with a finger.
- **Never destructive.** A repair is a step on the clip, kept in the song with its
  settings and rendered into the cache as stretching is (ADR-0012). The recording isn't
  touched; steps can be changed, reordered, switched off and undone, and copied
  to other clips.
- **What rules can't do well is said, not faked:** separating a voice from a full mix
  needs a trained model, so it isn't here. The door is plugins: ARA (M8) lets an
  installed repair tool open on the clip.
- **To look at first:** Rubber Band's and the stretcher's FFT, LSP Plugins, Audacity's
  and noise-repellent's methods, licences checked, before writing any.
- **Exit test:** a clean recording comes through each module at its usual setting below
  -60 dB of change; made-up clicks and hum added to clean sound are down by 30 dB;
  the same clip gives the same samples every time. **Budget:** ten times as fast as it plays
  on the reference PC, the view by frequency smooth at 60 frames a second. **Hostile:** silence, full
  scale, NaN, one sample, hours long, 8 to 192 kHz.

### A second look for gaps (Dec 27, 2026)

"Feature complete for professionals": the plan and the list of commands, read
against a tracking session, a big mix, post work and a recall. Not in either until
now:

| For | Feature | When |
|---|---|---|
| **Everyone** | A colour of its own for each track, kept with the song: it's the track's place in the list now, so adding or bouncing one recolours those below it (M6's closing pass) | M7b, first |
| | Mute, solo, arm, colour, rename, route and hide many tracks at once, names numbered by rule | M7b, first |
| | Bring in tracks from another song, with or without their clips, plugins and sends | M7b |
| | Markers: a named place on a key, beside sections (which are stretches); with zoom and what's shown, if you like | M7b |
| **Tracking** | Headphone mixes: one per player from sends that ignore solo, a talkback key that dims the room | M8, with hardware |
| | Input and output names per studio, so a song from another room opens with its routing asked once | M8 |
| **Mixing** | Instruments with many outputs, each on its own strip | M7b |
| | Listening levels to jump between, behind the master (`alpha.md`, piece 2); mono and a second pair of speakers on one key | alpha, M7b |
| | Mix snapshots: faders and plugins of chosen tracks from another Version, without the rest. Compare already names what differs (M6 piece 12); this puts chosen lines of it into the song | M7b |
| **Repair** | Hum, clicks, breaths and noise, by ordinary signal processing; a view of the sound by frequency, to paint out a cough ("Repair", below) | after M8, own ADR |
| **MIDI** | Program and bank changes, aftertouch, system exclusive kept with the song | M7b, with controller lanes |
| **With other machines** | Follow or send MIDI timecode; frames in the ruler | M8, with Link and clock |
| **Getting around** | Everything by keyboard, and with a screen reader on the desktop as in the page | from now on in every piece; proven in M9 |
| **Trust** | A plugin that crashes takes itself out and not the song, and says which it was | studied with the plugin manager (§2x) |

## 2z. A free studio in the browser (Dec 24, 2026, AJ)

"With BandLab going paid, having some level of feature parity for the web
versions", and "iOS, iPadOS, and Android versions?" Decided by AJ, Dec 24, 2026:
the web version becomes a real studio **right after M6** (milestone **M6b**),
and phones and tablets get it first as a web app.

**Why now.** BandLab's help centre says its Studio leaves the free plan on
January 22, 2027, on web, iOS and Android
([notice](https://help.bandlab.com/hc/en-us/articles/63415042774553-An-update-to-BandLab-s-Free-Plan);
read through search results, the page itself refuses automated readers).
M6 closed on Dec 27, 2026. We aim for that date and promise nothing (AJ, Dec 27;
`docs/milestones/M6b.md`, decision 4). It's a free place to go, not a race. Free means free: no account, no limit on
tracks but the machine's.

**What parity means.** The BandLab column comes from its App Store pages and
reviews. More about what they have, pay and can take along is in
`docs/milestones/M6b-ux.md`; AJ is asked to look at the real thing.

| BandLab Studio | Backline Web | When |
|---|---|---|
| Record from the mic, 16 tracks | Record with measured latency; tracks up to what the machine plays | M6b |
| Import audio, cut, move, fade | The same clip editing as the desktop (same core) | M6b |
| Mixer, effects, automation with effect blend | The same mixer, lanes and blend (§2v); Backline's own effects | M6b |
| Virtual instruments, MIDI editor | Synth, Keys and Drums, the piano roll, musical typing and pads | M6b |
| Drum machine | The step sequencer, moved here from M7 | M6b |
| Loops and packs | Your own folders and files, plus a small set we may share (licences checked) | M6b, set later |
| Metronome, tuner, tempo and key | The metronome and tempo map the app has; tuner from §2y | M6b |
| Export a mix and stems | WAV mix and stems; MP3 with §2y | M6b |
| Work with others, cloud storage | Songs stay on the device and as a file you can share; shared by link, straight between people (§2, Sharing a song) | M8b |
| Sampler, looper | After M6b, with The Riser | M7 |
| AutoPitch | Pitch correction by rule, not a model; after v1 with Contour | after v1 |
| Mastering presets | A master chain from templates, every setting visible ("Mastering", in §2y) | M7, the tools M7b |
| AI tools (song starters, stem splitting, voices) | **No.** The rule in `CLAUDE.md` stands | never |

- **Coming from BandLab:** a guide, and an import that takes a folder of stems
  and lines them up at 0:00 at the song's tempo.
- **M6b's pieces, budgets and exit tests are in `docs/milestones/M6b.md`,** from a look
  at the page and at BandLab on Dec 27, 2026 (`M6b-ux.md`). What that look changed here:
  - The page has no EQ, reverb, delay, chorus, phaser or pitch: they're Tracktion's. Ours
    are a piece of their own, for the desktop too.
  - What's played is worked out inside the C++ bridge. It moves out first, so both
    engines read one answer.
  - The engine is built and judged on the desktop, against Tracktion, before it goes
    into a page. The studio must be plain files that work from any web host, so it
    does without shared memory, which needs headers GitHub Pages doesn't send.
  - Sound is read from storage as it plays: 16 tracks of 5 minutes are 920 MB.
  - It comes with every home too (the PHP file, the WordPress plugin and the rest), so
    people can run their own copy.
- **Done when:** on a Chromebook, a new user records two takes over a beat they
  made, comps, mixes and exports without an account; the song opens on the
  desktop and its mix nulls below -90 dB for what both can play; 16 audio tracks
  play for 10 minutes without a dropout there.

**Phones and tablets: the web app first.** The same page, laid out for touch,
installed from the browser on iPhone, iPad and Android.
- **Touch layout:** one view at a time on a phone (tracks, mixer, instrument,
  lyrics); the desktop's panes on a tablet. Controls at least 44 points, no
  hover, no right-click: a long press opens every menu. Pinch zooms both ways.
- **To find out in the spike:** background audio, a screen lock during a take,
  Bluetooth delay, MIDI (Safari has had none), storage limits, and how low
  latency gets on each.
- **Never on the web:** third-party plugins. They play from a frozen copy (§2f).
- **Native apps after v1, licence decision first.** JUCE 8 (AGPLv3), Tracktion
  (GPLv3) and Rubber Band (GPL) are widely held to clash with the App Store's
  terms. The ways out are commercial licences for all three, a native app around
  our own web engine and stretcher, or no App Store. An ADR, with proper legal
  advice, before any native work. Google Play is less of a problem. AUv3
  plugins on iPad need native.
- **Our own engine first, in Rust** (Dec 26, 2026, AJ: "if its feasible and
  makes sense and can increase performance"). Accepted in ADR-0018, with today's
  licence prices: grow M6b's web engine into the desktop's a piece at a time,
  each only if it sounds the same and is at least as fast. A thin C++ layer for
  VST3 and Audio Units may stay.

## 2aa. From first idea to delivered (Dec 27, 2026, AJ; M8c)

"All the tools and features you could want or need while mixing, producing and
mastering and collaborating and project management and client communications, local
where smart and possible, but the same simple hosting rules as the rest. It's all
very Apple-like and as one click as possible."

**The rule for every feature here and elsewhere**
- **On your computer first.** It works whole with no account, server or internet.
  Only what another person must see goes anywhere, and only when you send it.
- **One way to host.** Whatever is shared uses the song's own sealed packets and
  mailbox (ADR-0016): the same invite, the same hosts, the same page. No feature
  brings its own server, login or subscription.
- **One click, with a sensible answer already in it.** The usual thing happens on the
  first tap; choices are there after it, never before it. If a step can be worked
  out, it isn't asked.
- **Never a second app to keep up.** What Backline already knows (Versions, exports,
  comments, takes) fills these in by itself.

**What the plan had already:** producing (§2b, §2u, M7), mixing and mastering chains
(§2k, §2l, reference track §2y), sharing, comments and the private page (M8b), the
song viewer (M6b), Marks on exports (M8).

**What was missing**
- **The board** ("think like kanban, DevOps, Jira, but for media like audio, video and
  graphics"). Below.
- **An album.** Songs in an order, with gaps, fades between them, and one place to
  hear and match their loudness and tone against each other. Changing a song's mix
  updates the album. Exports a set of masters, a single file, and what a distributor
  or a pressing plant wants (titles, ISRC, credits, DDP if a licence allows).
- **Clients.** "Send for review" makes the mix, puts it on the private page and
  copies the link. They listen in any browser with nothing to install, comment at a
  time in the song, compare with the last one matched in loudness, and press
  **Approve** or **Changes**. Their notes arrive as to-dos. Each round is a Version,
  so "round 3" always means one exact song, and what changed since round 2 is
  written by Compare. A link can end on a date or allow streaming only.
- **Delivery.** (In full under Sending it off, below.) One button with a named set ("streaming", "stems for the mix
  engineer", "vinyl"): files checked for length, level, true peak and clipping,
  named by rule, with a sheet of what's in it. Remembered per client.
- **Credits and splits.** Who played and wrote what, suggested from who recorded
  which take; a split sheet everyone can agree to, exported as PDF. It says it's a
  record, not legal advice.
- **Left out on purpose:** taking payments and holding contracts (link to the tools
  people use), a chat to rival their messenger, and anything that reports on people:
  no time sheets unless you switch time on for yourself, no scores, no velocity.

### Sending it off: exactly what they asked for (Dec 27, 2026, AJ; M8, sets kept per client M8c)

"Mix alternates, stem and multitrack export wizards to get exactly what you need
to send off." This is the Mix Export wizard. The first question is who it's for, and
the answer fills in the rest; everything it filled in can be opened and changed.

| For | What it makes, unless you change it |
|---|---|
| **Mastering** | The mix, 24-bit or float, at the song's own rate, not limited: it asks about plugins on the master that make it loud and offers a second one with them on, as a reference |
| **Someone to mix it** | Multitracks: every track from the song's start, dry or as you hear it (or both), with the rough mix, tempo and meter map as MIDI, markers and a sheet |
| **A label or a distributor** | The master and the mix alternates they list, titles, ISRC and credits filled in |
| **Sync: film, TV, adverts and games** | The Sync Pack, below |
| **A stage** | Backing stems, a click and count-in on their own channel, optional guide cues |
| **Another studio or a remix** | DAWproject and multitracks; vocal and instrumental, key and tempo in the names |
| **Yourself** | What you sent last time |

- **Mix alternates are a rule, not a render you set up.** Instrumental, a cappella, TV
  (no lead, backing stays), clean, vocal up and vocal down by an amount. Each is a
  few words about what's muted or moved, worked out from what tracks are for (lead,
  backing, drums…), guessed from their names and changed by a tap. It's never saved
  into the song, so an instrumental can't be left muted by accident. A clean one uses
  a word list you mark on the lyrics or the track: mute, reverse or your own clip.
- **Stems that add up.** Groups by stack or by what tracks are for. Shared reverbs and
  sidechains go where you say: each stem with its own share, or as stems of their
  own. It plays them against the mix and says how close the sum is. A plugin on the
  master that squashes everything makes an exact sum impossible, and it says so
  instead of passing.
- **Multitracks that line up.** All from the same first sample and equally long, mono
  stays mono, tails kept, silent and hidden tracks left out unless ticked. Edits and
  comps are printed; takes and unprinted plugins can go along.
- **Names made by rule**, with an example as you type: song, what it is, tempo, key,
  Version, date. No two alike, safe on every system, in the order of the mixer.
- **A check before it's sent**, not after: missing files, a take still being
  chosen, muted or soloed tracks, clipping, true peak, a cut-off tail, silence at the
  start, wrong length, stand-ins. Each says what's wrong and goes to its place.
- **One pass.** What can be worked out together is played once; the work goes on in the
  background and can be stopped, or picked up again after a crash. A change made
  meanwhile doesn't get into half the files: a set is of one Version, kept with it,
  and "send it again" after a fix makes only the files that differ.
- **Offline or in real time** (Dec 27, 2026, AJ: "online and offline bouncing"), for
  every export, bounce and freeze. **Offline** is the answer it comes with: as fast as the
  computer can, in the background, which is how all three work today. **Real time** plays it
  through once at the song's speed: when hardware is in the way (§2n), for a plugin that only
  works so (its slot remembers it), or because you want to hear it go by. Backline picks it by
  itself when something in the song needs it, says what, and does only those tracks in real time
  and the rest offline. While it runs you can listen, stop, and see how long is left. A
  dropout on the way is never in the file: that stretch is played again. Both ways give the
  same file where nothing outside the computer is in it, and a test says so.
- **Out as** a folder or a zip with a sheet anyone can read and check sums, or straight
  into a review link (M8b). Kept as a set to use again; ours are plain files too
  (§2r), so a studio can pass its own on. From the command line: `export.set`.

**Sync: a song in a film, a series, an advert or a game** ("making everything easy
and intuitive for sync feels smart"). The people who ask are in a hurry and want
the same things each time, so **Sync Pack** has them ready before they ask:

- **The versions they need:** full, instrumental, clean, no lead, a cappella, the
  stems, and cuts of 60, 30 and 15 seconds. A cut is an Alternate built from the
  song's sections (M6 piece 7), on whole bars, with the song's real ending: it offers
  two or three, you listen and pick, and it stays yours to edit. To the frame if a
  length is given. A **sting** and a loop from the hook, if you tick them.
- **What they search by, inside the files too:** tempo, key, length, whether it has
  vocals and in which language, instruments (from the tracks), mood and "sounds
  like" in your own words, the lyrics, ISRC and ISWC. Worked out where it can be.
- **Can it be cleared?** The first question of all. One line from the splits: who
  wrote it, who owns the recording, whether everyone has agreed, whom to write to.
  Samples and loops are listed with where they came from and what their licence says
  (§2g keeps that), so an uncleared one is found now and not by their lawyer.
  "Unknown" is said as unknown. It's a record, not legal advice.
- **One link, or one folder.** A private page that plays the versions side by side,
  with downloads if you allow them (M8b), or a zip with the same sheet. **Answer a
  Brief:** paste what they asked for ("uplifting, 120-ish, female vocal, by Friday")
  and it finds your own songs that fit by tempo, key, length and your words, by
  plain rules on your computer. It makes a card on the board with the date.
- **To picture**, when they send one: the video track and spotting are §2h. Until then
  a cut can be made to a length and a list of hit points.
- **What was sent to whom** is on the song's card: which versions, when, and until
  when it's on hold, with exclusive ones marked, so nothing is promised twice.

**Exists already:** freeze and bounce in place print any track, off the audio thread
(M6), and `song.export` writes the mix. **Done when** each set above opens in Reaper
lined up to the sample; stems without a master plugin null against the mix below
-90 dB; every mix alternate leaves the song exactly as it was; and a set of 12 mixes and
100 tracks is made in one go, stopped, and picked up again.

### The board: every piece of work, whatever it's made of

A card is a **piece**: a song, a video, a cover, a loop pack, or anything with a
folder. It isn't a note about the work; it is the work, seen from outside.

- **Columns are stages, and each kind has its own:** a song goes idea, tracking,
  editing, mixing, mastering, delivered; a cover goes brief, sketch, draft, final. All
  yours to change. Pieces group into a **release** (an EP is five songs, a cover and a
  video), and the release says what's holding it up.
- **Cards fill themselves in.** Picture or waveform, the newest Version to play right
  there, length and key, what changed last (Compare's own summary), who's on this
  stage, notes still open, the date if there is one. Backline moves nothing by itself;
  it offers: "you exported stems, move to mixing?"
- **To-dos live in the work.** Each can point at a place in the song, a track, a frame
  or a spot on the picture; a tap goes there. A comment is a to-do in one tap.
- **Definition of done,** the DevOps idea worth having: a stage can hold checks that
  Backline runs itself ("no clipping", "true peak under -1", "every track named", "no
  stand-ins left", "credits filled in"). They're the same checks as delivery, and red
  ones say where. Nothing is blocked; it tells you.
- **Waiting on:** one list of everything that waits for somebody: you, a bandmate, a
  client's yes. Approving belongs to one exact Version: **Approve** or **Changes**.
- **Other views of the same cards:** a list, a calendar, a timeline to a release date.
- **Video and graphics are guests, with stand-ins.** Backline keeps their versions,
  shows and plays them, takes notes on a frame or a spot, and compares two of them side
  by side. It opens them in the program that made them and sees the new file when it's
  saved. Like recordings, a small stand-in travels first and the big file follows.
- **Kept with the work:** a piece's card is a small sealed document in its own folder
  (Loro, as songs are), so it syncs, merges and works offline the same way, and moving
  the folder moves its card. The board is only a view of those: lose it and it's
  built again. Every action is a command, so scripts can run it too.
- **In and out:** import from Trello or a CSV; export the lot. Handing a piece over can
  give the client everything, history too.

**What exists (looked up Dec 27, 2026)**

| What | Licence | Use to us |
|---|---|---|
| Kitsu and Zou (film and animation studios) | AGPL-3.0 | Best model for review: a "waiting for approval" queue, Approve or Retake, notes on a frame, two versions side by side. A Python server for studios, so ideas only |
| Ayon | Apache-2.0 | How a piece's files, versions and the programs that open them are described |
| OpenTimelineIO | Apache-2.0 | The format for exchanging edits with video programs; a candidate for §2h |
| Plane, Planka, Kanri | AGPL-3.0; its own licence; GPL-3.0 | Ordinary boards. Kanri shows an offline desktop board can be small. Ideas only |
| studio-kanban, Kanbo | MIT | Very small and new. Kanbo's data in a git repo is the nearest to ours |
| Loro | MIT | Ours already: a board is one of its movable lists. No other library is needed |
| Opusonix, AudioFarm, Vantom | Not open | For musicians. Worth having: reviewing with no account, a person per stage, tasks kept beside the project's folder without touching it, handing over a project with its history |

**What apps for producers advertise** (TrackIT is the one AJ saw; these are from AJ's
own search results, not tried by us), and what we'd take:

| App | Idea | In Backline |
|---|---|---|
| **TrackIT** | "How many tracks do you have unfinished?": columns with progress on each card, checklists, an "Idea Drop" for loose audio and MIDI, notes on the waveform, bought once | **The idea tray:** drop a voice memo, a riff or a MIDI file on the board before it's a song; hum into it from the phone companion. One tap makes it a song. Progress is the stage's own checks, not a number you type. **"Unfinished"** is a view of its own: songs by how close they are |
| Sondbord | Every card is a song with a player, stacked mixes, key, tempo, lyrics | The card plays; stacks are Versions; the rest is in the song already |
| Bounce.fm | An album's progress to show a label; a stem mixer in the browser | A release can be shared as a read-only page; stems on the review page, if you tick it |
| StudioTrackr | Picks up new bounces from a watched folder; "Radio Mode", levels matched; dictated notes; plays in the car | **Radio:** play everything in a stage back to back, loudness-matched, and speak or tap a note as it plays; it lands as a to-do at that second |
| Opusonix | Loudness-matched A/B, spoken and video notes, a client's intake form | Compare by ear (M6 piece 13) on the review page; an intake form that makes the card: names, deadline, references, files |
| Vantom | Finds projects of nine DAWs without moving them, a changelog of its own | Songs from other programs are guests, as video is: a card, its bounces and notes, opened where it was made. The changelog is Compare's |
| dBdone | Makes a preview by itself; points and awards | The preview is each Version's mixdown (M6b). No points: finishing is the reward |

**Order:** the board, the idea tray and Radio for songs alone, on this computer, first; then releases and
checks; then review with others (needs M8b); then video and graphics.

**Exit test:** from an open song to a client hearing it in a browser in two taps; the
client's three notes are three to-dos at the right bars; an album of 12 songs matched
and exported in one go; all of it but the client's page with the network off.
**Hostile:** a client's page guessed, shared on or reopened after it ended; a comment
with markup; a delivery stopped half way. **Watch out for:** the approval belongs to
the exact mix that was heard, never to a later one.

### Old songs always open, and other people's too (Dec 27, 2026, AJ; from M6's end, then M8)

"Ideally we consider version compatibility and backwards compatibility, always
having a way to open old files, and import sessions and projects and files from
all the other apps pros use." And: "that should apply to all the creative
apps", so picture, colour, animation and images hold to it as well (§2h).

**Our own files, from now on:**
- **Every Backline opens every older song,** for good. One song from each milestone,
  with all that it could do, is kept in the tests with a render of it. Each build
  opens them all, saves, opens again, and nulls against that render. A song that
  no longer sounds the same fails the build.
- **What sounds different on purpose** (a better compressor) gets a new version
  number beside the old one. An old song keeps the old sound until you say
  "Update", and hears the difference first (M6 piece 13).
- **A newer song in an older Backline** opens as far as it's understood. What
  isn't is named, kept, and saved again untouched; if that can't be done safely
  it opens to look at only. It never writes over what it doesn't know.
- **Without Backline:** the audio is WAV with its place in it, the notes are MIDI,
  the format is written down in `docs/`, and `backline export` runs with no window.
- **Plugins that are gone** play from their last frozen copy (§2x).

**From other apps (M8, one reader at a time, the ones people ask for first).** What
can be read is each maker's choice; to be checked when it's built:

| From | The way in |
|---|---|
| Bitwig, Studio One, newer Cubase | DAWproject, an open format: tracks, clips, notes, levels, automation, plugins with their settings |
| Reaper, Ardour | Their own files, which are text |
| Ableton Live | Its set, which is packed text nobody promised to keep as it is |
| Pro Tools, Logic, Nuendo, Digital Performer | AAF with its audio and MIDI. Their session files are closed. Ardour reads some older Pro Tools sessions: look at how first |
| FL Studio, GarageBand, Cubase's older files, BandLab | Stems and MIDI; a reader if an open one is good enough |
| Anything | A folder of stems lined up at 0:00, with tempo and names found (§2z) |
| Picture | OpenTimelineIO, FCP XML, EDL, AAF; cube LUTs and CDL for colour; layered PSD, SVG, EXR; glTF, USD, Lottie for animation |

The drawing, sculpting and picture apps people bring work from have a table of
their own in Groundwork's `docs/vision.md` (Procreate, ZBrush and the rest).

- **Always a report:** what came across, what came across otherwise, what didn't,
  by track, and saved with the song. Nothing is left out in silence. The other
  app's file is never changed, and a copy of it stays in the song's folder.
- **Settings of the other app's own plugins** can't be read across. The nearest of
  ours goes in switched off with the numbers in a note, or the frozen sound if the
  file has it.
- **And back out:** DAWproject, AAF, MIDI and stems (Sending it off, above), so that
  nobody is locked in.
- **One reader is one part:** bytes in, a neutral song and a report out, no window
  and no engine, so that other tools can use them and a fuzzer can feed them. They
  read strangers' files: size limits, no paths outside the folder, no code run.

**Done when:** every song kept in the tests opens and nulls below -120 dB; for each
reader, five real sessions from people who use that app come in with clips in
place to the sample and a report that's true; 10,000 damaged files each never
crash it.

## 2ab. Mono, stereo, surround and Atmos (Dec 27, 2026, AJ; ready from M7, built after v1)

"Consider the mono versus stereo versus surround versus Atmos view for everything."
Until today surround and Atmos were left out on purpose. Now they come after v1, and
nothing built before then may stand in their way.

**One idea carries it: a track, a bus and the song each have a format,** which is a
list of named channels (mono, stereo, 5.1, 7.1, 7.1.4) or an **object** (a mono or stereo sound
with a place in the room). Every view draws from that list and none asks "is it
stereo?". Someone who works in stereo never meets any of it: the word "format"
shows up once there's more than one in a song.

| View | Mono | Stereo | Surround | Atmos: a bed and objects |
|---|---|---|---|---|
| **Track header, strip** | One bar, a dot | Two bars | A bar a channel in the room's order, named on hover and tap | The same for the bed; an object has one or two bars and its place |
| **Waveform** | One | One, or left over right in tall rows | Folded: the loudest of all. Open: a lane a channel, grouped front, sides, back, top | As mono or stereo |
| **Clip editing** | As now | As now | An edit is on all channels; one can be muted or replaced | As now; the place is automation, not the clip |
| **Pan** | Left to right | Balance, or each side, or width | A room from above: a dot, spread, centre and LFE amounts | The same with height, as a room you turn. By finger, by numbers, on a path in time |
| **Automation** | One lane | One, or left and right | X, Y, spread | X, Y, Z, size, drawn as a path in the room beside its lanes |
| **Meters** | Peak and loudness | And correlation | Loudness over all channels as BS.1770 weighs them; correlation in pairs | And loudness of the room folded to stereo, which is what gets checked |
| **Analyzer, scope** | One curve | Two, or middle and sides | One by group, the loudest behind | The same |
| **Plugins** | Mono in | Stereo; mono in, stereo out | One that knows the format; else one a channel, linked; else on chosen channels. Which it is, is said on the slot | On the bed or on the object |
| **Sends, busses, stacks** | To anything | To anything | A bus has a format; going to a smaller one folds down by the standard, going to a bigger one doesn't invent sound | Stack to object, or into the bed |
| **Freeze, bounce, stems** | One channel | Two | All, in the standard order, with the layout in the file | With the object's place |
| **Compare, the board, the song page** | As now | As now | "Now 5.1", said in words; heard in stereo | "Vox moved up and back" is a sentence like any other |
| **Listening** | Mono key | Speakers or headphones | Speakers, or folded to stereo, or on headphones as a room | The same, and every fold a listener may get, one key each |
| **Export** | One file | Stereo | One file or one a channel | The master file (ADM), the open format for listeners (IAMF), headphones, stereo and 5.1, in one go |

**What has to be right early** (each is cheap now and expensive later)
- **From now on:** new code takes a list of channels, not left and right. Rust's meters
  do. 14 places in it take exactly two; they're looked at when touched.
- **M7, with the mixer as a desk:** `format` in the song (default stereo, a mono source
  stays mono), channel names from one table, plugins' ins and outs read and kept, the
  mono switch as a fold like the others.
- **M7b:** panning written as a place with named coordinates, so a stereo pan is a
  room with one of them used, and old songs read the same.
- **M6b:** the web page folds to what the device has.
- An ADR before any of it, and a spike: Tracktion with a 7.1.4 bus and a
  12-channel plugin, on all four systems.

**After v1, in this order:** listening on headphones and folds; 5.1 and 7.1; beds and
objects with the room pan; the exports.

**What there is to build on** (licences read Dec 27, 2026)
- `libadm` reads and writes the open master format (ITU BS.2076) and `libear` plays it
  on any speakers: both the EBU's, Apache 2.0. `libiamf` is the open format for
  listeners, BSD.
- A master in that format isn't Dolby's property, and other makers write it; Dolby
  has a profile of it that shops ask for. **Dolby's own renderer needs Dolby's
  licence,** and so does the name. So Backline says "ADM master" and "immersive", and
  "Atmos" only when someone who knows has read the terms. To settle: whether files we
  write pass a distributor's check, tried with real ones.
- Headphone listening needs a set of head measurements we may ship, and one of your own
  if you have it.

**Small machines:** a 7.1.4 mix is six times a stereo one. The rule in §2q holds: it opens and
exports on all of them, and folds to headphones while playing where that's all it
can do.

**Done when** a song goes mono, stereo, 7.1.4 and back with nothing lost; a sweep on every
channel comes out of that channel only, in every view, freeze and export; the stereo
fold is within 0.1 dB of the standard's sums; and a stereo song looks, sounds and costs
exactly what it did.

## 2ac. The pattern maker, new instruments and your own MIDI effects (Dec 31, 2026, AJ; with the players in M7)

"A step sequencer/smart arp type pattern blender", "parametric pattern finder, kinda like
bandlab, but better, suggestions based on theory I don't know", "get really inventive with midi
instruments", "could people not create their own midi effect plugins". All of it is rules,
patterns written by hand and seeded chance: the same settings and seed give the same notes, and
everything it makes is ordinary notes you can edit. Look in `bl-theory`, the four MIDI effects
and open pattern sources (licences checked) before building.

- **Finder.** Pick a mood or a key, or let it read them from the song's chords and notes. It
  shows patterns that fit, each played in the song as you point at it. A few plain knobs: busier,
  darker, more swing, higher, looser. One line says why it works ("the third note of each chord,
  so it sounds settled"), with the theory's own word beside it for whoever wants to learn.
- **A lot of them, and nearly all worth using** (AJ, Dec 31). The number comes from mixing: a
  few hundred rhythms, shapes and phrasings written by hand, each marked with what it goes
  with, and only marked pairs are mixed. Then a sieve, before anything is shown: out goes what
  clashes with the chords, can't be played on that instrument, or is too close to one already
  shown. The best fits come first; keep, skip, or "more like this". How many pass the sieve and
  how different they are is measured by a script; whether they're good is AJ's ears: forty picked
  by seed, and a family where fewer than eight in ten are "I'd use that" is mended or dropped.
- **Blender.** A pattern is lanes that loop at their own lengths: which step plays, pitch as a
  place in the chord or scale, interval jumps, length, ties, accent, chance, repeats. An arp is
  the same thing fed by held keys. Two patterns sit at the ends of one knob, and between them
  the blend is made lane by lane, so rhythm can come from one and pitch from the other.
- **Lock.** To the chord track, to a key and mode, to both (chord on strong beats, key between),
  or to nothing. A note outside goes to the nearest allowed one, up, down, or isn't played: said
  once in `bl-theory`, shared by the piano roll, the finder, the players and pitch correction.
- **Instruments.** Pitched: plucked and struck strings, blown pipes, bells and metal from
  modes, a drone that follows the chords, one sound sung through another. Percussive and
  sampled: a kit whose hits are made instead of sampled, any recording cut into playable
  slices, one recording as a keyboard by its own pitch, grains held on a pad. Each is small,
  opens on something good and has at most eight knobs in front.
- **Your own MIDI effects.** Snap rules in a row (transpose, chance, repeat, chord, lock,
  delay, split by key or loudness, echo that falls), turn up to four of their knobs into the
  effect's own, name it, and it's in the menu. Saved as a small text file to share. It's data,
  never code: a file from a stranger can only ask for rules we have, with limits on how many
  notes come out.
- **Done when:** somebody who knows no theory has a bass line and a beat that fit their song in
  a minute; a thousand seeds never leave the lock; every pattern, blend and home-made effect
  passes the stuck-note fuzz and allocates nothing on the audio thread.

### Telling plugins apart (same day; the look, before the alpha is out)
Instrument, effect, MIDI effect, and among effects what it does (tone, loudness, space, colour,
movement, pitch, measuring): one icon and one colour each, from `design/tokens.json`, the same
in the insert slots, the menus, the browser and the search. Never by colour alone. An
installed plugin gets its kind from what it says of itself, and you can change it.

### Loading only what's needed (same day; measured first, after 8k)
Plugins cost graphics because each window is a small game: its own GPU context, painted 60 times
a second whether or not anything moved, often still when hidden. What a host can do: make a
plugin's window when it's opened and let go of it when closed (after a while, so a second look is
quick); never more than a few open by itself; on a frozen or switched-off track don't load the
plugin until somebody opens or thaws it, with its saved settings kept byte for byte; load the
tracks near the playhead first and let the song be looked at meanwhile. **First** a heavy song
with real plugins, with time to open, memory, and GPU and processor use while idle and playing,
so each step shows what it gave. Never at the cost of a plugin's settings.

### The order from here, and the bar (Dec 31, 2026, AJ)

1. **Desktop first**, until usability and features are about as wanted.
2. **Then the web**, scaled up as far as it goes.
3. **Then strangle the licence-bound pieces** (strangler fig): our own Rust replaces them one at a time
   behind the same interface, faster and held to our building and testing rules, with as little C++ left
   as can be. Native iPad and iPhone come after what stands in the App Store's way is gone.

**The bar:** the most reliable and robust DAW there is: the fewest memory problems, the best use of the
processors, and latency and buffering that hold up under load. Each needs a number and a test, measured
against the DAWs people use, before anyone says it.

## 3. Repo layout (git repo `backline`; on AJ's PC at `~/backline` in WSL Ubuntu)

```
backline/
  CMakeLists.txt            top-level: JUCE app, Tracktion, Corrosion for Rust
  Cargo.toml                Rust workspace
  app/                      JUCE application (C++): main window, views, LookAndFeel
    src/ui/                 arrange, edit, mixer, piano roll (native, GPU)
    src/web/                WebView panels (browser, inspectors, settings)
  engine/                   C++ wrapper around Tracktion Engine; the CRDT→Edit binder
  crates/
    bl-model/               CRDT project model (Loro): scopes, clips, mixer, markers
    bl-assets/              content-addressed asset manifest, BWF stamping, file naming
    bl-theory/              scales, chords, Changes, Counterpart (from M7)
    bl-typing/              musical typing, keymaps
    bl-metrics/             lock-free metrics ring (CPU per track, xruns, frame time)
    bl-bridge/              cxx bridge exposing the crates to C++
    bl-sync/                sync protocol (M8b)
  mailbox/                  sharing: the protocol, its tests, and the hosts (PHP, WordPress, serverless, Rust; M8b)
  web/                      WASM companion (M8b)
  design/                   tokens.json, fonts, screens copied from Stripline's design system
  third_party/              git submodules (tracktion_engine incl. JUCE), patches/
  tests/                    golden projects and renders, C++ tests, UI smoke tests
  docs/
    architecture.md  plan.md  decisions/ (ADRs)  milestones/  glossary.md
  THIRD_PARTY.md  CHANGELOG.md  LICENSE (GPLv3)  CLAUDE.md
  .github/workflows/ci.yml  macOS x64/arm64, Windows x64, Linux x64
```

## 4. Milestones (brief's M0–M9; spec items and tests folded in)

**The order from Dec 29, 2026 (AJ), added to on Dec 31 ("The order from here", above).** "I also want to like get to an "alpha" for this whole
thing that is a full functioning DAW that can be tested by other people easily on desktop,
then we can do the custom engine and web and collab and beyond..." So:

1. **The look** (`docs/milestones/M6b-ux.md`, the "Wanted" sections): fader caps, headers and
   Arrange are built.
2. **The desktop alpha, on Tracktion:** `docs/milestones/alpha.md`, in eleven pieces from
   themes to five people who aren't AJ making a song with it. What can go wrong, and what
   then: `docs/milestones/alpha-risks.md`.
3. **Then** our own engine (M6b piece 4 on), Backline Web, sharing, and the rest as below.

**Plugins where there are none** (web, phones; also a computer that lacks one). AJ: "we need an
elegant way to 1) hide them in the GUI, 2) find a way to render the audio accurately cross
platforms without the plugins, even if that is somehow like a "freeze" render, that can only
be muted and soloed but not touched or edited? ... it needs to be seemless and not break
shit." For the web work after the alpha, with an ADR of its own first:

- **A stand-in is a freeze** (M3's) that keeps itself fresh: the desktop renders every track
  that uses an installed plugin, before the fader, in the background, and saves it with the
  song. Elsewhere that's what plays; fader, pan, mute, solo, sends and their lanes stay live.
- **On screen the plugin is one quiet tile,** "Plays as made on the desktop", locked and not
  vanished, so nobody wonders where the sound comes from. Our own plugins on that track stay
  editable where they come after the installed ones.
- **Nothing is lost:** the plugin and its settings stay in the song untouched, and are back
  on the desktop. When what's before it changes (a note, a clip, the tempo), its fingerprint
  no longer fits: the track says it needs a fresh render and plays the old one where that's
  still true, silence nowhere without a word.
- **No bloat** (AJ: "We also don't want project file/media file bloat - be smart about how and
  when and where that type of thing happens"), for these and for everything Backline writes:
  only what's needed (a render for a track that really uses an installed plugin, and only
  once the song has rested a while); one current one, replaced and never piled up; compressed
  without loss; what can be made again lives in the song's cache, which is safe to delete,
  never beside your recordings; and it goes along with a song only when it's going somewhere
  without those plugins, with its size said first. Each song says what its folder holds and
  what of it can go (§2, Clean up), and a test keeps an hour's work from growing it past a
  budget.
- **To find out first:** how large these are and what goes along when a song is opened on
  the web; plugins that play on from track to track (sidechains, busses); an instrument that
  isn't there, whose notes one of ours can play meanwhile if you say so.

**The web has no date** (AJ, Dec 29, 2026): "Alpha first". January 22, 2027, when BandLab's
Studio leaves its free plan, was M6b's aim; it no longer steers anything.


Every milestone opens and closes with a considered UX pass (Dec 20, 2026, AJ): before, the screens it touches are walked and the fixes and decisions written in `docs/milestones/Mx-ux.md`; after, the result is checked against the design rules and fresh screenshots, and what's left goes in the report.

| # | Build | Done when |
|---|---|---|
| **M0** | Repo, CMake + Cargo, Corrosion + `cxx` bridge, 4-target CI, tracing off the audio thread, crash reporter, metrics ring, test harness, ADR template, THIRD_PARTY.md, design tokens → C++. **Loro vs Automerge spike (ADR), judged also on fork, checkout and history size for Versions**, `bl-model` with nested scopes, `bl-assets`, one-way CRDT → Tracktion Edit binding | App launches on all 4 targets and shows a window in the Stripline style; a CRDT doc with nested scopes builds an identical Tracktion Edit (golden test); bridge round-trip test passes |
| **M1** | Tracktion integrated, device settings (ASIO on Windows), transport, record/play, metronome, count-in, out-of-process plugin scan (VST3/AU/CLAP), save/load (CRDT + readable folder, BWF-stamped audio), per-user undo, autosave + crash recovery, **Versions** (save with a name, history list, restore), **command layer + `backline` CLI** (ADR-0004: every action a named command; `run`, `script`, `doctor`, `info`; command log + replay) | A stereo WAV plays at 64 samples for 1 hour with no dropouts; a recorded take drops into another DAW at the right position; a forced crash loses < 2 min |
| **M2** | Edit window: smart tool, clip gain spline, fades/crossfades, edit modes, grid, nudge, sample zoom, single-key mode, 3 keymap presets | The spec's editing tests: zone hit-tests, crossfade flat within 0.1 dB, zoom < 4 ms per frame |
| **M3** | Mixer, smart meters (peak, true peak, RMS, LUFS; §2l), auto gain-match on stock inserts, default strips, default master bus, preset sends, inserts with micro strips, stock effects (§2k: built-in + Airwindows + bundled), Stripline strip slot + default strip, sends, busses, summing/folder stacks, nested scopes, sidechain, PDC, low-latency mode, freeze, render-ahead ADR | Phase-aligned null across mixed-latency paths; summing stack nulls against bus routing |
| **M4** | Gain-match for third-party plugins (§2l), instrument tracks, piano roll in its own window and in place on tall tracks (§2j), musical typing, scale lock, chord pads, step input, capture recording, quantize/humanize, MIDI FX, hosted synths, stock synths (§2k) | Key-to-sound < 10 ms; no stuck notes in a 1-hour fuzz |
| **M5** | Browser: library index (SQLite) over Logic's loops where installed plus any folders (§2g), aubio analysis, in-key/in-tempo preview (follows song key, tempo and bar; `song.key`), drag-and-drop, patches, channel-strip presets, track/strip/session templates and the start browser (templates, recent projects, Versions; §2l) | Preview follows project key and tempo; 20k-file library searches in < 200 ms |
| **= Alpha, as first planned** | | *What an alpha is now: `docs/milestones/alpha.md`, after M6* |
| **M6** | *Pieces and decisions: `docs/milestones/M6.md`.* Takes/playlists and comping, cycle, punch, automation modes, arrangement markers, tempo/time-sig tracks, time-stretch, bounce in place, drawing out clicks, **Alternates, History lane, Compare (visual, A/B, null listen), Bring over, Song comping, Sketch** | Comp renders click-free; Compare lists every change in a scripted edit session; bounce nulls < −120 dB; moving a section moves everything |
| **M6b** | **Backline Web as a free studio** (§2z): sound in the browser, recording, mixing, instruments, the step sequencer, export, a touch layout for phones and tablets, the "Get Backline" menu (§2f); the **song viewer**, local (§2) | On a Chromebook, two takes over a beat, comped, mixed and exported with no account; the song nulls below -90 dB against the desktop; 16 tracks for 10 minutes with no dropout |
| **M7** | Quick controls with their editor, the mixer as a desk, and plugin views (§2w), the plugin manager (§2x), what's using the processor and memory, and plugin load and delay over the whole song (§2q), macros, scripts, the Mods folder and the process builder (§2r), chord track, Changes, Counterpart, **the backing band** (drums, bass, keys, rhythm guitar; §2u), The Riser, Lyrics pad, **score view** (live notation, PDF/MusicXML; §2t, ADR first) | Each tool's done-when tests from the spec; same seed gives byte-identical MIDI for every band player; a score round-trips through MusicXML with every note |
| **M7b** | What every professional DAW has (§2y): controller lanes and MPE, audio editing, groups and VCAs, references on the master with meters side by side (§2y, References), the mastering chain (§2y, Mastering), plugin presets and A/B, your own keys, finding missing files, Clean up (files, Versions and Alternates by size and use), managing samples and loops and keeping clips as yours (§2g), tuner, MP3/FLAC | Every row of §2y's tables that says M7b works from the window, the command line and undo |
| **M8** | Hardware insert with Ping and reamping (§2n), Dante and other network interfaces tried and written down (§2n), ARA2/Melodyne, MPC One+ (profile, Learn wizard, clock, .xpm), Ableton Link, Mackie/HUI, MIDI learn, Mix Export wizard with mix alternates, stems and multitracks (§2aa, Sending it off), **reading other apps' sessions, with a report** (§2aa, Old songs always open), MIDI mirroring, collect all files, DAWproject (AAF stretch), export **Marks** | Stems import into Reaper and line up to the sample; MPC kit round-trip keeps every pad |
| **M8b** | Sharing a song (§2, ADR-0016; threat model and spike first, outside security review last): sealed packets, change files, stand-ins, direct connections, the mailbox and its hosts, the **WordPress plugin** with the song viewer, invites/roles, presence, comments, history, offline sync, frozen proxies, E2E encryption, web companion, shared alternates, **Who changed this** | Two desktops + one browser edit one song with no lost data across a forced disconnect |
| **M8c** | From first idea to delivered (§2aa): a board of songs, videos and artwork with stages, to-dos and checks, albums, review rounds with a client, delivery sets, the Sync Pack, credits and splits | A client hears a mix two taps from the open song, and their notes are to-dos at the right bars; an album of 12 songs exports in one go; everything but the client's page works offline |
| **M8d** | Make it your own (§2r): extensions and their starter, passing mods on, a song that opens without them, a fork that builds with one command, walk-throughs CI follows | An extension made from the starter adds a command, a panel and a check; one that hangs, or asks for a file it wasn't given, is stopped while the song plays on; a fresh fork builds and passes CI with none of our keys |
| **M9** | Performance on the reference machines, theme pass, accessibility, fuzzing of project files and plugin loads, installing in one step on every system (§2f), onboarding + demo song | 64 tracks at 256 samples on the Intel Mac mini; 4-hour soak with no glitches |
| **= Beta** | | |

After v1: **surround and Atmos (§2ab)**; **Video (§2h)**: picture tracks in the same timeline, film-style editing, titles and compositing, render, all as commands; Contour native pitch editor, Circuits synths, AAF/OMF, native tablet and phone apps (licences first, §2z), the phone companion's extras.

**M1 status, Dec 19, 2026.** Done: transport, record/play with arming and takes, metronome, count-in, save/load, undo, autosave and recovery, Versions, the command layer and CLI, out-of-process VST3/AU scan, ASIO on Windows (Steinberg SDK, GPLv3 option). Left: CLAP hosting (not in JUCE 8 / Tracktion 3.2; revisit when either adds it, or host it through a CLAP-to-JUCE wrapper), and the exit tests that need a real audio device (one hour at 64 samples, a recorded take placed correctly in another DAW).

## 5. Waiting on AJ, or on hardware

- The licence for Logic's loops, and fonts for Chinese and Arabic names.
- By hand with real devices: an hour at 64 samples, a recorded take placed right in another DAW,
  real ASIO and MIDI devices, the mouse wheel (M4 UX fix 9), a spare output for hardware inserts
  and sends (§2n).
- CLAP hosting waits on JUCE and Tracktion, or a wrapper.
