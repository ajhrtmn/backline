// An insert's blend (plan §2v) as the engine plays it: exact at both ends with
// a plugin that's late, alike for our own plugins and installed ones, and
// quiet when the pair around an installed one comes, or its delay changes.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "Installed.h"

namespace
{
const juce::String installed ("\"ext:BLTest:Test Gain\"");

/** The biggest step from one sample to the next, from `from` on. */
float biggestStep (const std::vector<float>& x, size_t from)
{
    float most = 0;
    for (size_t i = from + 1; i < x.size(); ++i)
        most = std::isfinite (x[i]) ? juce::jmax (most, std::abs (x[i] - x[i - 1])) : 1.0e9f;
    return most;
}

/** The delay the installed plugin has, for as long as this is around. */
struct Late
{
    Late (int frames, int says) { Hosted::setLate (frames, says); }
    explicit Late (int frames) : Late (frames, frames) {}
    ~Late() { Hosted::setLate (0, 0); Hosted::broken = false; }
};
/** A step of the test tone (441 Hz at -12 dB) as it is. */
constexpr float toneStep = 0.0146f;
} // namespace

void blendingTests()
{
    run ("exit test: at 100% a slot sounds as it did without its blend, to the bit, and at 0% as if bypassed", []
    {
        const Late late (777);
        for (const auto& kind : { juce::String ("limiter"), installed, juce::String ("chorus"), juce::String ("airwindows_density") })
        {
            Stage s;
            install (s);
            // Beside a dry track, so a dry side that isn't in time shows.
            lines (s, { "clip.trim Tone#1 end 1s", "track.add audio Dry", "clip.add Dry tone 0s 1s", "fader.set Dry -3", "track.add audio On" });
            s.run ("clip.add On tone 0s 1s");
            s.run ("insert.add Tone " + kind);
            if (kind == "limiter")
                s.run ("insert.set Tone 1 gain 12");
            s.bind();
            const auto wet = made (s, 512, 0.0, 1.0);
            // By way of 40%, so what does the blend is there, or has been.
            s.run ("insert.mix Tone 1 40");
            s.apply();
            const auto between = made (s, 512, 0.0, 1.0);
            s.run ("insert.mix Tone 1 100");
            s.apply();
            // The chorus' LFO runs on from one render to the next, and so does
            // Airwindows' dither.
            if (kind != "chorus")
                CHECK (apart (made (s, 512, 0.0, 1.0), wet) <= (kind.startsWith ("air") ? 1.0e-6f : 0.0f));
            s.run ("insert.mix Tone 1 0");
            s.apply();
            const auto dry = made (s, 512, 0.0, 1.0);
            CHECK (wet.getNumSamples() > 0 && peakOf (wet) > 0.1f);
            CHECK (apart (wet, dry, 4800) > 1.0e-3f || kind.startsWith ("air")); // it does something
            // A render leaves out what's bypassed; on the device it stays, as
            // late as it was.
            const auto live = played (s, 0.5);
            s.run ("insert.bypass Tone 1 on");
            const auto nulls = apart (live, played (s, 0.5));
            std::cout << "  " << kind << ": 0% against bypassed " << juce::Decibels::gainToDecibels (nulls, -200.0f) << " dB\n";
            CHECK (peakOf (live) > 0.1f && nulls < 1.0e-6f);
            // 40% is 40% of the way.
            juce::AudioBuffer<float> sum (dry);
            for (int c = 0; c < 2; ++c)
            {
                sum.applyGain (c, 0, sum.getNumSamples(), 0.6f);
                sum.addFrom (c, 0, wet, c, 0, sum.getNumSamples(), 0.4f);
            }
            if (kind != "chorus")
                CHECK (apart (between, sum) < 2.0e-6f);
        }
    });

    run ("a blend's lane plays the same on our own plugin and on an installed one", []
    {
        Stage s;
        install (s);
        lines (s, { "clip.trim Tone#1 end 1s", "track.add audio Ours", "clip.add Ours tone 0s 1s", "insert.add Ours utility", "insert.set Ours 1 gain -6",
                    "auto.draw Ours 1.blend 0s=100,0.3s=0,0.5s=60:hold,0.7s=100", });
        s.run ("insert.add Tone " + installed);
        lines (s, { "auto.draw Tone 1.gain 0s=0.501187", "auto.draw Tone 1.blend 0s=100,0.3s=0,0.5s=60:hold,0.7s=100" });
        const auto alone = [&] (const char* off, const char* on)
        {
            s.run (juce::String ("track.mute ") + off + " on");
            s.run (juce::String ("track.mute ") + on + " off");
            s.bind();
            return made (s, 512, 0.0, 1.0);
        };
        const auto theirs = alone ("Ours", "Tone"), ours = alone ("Tone", "Ours");
        const auto off = apart (theirs, ours, 960);
        std::cout << "  " << juce::Decibels::gainToDecibels (off, -200.0f) << " dB apart\n";
        CHECK (peakOf (ours) > 0.1f);
        CHECK (off < 1.0e-4f);
        CHECK (apart (made (s, 64, 0.0, 1.0), made (s, 2048, 0.0, 1.0)) < 1.0e-6f);
    });

    run ("a blend put on, moved and taken off while it plays makes no click", []
    {
        for (const int late : { 0, 900 })
        {
            const Late l (late);
            Stage s;
            install (s);
            s.run ("insert.add Tone " + installed);
            s.play (late == 0);
            s.sound (40);
            // What a pair alone does, for comparison.
            s.run ("insert.match Tone 1 on");
            s.apply();
            s.settle();
            const auto before = s.heard.size();
            s.sound (12);
            std::cout << "  match: " << biggestStep (s.heard, before - 1) << "\n";
            s.run ("undo");
            s.bind();
            s.settle();
            s.sound (40);
            for (const char* line : { "insert.mix Tone 1 50", "insert.mix Tone 1 0", "insert.mix Tone 1 100", "insert.mix Tone 1 30",
                                      "insert.bypass Tone 1 on", "insert.bypass Tone 1 off", "insert.remove Tone 1", "undo" })
            {
                s.sound (12);
                const juce::String what (line);
                const auto from = s.heard.size();
                s.run (line);
                s.apply();
                s.settle();
                s.sound (12);
                const auto step = biggestStep (s.heard, from - 1);
                std::cout << "  " << late << " late, " << what << ": " << step << "\n";
                // Bypass, and a plugin that comes and goes, are the engine's own.
                if (what.startsWith ("insert.mix"))
                    CHECK (step < toneStep * (late == 0 ? 1.6f : 4.0f));
                CHECK (step < 1.0f);
            }
        }
    });

    run ("a plugin whose delay changes while it plays, is said wrong, or is absurd is blended without harm", []
    {
        const Late l (300);
        Stage s;
        install (s);
        s.run ("insert.add Tone " + installed);
        s.run ("insert.mix Tone 1 0");
        s.play (false);
        s.sound (40);
        const auto* plugin = dynamic_cast<te::ExternalPlugin*> (s.binder->keptPlugin (bl::toJuce (s.song->nodes()[(size_t) nodeIndex (*s.song, "Tone")].id), 0));
        auto* hosted = plugin != nullptr ? plugin->getAudioPluginInstance() : nullptr;
        CHECK (hosted != nullptr);
        if (hosted == nullptr)
            return;
        // Longer than the line can hold, back, said wrong, and more than a day.
        for (const auto& [late, says] : { std::pair { 40000, 40000 }, { 10, 10 }, { 0, 5000 }, { 700, 0 }, { 0, std::numeric_limits<int>::max() }, { 0, -100 }, { 0, 0 } })
        {
            Hosted::setLate (late, says);
            hosted->setLatencySamples (says);
            messages();
            s.settle();
            const auto from = s.heard.size();
            s.sound (400);
            const auto end = s.heard.end();
            CHECK (std::all_of (s.heard.begin() + (std::ptrdiff_t) from, end, [] (float x) { return std::isfinite (x) && std::abs (x) < 0.6f; }));
            const auto loud = *std::max_element (end - 4096, end);
            std::cout << "  " << late << " late, says " << says << ": " << loud << "\n";
            // All dry: the tone as it was, as soon as there's enough of it.
            if (says >= 0 && says < 100000)
                CHECK (std::abs (loud - 0.25f) < 0.01f);
        }
    });

    run ("a plugin that breaks at 50% leaves its dry side, and the song plays on", []
    {
        const Late l (64);
        Stage s;
        install (s);
        s.run ("insert.add Tone " + installed);
        s.run ("insert.mix Tone 1 50");
        s.play();
        Hosted::broken = true;
        s.sound (40);
        Hosted::broken = false;
        const auto from = s.heard.size();
        s.sound (40);
        CHECK (std::all_of (s.heard.begin(), s.heard.end(), [] (float x) { return std::isfinite (x); }));
        CHECK (*std::max_element (s.heard.begin() + (std::ptrdiff_t) from, s.heard.end()) > 0.1f);
    });
}
