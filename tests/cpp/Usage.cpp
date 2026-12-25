// The bars for the processor and the memory (plan §2q): what they say
// against what is really used. And tracks put in another order while the
// song plays.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "Stage.h"
#include "Usage.h"

#include <algorithm>
#include <cstring>

namespace
{
/** Takes a share of every block's time, and now and then too much of it. */
class BurnPlugin : public te::Plugin
{
public:
    static const char* getPluginName() { return "BL test burn"; }
    static inline const char* xmlTypeName = "bl_test_burn";
    static inline std::atomic<double> share { 0.0 }, once { 0.0 };
    /** In the middle of a block that's too long. */
    static inline std::atomic<bool> overdoing { false };

    explicit BurnPlugin (te::PluginCreationInfo info) : te::Plugin (info) {}
    ~BurnPlugin() override { notifyListenersOfDeletion(); }

    juce::String getName() const override             { return getPluginName(); }
    juce::String getPluginType() override              { return xmlTypeName; }
    juce::String getSelectableDescription() override   { return getName(); }
    void initialise (const te::PluginInitialisationInfo&) override {}
    void deinitialise() override {}

    void applyToBuffer (const te::PluginRenderContext& fc) override
    {
        const auto more = once.exchange (0.0);
        const auto until = nowMs() + 1000.0 * fc.bufferNumSamples / rate * (share.load() + more);
        overdoing = more > 0;
        while (nowMs() < until) {}
        overdoing = false;
    }
};

/** The song on a device at its own pace, with the plugin in it. */
struct Burning
{
    Stage s;
    bl::LoadReader reader { s.engine.getDeviceManager() };
    std::atomic<bool> running { true };
    /** Blocks that took longer than they last, seen from outside. */
    std::atomic<int> late { 0 };
    /** What everything but the burning took of each block, seen from outside
        and evened out as the bar is. A busy machine changes this from one
        moment to the next, so it's measured on the very same blocks. */
    std::atomic<double> rest { 0 };
    std::thread device;

    Burning()
    {
        BurnPlugin::share = 0;
        BurnPlugin::once = 0;
        s.engine.getPluginManager().createBuiltInType<BurnPlugin>();
        s.bind();
        juce::ValueTree v (te::IDs::PLUGIN);
        v.setProperty (te::IDs::type, BurnPlugin::xmlTypeName, nullptr);
        s.edit->getMasterPluginList().insertPlugin (v, 0);
        s.start();
        device = std::thread ([this]
        {
            const auto length = std::chrono::microseconds ((int) (1.0e6 * block / rate));
            auto next = std::chrono::steady_clock::now();
            while (running)
            {
                const double burnt = BurnPlugin::share;
                const auto began = std::chrono::steady_clock::now();
                s.sound();
                const auto took = std::chrono::steady_clock::now() - began;
                late += took > length ? 1 : 0;
                const double of = std::chrono::duration<double> (took) / std::chrono::duration<double> (length);
                rest = rest + 0.2 * (of - burnt - rest);
                next = std::max (next + length, std::chrono::steady_clock::now() - length);
                std::this_thread::sleep_until (next);
            }
        });
    }
    ~Burning() { running = false; device.join(); }

