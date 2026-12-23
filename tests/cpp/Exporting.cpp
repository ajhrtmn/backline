// Exporting the song (SongExport): the file is what you hear, and what you
// do meanwhile neither gets into it nor stops for it.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "SongExport.h"
#include "Stage.h"

namespace
{
/** A folder for the files, and one export at a time into it. */
struct Exports
{
    explicit Exports (Stage& from) : s (from) { dir.createDirectory(); }
    ~Exports()
    {
        e = nullptr;
        dir.deleteRecursively();
    }

    void begin (const juce::String& name = "Song.wav", const bl::EditBinder::AssetResolver& files = {})
    {
        e = std::make_unique<bl::SongExport> (s.engine, *s.song, files ? files : s.files(),
                                              s.song->start_export (bl::toRust (dir.getChildFile (name).getFullPathName()), true, "2026-12-23", "12:00:00"));
    }
    bl::SongExport::Result end()
    {
        for (const auto t0 = nowMs(); ! e->isDone() && nowMs() - t0 < 60000.0;)
            juce::MessageManager::getInstance()->runDispatchLoopUntil (2);
        CHECK (e->isDone());
        auto r = e->finish();
        e = nullptr;
        return r;
    }
    /** All of it: the file's sound. */
    juce::AudioBuffer<float> all (const juce::String& name = "Song.wav")
    {
        begin (name);
        const auto r = end();
        CHECK (! r.failed);
        said = r.said;
        return read (name);
    }
    juce::AudioBuffer<float> read (const juce::String& name = "Song.wav")
    {
        juce::WavAudioFormat wav;
        const auto f = dir.getChildFile (name);
        std::unique_ptr<juce::AudioFormatReader> r (f.existsAsFile() ? wav.createReaderFor (f.createInputStream().release(), true) : nullptr);
        CHECK (r != nullptr && r->numChannels == 2 && r->bitsPerSample == 24);
        juce::AudioBuffer<float> b (2, r != nullptr ? (int) r->lengthInSamples : 0);
        if (r != nullptr)
        {
            fileRate = r->sampleRate;
            r->read (&b, 0, b.getNumSamples(), 0, true, true);
        }
        return b;
    }
    int files() const  { return dir.getNumberOfChildFiles (juce::File::findFiles); }

    Stage& s;
    juce::File dir = juce::File::createTempFile ("exports");
    std::unique_ptr<bl::SongExport> e;
    juce::String said;
    double fileRate = 0;
};

/** The biggest difference over what both have, from `from` on. */
float apart (const juce::AudioBuffer<float>& a, const juce::AudioBuffer<float>& b, int from = 0)
{
    float most = 0;
    for (int c = 0; c < 2; ++c)
        for (int i = from; i < juce::jmin (a.getNumSamples(), b.getNumSamples()); ++i)
            most = juce::jmax (most, std::abs (a.getSample (c, i) - b.getSample (juce::jmin (c, b.getNumChannels() - 1), i)));
    return most;
}

/** A 24-bit file is this close to what went in. */
constexpr float step = 1.0f / 8388608.0f;

void lines (Stage& s, std::initializer_list<const char*> all)
{
    for (const char* l : all)
        s.run (l);
}
} // namespace

/** What the device plays, both sides, from the top. */
juce::AudioBuffer<float> played (Stage& s, double seconds)
{
    s.play (false);
    s.edit->getTransport().stop (false, false);
    s.bind();
    s.settle();
    s.sound (4);
    const auto blocks = (int) (seconds * rate) / block;
    juce::AudioBuffer<float> b (2, blocks * block);
    for (int i = 0; i < blocks; ++i)
    {
        i == 0 ? s.start() : s.sound();
        for (int c = 0; c < 2; ++c)
            b.copyFrom (c, i * block, s.buf, c, 0, block);
    }
    s.edit->getTransport().stop (false, false);
    return b;
}

/** A place both the device's blocks and the export's begin at. Tracktion
    comes into a clip that starts within a block a part of a sample late, by
    how long its blocks are, and has caught up by the next one. */
