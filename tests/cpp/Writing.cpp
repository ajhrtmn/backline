// Writing automation (ADR-0014 §6) in the engine: what a hand on a control
// does while the song plays is heard, and is what the song plays afterwards.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "Installed.h"

#include <set>

namespace
{
/** A song with someone's hands on it: a block of sound, then a look at the
    clock, as the app does it. */
struct Desk
{
    Stage s;
    /** The place the next block starts at. */
    int64_t at = 0;
    bool rolls = false;

    Desk()
    {
        s.binder->isWindowOpen = [] (te::Plugin&) { return true; };
        s.binder->onHand = [this] (const bl::EditBinder::WindowHand& h)
        {
            if (h.on)
                s.song->touch_setting (bl::toRust (h.nodeId), h.slot, bl::toRust (h.setting), h.value, h.stood);
            else if (s.song->let_go_setting (bl::toRust (h.nodeId), h.slot, bl::toRust (h.setting), 0))
                s.apply();
            hold();
        };
    }

    ~Desk()
    {
        s.binder->onHand = nullptr;
    }

    juce::String node (int row = 0)   { return bl::toJuce (s.binder->getSong().nodes()[(size_t) row].id); }
    void hold()                       { s.binder->holdSettings (s.song->held_apart (s.binder->getSong())); }

    void look()
    {
        if (s.song->follow_hands (rolls, at, true, 0))
            s.apply();
        hold();
        s.settle();
    }

    /** From the top. The tone is there from the first block on. */
    void play()
    {
        s.play();
        at = block;
        rolls = true;
        look();
    }

    void blocks (int count = 1)
    {
        for (int i = 0; i < count; ++i)
        {
            s.sound();
            at += rolls ? block : 0;
            look();
        }
    }

    void stop()
    {
        s.edit->getTransport().stop (false, false);
        rolls = false;
        look();
        s.sound (4);
        look();
    }

    /** What's held, as it's kept: whose, and the setting. */
    std::set<std::pair<juce::String, juce::String>> held;

    bool touch (const juce::String& what, double value, double stood, int row = 0)
    {
        const auto name = bl::toJuce (s.song->hold_control (bl::toRust (node (row)), bl::toRust (what), value, stood));
        if (name.isNotEmpty())
            held.insert ({ node (row), name });
        hold();
        return name.isNotEmpty();
    }

    /** Whether it was written, or will be. */
    bool letGo (const juce::String& what, int row = 0)
    {
        const bool wrote = s.song->let_go_control (bl::toRust (node (row)), bl::toRust (what), 0);
        if (wrote)
            s.apply();
        look();
        return wrote;
    }

    void mode (const char* m, int row = 0)
    {
        if (s.song->set_write_mode (bl::toRust (node (row)), m, 0))
            s.apply();
        look();
    }

    juce::String points (const juce::String& what)
    {
        try { return bl::toJuce (s.song->run_command (bl::toRust ("auto.points Tone " + what), 0)); }
        catch (const std::exception& e) { return e.what(); }
    }
};

/** How loud each 32 frames were against the plain tone, in dB; NaN where the
    tone is too near nothing to say. */
std::vector<double> levels (const std::vector<float>& b, const std::vector<float>& plain)
{
    std::vector<double> out;
    for (size_t i = 0; i + 32 <= juce::jmin (b.size(), plain.size()); i += 32)
    {
        double sum = 0;
        int n = 0;
        for (size_t k = i; k < i + 32; ++k)
            if (std::abs (plain[k]) > 0.03f)
            {
                sum += b[k] / plain[k];
                ++n;
            }
        out.push_back (n < 4 ? std::nan ("") : juce::Decibels::gainToDecibels (std::abs (sum / n), -200.0));
    }
    return out;
}

/** How far apart at most from one frame to another, letting `a` be up to so
    many 32-frame steps early or late. */
double furthest (const std::vector<double>& a, const std::vector<double>& b, int64_t from, int64_t to, size_t slack)
{
    double worst = 0;
    int compared = 0;
    for (auto k = (size_t) (from / 32); k + slack < juce::jmin (a.size(), b.size(), (size_t) (to / 32)); ++k)
    {
        double low = 1e9, high = -1e9;
        for (size_t j = k - juce::jmin (k, slack); j <= k + slack; ++j)
            if (! std::isnan (a[j]))
            {
                low = juce::jmin (low, a[j]);
                high = juce::jmax (high, a[j]);
            }
        if (std::isnan (b[k]) || high < low)
            continue;
        ++compared;
        worst = juce::jmax (worst, low - b[k], b[k] - high);
    }
    CHECK (compared > (to - from) / 32 / 3);
    return worst;
}
} // namespace

