// Rubber Band's offline mode as a few plain C calls, for lib.rs. Nothing it
// throws (it runs out of memory, say) gets past here.

#include "rubberband/RubberBandStretcher.h"

#include <map>
#include <new>

using RubberBand::RubberBandStretcher;

namespace
{
    // Its warnings go nowhere: what matters is checked in lib.rs.
    struct Quiet : RubberBandStretcher::Logger
    {
        void log (const char*) override {}
        void log (const char*, double) override {}
        void log (const char*, double, double) override {}
    };

    template <typename F>
    bool carefully (F f) noexcept
    {
        try { f(); return true; }
        catch (...) { return false; }
    }
}

extern "C"
{
    // `points` are `count` pairs of (frame in, frame out), start and end
    // left out: the ratio of the lengths says where the end is.
    void* bl_rb_new (size_t rate, size_t channels, size_t in, size_t out, double pitch,
                     const size_t* points, size_t count, size_t block) noexcept
    {
        RubberBandStretcher* s = nullptr;
        const bool ok = carefully ([&]
        {
            const int options = RubberBandStretcher::OptionProcessOffline
                              | RubberBandStretcher::OptionEngineFiner
                              | RubberBandStretcher::OptionThreadingNever
                              | RubberBandStretcher::OptionChannelsTogether;
            s = new RubberBandStretcher (rate, channels, std::make_shared<Quiet>(), options,
                                         double (out) / double (in), pitch);
            s->setExpectedInputDuration (in);
            s->setMaxProcessSize (block);
            std::map<size_t, size_t> keys;
            for (size_t i = 0; i < count; ++i)
                keys[points[2 * i]] = points[2 * i + 1];
            if (! keys.empty())
                s->setKeyFrameMap (keys);
        });
        if (ok)
            return s;
        delete s;
        return nullptr;
    }

    void bl_rb_free (void* s) noexcept { delete static_cast<RubberBandStretcher*> (s); }

    bool bl_rb_study (void* s, const float* const* x, size_t frames, bool last) noexcept
    {
        return carefully ([&] { static_cast<RubberBandStretcher*> (s)->study (x, frames, last); });
    }

    bool bl_rb_process (void* s, const float* const* x, size_t frames, bool last) noexcept
    {
        return carefully ([&] { static_cast<RubberBandStretcher*> (s)->process (x, frames, last); });
    }

    // How many frames it gave, at most `frames`; 0 when there are none yet.
    size_t bl_rb_take (void* s, float* const* y, size_t frames) noexcept
    {
        size_t got = 0;
        carefully ([&]
        {
            auto* r = static_cast<RubberBandStretcher*> (s);
            const int ready = r->available();
            if (ready > 0)
                got = r->retrieve (y, frames < size_t (ready) ? frames : size_t (ready));
        });
        return got;
    }
}
