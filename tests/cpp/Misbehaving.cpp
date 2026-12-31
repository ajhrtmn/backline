// A plugin made to crash, hang and lie at each moment it can (alpha piece 6):
// the song is whole and plays again within one restart. What goes wrong does
// so in a copy of this program; then this one is the restart.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "Installed.h"
#include "KeptStates.h"
#include "PluginWatch.h"

#if ! JUCE_WINDOWS
 #include <cstdlib>
#endif

namespace
{
using bl::Doing;
struct Moment { const char* word; Doing doing; const char* during; };
const Moment moments[] = {
    { "load", Doing::load, "loading" },          { "settings", Doing::settings, "given its settings" },
    { "prepare", Doing::prepare, "getting ready" }, { "play", Doing::play, "while it was playing" },
    { "keep", Doing::keep, "being saved" },      { "window", Doing::window, "window was opening" },
    { "close", Doing::close, "being closed" },
};
const char* const plugin = "BLTest:Test Gain";

/** A folder with a song in it: a tone through the plugin, turned to 0.5. */
struct Home
{
    juce::File dir = juce::File::createTempFile ("misbehaving");
    juce::String hash;
    Home() { dir.createDirectory(); }
    ~Home() { dir.deleteRecursively(); }
    juce::String song() const { return dir.getChildFile ("Song.backline").getFullPathName(); }
};

te::ExternalPlugin* gainOf (Stage& s)
{
    return dynamic_cast<te::ExternalPlugin*> (s.binder->keptPlugin (bl::toJuce (s.song->nodes()[(size_t) nodeIndex (*s.song, "Tone")].id), 0));
}

void useStates (Stage& s)
{
    s.binder->setStateLoader ([&s] (const juce::String& h) { return bl::stateLoaderFor (*s.song) (h); });
}

juce::String stateOf (Stage& s)
{
    return bl::toJuce (s.song->nodes()[(size_t) nodeIndex (*s.song, "Tone")].inserts[0].state);
}

void makeSong (Home& h)
{
    Stage s;
    install (s);
    s.song = bl::project_create_at (bl::toRust (h.song()), "Song");
    for (const char* l : { "click off", "countin 0", "track.add audio Tone" })
        s.song->run_command (l, 0);
    const auto got = s.song->import_audio (s.song->nodes()[0].id, bl::toRust (s.tone.getFile().getFullPathName()), 0);
    s.toneId = bl::toJuce (got.asset);
    if (s.song->clips().size() == 0)
        s.run ("clip.add Tone tone 0s 60s");
    s.run ("insert.add Tone \"ext:BLTest:Test Gain\"");
    useStates (s);
    s.bind();
    auto* p = gainOf (s);
    CHECK (p != nullptr);
    if (p != nullptr)
        dynamic_cast<Hosted*> (p->getAudioPluginInstance())->gain->setValueNotifyingHost (0.5f);
    CHECK (bl::keepPluginStates (*s.song, *s.binder));
    s.song->save_to_disk();
    h.hash = stateOf (s);
    CHECK (h.hash.isNotEmpty());
    s.song->close_session();
}

/** The loudest of the next half second or so. */
float loud (Stage& s)
{
    float most = 0;
    for (int i = 0; i < 100; ++i)
    {
        s.sound();
        most = juce::jmax (most, s.buf.getMagnitude (0, block));
    }
    return most;
}
} // namespace

