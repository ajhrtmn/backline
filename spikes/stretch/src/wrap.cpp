#include "rubberband/RubberBandStretcher.h"
#include "signalsmith-stretch.h"
#include <algorithm>
#include <map>
#include <vector>

using RB = RubberBand::RubberBandStretcher;

// Returns how many frames came out before being cut or padded to `out`.
extern "C" size_t sp_rubberband(int finer, size_t rate, size_t ch, const float* const* in, size_t n,
                                const size_t* pts, size_t npts, float* const* out, size_t m) {
    int o = RB::OptionProcessOffline | RB::OptionThreadingNever | RB::OptionChannelsTogether
          | (finer ? RB::OptionEngineFiner : RB::OptionEngineFaster);
    RB s(rate, ch, o, double(m) / double(n), 1.0);
    s.setExpectedInputDuration(n);
    std::map<size_t, size_t> k;
    // Not the last: the ratio says where it ends, and as a key frame it makes 0/0.
    for (size_t i = 0; i + 1 < npts; ++i) k[pts[2 * i]] = pts[2 * i + 1];
    if (npts > 2) s.setKeyFrameMap(k);
    const size_t B = 4096;
    s.setMaxProcessSize(B);
    std::vector<const float*> p(ch);
    for (size_t a = 0; a < n; a += B) {
        for (size_t c = 0; c < ch; ++c) p[c] = in[c] + a;
        s.study(p.data(), std::min(B, n - a), a + B >= n);
    }
    std::vector<std::vector<float>> t(ch, std::vector<float>(B));
    std::vector<float*> q(ch);
    for (size_t c = 0; c < ch; ++c) q[c] = t[c].data();
    size_t got = 0;
    auto drain = [&] {
        while (s.available() > 0) {
            size_t r = s.retrieve(q.data(), std::min<size_t>(B, s.available()));
            for (size_t c = 0; c < ch; ++c)
                for (size_t i = 0; i < r && got + i < m; ++i) out[c][got + i] = t[c][i];
            got += r;
        }
    };
    for (size_t a = 0; a < n; a += B) {
        for (size_t c = 0; c < ch; ++c) p[c] = in[c] + a;
        s.process(p.data(), std::min(B, n - a), a + B >= n);
        drain();
    }
    drain();
    return got;
}

struct At {
    const float* const* p; size_t o;
    const float* operator[](int c) const { return p[c] + o; }
};
struct AtOut {
    float* const* p; size_t o;
    float* operator[](int c) const { return p[c] + o; }
};

// The input is padded with silence at the end by the caller.
extern "C" void sp_signalsmith(size_t rate, size_t ch, const float* const* in, size_t n,
                               const size_t* pts, size_t npts, float* const* out, size_t m) {
    signalsmith::stretch::SignalsmithStretch<float> s(1);
    s.presetDefault(int(ch), float(rate));
    double r0 = double(pts[2]) / double(pts[3]);
    size_t seek = size_t(s.outputSeekLength(float(r0)));
    s.outputSeek(At{in, 0}, int(seek));
    // From here each output block gets the recording that far on.
    size_t i = 1, done = 0, read = seek;
    const size_t B = 512;
    while (done < m) {
        size_t b = std::min(B, m - done), y = done + b;
        while (i + 1 < npts && pts[2 * i + 1] < y) ++i;
        double x0 = double(pts[2 * i - 2]), y0 = double(pts[2 * i - 1]);
        double x = x0 + (double(y) - y0) * (double(pts[2 * i]) - x0) / (double(pts[2 * i + 1]) - y0);
        size_t want = std::max(read, std::min(n, size_t(x) + seek));
        s.process(At{in, read}, int(want - read), AtOut{out, done}, int(b));
        read = want; done = y;
    }
}
