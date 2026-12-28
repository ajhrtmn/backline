// Our own engine (crates/bl-engine) against Tracktion's: random songs of
// every shape, rendered by both and compared sample by sample. It may take a
// piece of Tracktion's place once these null (ADR-0018).
// SPDX-License-Identifier: GPL-3.0-or-later
#include "AnySong.h"

namespace
{
double now() { return juce::Time::getMillisecondCounterHiRes(); }

/** A setting of a plugin, and how far it goes here. */
struct Knob { const char* id; double from, to; };

/** Backline's own plugins, which both engines run. The EQ, reverb, delay,
    chorus, phaser and pitch are Tracktion's until M6b piece 5. */
const std::map<juce::String, std::vector<Knob>> knobs {
    { "compressor", { { "threshold", -50, -5 }, { "ratio", 1.5, 12 }, { "knee", 0, 20 }, { "attack", 0.2, 40 }, { "release", 20, 400 }, { "makeup", -6, 9 }, { "auto", 0, 1 } } },
    { "limiter", { { "ceiling", -12, 0 }, { "gain", 0, 18 }, { "release", 2, 300 } } },
    { "gate", { { "threshold", -40, -8 }, { "range", -70, -6 }, { "attack", 0.1, 20 }, { "hold", 0, 80 }, { "release", 10, 300 }, { "sc_hpf", 20, 900 } } },
    { "utility", { { "gain", -20, 9 }, { "flip_l", 0, 1 }, { "flip_r", 0, 1 }, { "width", 0, 200 }, { "swap", 0, 1 }, { "ms", 0, 2 }, { "dc", 0, 1 } } },
    { "multiband", { { "depth", 0, 100 }, { "time", 0.3, 4 }, { "down_ratio", 1, 20 }, { "up_ratio", 1, 6 }, { "xover_low", 60, 400 }, { "xover_high", 1500, 6000 }, { "output", -9, 3 } } },
    { "tone", { { "level", -40, -18 }, { "freq", 50, 5000 } } },
    { "noise", { { "level", -40, -18 }, { "colour", 0, 1 } } },
};

/** A random song with everything M6b piece 3 plays: clips cut, moved over
    each other, faded, looped, drawn on and turned up and down; slots set,
    blended, matched, bypassed and keyed; the master's own. */
juce::StringArray songOf (unsigned seed)
{
    std::mt19937 random (seed);
    const auto one = [&] (int n) { return (int) (random() % (unsigned) n); };
    const auto between = [&] (double from, double to, int places = 3) { return juce::String (from + (to - from) * (one (10001) / 10000.0), places); };
    juce::StringArray names;
    // Those that sound by themselves are rare: they play on for 20 s.
    const juce::StringArray plugins { "compressor", "limiter", "gate", "utility", "multiband", "compressor", "limiter", "gate", "utility", "multiband", one (8) == 0 ? "tone" : "gate",
                                      one (8) == 0 ? "noise" : "utility" };
    auto lines = anySong (random, plugins, names);
    // Most of the mutes and solos go, or a third of the songs are silent.
    for (int i = lines.size(); --i >= 0;)
        for (const char* quiet : { "mute ", "solo ", "track.active " })
            if (lines[i].startsWith (quiet) && one (3) > 0)
            {
                lines.remove (i);
                break;
            }
    const auto add = [&] (const juce::String& l) { lines.add (l); };
    const auto shape = [&] { return " --shape " + juce::StringArray { "linear", "convex", "concave", "s-curve" }[one (4)]; };

    for (const auto& n : names)
    {
        if (one (5) == 0)
            add ("insert.add " + n + " " + plugins[one (plugins.size())]);
        if (one (8) == 0)
            add ("mono " + n);
        if (! n.startsWith ("T"))
            continue;
        const auto clip = [&] { return n + "#" + juce::String (1 + one (3)); };
        for (int k = one (6); --k >= 0;)
            switch (one (14))
            {
                case 0: add ("clip.fade " + clip() + " in " + between (0.001, 0.3) + "s" + shape()); break;
                case 1: add ("clip.fade " + clip() + " out " + between (0.001, 0.3) + "s" + shape()); break;
                case 2: add ("clip.gain " + clip() + " " + between (-15, 6, 2)); break;
                case 3: add ("clip.line " + clip() + " 0s=" + between (-12, 6, 1) + " " + between (0.02, 0.15) + "s=" + between (-20, 6, 1) + " " + between (0.16, 0.5) + "s=" + between (-9, 3, 1)); break;
                case 4: add ("clip.duplicate " + clip() + " " + juce::String (1 + one (2))); break;
                case 5: case 6: add ("clip.move " + clip() + " " + between (0, 1.2, 4) + "s"); break;
                case 7: add ("clip.crossfade " + clip() + (one (2) == 0 ? " start " : " end ") + between (0.002, 0.15) + "s" + shape()); break;
                case 8: add ("clip.loop " + clip() + " " + between (1.1, 4, 2)); break;
                case 9: add ("clip.split " + clip() + " " + between (0.1, 0.9, 4) + "s"); break;
                case 10: add ("clip.trim " + clip() + (one (2) == 0 ? " start " : " end ") + between (0.05, 1.1, 4) + "s"); break;
                case 11: add ("clip.mute " + clip()); break;
                case 12:
                {
                    const auto at = 4800 + one (30000);
                    add ("clip.patch " + clip() + " " + juce::String (at) + "=" + between (-0.4, 0.4) + "," + juce::String (at + 5 + one (200)) + "=" + between (-0.4, 0.4));
                    break;
                }
                default:
                {
                    const auto at = 4800 + one (30000);
                    add ("clip.smooth " + clip() + " " + juce::String (at) + " " + juce::String (at + 20 + one (400)));
                    break;
                }
            }
    }
    if (one (3) == 0)
        add ("master.fader " + between (-12, 3, 1));
    if (one (6) == 0)
        add ("master.mono on");
    if (one (3) == 0)
        add ("insert.add master " + plugins[one (10)]);

    // How each slot is set.
    juce::StringArray strips (names);
    strips.add ("master");
    for (const auto& n : strips)
        for (int slot = 1; slot <= 2; ++slot)
        {
            juce::StringArray kinds;
            for (const auto& l : lines)
                if (l.startsWith ("insert.add " + n + " "))
                    kinds.add (l.fromLastOccurrenceOf (" ", false, false));
            if (n == "master")
                kinds.insert (0, "limiter"); // every song starts with one there, bypassed
            if (slot > kinds.size())
                break;
            const auto at = n + " " + juce::String (slot);
            const auto& all = knobs.at (kinds[slot - 1]);
            for (int k = one (4); --k >= 0;)
            {
                const auto& s = all[(size_t) one ((int) all.size())];
                add ("insert.set " + at + " " + s.id + " " + between (s.from, s.to, s.to - s.from <= 2.0 && s.from == 0.0 ? 0 : 2));
            }
            if (one (6) == 0)
                add ("insert.mix " + at + " " + between (0, 100, 1));
            if (one (8) == 0)
                add ("insert.match " + at + " on");
            if (one (12) == 0)
                add ("insert.delta " + at + " on");
            if (one (8) == 0)
                add ("insert.bypass " + at + (n == "master" ? " off" : " on"));
        }
    for (int k = one (3); --k >= 0;)
        add ("send.on " + names[one (names.size())] + " " + names[one (names.size())] + " off");
    return lines;
}

/** One song by both. */
struct Both
{
    /** How far apart, where first and last, and how many samples there are. */
    float off = 0;
    int from = -1, to = -1, frames = 0;
    float peak = 0;
    /** Milliseconds: Tracktion's with and without what it waits before the
        first sample, and ours with getting it ready and without. */
    double theirs = 0, theirsPlaying = 0, ours = 0, oursPlaying = 0;
    /** Lines the song wouldn't have. */
    int refused = 0;
    juce::String wrong;
};

/** With BL_KEEP, a folder: the song and Tracktion's render of it stay there,
    so `cargo run --release -p bl-project --example nulls <folder>` can
    compare ours again without it, in seconds. */
void keep (Song& s, const Hears& h, const juce::StringArray& lines, unsigned seed)
{
    const auto to = juce::SystemStats::getEnvironmentVariable ("BL_KEEP", {});
    const auto dir = juce::File (to).getChildFile (juce::String (seed));
    if (to.isEmpty() || seed == 0 || dir.exists()) // never over something that's there
        return;
    s.song->save_to_disk();
    s.dir.copyDirectoryTo (dir);
    dir.getChildFile ("lines.txt").replaceWithText (lines.joinIntoString ("\n"));
    juce::FileOutputStream out (dir.getChildFile ("theirs.f32"));
    for (size_t i = 0; i < h.l.size(); ++i)
    {
        out.writeFloat (h.l[i]);
        out.writeFloat (h.r[i]);
    }
}

/** `seed`: to be kept by, if songs are. */
Both both (Song& s, const juce::StringArray& lines, unsigned seed)
{
    Both b;
    Hears h;
    const auto t0 = now();
    hear (h, s.engine, *s.song, filesOf (s.song));
    b.theirs = now() - t0;
    b.theirsPlaying = h.last - h.first;
    keep (s, h, lines, seed);
    const auto t1 = now();
    try
    {
        const auto ours = s.song->mix_by_ours (0);
        b.ours = now() - t1;
        b.oursPlaying = ours.playing * 1000.0;
        if (ours.late > 0 || ours.missing > 0)
            b.wrong = juce::String ((juce::int64) ours.late) + " frames late, " + juce::String ((int) ours.missing) + " sounds missing";
        b.frames = (int) std::max (h.l.size(), (size_t) ours.left.size());
        const auto at = [] (const auto& x, int i) { return (size_t) i < x.size() ? x[(size_t) i] : 0.0f; };
        for (int i = 0; i < b.frames; ++i)
        {
            const auto off = juce::jmax (std::abs (at (h.l, i) - at (ours.left, i)), std::abs (at (h.r, i) - at (ours.right, i)));
            // What isn't a number is as wrong as it gets.
            b.off = off <= 1000.0f ? juce::jmax (b.off, off) : 1000.0f;
            b.peak = juce::jmax (b.peak, std::abs (at (h.l, i)), std::abs (at (h.r, i)));
            if (! (off < nothing))
                b.from = b.from < 0 ? i : b.from, b.to = i;
        }
    }
    catch (const std::exception& e) { b.wrong = e.what(); }
    if (b.wrong.isNotEmpty())
        b.off = 1000.0f;
    return b;
}

Both both (const juce::StringArray& lines, unsigned seed = 0)
{
    Song s { "click off" };
    int refused = 0;
    for (const auto& l : lines)
        refused += addLine (s, l) ? 0 : 1;
    auto b = both (s, lines, seed);
    b.refused = refused;
    return b;
}

/** Songs of every shape (BL_SONGS of them, from BL_SEED on), or the one in
    BL_SONG. */
void anySongs()
{
    run ("our engine plays any song as Tracktion does", []
    {
        if (const auto lines = songToPlayAgain(); ! lines.isEmpty())
        {
            const auto b = both (lines);
            std::cout << "  " << db (b.off) << " apart, from " << b.from << " to " << b.to << " of " << b.frames << " samples, peak " << db (b.peak) << ", " << b.refused << " lines refused " << b.wrong << "\n";
            CHECK (b.off < nothing);
            return;
        }
        const auto songs = fromEnvironment ("BL_SONGS", 12);
        const auto first = (unsigned) fromEnvironment ("BL_SEED", 1);
        const auto show = fromEnvironment ("BL_SHOW", 0) > 0;
        Both all;
        int silent = 0, lines = 0, slower = 0, slowerAll = 0;
        double sound = 0;
        juce::StringArray wrong;
        for (unsigned seed = first; seed < first + (unsigned) songs; ++seed)
        {
            const auto song = songOf (seed);
            const auto b = both (song, seed);
            all.off = juce::jmax (all.off, b.off);
            all.theirs += b.theirs;
            all.theirsPlaying += b.theirsPlaying;
            all.ours += b.ours;
            all.oursPlaying += b.oursPlaying;
            all.refused += b.refused;
            sound += b.frames / rate;
            lines += song.size();
            silent += b.peak < 1.0e-4f ? 1 : 0;
            slower += b.ours > b.theirsPlaying ? 1 : 0;
            slowerAll += b.frames > 0 && b.ours > b.theirs * perfSlack() ? 1 : 0;
            if (show || b.off >= nothing || (b.frames > 0 && b.ours > b.theirs * perfSlack()))
                std::cout << "  seed " << seed << ": " << db (b.off) << " apart, from " << b.from << " to " << b.to << " of " << b.frames << ", peak " << db (b.peak) << ", Tracktion " << b.theirs << " ms (" << b.theirsPlaying << "), ours " << b.ours << " " << b.wrong << "\n" << std::flush;
            if (b.off >= nothing)
                wrong.add ("  seed " + juce::String (seed) + ", " + db (b.off) + ": "
                           + (wrong.size() < 2 ? fewest (song, [] (const auto& l) { return both (l).off >= nothing; }) : song).joinIntoString ("; "));
        }
        std::cout << "  " << songs << " songs, " << sound << " s of sound, " << silent << " of them silent; " << all.refused << " of " << lines << " lines refused\n"
                  << "  the worst " << db (all.off) << " apart, " << wrong.size() << " wrong\n"
                  << "  Tracktion took " << all.theirs << " ms, " << all.theirsPlaying << " of them playing; ours " << all.ours << " ms, " << all.oursPlaying << " of them playing; "
                  << slower << " songs took ours longer than Tracktion played, " << slowerAll << " longer than its whole render\n";
        for (const auto& w : wrong)
            std::cout << w << "\n";
        CHECK (wrong.isEmpty());
        CHECK (slowerAll == 0);
        CHECK (silent <= songs / 4);
    });
}
/** What random songs seldom come to: every way a mute, a key, a late plugin
    and a route can be in each other's way. */
void oddCorners()
{
    run ("our engine plays odd routes, keys and mutes as Tracktion does", []
    {
        // One loud track, and one with a compressor that's never idle.
        const juce::String two ("+T0 0.80 0.00 48000; +T1 0.80 0.10 48000; insert.add T1 compressor; insert.set T1 1 threshold -45; insert.set T1 1 ratio 10; ");
        juce::String many;
        for (int i = 1; i <= 36; ++i)
            many << "track.add aux X" << i << "; send.set T0 X" << i << " -30; ";
        struct Corner { const char* what; juce::String song; };
        for (const auto& c : std::initializer_list<Corner> {
                 { "keyed by a track", two + "insert.sidechain T1 1 T0" },
                 { "keyed by a stack", "track.add stack S0; " + two + "track.move T0 --in S0; fader.set S0 -3; insert.sidechain T1 1 S0" },
                 { "keyed by a muted stack", "track.add stack S0; " + two + "track.move T0 --in S0; insert.sidechain T1 1 S0; mute S0" },
                 { "keyed by a late track", two + "insert.add T0 limiter; insert.sidechain T1 1 T0" },
                 { "keyed by a muted track that sends", "track.add aux X; " + two + "insert.sidechain T1 1 T0; send.set T0 X -3; mute T0" },
                 { "the same, bypassed", "track.add aux X; " + two + "insert.sidechain T1 1 T0; send.set T0 X -3; mute T0; insert.bypass T1 1 on" },
                 { "keyed by a track in a muted stack", "track.add stack S0; " + two + "track.move T0 --in S0; insert.sidechain T1 1 T0; mute S0" },
                 { "a folder that sends", "track.add folder F; track.add aux X; insert.add X limiter; " + two + "track.move T0 --in F; send.set F X -3; fader.set X -4" },
                 { "the same, muted", "track.add folder F; track.add aux X; " + two + "track.move T0 --in F; send.set F X -3; mute F" },
                 { "a stack that sends, into a muted bus", "track.add stack S0; track.add aux X; track.add aux Y; " + two + "track.move T0 --in S0; track.output S0 X; mute X; send.set S0 Y -3; send.set T0 Y -6" },
                 { "a track that sends, into a bus in a muted stack", "track.add stack S0; track.add aux X; track.add aux Y; " + two + "track.move X --in S0; track.output T0 X; mute S0; send.set T0 Y -6" },
                 { "a track that sends, into a bus that's off", "track.add aux X; track.add aux Y; " + two + "track.output T0 X; send.set T0 Y -6; track.active X off" },
                 { "busses of busses, all late", "track.add aux X; track.add aux Y; track.add aux Z; " + two + "insert.add X limiter; insert.add Y limiter; track.output T0 X; track.output X Y; send.set Y Z -3; track.output T1 Z; send.set T1 X -9 --pre" },
                 { "more busses than there are", two + many },
                 { "a late master", two + "insert.bypass master 1 off; insert.add master compressor; insert.add master limiter; insert.match master 2 on" },
             })
        {
            auto lines = juce::StringArray::fromTokens (c.song, ";", "");
            lines.trim();
            lines.removeEmptyStrings();
            const auto b = both (lines);
            if (b.off >= nothing || b.peak < 0.01f)
                std::cout << "  " << c.what << ": " << db (b.off) << " apart, from " << b.from << " to " << b.to << ", peak " << db (b.peak) << " " << b.wrong << "\n";
            CHECK (b.off < nothing && b.peak >= 0.01f);
        }
    });
}

/** A band of `tracks`, eight to a stack, all sent to one bus, `seconds` long;
    `plugins` on every track. */
void band (Song& s, int tracks, double seconds, const juce::StringArray& plugins)
{
    s.track ("First", seconds);
    const auto file = juce::String (s.song->clips()[0].asset.c_str());
    s.run ("track.add aux Room");
    s.run ("insert.add Room utility");
    for (int i = 0; i < tracks; ++i)
    {
        const auto n = "B" + juce::String (i), stack = "Stack" + juce::String (i / 8);
        if (i % 8 == 0)
        {
            s.run ("track.add stack " + stack);
            if (! plugins.isEmpty())
                s.run ("insert.add " + stack + " compressor");
        }
        s.run ("track.add audio " + n + " --in " + stack);
        s.run ("clip.add " + n + " " + file + " 0s " + juce::String (seconds) + "s --offset " + juce::String (i * 0.01) + "s");
        for (const auto& p : plugins)
            s.run ("insert.add " + n + " " + p);
        s.run ("fader.set " + n + " -" + juce::String (20 + i % 9));
        s.run ("send.set " + n + " Room -12");
    }
}

void bigSongs()
{
    // Where everything takes ten times as long (CI, a Debug build), a tenth of it.
    const bool all = perfSlack() <= 1.0;
    const juce::StringArray none, two { "compressor", "limiter" };
    struct Big { const char* what; int tracks; double seconds; juce::StringArray plugins; };
    for (const auto& big : { Big { "64 tracks", 64, 30, none }, Big { "64 tracks with two plugins", 64, 10, two }, Big { "512 tracks", 512, 10, none } })
        run (("budget: our engine renders " + juce::String (big.what) + " as fast as Tracktion").toRawUTF8(), [&]
        {
            Song s { "click off" };
            const auto tracks = all ? big.tracks : big.tracks / 4;
            const auto seconds = all ? big.seconds : 1.0;
            band (s, tracks, seconds, big.plugins);
            // The middle of three of each, one after the other.
            std::vector<double> theirs, ours;
            float off = 0;
            for (int k = 0; k < (all ? 3 : 1); ++k)
            {
                const auto b = both (s, {}, 0);
                theirs.push_back (b.theirsPlaying);
                ours.push_back (b.ours);
                off = juce::jmax (off, b.off);
            }
            std::sort (theirs.begin(), theirs.end());
            std::sort (ours.begin(), ours.end());
            const auto middle = theirs.size() / 2;
            std::cout << "  " << seconds << " s of " << tracks << " tracks: Tracktion plays it in " << theirs[middle] << " ms, ours reads and plays it in " << ours[middle] << ", " << db (off) << " apart\n";
            CHECK (off < nothing);
            CHECK (ours[middle] <= theirs[middle] * perfSlack());
        });
}
} // namespace

void ourEngineTests()
{
    oddCorners();
    anySongs();
    if (fromEnvironment ("BL_BUDGET", 0) > 0)
        bigSongs();
}
