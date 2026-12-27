// Bounce in place and freezes (SongPrint): the song sounds the same with the
// bounce in place of what it was made from, and nothing waits for it.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "Rendering.h"
#include "Stage.h"

namespace
{
/** -120 dB: M6's exit test. */
constexpr float nothing = 1.0e-6f;

juce::String db (float x) { return juce::String (juce::Decibels::gainToDecibels (x, -200.0f), 1) + " dB"; }

/** A song in a folder, with the engine to render it. */
struct Song
{
    juce::File dir = juce::File::createTempFile ("bouncing");
    te::Engine engine { std::make_unique<bl::EngineSettings> ("BacklineTests"), nullptr, std::make_unique<HeadlessBehaviour>() };
    rust::Box<bl::Project> song;

    explicit Song (std::initializer_list<const char*> lines = {}) : song (made())
    {
        bl::registerBuiltInPlugins (engine);
        for (const char* l : lines)
            run (l);
    }
    ~Song()
    {
        song->close_session();
        dir.deleteRecursively();
    }
    rust::Box<bl::Project> made()
    {
        dir.createDirectory();
        return bl::project_create_at (bl::toRust (dir.getChildFile ("Song.backline").getFullPathName()), "Song");
    }

    void run (const juce::String& line)
    {
        song->run_command (bl::toRust (line), 0);
    }
    bool can (const juce::String& line)
    {
        try { run (line); return true; }
        catch (const std::exception&) { return false; }
    }
    juce::String id (const juce::String& name) { return bl::toJuce (song->nodes()[(size_t) nodeIndex (*song, name.toRawUTF8())].id); }

    /** A track that plays `seconds` of a sound of its own from `at`. */
    void track (const juce::String& name, double seconds, double at = 0, double fileRate = rate)
    {
        const auto f = dir.getChildFile (name + ".wav");
        juce::WavAudioFormat wav;
        juce::Random random (name.hashCode());
        {
            std::unique_ptr<juce::AudioFormatWriter> w (wav.createWriterFor (new juce::FileOutputStream (f), fileRate, 2, 24, {}, 0));
            juce::AudioBuffer<float> b (2, (int) (seconds * fileRate));
            const auto hz = 80.0 + random.nextInt (900);
            for (int c = 0; c < 2; ++c)
                for (int i = 0; i < b.getNumSamples(); ++i)
                    b.setSample (c, i, 0.15f * (float) std::sin (i * hz * juce::MathConstants<double>::twoPi / fileRate) + 0.05f * (random.nextFloat() - 0.5f));
            w->writeFromAudioSampleBuffer (b, 0, b.getNumSamples());
        }
        if (nodeIndex (*song, name.toRawUTF8()) < 0)
            run ("track.add audio " + name);
        song->import_audio (bl::toRust (id (name)), bl::toRust (f.getFullPathName()), (int64_t) (at * rate));
    }

