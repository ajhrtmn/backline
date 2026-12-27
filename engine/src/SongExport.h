// SPDX-License-Identifier: GPL-3.0-or-later
// SongExport: the whole song's mix to a WAV, as you hear it, while you go on
// working (SongRender).
#pragma once

#include "SongRender.h"

namespace bl
{

class SongExport : private SongRender::Taker
{
public:
    /** Begin: `out` is the file (Project::start_export). Everything here is
        the message thread's. */
    SongExport (tracktion::Engine&, const Project&, const EditBinder::AssetResolver&, rust::Box<Export> out);
    /** Gives up what isn't finished; no file is left. */
    ~SongExport() override;

    /** 0 to 1. */
    float getProgress() const         { return render->getProgress(); }
    bool isDone() const               { return render->isDone(); }
    /** Wait, while something matters more (a take). */
    void setPaused (bool wait)        { render->setPaused (wait); }

    /** Once it's done: put the file in its place. Gives what to say, and
        whether it went wrong. */
    struct Result { juce::String said; bool failed; };
    Result finish();

private:
    void add (rust::Slice<const float> l, rust::Slice<const float> r) override  { (*out)->add (l, r); }
    uint64_t quietFor() const override                                          { return (*out)->quiet_for(); }

    std::optional<rust::Box<Export>> out; // the render's own until it's done
    std::unique_ptr<SongRender> render;
};

} // namespace bl
