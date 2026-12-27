// SPDX-License-Identifier: GPL-3.0-or-later
// SongRender: a song played into something else than your ears, as fast as it
// goes, on a thread of its own while you go on working. It has a copy of the
// song of its own, made from nothing, so nothing you play, change or record
// meanwhile is in it, or stops for it. Exports and prints are made with it.
#pragma once

#include "EditBinder.h"
#include <atomic>
#include <thread>

namespace bl
{

class SongRender : private juce::AudioFormatWriter::ThreadedWriter::IncomingDataReceiver
{
public:
    /** The most that sounds after the last clip: reverbs and delays. It ends
        earlier, once it has been silent for `quietSeconds`. */
    static constexpr double tailSeconds = 20.0, quietSeconds = 3.0;

    /** What takes the sound. Called from the render's thread; what it throws
        ends the render. */
    struct Taker
    {
        virtual ~Taker() = default;
        virtual void add (rust::Slice<const float> left, rust::Slice<const float> right) = 0;
        /** Samples of silence since the last sound. */
        virtual uint64_t quietFor() const = 0;
        /** That was all of it. */
        virtual void over() {}
    };

    /** Where the song's sounds are, and its plugins' kept settings. */
    struct From
    {
        EditBinder::AssetResolver files;
        EditBinder::StateLoader states;
        /** As EditBinder::keepEngineEffectStates (tests). */
        bool engineEffectsToo = false;
    };

    /** Begin. Everything here is the message thread's; `taker` outlives it. */
    SongRender (tracktion::Engine&, rust::Box<EngineSong>, const From&, Taker& taker);
    /** Gives up what isn't finished. */
    ~SongRender() override;

    /** 0 to 1. */
    float getProgress() const;
    bool isDone() const               { return done; }
    /** Wait, while something matters more (a take). */
    void setPaused (bool wait)        { paused = wait; }

    // Once it's done:
    /** Why it isn't whole, or nothing: the end of a sentence. */
    const juce::String& getProblem() const  { return problem; }
    /** What the taker threw: a sentence. */
    const juce::String& getRefusal() const  { return refusal; }
    /** Nothing in it ever sounds. */
    bool isEmpty() const                    { return empty; }
    int64_t getSongEnd() const              { return songEnd; }
    int getNumMissing() const               { return (int) missing.size(); }

private:
    void reset (int, double, juce::int64) override {}
    void addBlock (juce::int64, const juce::AudioBuffer<float>&, int, int) override;
    void work();
    bool going() const                { return ! stop && ! whole && problem.isEmpty() && refusal.isEmpty(); }

    Taker& taker;
    std::unique_ptr<tracktion::Edit> edit;
    std::unique_ptr<EditBinder> binder;
    std::unique_ptr<tracktion::Edit::ScopedRenderStatus> offTheDevice;
    std::unique_ptr<tracktion::Renderer::RenderTask> task;
    int64_t songEnd = 0, mostTail = 0, quietTail = 0; // in samples
    std::set<juce::String> missing;
    juce::String problem, refusal;                    // the thread's own until `done`
    bool empty = false;
    std::atomic<int64_t> frames { 0 };
    std::atomic<bool> stop { false }, paused { false }, done { false }, whole { false };
    std::thread thread;
};

/** The settings of a song's plugins, for a render of it. */
EditBinder::StateLoader stateLoaderFor (const Project&);

} // namespace bl