static void theFader()
{
    for (const char* mode : { "touch", "latch", "write", "trim" })
        run ((juce::String ("a hand on a fader in ") + mode + " is played back within 0.1 dB, one undo step").toRawUTF8(), [&]
        {
            // Blocks: when the hand comes and goes, and the song's end.
            constexpr int from = 80, to = 220, last = 400;
            const juce::String is (mode);
            const bool comesBack = is == "touch" || is == "trim";
            // Down 8 dB, a fast wobble, a jump, and still.
            const auto hand = [&] (int k)
            {
                const double x = (k - from) / (double) (to - from);
                return x < 0.4 ? -12.0 - 20.0 * x : x < 0.7 ? -14.0 + 4.0 * std::sin (k * 0.7) : x < 0.85 ? -3.0 : -20.0;
            };
            for (int tries = 0; tries < 5; ++tries)
            {
                Desk d;
                auto& cache = d.s.engine.getAudioFileManager().cache;
                const auto pass = [&] (const std::function<void (int)>& each)
                {
                    d.play();
                    for (int k = 1; k < last; ++k)
                    {
                        if (each)
                            each (k);
                        d.blocks();
                    }
                    const auto h = d.s.heard;
                    d.stop();
                    return h;
                };
                (void) pass ({});
                (void) cache.hasCacheMissed (true);
                const auto plain = pass ({});
                lines (d.s, { "auto.draw Tone fader 0s=-12,1.4s=-12:s-curve,1.8s=-4,2s=-9:hold" });
                d.s.apply();
                const auto drawn = d.points ("fader");
                const auto before = levels (pass ({}), plain);
                // What the hand did, drawn point by point where each block
                // starts. (Live, a fader comes 5 ms after the hand, as far as
                // it looks ahead; so the hand is what to compare with.)
                juce::String line ("auto.draw Tone fader");
                for (int k = from; k <= to; ++k)
                    line << (k % 10 == 0 ? " " : ",") << k * block << "=" << juce::String (hand (juce::jmin (k, to - 1)), 6);
                d.s.run (line);
                d.s.apply();
                const auto wanted = levels (pass ({}), plain);
                d.s.run ("undo");
                d.s.apply();
                CHECK (d.points ("fader") == drawn);

                d.mode (mode);
                const auto live = levels (pass ([&] (int k)
                {
                    if (k >= from && k < to)
                        CHECK (d.touch ("fader", hand (k), -12.0));
                    if (k == to)
                        CHECK (d.letGo ("fader"));
                }), plain);
                CHECK (! d.s.song->is_writing() && d.s.song->hands_on() == 0);
                const auto written = d.points ("fader");
                CHECK (written != drawn);
                // Nobody touches anything: nothing changes. (Write writes
                // what plays, so that one is off.)
                if (is == "write")
                    d.mode ("read");
                const auto after = levels (pass ({}), plain);
                CHECK (d.points ("fader") == written);
                if (cache.hasCacheMissed (true) && tries < 4)
                {
                    std::cout << "  the disk was too slow for this test's blocks: once more\n";
                    continue;
                }
                const auto off = furthest (wanted, after, (from + 1) * block, (to - 2) * block, 1);
                std::cout << "  " << mode << ": " << off << " dB off at most, " << juce::StringArray::fromLines (written).size() << " points\n";
                CHECK (off < 0.1);
                // Heard as it was done, too, and what's outside is as it was.
                CHECK (std::abs (live[(size_t) (to - 5) * block / 32] + 20.0) < 0.1);
                CHECK (furthest (before, after, 0, (from - 1) * block, 0) < 0.01);
                if (comesBack)
                    CHECK (furthest (before, after, to * block + 7200, last * block, 0) < 0.01);
                else
                    CHECK (std::abs (after[(size_t) (last - 5) * block / 32] + 20.0) < 0.1);
                d.s.run ("undo");
                CHECK (d.points ("fader") == drawn);
                d.s.run ("redo");
                CHECK (d.points ("fader") == written);
                d.s.apply();
                const auto now = everything (d.s);
                d.s.bind();
                CHECK (everything (d.s) == now);
                break;
            }
        });
}