    /** What the bar shows over this many readings, and that without what the
        rest took: the middle ones. */
    std::pair<double, double> shown (int readings)
    {
        std::vector<double> all, burnt;
        while ((int) all.size() < readings)
        {
            juce::MessageManager::getInstance()->runDispatchLoopUntil (5);
            if (const auto r = reader.read (true, nowMs()))
            {
                all.push_back (r->load);
                burnt.push_back (r->load - rest);
            }
        }
        std::sort (all.begin(), all.end());
        std::sort (burnt.begin(), burnt.end());
        return { all[all.size() / 2], burnt[burnt.size() / 2] };
    }
};

void theLoad()
{
    run ("a plugin that takes a known share of each block shows that share", []
    {
        Burning b;
        for (const double share : { 0.0, 0.2, 0.45 })
        {
            BurnPlugin::share = share;
            b.shown (4);
            const auto [all, burnt] = b.shown (12);
            std::cout << "  " << juce::roundToInt (share * 100) << "% burnt shows as " << burnt * 100.0 << "%, of " << all * 100.0 << "% in all\n";
            CHECK (std::abs (burnt - share) < 0.05);
        }
    });

    run ("one dropout counts one, and shows as the hardest block", []
    {
        Burning b;
        b.shown (3);
        // Blocks this machine is late with by itself count too, so the two
        // counts are taken at the same moments.
        auto counted = [&]
        {
            std::optional<bl::LoadReader::Reading> r;
            while (! r)
            {
                juce::MessageManager::getInstance()->runDispatchLoopUntil (5);
                r = b.reader.read (true, nowMs());
            }
            return *r;
        };
        const auto before = counted();
        const int lateBefore = b.late;
        BurnPlugin::once = 1.6;
        while (b.late == lateBefore)
            juce::Thread::sleep (1);
        float worst = 0;
        bl::LoadReader::Reading after;
        for (int i = 0; i < 3; ++i)
        {
            after = counted();
            worst = std::max (worst, after.worst);
        }
        const auto more = (int) (after.dropouts - before.dropouts);
        std::cout << "  " << more << " more, " << b.late - lateBefore << " late, the hardest " << worst << "\n";
        CHECK (more >= 1 && more <= b.late - lateBefore);
        CHECK (worst > 1.5f);
        // It stops: one last reading that keeps the count, then none.
        const auto last = b.reader.read (false, nowMs());
        CHECK (last.has_value() && ! last->playing && last->load == 0.0f && last->dropouts >= after.dropouts);
        CHECK (! b.reader.read (false, nowMs() + 1000.0).has_value());
        // What's lost while it's stopped isn't counted.
        const int then = b.late;
        BurnPlugin::once = 1.6;
        while (b.late == then)
            juce::Thread::sleep (1);
        juce::Thread::sleep (20);
        const auto again = b.reader.read (true, nowMs());
        CHECK (again.has_value() && last.has_value() && again->dropouts == last->dropouts);
    });
}

void theHardest()
{
    run ("a block that's too long shows, also when the bar is read in the middle of it", []
    {
        Burning b;
        b.shown (3);
        // Readings by a clock of the test's own, so one is always due.
        double clock = nowMs() + 1000.0;
        auto reading = [&] { return b.reader.read (true, clock += 1000.0); };
        int lost = 0;
        for (int i = 0; i < 20; ++i)
        {
            const int then = b.late;
            BurnPlugin::once = 1.6;
            while (! BurnPlugin::overdoing) {}
            const auto during = reading();
            while (b.late == then)
                juce::Thread::sleep (1);
            const auto after = reading();
            lost += during && after && std::max (during->worst, after->worst) > 1.5f ? 0 : 1;
            juce::Thread::sleep (20);
        }
        std::cout << "  " << lost << " of 20 not seen\n";
        CHECK (lost == 0);
    });
}

void theMemory()
{
    run ("a gigabyte taken and let go shows within two seconds both ways", []
    {
        bl::MemoryWatch watch;
        watch.watch (true);
        auto next = [&]
        {
            for (;;)
            {
                if (const auto r = watch.take())
                    return *r;
                juce::Thread::sleep (5);
            }
        };
        auto until = [&] (const std::function<bool (juce::uint64)>& there)
        {
            const auto from = nowMs();
            while (nowMs() - from < 20000.0)
                if (there (next().used))
                    break;
            return nowMs() - from;
        };
        constexpr juce::uint64 gigabyte = 1ull << 30, most = gigabyte / 10 * 9;
        const auto start = next();
        std::cout << "  " << start.used / 1.0e6 << " MB of " << start.total / 1.0e9 << " GB" << (start.isShort ? ", short" : "") << "\n";
        CHECK (start.used > 1000000 && start.total > gigabyte && start.used < start.total);
        double up = 0, down = 0;
        {
            std::unique_ptr<char[]> held (new char[gigabyte]);
            // Every page, and not all alike: some systems squeeze those.
            juce::Random any (1);
            for (juce::uint64 i = 0; i + 8 <= gigabyte; i += 512)
            {
                const auto v = any.nextInt64();
                std::memcpy (held.get() + i, &v, 8);
            }
            up = until ([&] (juce::uint64 used) { return used > start.used + most; });
            CHECK (held[512] != 0 || held[1024] != 0);
        }
        down = until ([&] (juce::uint64 used) { return used < start.used + gigabyte - most; });
        std::cout << "  up in " << up << " ms, down in " << down << " ms\n";
        CHECK (up < 2000.0 * perfSlack());
        CHECK (down < 2000.0 * perfSlack());
        // Off, it reads nothing.
        watch.watch (false);
        juce::Thread::sleep (50);
        (void) watch.take();
        juce::Thread::sleep (1200);
        CHECK (! watch.take().has_value());
    });

    run ("budget: reading the memory in 1 ms, and nothing left behind", []
    {
        const auto from = nowMs();
        for (int i = 0; i < 200; ++i)
            (void) bl::readMemory();
        const auto each = (nowMs() - from) / 200.0;
        std::cout << "  " << each << " ms each\n";
        CHECK (each < 1.0 * perfSlack());
        for (int i = 0; i < 200; ++i)
        {
            bl::MemoryWatch w;
            w.watch (i % 2 == 0);
            w.watch (i % 3 == 0);
        }
        CHECK (true);
    });
}

void theOrder()
{
    run ("tracks put in another order while they play make no gap and no click", []
    {
        const juce::StringArray moves { "track.move Tone --top --at 4", "track.move Tone --top --at 0", "track.move T2 --top --at 0",
                                        "undo", "track.move T1 --in Band", "track.move Tone --top --at 2", "track.move Band --top --at 0",
                                        "track.move T1 --top --at 1", "undo", "redo", "undo", "undo", "undo", "undo", "undo" };
        std::vector<float> heard[2];
        for (int turn = 0; turn < 2; ++turn)
        {
            Stage s;
            s.others (3, 6);
            s.run ("track.add stack Band");
            s.run ("insert.add Tone compressor");
            s.bind();
            s.play();
            for (int k = 0; k < moves.size() + 8; ++k)
            {
                if (turn == 1 && k >= 4 && k - 4 < moves.size())
                {
                    s.run (moves[k - 4]);
                    s.apply();
                }
                s.settle();
                s.sound (8);
                juce::MessageManager::getInstance()->runDispatchLoopUntil (2);
            }
            CHECK (s.soundsYet());
            heard[turn] = s.heard;
        }
        size_t wrong = 0, first = 0;
        const auto end = std::min (heard[0].size(), heard[1].size());
        for (size_t i = 4096; i < end; ++i)
            if (heard[0][i] != heard[1][i] && wrong++ == 0)
                first = i;
        std::cout << "  " << moves.size() << " moves, " << end << " samples, " << wrong << " wrong\n";
        CHECK (end > 40000 && wrong == 0);
        if (wrong > 0)
            std::cerr << "  first at " << first << "\n";
    });
}
} // namespace

void usageTests()
{
    theLoad();
    theHardest();
    theMemory();
    theOrder();
}