/** The copy: <how> <moment> <folder>. 77 if nothing went wrong. */
int misbehave (const juce::StringArray& args)
{
    const auto how = args[0], moment = args[1];
    const juce::File dir (args[2]);
    // Its test sounds go where the test tidies up: this copy won't live to.
   #if JUCE_WINDOWS
    _putenv_s ("TMP", dir.getFullPathName().toRawUTF8());
   #else
    setenv ("TMPDIR", dir.getFullPathName().toRawUTF8(), 1);
    setenv ("HOME", dir.getFullPathName().toRawUTF8(), 1); // not the settings of four at once
   #endif
    bl::CrashReporter::install (dir.getChildFile ("Crashes"));
    bl::PluginWatch::start (dir.getChildFile ("Runs"));
    bl::HangWatcher watch (10);
    watch.ask = [&dir] (const juce::String& title, const juce::String& says, const std::function<bool()>& goesOn)
    {
        if (! goesOn())
            return false;
        dir.getChildFile ("asked.txt").replaceWithText (title + "\n" + says);
        return true;
    };
    watch.leave = [] { bl::PluginWatch::endNow(); };
    if (how != "frozen")
        watch.begin();

    Stage s;
    install (s);
    s.song = bl::project_open_at (bl::toRust (dir.getChildFile ("Song.backline").getFullPathName()));
    bl::PluginWatch::run()->up();
    // Work that's in an autosave only.
    s.song->run_command ("track.add audio Lately", 0);
    s.song->autosave (juce::Time::currentTimeMillis());

    Hosted::at = [how, moment, dir] (Doing d)
    {
        for (const auto& m : moments)
            if (m.doing == d && moment == m.word)
            {
                if (how == "frozen")
                    dir.getChildFile ("frozen.txt").create();
                if (how == "crash")
                {
                    volatile int* volatile nowhere = nullptr;
                    *nowhere = 1;
                }
                if (how == "abort")
                    std::abort();
                for (;;)
                    juce::Thread::sleep (100);
            }
    };
    useStates (s);
    s.own = [&s] (const juce::String&) { return s.tone.getFile(); };
    s.bind();
    s.settle();
    if (how == "alone")
    {
        juce::DynamicLibrary lib (BL_TEST_GAIN);
        std::thread ([&] { reinterpret_cast<void (*)()> (lib.getFunction ("crash_by_itself"))(); }).join();
        return 77;
    }
    // As a device does: not on the window's thread.
    s.start();
    std::atomic<bool> over { false };
    std::thread device ([&] { for (int i = 0; i < 200; ++i) s.sound(); over = true; });
    while (! over)
        juce::MessageManager::getInstance()->runDispatchLoopUntil (5);
    device.join();
    bl::keepPluginStates (*s.song, *s.binder);
    if (auto* p = gainOf (s))
        p->createEditor();
    s.run ("insert.remove Tone 1");
    s.apply();
    s.settle();
    juce::MessageManager::getInstance()->runDispatchLoopUntil (1500);
    return 77;
}