juce::String even (int blocks) { return juce::String (blocks * 512 / rate, 7) + "s"; }

static void whatYouHear()
{
    run ("the exported file is what you hear, to the sample, and the click isn't in it", []
    {
        Stage s;
        for (const auto& l : { "clip.move Tone#1 " + even (20), juce::String ("clip.trim Tone#1 end 4s"), juce::String ("track.add audio Two"),
                               "clip.add Two tone " + even (94) + " 2s", juce::String ("track.add audio Out"), juce::String ("clip.add Out tone 0s 4s") })
            s.run (l);
        lines (s, { "fader.set Two -9", "pan.set Two L40", "insert.add Two compressor", "track.add aux Room", "send.set Tone Room -12",
                    "insert.add Room delay", "mute Out", "fader.set Tone -6", "master.fader -3" });
        const auto heard = played (s, 4.0);
        s.run ("click always"); // in what you hear, and not in the file
        s.apply();
        Exports x (s);
        const auto file = x.all();
        const auto off = apart (file, heard);
        std::cout << "  " << x.said << "; " << off / step << " steps of 24 bits apart\n";
        CHECK (peakOf (file) > 0.05f && off <= 4.0f * step);
        CHECK (file.getNumSamples() >= (int) (4 * rate));
        CHECK (x.files() == 1 && x.fileRate == rate);
    });

    run ("any song exports as it plays", []
    {
        Stage s;
        std::mt19937 random (11);
        const auto any = [&] (std::initializer_list<const char*> l) { return juce::String (l.begin()[random() % l.size()]); };
        int sounding = 0;
        for (int song = 0; song < 6; ++song)
        {
            s.song = bl::project_new();
            lines (s, { "click off", "countin 0", "track.add stack Band", "track.add aux Room", "insert.add Room delay" });
            for (int t = 1; t <= 4; ++t)
            {
                const auto n = "T" + juce::String (t);
                s.run ("track.add audio " + n);
                if (random() % 2)
                    s.run ("track.move " + n + " --in Band");
                s.run ("clip.add " + n + " tone " + even (20 + (int) (random() % 200)) + " " + juce::String (1 + random() % 2) + "s");
                s.run ("fader.set " + n + " -" + juce::String (random() % 20));
                s.run ("pan.set " + n + " " + any ({ "L30", "R70", "C" }));
                s.run ("insert.add " + n + " " + any ({ "compressor", "gate", "delay" }));
                if (random() % 3 == 0)
                    s.run ("send.set " + n + " Room -10");
            }
            const auto last = any ({ "mute T1", "solo T2", "master.mono", "master.fader -4" });
            s.run (last);
            const auto heard = played (s, 5.0);
            Exports x (s);
            const auto file = x.all();
            const auto off = apart (file, heard);
            std::cout << "  song " << song << " (" << last << "): " << file.getNumSamples() / rate << " s, peak " << peakOf (file) << ", " << off / step << " steps apart\n";
            CHECK (off <= 8.0f * step);
            sounding += peakOf (file) > 0.01f ? 1 : 0;
        }
        CHECK (sounding >= 5);
    });

    run ("a clip that starts anywhere is in the file where it's heard", []
    {
        Stage s;
        std::mt19937 random (5);
        for (int i = 0; i < 4; ++i)
        {
            s.song = bl::project_new();
            lines (s, { "click off", "countin 0", "track.add audio A" });
            const auto from = 10000 + (int) (random() % 40000);
            s.run ("clip.add A tone " + juce::String (from / rate, 7) + "s 1s");
            const auto heard = played (s, 2.5);
            Exports x (s);
            const auto file = x.all();
            const auto settled = (from / 512 + 1) * 512;
            const auto first = apart (file, heard), later = apart (file, heard, settled);
            std::cout << "  from " << from << ": " << first << " apart in its first block, " << later / step << " steps after\n";
            CHECK (first < 0.02f && later <= 4.0f * step);
        }
    });

    run ("the end of a delay is in the file, and the silence after it isn't", []
    {
        Stage s;
        lines (s, { "clip.trim Tone#1 end 1s", "insert.add Tone delay" });
        Exports x (s);
        const auto file = x.all();
        const auto last = file.getMagnitude (juce::jmax (0, file.getNumSamples() - 8), 8);
        std::cout << "  " << file.getNumSamples() / rate << " s for a second of sound\n";
        CHECK (file.getNumSamples() > (int) (1.1 * rate) && file.getNumSamples() <= (int) ((1.0 + bl::SongExport::tailSeconds) * rate) + 1024);
        CHECK (last > 0.0f && last < 0.01f);
        s.run ("insert.remove Tone 1");
        CHECK (std::abs (x.all().getNumSamples() - (int) rate) <= 1);
    });
}