static void theirSettings()
{
    run ("a knob in an installed plugin's own window is written over its lane, and heard as it moves", []
    {
        Desk d;
        install (d.s);
        lines (d.s, { "insert.add Tone \"ext:BLTest:Test Gain\"" });
        d.s.bind();
        d.play();
        d.blocks (300);
        const auto plain = d.s.heard; // at its own 0.25
        d.stop();
        d.s.run ("auto.draw Tone 1.gain 0s=0.25");
        d.s.apply();
        const auto gain = [&] { return dynamic_cast<te::ExternalPlugin*> (d.s.binder->insertPlugin (0, 0))->getAudioPluginInstance()->getParameters()[0]; };
        const auto pass = [&] (bool hand)
        {
            d.play();
            CHECK (d.s.binder->openPluginWindow (d.node(), 0));
            for (int k = 0; k < 300; ++k)
            {
                if (hand && k == 100)
                    gain()->beginChangeGesture();
                if (hand && k >= 100 && k < 200)
                    gain()->setValueNotifyingHost (k < 150 ? 0.25f + 0.01f * (float) (k - 100) : 0.5f);
                if (hand && k == 200)
                    gain()->endChangeGesture();
                messages();
                d.blocks();
            }
            const auto h = d.s.heard;
            d.stop();
            return h;
        };
        const auto at = [&] (const std::vector<float>& h, int k) { return levels (h, plain)[(size_t) (k * block / 32 + 4)]; };
        // In Read the hand is heard while it holds, then the lane again.
        const auto drawn = d.points ("1.gain");
        const auto read = pass (true);
        CHECK (d.points ("1.gain") == drawn);
        CHECK (std::abs (at (read, 180) - 6.02) < 0.1 && std::abs (at (read, 260)) < 0.1);
        d.mode ("touch");
        const auto first = pass (true);
        const auto written = d.points ("1.gain");
        CHECK (written != drawn && ! d.s.song->is_writing() && d.s.song->hands_on() == 0);
        const auto second = pass (false);
        CHECK (d.points ("1.gain") == written);
        std::cout << "  held " << at (first, 180) << " dB, played back " << at (second, 180) << " dB, after it " << at (second, 260) << " dB\n";
        CHECK (std::abs (at (first, 180) - 6.02) < 0.1 && std::abs (at (second, 180) - 6.02) < 0.1);
        CHECK (std::abs (at (second, 130) - at (first, 130)) < 0.4); // every 128 frames
        CHECK (std::abs (at (second, 50)) < 0.1 && std::abs (at (second, 260)) < 0.1);
        d.s.run ("undo");
        CHECK (d.points ("1.gain") == drawn);
    });

    run ("settings Tracktion runs are heard under a hand, written, and as the song says again after it", []
    {
        Desk d;
        lines (d.s, { "insert.add Tone eq", "insert.add Tone airwindows_purestgain", "track.add aux Room", "send.set Tone Room -20",
                      "auto.draw Tone 1.midGain1 0s=0,1s=3" });
        d.s.bind();
        for (const char* mode : { "read", "touch", "latch", "trim" })
        {
            d.mode (mode);
            d.play();
            d.blocks (20);
            auto* const eq = dynamic_cast<te::EqualiserPlugin*> (d.s.binder->insertPlugin (0, 0));
            auto* const air = dynamic_cast<te::AirWindowsPlugin*> (d.s.binder->insertPlugin (0, 1));
            CHECK (eq != nullptr && air != nullptr);
            if (eq == nullptr || air == nullptr)
                return;
            const auto was = everything (d.s);
            CHECK (d.touch ("1.midGain1", -9.0, 0.0) && d.touch ("2.gain", 0.9, 0.5) && d.touch ("send:Room", -3.0, -20.0));
            d.blocks (20);
            if (juce::String (mode) != "trim")
            {
                CHECK (std::abs (eq->midGain1->getCurrentValue() + 9.0f) < 0.01f);
                CHECK (std::abs (air->parameters[0]->getCurrentValue() - 0.9f) < 0.001f);
            }
            for (const char* what : { "1.midGain1", "2.gain", "send:Room" })
                CHECK (d.letGo (what) == (juce::String (mode) != "read"));
            d.blocks (20);
            d.stop();
            CHECK (d.s.song->hands_on() == 0 && ! d.s.song->is_writing());
            const auto now = everything (d.s);
            if (juce::String (mode) == "read")
                CHECK (now == was);
            else
                CHECK (now != was);
            d.s.bind();
            CHECK (everything (d.s) == now);
        }
    });
}