    juce::AudioBuffer<float> mix() { return mixOf (engine, *song, filesOf (song)); }
    bl::SongPrint::Result bounce (const juce::String& name) { return print (engine, song, jobFor (*song, name, false)); }
    bl::SongPrint::Result freeze (const juce::String& name) { return print (engine, song, jobFor (*song, name, true)); }
    bl::BridgePrintJob range (const juce::String& name, double from, double to)
    {
        auto j = jobFor (*song, name, false);
        j.range = true;
        j.from = (int64_t) (from * rate);
        j.to = (int64_t) (to * rate);
        return j;
    }
    /** Files left over from prints. */
    int leftOver() const
    {
        return dir.getChildFile ("Song.backline").getNumberOfChildFiles (juce::File::findFiles, "print-*")
               + dir.getChildFile ("Song.backline").findChildFiles (juce::File::findFiles, true, "print-*").size();
    }
};

/** Everything the exit test asks for, in one song. */
void full (Song& s)
{
    s.run ("click off");
    s.track ("Kick", 3.0, 0.3);
    s.track ("Snare", 2.0, 1.013, 44100.0); // at another rate
    s.track ("Hat", 2.5, 0.0);
    s.track ("Vox", 3.5, 0.7);
    for (const char* l : { "track.add stack Drums", "track.move Kick --in Drums", "track.move Snare --in Drums", "track.move Hat --in Drums",
                           "track.add aux Room", "insert.add Room delay", "track.add instrument Keys", "instrument.set Keys synth",
                           "clip.new Keys 0.5s 2s", "note.add Keys#1 60 1 1", "note.add Keys#1 67 2 1.5",
                           "insert.add Kick compressor", "insert.add Kick limiter", "insert.add Vox eq", "insert.add Vox limiter", "insert.add Vox delay",
                           "insert.add Drums compressor", "insert.add Drums limiter", "insert.add Keys delay",
                           "send.set Kick Room -9", "send.set Snare Room -4 --pre", "send.set Vox Room -6", "send.set Drums Room -15",
                           "mute Hat", "fader.set Vox -7", "pan.set Vox L30", "fader.set Drums -3", "pan.set Drums R20", "fader.set Kick -2",
                           "auto.draw Vox fader 0.8s=-20,2s=-3,3s=-9", "auto.draw Vox pan 0.8s=L60,3s=R60", "auto.draw Vox send:Room 1s=-30,2s=-6",
                           "auto.draw Drums fader 0.5s=-9,2.5s=0", "auto.draw Kick fader 0.5s=0,2s=-12",
                           "tempo.add 2.1 90 --ramp", "tempo.add 3.1 150" })
        s.run (l);
}

/** Bounce it, and see that the song sounds as it did. */
void same (Song& s, const juce::AudioBuffer<float>& before, const juce::String& what, const bl::BridgePrintJob& job)
{
    const auto r = print (s.engine, s.song, job);
    CHECK (! r.failed);
    const auto after = s.mix();
    const auto off = farthest (before, after);
    if (off >= nothing) // where, to look for it
    {
        int first = -1, last = 0, many = 0;
        for (int i = 0; i < juce::jmin (before.getNumSamples(), after.getNumSamples()); ++i)
            if (std::abs (before.getSample (0, i) - after.getSample (0, i)) >= nothing)
                last = i, ++many, first = first < 0 ? i : first;
        std::cout << "  " << many << " samples off, from " << first << " to " << last << "\n";
    }
    std::cout << "  " << what << ": " << r.said << " " << db (off) << " apart\n";
    CHECK (off < nothing);
    CHECK (s.leftOver() == 0);
}
} // namespace

