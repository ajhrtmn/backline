// What a whole song sounds like, mutes and solos and all, and prints of it,
// made as the app makes them: for the tests of exports, bounces and freezes.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include "Harness.h"
#include "SongPrint.h"

namespace
{
/** Everything a render hears, kept. */
struct Hears : bl::SongRender::Taker
{
    std::vector<float> l, r;
    uint64_t quiet = 0;
    /** When the first and the last of it came. */
    double first = 0, last = 0;
    void add (rust::Slice<const float> a, rust::Slice<const float> b) override
    {
        last = juce::Time::getMillisecondCounterHiRes();
        first = l.empty() ? last : first;
        for (size_t i = 0; i < a.size(); ++i)
            quiet = std::abs (a[i]) > 1.0e-7f || std::abs (b[i]) > 1.0e-7f ? 0 : quiet + 1;
        l.insert (l.end(), a.begin(), a.end());
        r.insert (r.end(), b.begin(), b.end());
    }
    uint64_t quietFor() const override { return quiet; }
};

/** As long as the slowest build here may take. */
inline bool waitFor (const std::function<bool()>& done, double ms = 60000.0)
{
    const auto v = juce::SystemStats::getEnvironmentVariable ("BL_PERF_SLACK", {});
    const auto patience = ms * (v.isEmpty() ? 1.0 : juce::jmax (1.0, v.getDoubleValue()));
    for (const auto t0 = juce::Time::getMillisecondCounterHiRes(); ! done();)
    {
        if (juce::Time::getMillisecondCounterHiRes() - t0 > patience)
            return false;
        juce::MessageManager::getInstance()->runDispatchLoopUntil (1);
    }
    return true;
}

/** Hear the song's whole mix, at its own rate, as you'd hear it. (Tracktion's
    renderToFile, and `render` and `made` with it, unmutes what's muted.) */
inline void hear (Hears& h, te::Engine& engine, const bl::Project& song, const bl::EditBinder::AssetResolver& files)
{
    // Stretched clips first get their good copies, as for an export.
    CHECK (waitFor ([&]
    {
        const auto now = song.engine_song_kept (*bl::engine_song_blank());
        bool rough = false;
        for (size_t i = 0; i < now->nodes().size(); ++i)
            rough |= now->rough (i);
        return ! rough;
    }));
    bl::SongRender r (engine, song.engine_song_kept (*bl::engine_song_blank()), { files, bl::stateLoaderFor (song) }, h, {});
    CHECK (waitFor ([&] { return r.isDone(); }));
    CHECK (r.getProblem().isEmpty() && r.getRefusal().isEmpty() && r.getNumMissing() == 0);
}

inline juce::AudioBuffer<float> mixOf (te::Engine& engine, const bl::Project& song, const bl::EditBinder::AssetResolver& files)
{
    Hears h;
    hear (h, engine, song, files);
    juce::AudioBuffer<float> b (2, (int) h.l.size());
    b.copyFrom (0, 0, h.l.data(), (int) h.l.size());
    b.copyFrom (1, 0, h.r.data(), (int) h.r.size());
    return b;
}

/** The furthest apart two mixes are; past the end of one is silence. */
inline float farthest (const juce::AudioBuffer<float>& a, const juce::AudioBuffer<float>& b)
{
    float most = 0;
    const auto at = [] (const juce::AudioBuffer<float>& x, int c, int i) { return i < x.getNumSamples() ? x.getSample (c, i) : 0.0f; };
    for (int c = 0; c < 2; ++c)
        for (int i = 0; i < juce::jmax (a.getNumSamples(), b.getNumSamples()); ++i)
            most = juce::jmax (most, std::abs (at (a, c, i) - at (b, c, i)));
    return most;
}

/** The files of a song in a folder. */
inline bl::EditBinder::AssetResolver filesOf (const rust::Box<bl::Project>& song)
{
    return [&song] (const juce::String& id)
    {
        try { return juce::File (bl::toJuce (song->playable_path (bl::toRust (id)))); }
        catch (const std::exception&) { return juce::File(); }
    };
}

inline bl::BridgePrintJob jobFor (const bl::Project& song, const juce::String& node, bool freeze)
{
    bl::BridgePrintJob j {};
    j.freeze = freeze;
    if (const auto i = nodeIndex (song, node.toRawUTF8()); i >= 0)
        j.node = song.nodes()[(size_t) i].id; // or else there's no such track
    return j;
}

/** A bounce or a freeze, start to end. */
inline bl::SongPrint::Result print (te::Engine& engine, rust::Box<bl::Project>& song, const bl::BridgePrintJob& job)
{
    try
    {
        bl::SongPrint p (engine, song->start_printing (job), { filesOf (song), bl::stateLoaderFor (*song) });
        CHECK (waitFor ([&] { return p.follow (*song); }));
        return p.finish (*song, 1);
    }
    catch (const std::exception& e) { return { juce::String::fromUTF8 (e.what()), true }; }
}
} // namespace