static void whateverHappens()
{
    run ("whatever is done mid-write, nothing stays held and the engine has the song", []
    {
        const int cases = fromEnvironment ("BL_FUZZ_WRITING", 12), first = fromEnvironment ("BL_FUZZ_SEED", 1);
        for (int seed = first; seed < first + cases; ++seed)
        {
            std::mt19937 random ((unsigned) seed);
            const auto any = [&] (int n) { return (int) (random() % (unsigned) n); };
            Desk d;
            install (d.s);
            lines (d.s, { "track.add audio Two", "clip.add Two tone 0s 20s", "track.add aux Room", "send.set Tone Room -20", "send.set Two Room -6 --pre",
                          "insert.add Tone utility", "insert.add Tone eq", "insert.add Two \"ext:BLTest:Test Gain\"", "insert.add Two compressor",
                          "auto.draw Tone fader 0s=-12,2s=0", "auto.draw Two 1.gain 0s=0.5,3s=1", "auto.draw Tone 2.midGain1 0s=-6,2s=6" });
            d.s.bind();
            d.s.binder->openPluginWindow (d.node (1), 0);
            static const juce::StringArray controls { "fader", "pan", "mute", "send:Room", "1.gain", "2.midGain1", "2.threshold" };
            juce::StringArray said;
            const auto line = [&] (const juce::String& l)
            {
                said.add (l);
                try { d.s.run (l); } catch (const std::exception&) {}
            };
            for (int step = 0; step < 60; ++step)
            {
                const auto rows = (int) d.s.binder->getSong().nodes().size();
                const auto row = any (juce::jmax (1, rows));
                switch (any (14))
                {
                    case 0:  if (! d.rolls) { d.s.start(); d.rolls = true; d.look(); said.add ("play"); } break;
                    case 1:  if (any (3) == 0) { d.stop(); said.add ("stop"); } break;
                    case 2:  d.at = any (90000); d.s.edit->getTransport().setPosition (te::TimePosition::fromSeconds (d.at / rate)); said.add ("goto"); break;
                    case 3:  line (any (2) ? "cycle 0s 1s" : "cycle off"); break;
                    case 4:  line (any (3) ? "undo" : "redo"); break;
                    case 5:  line (any (2) ? "tempo " + juce::String (60 + any (120)) : juce::String ("tempo.add 1.3 ") + juce::String (70 + any (80))); break;
                    case 6:  if (rows > 0) { said.add ("mode"); static const char* const all[] { "read", "touch", "latch", "write", "trim" }; d.mode (all[any (5)], row); } break;
                    case 7:  line (any (4) == 0 ? "track.delete Two" : any (2) ? "insert.remove Tone 1" : "auto.remove Tone fader"); break;
                    case 8:  line (any (2) ? "insert.bypass Two 1" : "auto.on Tone fader"); break;
                    case 9:
                        if (rows > 0)
                        {
                            const auto w = controls[any (controls.size())];
                            said.add ("let go " + juce::String (row) + " " + w);
                            d.letGo (w, row);
                        }
                        break;
                    default:
                        if (rows > 0)
                        {
                            const auto w = controls[any (controls.size())];
                            const double v = any (12) == 0 ? std::numeric_limits<double>::infinity() * (any (2) ? 1 : -1) : any (3000) * 0.01 - 20.0;
                            said.add ("touch " + juce::String (row) + " " + w + " " + juce::String (v));
                            d.touch (w, v, any (100) * 0.1 - 5.0, row);
                        }
                }
                d.s.apply();
                d.blocks (1 + any (3));
            }
            // Every hand lets go, and the song stops and goes elsewhere.
            for (const auto& [id, what] : d.held)
                if (d.s.song->let_go_control (bl::toRust (id), bl::toRust (what), 0))
                    d.s.apply();
            d.stop();
            d.at += 4800;
            d.look();
            d.look();
            const bool free = d.s.song->hands_on() == 0 && ! d.s.song->is_writing() && d.s.song->held_apart (d.s.binder->getSong()).empty();
            // An installed plugin keeps what has no lane itself, and these
            // tests' one forgets it when it's made anew.
            const auto all = [&]
            {
                auto a = juce::StringArray::fromLines (everything (d.s));
                for (auto& l : a)
                    if (l.contains ("[vst Test Gain") && ! l.fromFirstOccurrenceOf (" gain=", false, false).upToFirstOccurrenceOf (" flip=", false, false).contains ("lane"))
                        l = l.upToFirstOccurrenceOf (" gain=", false, false) + l.fromFirstOccurrenceOf (" flip=", true, false);
                return a.joinIntoString ("\n");
            };
            const auto now = all();
            d.s.bind();
            const auto anew = all();
            CHECK (free);
            CHECK (now == anew);
            if (! free || now != anew)
            {
                std::cerr << "  seed " << seed << ", hands " << d.s.song->hands_on() << ": " << said.joinIntoString ("; ") << "\n";
                const auto a = juce::StringArray::fromLines (now), b = juce::StringArray::fromLines (anew);
                for (int i = 0; i < juce::jmax (a.size(), b.size()); ++i)
                    if (a[i] != b[i])
                    {
                        std::cerr << "  has  " << a[i] << "\n  want " << b[i] << "\n";
                        break;
                    }
                return;
            }
        }
    });
}

void writingTests()
{
    theFader();
    theirSettings();
    whateverHappens();
}