static void theSame()
{
    run ("the song before and after a bounce nulls, whatever is bounced", []
    {
        Song s;
        full (s);
        const auto before = s.mix();
        CHECK (peakOf (before) > 0.1f);
        for (const char* name : { "Kick", "Snare", "Vox", "Keys", "Room", "Drums" })
        {
            same (s, before, name, jobFor (*s.song, name, false));
            s.run ("undo");
            CHECK (farthest (before, s.mix()) == 0.0f);
        }
        // All of it, one after the other, and a bounce of a bounce.
        for (const char* name : { "Drums", "Keys", "Vox", "Vox (bounced)", "Drums (bounced)", "Room" })
            same (s, before, juce::String ("and ") + name, jobFor (*s.song, name, false));
    });

    run ("clips and a stretch of time null too", []
    {
        Song s { "click off" };
        s.track ("A", 2.0, 0.21);
        s.track ("B", 2.0, 1.0, 44100.0);
        for (const char* l : { "track.add stack S", "track.move A --in S", "track.move B --in S", "track.add aux Room", "insert.add Room delay",
                               "send.set A Room -8", "insert.add A eq", "insert.set A 1 midGain1 6", "insert.add S delay", "clip.split A#1 1s", "fader.set A -5",
                               "clip.fade A#1 in 0.1s", "clip.gain A#2 -4", "auto.draw A fader 0.5s=-9,2s=0", "tempo.add 2.1 90 --ramp" })
            s.run (l);
        const auto before = s.mix();
        for (const auto& [what, job] : std::initializer_list<std::pair<const char*, bl::BridgePrintJob>> {
                 { "a stretch of a track", s.range ("A", 0.5, 1.7) }, { "of a stack", s.range ("S", 0.9001, 1.8) }, { "from the start", s.range ("S", -5, 0.7) } })
        {
            same (s, before, what, job);
            s.run ("undo");
        }
        bl::BridgePrintJob clips {};
        // The third clip in the song: A's second.
        const auto ids = juce::StringArray::fromTokens (bl::toJuce (s.song->snapshot_json()).replace ("ClipId(", "\x01"), "\x01", {});
        CHECK (ids.size() == 4);
        clips.clips.push_back (rust::String (ids[2].fromFirstOccurrenceOf ("\"", false, false).upToFirstOccurrenceOf ("\"", false, false).toStdString()));
        same (s, before, "one clip", clips);
    });

    run ("a muted track in a bounced stack stays silent, and a solo counts", []
    {
        Song s { "click off" };
        s.track ("A", 1.0);
        s.track ("B", 1.0);
        s.track ("C", 1.0);
        for (const char* l : { "track.add stack S", "track.move A --in S", "track.move B --in S" })
            s.run (l);
        const auto all = s.mix();
        for (const char* l : { "mute A", "solo A", "solo C", "solo S" })
        {
            s.run (l);
            const auto before = s.mix();
            CHECK (farthest (all, before) > 0.01f && peakOf (before) > 0.01f);
            same (s, before, l, jobFor (*s.song, "S", false));
            s.run ("undo");
            s.run ("undo");
        }
        // Silent for now, it's bounced all the same, and heard again later.
        s.run ("mute S");
        CHECK (! s.bounce ("S").failed);
        s.run ("mute \"S (bounced)\" off");
        CHECK (farthest (all, s.mix()) < nothing);
    });

    run ("a stack in a folder in a stack is heard, and bounces", []
    {
        Song s { "click off" };
        s.track ("A", 1.0);
        const auto alone = s.mix();
        for (const char* l : { "track.add stack In", "track.add folder Mid", "track.add folder Mid2", "track.add stack Out",
                               "track.move A --in In", "track.move In --in Mid2", "track.move Mid2 --in Mid", "track.move Mid --in Out" })
            s.run (l);
        CHECK (peakOf (alone) > 0.01f && farthest (alone, s.mix()) < nothing);
        s.run ("mute Mid");
        CHECK (peakOf (s.mix()) == 0.0f);
        s.run ("undo");
        same (s, alone, "the folder in it", jobFor (*s.song, "Mid", false));
    });

    run ("what's sent to a stack is heard, also with nothing in it, and bounces", []
    {
        for (const char* inside : { "", "track.add audio Silent --in Out", "track.add folder F --in Out", "track.add stack E --in Out" })
        {
            Song s { "click off", "track.add stack Out" };
            s.track ("A", 1.0);
            const auto alone = s.mix();
            if (*inside != 0)
                s.run (inside);
            s.run ("send.set A Out 0");
            const auto twice = s.mix();
            std::cout << "  \"" << inside << "\": " << peakOf (alone) << " alone, " << peakOf (twice) << " sent\n";
            CHECK (peakOf (twice) > 1.9f * peakOf (alone));
            // Its own bounce, and then what it's sent to.
            same (s, twice, "the track", jobFor (*s.song, "A", false));
        }
    });

    run ("a frozen track or stack sounds the same, and its fader and sends still play", []
    {
        Song s;
        full (s);
        const auto before = s.mix();
        for (const char* name : { "Vox", "Kick", "Drums", "Keys" })
        {
            const auto r = s.freeze (name);
            const auto off = farthest (before, s.mix());
            std::cout << "  " << r.said << " " << db (off) << " apart\n";
            CHECK (! r.failed && off < nothing);
        }
        // One that nothing plays out of is one sound.
        for (const char* t : { "Kick", "Snare", "Hat" })
            s.can (juce::String ("send.remove ") + t + " Room");
        const auto alone = s.mix();
        const auto r = s.freeze ("Drums");
        const auto off = farthest (alone, s.mix());
        std::cout << "  " << r.said << " " << db (off) << " apart\n";
        CHECK (! r.failed && r.said.contains ("Froze \"Drums\"") && off < nothing);
        s.run ("fader.set Drums -40");
        s.run ("auto.on Drums fader off");
        CHECK (farthest (alone, s.mix()) > 0.01f);
        s.run ("undo");
        s.run ("undo");
        // Out of date once something in it changes; then it plays live.
        s.run ("mute Kick");
        const auto muted = s.mix();
        s.run ("track.unfreeze Drums");
        CHECK (farthest (muted, s.mix()) < nothing && farthest (muted, alone) > 0.01f);
    });

    run ("the window's plugin settings are in a bounce, a freeze and an export", []
    {
        // The engine's EQ stands in for an installed plugin (ADR-0006).
        Song s { "click off", "track.add audio A", "insert.add A eq" };
        s.track ("A", 1.0);
        auto edit = bl::createBindableEdit (s.engine);
        bl::EditBinder b (*edit);
        b.keepEngineEffectStates = true;
        b.rebuild (*s.song, filesOf (s.song));
        const auto node = s.id ("A");
        auto* eq = b.keptPlugin (node, 0);
        CHECK (eq != nullptr);
        if (eq == nullptr)
            return;
        eq->state.setProperty ("midGain1", -18.0, nullptr);
        eq->state.setProperty ("midFreq1", 400.0, nullptr);
        for (const auto& k : b.collectPluginStates())
            s.song->save_plugin_state (bl::toRust (k.nodeId), k.slot, rust::Slice<const uint8_t> ((const uint8_t*) k.bytes.getData(), k.bytes.getSize()));
        const auto peak = [&] (bool states)
        {
            Hears h;
            bl::SongRender r (s.engine, s.song->engine_song_kept (*bl::engine_song_blank()),
                              { filesOf (s.song), states ? bl::stateLoaderFor (*s.song) : bl::EditBinder::StateLoader(), true }, h);
            CHECK (waitFor ([&] { return r.isDone(); }));
            float p = 0;
            for (const auto v : h.l)
                p = juce::jmax (p, std::abs (v));
            return p;
        };
        const auto fresh = peak (false), kept = peak (true);
        std::cout << "  " << fresh << " at its default, " << kept << " as it's set\n";
        CHECK (fresh > 0.05f && std::abs (kept - fresh) > 0.01f);
    });
}

