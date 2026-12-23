// SPDX-License-Identifier: GPL-3.0-or-later
// SongExport: the whole song's mix to a WAV, as you hear it, while you go on
// working. It has a copy of the song of its own, made from nothing, so
// nothing you play, change or record meanwhile is in it, or stops for it.
#pragma once

#include "EditBinder.h"
#include <atomic>
#include <thread>

namespace bl
{

class SongExport : private juce::AudioFormatWriter::ThreadedWriter::IncomingDataReceiver
{
public:
    /** The most that sounds after the last clip: reverbs and delays. It ends
        earlier, once it has been silent for `quietSeconds`. */
    static constexpr double tailSeconds = 20.0, quietSeconds = 3.0;

    /** Begin: `out` is the file (Project::start_export). Everything here is
        the message thread's. */
    SongExport (tracktion::Engine&, const Project&, const EditBinder::AssetResolver&, rust::Box<Export> out);
    /** Gives up what isn't finished; no file is left. */
    ~SongExport() override;

    /** 0 to 1. */
    float getProgress() const;
    bool isDone() const               { return done; }
    /** Wait, while something matters more (a take). */
    void setPaused (bool wait)        { paused = wait; }

    /** Once it's done: put the file in its place. Gives what to say, and
        whether it went wrong. */
    struct Result { juce::String said; bool failed; };
    Result finish();

private:
    void reset (int, double, juce::int64) override {}
    void addBlock (juce::int64, const juce::AudioBuffer<float>&, int, int) override;
    void work();

    std::optional<rust::Box<Export>> out; // the thread's own until `done`
    std::unique_ptr<tracktion::Edit> edit;
    std::unique_ptr<EditBinder> binder;
    std::unique_ptr<tracktion::Edit::ScopedRenderStatus> offTheDevice;
    std::unique_ptr<tracktion::Renderer::RenderTask> task;
    int64_t songEnd = 0, mostTail = 0, quietTail = 0; // in samples
    std::set<juce::String> missing;
    juce::String problem;                             // the thread's own until `done`
    std::atomic<int64_t> frames { 0 };
    std::atomic<bool> stop { false }, paused { false }, done { false }, whole { false };
    std::thread thread;
};

} // namespace bl