static void meanwhile()
{
    run ("what you play and change meanwhile isn't in the file, and playing goes on", []
    {
        Stage s;
        Exports x (s);
        const auto before = x.all ("a.wav");
        s.binder->setLowLatency (true);
        s.play();
        const auto* behaviour = dynamic_cast<bl::EngineBehaviour*> (&s.engine.getEngineBehaviour());
        CHECK (behaviour != nullptr && behaviour->bypassedLeaveGraph);
        s.heard.clear();
        x.begin ("b.wav");
        CHECK (behaviour->bypassedLeaveGraph && behaviour->fewerCores == 0);
        int edits = 0;
        while (! x.e->isDone() && edits < 5000)
        {
            s.sound();
            if (edits++ % 5 == 0)
            {
                s.run ("track.add audio X" + juce::String (edits));
                s.run ("fader.set Tone -" + juce::String (edits % 30));
                s.apply();
            }
            juce::MessageManager::getInstance()->runDispatchLoopUntil (1);
        }
        CHECK (! x.end().failed);
        const auto after = x.read ("b.wav");
        int quiet = 0, holes = 0;
        for (const auto v : s.heard)
        {
            quiet = v == 0.0f ? quiet + 1 : 0;
            holes += quiet == 32 ? 1 : 0;
        }
        std::cout << "  " << edits << " blocks played and " << edits / 5 << " changes made meanwhile, " << holes << " holes\n";
        CHECK (edits > 20 && holes == 0);
        CHECK (after.getNumSamples() == before.getNumSamples() && apart (before, after) == 0.0f);
    });

    run ("it waits while you record, and giving it up leaves nothing", []
    {
        Stage s;
        Exports x (s);
        x.begin();
        x.e->setPaused (true);
        juce::MessageManager::getInstance()->runDispatchLoopUntil (100);
        const auto at = x.e->getProgress();
        juce::MessageManager::getInstance()->runDispatchLoopUntil (200);
        CHECK (x.e->getProgress() == at && ! x.e->isDone() && x.files() == 1);
        const auto t0 = nowMs();
        x.e = nullptr;
        std::cout << "  given up in " << nowMs() - t0 << " ms\n";
        CHECK (nowMs() - t0 < 1000.0 && x.files() == 0);
        // At any moment, and never finished with anything half made.
        for (const int ms : { 0, 1, 20, 700 })
        {
            x.begin();
            if (ms > 0)
                juce::MessageManager::getInstance()->runDispatchLoopUntil (ms);
            x.e = nullptr;
            CHECK (x.files() == 0);
        }
        x.begin();
        x.e->setPaused (true);
        juce::MessageManager::getInstance()->runDispatchLoopUntil (50);
        x.e->setPaused (false);
        CHECK (! x.end().failed && x.files() == 1);
    });
}