/** Any stacks, routes, mutes and solos, any part of it bounced. */
/** A random song and what's done to it, as lines: tracks ("+T0 0.4 0.1
    44100": how long, from when, at which rate), commands, then what's
    bounced ("!bounce S0", "!freeze T1", "!part S0 0.25"). */
static juce::StringArray songOf (unsigned seed)
{
    std::mt19937 random (seed);
    const auto one = [&] (int n) { return (int) (random() % (unsigned) n); };
    // A part of a compressed track isn't compressed as all of it is.
    const bool even = one (2) == 0;
    juce::StringArray lines, names;
    const auto tracks = 2 + one (4), stacks = one (4), busses = one (3);
    for (int i = 0; i < stacks; ++i)
    {
        names.add ("S" + juce::String (i));
        lines.add ("track.add " + juce::String (one (3) == 0 ? "folder " : "stack ") + names[i]);
    }
    for (int i = 0; i < busses; ++i)
    {
        names.add ("X" + juce::String (i));
        lines.add ("track.add aux X" + juce::String (i));
    }
    for (int i = 0; i < tracks; ++i)
    {
        names.add ("T" + juce::String (i));
        const auto length = 0.3 + 0.1 * one (6), start = 0.05 * one (9);
        lines.add ("+T" + juce::String (i) + " " + juce::String (length, 2) + " " + juce::String (start, 2) + " " + (one (4) == 0 ? "44100" : "48000"));
    }
    const auto any = [&] { return names[one (names.size())]; };
    for (const auto& n : names)
    {
        if (stacks > 0 && one (3) > 0)
            lines.add ("track.move " + n + " --in S" + juce::String (one (stacks)));
        if (one (2) == 0)
            lines.add ("insert.add " + n + " " + juce::StringArray { "delay", "eq", "compressor", "limiter", "gate" }[one (even ? 2 : 5)]);
        lines.add ("fader.set " + n + " -" + juce::String (one (12)));
        if (one (3) == 0)
            lines.add ("pan.set " + n + " L" + juce::String (one (90)));
    }
    for (int i = 0; i < 4 + busses * 3; ++i)
    {
        const auto a = any(), b = any();
        switch (one (8))
        {
            case 0: lines.add ("mute " + a); break;
            case 1: lines.add ("solo " + a); break;
            case 2: lines.add ("track.output " + a + " " + b); break;
            case 3: lines.add ("insert.sidechain " + a + " 1 " + b); break;
            case 4: lines.add ("track.active " + a + " off"); break;
            case 5: lines.add ("auto.draw " + a + " fader 0.1s=-9,0.5s=0"); break;
            default: lines.add ("send.set " + a + " " + b + " -" + juce::String (one (12)) + (one (2) == 0 ? " --pre" : "")); break;
        }
    }
    for (int go = 0; go < 2; ++go)
    {
        const auto what = any();
        const auto from = 0.05 * one (12);
        lines.add (one (3) == 0 ? "!freeze " + what : even && one (2) == 0 ? "!part " + what + " " + juce::String (from, 2) : "!bounce " + what);
    }
    return lines;
}

