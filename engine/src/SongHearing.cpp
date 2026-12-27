// SPDX-License-Identifier: GPL-3.0-or-later
#include "SongHearing.h"

namespace bl
{

struct SongHearing::Render : private SongRender::Taker
{
    Render (tracktion::Engine& engine, rust::Box<HearJob> j, const SongRender::From& from) : job (std::move (j))
    {
        SongRender::Stretch part;
        part.rate = job->rate();
        part.from = job->start();
        part.most = job->most();
        part.giveWay = true;
        render.reset (new SongRender (engine, job->song(), from, *this, part));
    }
    ~Render() override  { render = nullptr; }

    void add (rust::Slice<const float> l, rust::Slice<const float> r) override
    {
        job->add (l, r);
        heard += (int64_t) l.size();
    }
    uint64_t quietFor() const override  { return job->quiet_for(); }
    void lacks (int files, int plugins) override  { job->lacks ((uint32_t) files, (uint32_t) plugins); }
    void over() override                { job->over (job->most() > 0 && heard >= job->most()); }

    /** Once it's done. */
    void finish()
    {
        if (render->isEmpty())
        {
            try { over(); } // silence, then
            catch (const std::exception& e) { job->failed (e.what()); }
        }
        else if (render->getProblem().isNotEmpty())
            job->failed (toRust (render->getProblem()));
        else if (render->getRefusal().isNotEmpty())
            job->failed (toRust (render->getRefusal()));
    }

    rust::Box<HearJob> job;
    int64_t heard = 0;
    std::unique_ptr<SongRender> render;
};

SongHearing::SongHearing (tracktion::Engine& e, const Hearing& deck) : engine (e), hearing (deck.share()) {}
SongHearing::~SongHearing() = default;

bool SongHearing::follow (const Project& project, const std::function<SongRender::From()>& from, const BridgeHearAt& at)
{
    // The device's own rate: known before anything has played.
    if (auto* device = engine.getDeviceManager().deviceManager.getCurrentAudioDevice())
        hearing->play_at (device->getCurrentSampleRate());
    const bool news = project.follow_hearing (*hearing, at);
    for (auto i = renders.begin(); i != renders.end();)
    {
        auto& r = **i;
        // A take is worth more than a render that's done sooner.
        r.render->setPaused (at.recording || r.job->waits());
        if (r.render->isDone())
            r.finish();
        i = r.render->isDone() || ! r.job->wanted() ? renders.erase (i) : i + 1;
    }
    // Beginning one holds the window for a moment, so one at a time.
    if (! at.recording && hearing->has_job())
    {
        try { renders.push_back (std::make_unique<Render> (engine, hearing->take_job(), from())); }
        catch (const std::exception& e) { hearing->give_up (e.what()); }
    }
    return news;
}

} // namespace bl