namespace
{
juce::StringArray copyOf (const Home& h, const char* how, const char* moment)
{
    return { juce::File::getSpecialLocation (juce::File::currentExecutableFile).getFullPathName(), "--misbehave", how, moment, h.dir.getFullPathName() };
}

/** Backline started again after it: whole, playing, and the plugin back when
    it's asked for. Gives how long it was until something was heard, in ms. */
double restart (Home& h, const juce::String& what, const char* during)
{
    auto ok = [&what] (bool fine, const char* said)
    {
        if (! fine)
            std::cerr << "    " << what << ": " << said << "\n";
        CHECK (fine);
    };
    // Read before it's learnt from and removed: a failure shows it.
    juce::String wrote;
    for (const auto& f : h.dir.getChildFile ("Runs").findChildFiles (juce::File::findFiles, false, "run-*.txt"))
        wrote << f.loadFileAsString().trim() << "\n";
    const auto began = nowMs();
    bl::PluginWatch::start (h.dir.getChildFile ("Runs"));
    auto* run = bl::PluginWatch::run();
    if (run->blamed() != 1)
        std::cerr << "    " << what << ", the last run wrote:\n" << wrote << "\n";
    ok (run->blamed() == 1 && run->is_off (bl::toRust (plugin)), "the plugin isn't left off");
    ok (run->off().size() == 1 && bl::toJuce (run->off()[0].says).contains (during), "it doesn't say when");
    if (run->off().size() == 1 && ! bl::toJuce (run->off()[0].says).contains (during))
        std::cerr << "      " << bl::toJuce (run->off()[0].says) << "\n";
    double heardAt = 0;
    {
        Stage s;
        install (s);
        s.song = bl::project_open_at (bl::toRust (h.song()));
        const auto autosave = s.song->newer_autosave();
        ok (! autosave.empty(), "what was done last isn't there");
        if (! autosave.empty())
            s.song->recover_autosave (rust::Str (autosave.data(), autosave.size()));
        ok (nodeIndex (*s.song, "Lately") >= 0 && s.song->nodes().size() == 2, "the song isn't whole");
        useStates (s);
        s.own = [&s] (const juce::String&) { return s.tone.getFile(); };
        s.bind();
        ok (gainOf (s) == nullptr, "the plugin was loaded");
        s.play (false);
        const auto without = loud (s);
        heardAt = nowMs() - began;
        ok (without > 0.05f, "nothing is heard");
        // A save while it's off forgets none of its settings.
        bl::keepPluginStates (*s.song, *s.binder);
        s.song->save_to_disk();
        ok (stateOf (s) == h.hash, "its settings are forgotten");
        // "Try it again".
        ok (run->turn (bl::toRust (plugin), true), "it can't be given back");
        s.binder->lookForPluginsAgain();
        s.apply();
        s.settle();
        auto* p = gainOf (s);
        ok (p != nullptr && ! p->isMissing(), "it isn't back");
        if (p != nullptr && ! p->isMissing())
            ok (std::abs (dynamic_cast<Hosted*> (p->getAudioPluginInstance())->gain->get() - 0.5f) < 1.0e-4f, "it's back without its settings");
        loud (s);
        const auto with = loud (s);
        ok (std::abs (with - without * 0.5f) < without * 0.05f, "it isn't heard");
        s.song->close_session();
    }
    bl::PluginWatch::end();
    return heardAt;
}

void each (const char* how)
{
    // Two at a time: each has an engine of its own.
    constexpr int atOnce = 2;
    double longest = 0;
    for (int from = 0; from < (int) std::size (moments); from += atOnce)
    {
        const int to = juce::jmin (from + atOnce, (int) std::size (moments));
        std::vector<std::unique_ptr<Home>> homes;
        std::vector<std::unique_ptr<juce::ChildProcess>> copies;
        for (int i = from; i < to; ++i)
        {
            homes.push_back (std::make_unique<Home>());
            makeSong (*homes.back());
            copies.push_back (std::make_unique<juce::ChildProcess>());
            CHECK (copies.back()->start (copyOf (*homes.back(), how, moments[i].word), 0));
        }
        for (int i = from; i < to; ++i)
        {
            auto& copy = *copies[(size_t) (i - from)];
            const auto what = juce::String (how) + " at " + moments[i].word;
            const bool ended = copy.waitForProcessToFinish (60000);
            CHECK (ended);
            if (! ended)
                copy.kill();
            if (copy.getExitCode() == 77)
                std::cerr << "    " << what << ": nothing went wrong\n";
            CHECK (copy.getExitCode() != 77);
            if (juce::String (how) == "hang")
                CHECK (homes[(size_t) (i - from)]->dir.getChildFile ("asked.txt").loadFileAsString().contains ("Test Gain isn't answering"));
            longest = juce::jmax (longest, restart (*homes[(size_t) (i - from)], what, moments[i].during));
        }
    }
    std::cout << "    " << how << " at 7 moments: the song played again " << juce::roundToInt (longest) << " ms after the start, at most\n";
    CHECK (longest < 5000.0 * perfSlack());
}
} // namespace