/** The farthest any of its bounces is from the song before them. */
struct Played { float off = 0; int bounced = 0, refused = 0, from = 0, to = 0; };
static Played play (const juce::StringArray& lines)
{
    Song s { "click off" };
    Played p;
    std::optional<juce::AudioBuffer<float>> before;
    for (const auto& l : lines)
    {
        const auto w = juce::StringArray::fromTokens (l.substring (1), " ", "");
        if (l.startsWith ("+"))
            s.track (w[0], w[1].getDoubleValue(), w[2].getDoubleValue(), w[3].getDoubleValue());
        else if (! l.startsWith ("!"))
            s.can (l);
        else
        {
            if (! before.has_value())
                before = s.mix();
            const auto from = w[2].getDoubleValue();
            const auto r = w[0] == "freeze" ? s.freeze (w[1]) : w[0] == "part" ? print (s.engine, s.song, s.range (w[1], from, from + 0.3)) : s.bounce (w[1]);
            ++(r.failed ? p.refused : p.bounced);
            if (r.failed)
                continue;
            const auto after = s.mix();
            p.off = juce::jmax (p.off, farthest (*before, after));
            if (p.off < nothing)
                continue;
            const auto at = [] (const juce::AudioBuffer<float>& b, int i) { return i < b.getNumSamples() ? b.getSample (0, i) : 0.0f; };
            p.from = p.to = -1;
            for (int i = 0; i < juce::jmax (before->getNumSamples(), after.getNumSamples()); ++i)
                if (std::abs (at (*before, i) - at (after, i)) >= nothing)
                    p.from = p.from < 0 ? i : p.from, p.to = i;
            break;
        }
    }
    return p;
}

/** The same going wrong with as few lines as it takes. */
static juce::StringArray fewest (juce::StringArray lines)
{
    // Many at once first: most of a song has nothing to do with it.
    for (int many = lines.size() / 2; many > 0;)
    {
        bool less = false;
        for (int i = lines.size() - many; i > -many; i -= many)
        {
            auto fewer = lines;
            fewer.removeRange (juce::jmax (0, i), many + juce::jmin (0, i));
            if (play (fewer).off >= nothing)
            {
                lines = fewer;
                less = true;
            }
        }
        if (! less || many > 1)
            many /= 2;
    }
    return lines;
}

/** Songs of every shape (BL_SONGS of them, from BL_SEED on): stacks in
    stacks, routes, sends, keys, solos and mutes, bounced twice. */
static void anySong()
{
    run ("any song sounds the same after any bounce", []
    {
        const auto songs = fromEnvironment ("BL_SONGS", 12);
        const auto first = (unsigned) fromEnvironment ("BL_SEED", 1);
        Played all;
        juce::StringArray wrong;
        // Or one that was printed here: BL_SONG="+T0 0.40 0.00 48000; !bounce T0".
        if (const auto song = juce::SystemStats::getEnvironmentVariable ("BL_SONG", {}); song.isNotEmpty())
        {
            auto lines = juce::StringArray::fromTokens (song, ";", "");
            lines.trim();
            const auto p = play (lines);
            std::cout << "  " << db (p.off) << ", from " << p.from << " to " << p.to << " samples\n";
            CHECK (p.off < nothing);
            return;
        }
        for (unsigned seed = first; seed < first + (unsigned) songs; ++seed)
        {
            const auto lines = songOf (seed);
            const auto p = play (lines);
            all.off = juce::jmax (all.off, p.off);
            all.bounced += p.bounced;
            all.refused += p.refused;
            if (p.off >= nothing)
                std::cout << "  seed " << seed << " is wrong: " << lines.joinIntoString ("; ") << "\n" << std::flush;
            if (p.off >= nothing)
                wrong.add ("  seed " + juce::String (seed) + ", " + db (p.off) + ": " + (wrong.size() < 2 ? fewest (lines) : lines).joinIntoString ("; "));
        }
        std::cout << "  " << songs << " songs, " << all.bounced << " bounced or frozen, " << all.refused << " refused, the worst " << db (all.off) << " apart, " << wrong.size() << " wrong\n";
        for (const auto& w : wrong)
            std::cout << w << "\n";
        CHECK (all.bounced > songs / 2 && wrong.isEmpty());
    });
}