static void inTheWay()
{
    run ("an empty song, a missing sound and a broken one are said in words, and nothing hangs", []
    {
        Stage s;
        Exports x (s);
        juce::TemporaryFile broken (".wav");
        broken.getFile().replaceWithText ("RIFF not really a WAV at all");
        lines (s, { "clip.trim Tone#1 end 2s", "track.add audio Gone", "clip.add Gone gone 0s 1s", "track.add audio Bad", "clip.add Bad bad 0s 1s" });
        x.begin ("Song.wav", [&] (const juce::String& id)
        {
            return id == "gone" ? juce::File (x.dir.getChildFile ("nowhere.wav")) : id == "bad" ? broken.getFile() : s.files() (id);
        });
        auto r = x.end();
        std::cout << "  " << r.said << "\n";
        CHECK (! r.failed && r.said.contains ("2 sounds' files are missing"));
        CHECK (peakOf (x.read()) > 0.05f);

        s.song = bl::project_new();
        x.begin ("Empty.wav");
        r = x.end();
        std::cout << "  " << r.said << "\n";
        CHECK (r.failed && r.said.contains ("nothing in the song"));
        CHECK (x.files() == 1); // the first one only
        // Where it can't go, before anything is rendered.
        for (const char* bad : { "", "nowhere/Song.wav" })
        {
            juce::String why;
            try { (void) s.song->start_export (bl::toRust (*bad == 0 ? juce::String() : x.dir.getChildFile (bad).getFullPathName()), false, "", ""); }
            catch (const std::exception& e) { why = e.what(); }
            CHECK (why.isNotEmpty());
        }
    });

    run ("the file is the same whatever the interface is set to", []
    {
        Stage s;
        for (const char* l : { "clip.trim Tone#1 end 1s", "insert.add Tone compressor", "insert.add Tone delay", "track.add audio Two", "clip.add Two tone 0.3s 1s" })
            s.run (l);
        Exports x (s);
        const auto first = x.all ("a.wav");
        for (const auto& [hz, size] : { std::pair { 44100.0, 64 }, { 96000.0, 1024 }, { 192000.0, 32 } })
        {
            te::HostedAudioDeviceInterface::Parameters p;
            p.sampleRate = hz;
            p.blockSize = size;
            s.io().initialise (p);
            s.io().prepareToPlay (hz, size);
            s.engine.getDeviceManager().dispatchPendingUpdates();
            const auto other = x.all ("b.wav");
            CHECK (x.fileRate == rate && other.getNumSamples() == first.getNumSamples() && apart (first, other) == 0.0f);
        }
        CHECK (peakOf (first) > 0.05f);
    });

    run ("too loud is said, and cut off rather than turned round", []
    {
        Stage s;
        lines (s, { "clip.trim Tone#1 end 1s", "fader.set Tone 6", "master.fader 6", "track.add audio Two", "clip.add Two tone 0s 1s", "fader.set Two 6" });
        Exports x (s);
        const auto file = x.all();
        std::cout << "  " << x.said << "\n";
        CHECK (peakOf (file) <= 1.0f);
        CHECK (x.said.contains ("too loud"));
        float jump = 0;
        for (int i = 1; i < file.getNumSamples(); ++i)
            jump = juce::jmax (jump, std::abs (file.getSample (0, i) - file.getSample (0, i - 1)));
        CHECK (jump < 1.0f);
    });
}

static void howFast()
{
    run ("budget: a minute of 32 tracks with two plugins each exports in 20 s", []
    {
        Stage s;
        s.others (32, 12);
        Exports x (s);
        const auto t0 = nowMs();
        x.begin();
        const auto held = nowMs() - t0;
        const auto r = x.end();
        const auto took = nowMs() - t0;
        const auto v = juce::SystemStats::getEnvironmentVariable ("BL_PERF_SLACK", {});
        std::cout << "  " << took / 1000.0 << " s, " << 60000.0 / took << " times as fast as playing it; the window waited " << held << " ms\n";
        CHECK (! r.failed && took < 20000.0 * (v.isEmpty() ? 1.0 : juce::jmax (1.0, v.getDoubleValue())));
    });
}


void exportingTests()
{
    whatYouHear();
    meanwhile();
    inTheWay();
    howFast();
}