void misbehavingTests()
{
    run ("misbehaving: a plugin that crashes, at each moment it can, costs that plugin only", [] { each ("crash"); });
    run ("misbehaving: one that gives up and ends the program is known too", [] { each ("abort"); });
    run ("misbehaving: one that hangs is named and can be switched off, at each moment", [] { each ("hang"); });

    run ("misbehaving: it crashes on a thread of its own, and the stack says whose that was", []
    {
        Home h;
        makeSong (h);
        juce::ChildProcess copy;
        CHECK (copy.start (copyOf (h, "alone", "-"), 0) && copy.waitForProcessToFinish (60000));
        restart (h, "alone", "in its code");
    });

    run ("misbehaving: Backline ended by force while a plugin hung leaves that plugin off", []
    {
        Home h;
        makeSong (h);
        juce::ChildProcess copy;
        CHECK (copy.start (copyOf (h, "frozen", "window"), 0));
        auto inIt = [&h] { return h.dir.getChildFile ("frozen.txt").existsAsFile(); };
        for (int i = 0; i < 600 && ! inIt(); ++i)
            juce::Thread::sleep (50);
        CHECK (inIt());
        CHECK (copy.kill());
        copy.waitForProcessToFinish (10000);
        restart (h, "frozen", "window was opening");
    });

    run ("misbehaving: one that lies about its delay, its tail or its sound doesn't take the song with it", []
    {
        struct Lie { const char* what; int late; double tail; bool broken; };
        for (const auto& lie : { Lie { "a delay under nothing", -5000, 0, false }, Lie { "a delay of hours", 0x7fffff00, 0, false },
                                 Lie { "a delay of a minute", 48000 * 60, 0, false }, Lie { "one of two seconds, which may be so", 96000, 0, false },
                                 Lie { "a tail without end", 0, std::numeric_limits<double>::infinity(), false },
                                 Lie { "a tail that's no number", 0, std::numeric_limits<double>::quiet_NaN(), false },
                                 Lie { "a sound that's no number", 0, 0, true } })
        {
            Hosted::setLate (0, lie.late);
            Hosted::tail = lie.tail;
            Hosted::broken = lie.broken;
            {
                Stage s;
                install (s);
                s.run ("track.add audio Liar");
                s.run ("clip.add Liar tone 0s 60s");
                s.run ("insert.add Liar \"ext:BLTest:Test Gain\"");
                s.bind();
                const auto began = nowMs();
                s.start();
                // The honest track is four times as loud as the liar's. What's
                // believed is ten seconds at most (TracktionFixes.cmake).
                double heardAt = -1;
                bool finite = true;
                for (int i = 0; i < (int) (12.0 * rate) / block && heardAt < 0; ++i)
                {
                    s.sound();
                    const auto now = s.buf.getMagnitude (0, block);
                    finite = finite && std::isfinite (now);
                    if (now > 0.2f)
                        heardAt = i * block / rate;
                }
                auto* liar = dynamic_cast<te::ExternalPlugin*> (s.binder->keptPlugin (bl::toJuce (s.song->nodes()[(size_t) nodeIndex (*s.song, "Liar")].id), 0));
                CHECK (liar != nullptr && ! liar->isMissing());
                const auto believed = liar != nullptr ? liar->getLatencySeconds() : -1.0;
                std::cout << "    " << lie.what << ": taken as " << believed << " s, the song is heard after " << heardAt << " s\n";
                CHECK (finite && believed >= 0 && believed <= 10.0 && heardAt >= 0 && heardAt < believed + 0.5);
                CHECK (nowMs() - began < 10000.0 * perfSlack());
            }
        }
        Hosted::setLate (0, 0);
        Hosted::tail = 0;
        Hosted::broken = false;
    });

    run ("misbehaving: in a safe start no installed plugin is loaded, and the song keeps them", []
    {
        Home h;
        makeSong (h);
        bl::PluginWatch::start (h.dir.getChildFile ("Runs"));
        bl::PluginWatch::run()->go_safe();
        {
            Stage s;
            install (s);
            s.song = bl::project_open_at (bl::toRust (h.song()));
            useStates (s);
            s.own = [&s] (const juce::String&) { return s.tone.getFile(); };
            s.bind();
            CHECK (gainOf (s) == nullptr);
            s.play (false);
            CHECK (loud (s) > 0.05f && stateOf (s) == h.hash);
            s.song->close_session();
        }
        bl::PluginWatch::end();
    });

    run ("misbehaving: saying who is in a plugin costs a block nothing you'd notice", []
    {
        Hosted p;
        bl::pluginIs (&p, Hosted::about());
        const auto began = nowMs();
        {
            const bl::rt::ScopedNoAlloc none;
            for (int i = 0; i < 100000; ++i)
                const bl::InPlugin in (&p, Doing::play);
        }
        const auto each = (nowMs() - began) * 1.0e6 / 100000; // ns
        std::cout << "    " << juce::roundToInt (each) << " ns each\n";
        CHECK (each < 2000.0 * perfSlack());
        CHECK (bl::thisThreadsCall().host == nullptr);
        bl::PluginCall none[4];
        CHECK (bl::callsIntoPlugins (none, 4) == 0);
    });
}