/** What the song is made of, in words: the same before and after something
    that must leave it alone. */
static juce::String whatsIn (const bl::Project& song)
{
    juce::String all;
    for (const auto& n : song.nodes())
        all << bl::toJuce (n.id) << " " << bl::toJuce (n.name) << " " << (n.active ? "on " : "off ") << n.fader_db << "; ";
    return all << (int) song.versions().size();
}

static double since (double t0) { return juce::Time::getMillisecondCounterHiRes() - t0; }
static double nowHiRes()        { return juce::Time::getMillisecondCounterHiRes(); }

static void inTheWay()
{
    run ("a bounce given up at any point answers at once and leaves nothing", []
    {
        Song s;
        full (s);
        s.can ("clip.warp Vox#1 on"); // waits for its good copy, too
        const auto was = whatsIn (*s.song);
        juce::Random random (7);
        double slowest = 0, whole = 0;
        for (int i = 0; i < 40; ++i)
        {
            const auto job = jobFor (*s.song, i % 2 == 0 ? "Drums" : "Vox", i % 5 == 4);
            auto p = std::make_unique<bl::SongPrint> (s.engine, s.song->start_printing (job), bl::SongRender::From { filesOf (s.song), bl::stateLoaderFor (*s.song) });
            const auto t0 = nowHiRes();
            // The first goes all the way, to know how long that is.
            const auto until = i == 0 ? 60000.0 * perfSlack() : random.nextDouble() * whole;
            while (! p->follow (*s.song) && since (t0) < until)
                juce::MessageManager::getInstance()->runDispatchLoopUntil (1);
            whole = i == 0 ? since (t0) : whole;
            const auto t1 = nowHiRes();
            p = nullptr;
            slowest = juce::jmax (slowest, since (t1));
            CHECK (s.leftOver() == 0 && whatsIn (*s.song) == was);
        }
        std::cout << "  40 given up within " << whole << " ms, the slowest answer " << slowest << " ms\n";
        CHECK (slowest < 200.0 * perfSlack());
        CHECK (! s.bounce ("Drums").failed);
    });

    run ("a bounce waits for a take and then sounds the same", []
    {
        Song s { "click off" };
        s.track ("A", 20.0);
        s.run ("insert.add A compressor");
        const auto before = s.mix();
        bl::SongPrint p (s.engine, s.song->start_printing (jobFor (*s.song, "A", false)), { filesOf (s.song), bl::stateLoaderFor (*s.song) });
        p.setPaused (true);
        for (int i = 0; i < 50; ++i)
        {
            CHECK (! p.follow (*s.song));
            juce::MessageManager::getInstance()->runDispatchLoopUntil (2);
        }
        CHECK (p.getProgress() == 0.0f);
        p.setPaused (false);
        CHECK (waitFor ([&] { p.follow (*s.song); return p.getProgress() > 0.0f; }));
        p.setPaused (true);
        juce::MessageManager::getInstance()->runDispatchLoopUntil (20);
        const auto there = p.getProgress();
        juce::MessageManager::getInstance()->runDispatchLoopUntil (100);
        CHECK (p.getProgress() == there); // or it ended before it could wait
        p.setPaused (false);
        CHECK (waitFor ([&] { return p.follow (*s.song); }));
        CHECK (! p.finish (*s.song, 1).failed && farthest (before, s.mix()) < nothing);
    });

    run ("a song that's closed, changed or locked while it's bounced stays whole", []
    {
        Song s { "click off" };
        s.track ("A", 8.0);
        s.track ("B", 8.0);
        const auto from = [&] { return bl::SongRender::From { filesOf (s.song), bl::stateLoaderFor (*s.song) }; };

        // What it was made from has changed: it would undo that.
        {
            bl::SongPrint p (s.engine, s.song->start_printing (jobFor (*s.song, "A", false)), from());
            CHECK (waitFor ([&] { return p.follow (*s.song); }));
            s.run ("insert.add A eq");
            const auto was = whatsIn (*s.song);
            const auto r = p.finish (*s.song, 1);
            std::cout << "  changed: " << r.said << "\n";
            CHECK (r.failed && whatsIn (*s.song) == was && s.leftOver() == 0);
        }
        // A track beside it may change.
        {
            bl::SongPrint p (s.engine, s.song->start_printing (jobFor (*s.song, "A", false)), from());
            CHECK (waitFor ([&] { return p.follow (*s.song); }));
            s.run ("fader.set B -3");
            CHECK (! p.finish (*s.song, 1).failed);
            s.run ("undo");
        }
        // Not even written to, or gone half way.
        const auto folder = s.dir.getChildFile ("Song.backline");
        const auto was = whatsIn (*s.song);
        for (const bool early : { true, false })
        {
            juce::String said;
            juce::Array<juce::File> dirs { folder };
            dirs.addArray (folder.findChildFiles (juce::File::findDirectories, true));
            const auto lock = [&] (bool on) { for (auto& d : dirs) d.setReadOnly (on, false); };
            try
            {
                if (early)
                    lock (true);
                bl::SongPrint p (s.engine, s.song->start_printing (jobFor (*s.song, "A", false)), from());
                CHECK (waitFor ([&] { return p.follow (*s.song); }));
                lock (true);
                const auto r = p.finish (*s.song, 1);
                said = r.said;
                CHECK (r.failed);
            }
            catch (const std::exception& e) { said = juce::String::fromUTF8 (e.what()); }
            lock (false);
            std::cout << "  read-only: " << said << "\n";
            CHECK (said.isNotEmpty() && whatsIn (*s.song) == was);
        }

        // Closed in the middle, and opened again.
        {
            bl::SongPrint p (s.engine, s.song->start_printing (jobFor (*s.song, "A", false)), from());
            waitFor ([&] { p.follow (*s.song); return p.getProgress() > 0.0f; });
        }
        s.song->close_session();
        s.song = bl::project_new();
        s.song = bl::project_open_at (bl::toRust (folder.getFullPathName()));
        CHECK (whatsIn (*s.song) == was && s.leftOver() == 0);
        CHECK (! s.bounce ("A").failed);
    });

    run ("nothing to bounce is said, not made", []
    {
        Song s { "click off", "track.add stack Empty", "track.add audio None", "track.add folder F", "track.move None --in F" };
        s.track ("A", 1.0);
        const auto was = whatsIn (*s.song);
        for (const char* name : { "Empty", "None", "F", "No such track" })
        {
            const auto r = s.bounce (name);
            std::cout << "  " << name << ": " << r.said << "\n";
            CHECK (r.failed && r.said.isNotEmpty());
        }
        for (const auto& j : { s.range ("A", 0.5, 0.5), s.range ("A", 5.0, 6.0), s.range ("A", 0.8, 0.2), s.range ("A", -5.0, -1.0) })
            CHECK (print (s.engine, s.song, j).failed);
        CHECK (whatsIn (*s.song) == was && s.leftOver() == 0);
        // Silence itself: a clip turned all the way down.
        s.can ("clip.gain A#1 -120");
        const auto before = s.mix();
        const auto r = s.bounce ("A");
        std::cout << "  silence: " << r.said << "\n";
        CHECK (farthest (before, s.mix()) < nothing && s.leftOver() == 0);
    });
}

