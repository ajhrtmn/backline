// SPDX-License-Identifier: GPL-3.0-or-later
// SongPrint: a bounce or a freeze being made while you go on working. What to
// render, the files and what they do to the song are Rust's (Printing); each
// song it's made from is played by a SongRender, one after the other.
#pragma once

#include "SongRender.h"

namespace bl
{

class SongPrint : private SongRender::Taker
{
public:
    /** Begin (Project::start_printing). Everything here is the message
        thread's. */
    SongPrint (tracktion::Engine&, rust::Box<Printing>, SongRender::From);
    /** Gives up what isn't finished: the song is as it was, and no file is
        left. */
    ~SongPrint() override;

    /** Go on with it: to be called now and then, with the song it's of. It
        waits for stretched sounds, then renders. Gives whether it's done. */
    bool follow (const Project&);
    /** Wait, while something matters more (a take). */
    void setPaused (bool);
    /** 0 to 1. */
    float getProgress() const;
    bool isFreeze() const             { return freeze; }

    /** Once it's done: put it in the song. Gives what to say, and whether it
        went wrong; then the song is as it was. */
    struct Result { juce::String said; bool failed; };
    Result finish (Project&, int64_t nowMs);

private:
    void add (rust::Slice<const float> l, rust::Slice<const float> r) override  { (*out)->add (l, r); }
    uint64_t quietFor() const override                                          { return (*out)->quiet_for(); }
    void over() override                                                        { (*out)->end_song(); }

    tracktion::Engine& engine;
    std::optional<rust::Box<Printing>> out; // the render's own while there is one
    rust::Box<PrintStop> stop;
    const SongRender::From from;
    const size_t songs;
    const bool freeze;
    size_t next = 0;
    bool ready = false, paused = false;
    juce::String problem;
    std::unique_ptr<SongRender> render;
};

} // namespace bl