static void howFast()
{
    run ("budget: a stack of 16 plain tracks bounces 10 times as fast as it plays, and the window goes on", []
    {
        Song s { "click off", "track.add stack All" };
        for (int i = 0; i < 16; ++i)
        {
            const auto name = "T" + juce::String (i);
            s.track (name, 60.0);
            s.run ("track.move " + name + " --in All");
        }
        const auto t0 = nowHiRes();
        bl::SongPrint p (s.engine, s.song->start_printing (jobFor (*s.song, "All", false)), { filesOf (s.song), bl::stateLoaderFor (*s.song) });
        double held = since (t0);
        for (bool done = false; ! done;)
        {
            const auto t = nowHiRes();
            done = p.follow (*s.song);
            held = juce::jmax (held, since (t));
            juce::Thread::sleep (1);
        }
        const auto t = nowHiRes();
        CHECK (! p.finish (*s.song, 1).failed);
        const auto last = since (t), took = since (t0);
        std::cout << "  a minute in " << took / 1000.0 << " s, " << 60000.0 / took << " times as fast as playing it; the window waited " << held << " ms at most, " << last << " ms at the end\n";
        CHECK (took < 6000.0 * perfSlack());
        CHECK (juce::jmax (held, last) < 50.0 * perfSlack());
    });
}

void bouncingTests()
{
    theSame();
    inTheWay();
    howFast();
    anySong();
}
