// What goes wrong around a recording, each caused on purpose with a made-up
// interface (alpha piece 5): what was sung is kept, it's said, and it goes on.
// By hand on real ones: docs/milestones/alpha-by-hand.md.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "DeviceKeeper.h"
#include "MadeUp.h"
#include "OnDisk.h"
#include "Usage.h"

namespace
{
/** A song on "Desk", with "Laptop" beside it, and one track armed on input 1
    that you hear yourself through. Wired as the app does it. */
struct Studio
{
    Desk desk;
    te::Engine engine { std::make_unique<bl::EngineSettings> ("BacklineTroubles"), nullptr, std::make_unique<HeadlessBehaviour>() };
    MadeUpInterfaces* type = nullptr;
    juce::File dir = juce::File::createTempFile ("troubles");
    rust::Box<bl::Project> song { bl::project_create_at (bl::toRust (dir.getFullPathName()), "Troubles") };
    std::unique_ptr<te::Edit> edit;
    std::unique_ptr<bl::EditBinder> binder;
    std::unique_ptr<bl::Recorder> rec;
    std::unique_ptr<bl::Transport> transport;
    std::unique_ptr<bl::DeviceKeeper> keeper;
    juce::StringArray lost, said, takes;
    /** Ahead of the real one: what waits half a minute doesn't here. */
    double ahead = 0;
    bool changed = false;
    struct Changes : juce::ChangeListener
    {
        std::function<void()> then;
        void changeListenerCallback (juce::ChangeBroadcaster*) override { then(); }
    };
    Changes changes;

    juce::AudioDeviceManager& devices()  { return engine.getDeviceManager().deviceManager; }
    juce::String open()
    {
        auto* d = devices().getCurrentAudioDevice();
        return d != nullptr && d->isOpen() ? d->getName() : juce::String();
    }

    explicit Studio (bool tells = true)
    {
        auto t = std::make_unique<MadeUpInterfaces> (desk, tells);
        type = t.get();
        devices().addAudioDeviceType (std::move (t));
        devices().setCurrentAudioDeviceType ("Made up", true);
        engine.getDeviceManager().setCpuLimitBeforeMuting (1.0e9);
        engine.getDeviceManager().initialise (2, 2);
        juce::AudioDeviceManager::AudioDeviceSetup s;
        s.inputDeviceName = s.outputDeviceName = "Desk";
        s.sampleRate = rate;
        s.bufferSize = block;
        CHECK (devices().setAudioDeviceSetup (s, true).isEmpty());
        engine.getDeviceManager().dispatchPendingUpdates();
        juce::MessageManager::getInstance()->runDispatchLoopUntil (100);
        engine.getDeviceManager().dispatchPendingUpdates();

        bl::registerBuiltInPlugins (engine);
        edit = bl::createBindableEdit (engine);
        binder = std::make_unique<bl::EditBinder> (*edit);
        for (const char* l : { "click off", "countin 0", "track.add audio Vox", "track.input Vox 1", "arm Vox", "monitor Vox on" })
            song->run_command (l, 0);
        binder->rebuild (*song, {});
        edit->dispatchPendingUpdatesSynchronously();
        rec = std::make_unique<bl::Recorder> (*edit, *binder);
        rec->onRecorded = [this] (rust::Box<bl::Capture> c)
        {
            try { takes.add (bl::toJuce (song->add_capture (std::move (c)))); }
            catch (const std::exception& e) { takes.add ("refused: " + juce::String::fromUTF8 (e.what())); }
        };
        keeper = std::make_unique<bl::DeviceKeeper> (devices(), tells);
        transport = std::make_unique<bl::Transport> (*edit, *rec);
        transport->onLost = [this] (const juce::String& why) { lost.add (why); };
        transport->onStalled = [this] { keeper->doubt(); };
        changes.then = [this] { changed = true; };
        devices().addChangeListener (&changes);
        CHECK (open() == "Desk");
    }

    ~Studio()
    {
        devices().removeChangeListener (&changes);
        transport->stop();
        rec->flush();
        transport = nullptr;
        rec = nullptr;
        keeper = nullptr;
        binder = nullptr;
        edit = nullptr;
        devices().closeAudioDevice();
        song->close_session();
        dir.deleteRecursively();
    }

    /** What the app does at each tick. */
    void tick()
    {
        juce::MessageManager::getInstance()->runDispatchLoopUntil (4);
        transport->poll (rate);
        const auto word = keeper->look (transport->isBusy(), nowMs() + ahead, std::exchange (changed, false));
        if (word.isNotEmpty())
            said.add (word);
    }
    bool until (const std::function<bool()>& so, double most = 20000.0)
    {
        for (const auto end = nowMs() + most; nowMs() < end;)
        {
            if (so())
                return true;
            tick();
        }
        return so();
    }
    void wait (double ms)  { until ([] { return false; }, ms); }

    juce::String record()  { return transport->record (*song, song->record_onto ("", {}).nodes); }
    juce::String play()    { return transport->play (*song, {}); }
    double heard()         { return transport->poll (rate).position / rate; }
    void stop()            { transport->stop(); rec->flush(); }
    bool hearsMyself()     { return until ([this] { return desk.out > 0.1f; }, 5000.0); }
    /** One more take, half a second of it, and you hear yourself meanwhile.
        The engine needs a moment to see a device that has just opened. */
    bool takesAgain()
    {
        const auto clips = song->clips().size();
        const int had = takes.size();
        desk.out = 0.0f;
        juce::String why;
        if (! until ([&] { return (why = record()).isEmpty(); }, 3000.0))
        {
            std::cout << "  not recording: " << why << "\n";
            return false;
        }
        const auto from = heard();
        const bool all = hearsMyself() && until ([&] { return heard() > from + 0.5; });
        stop();
        std::cout << "  again: " << (all ? "heard" : "not heard") << ", " << song->clips().size() << " clips\n";
        return all && takes.size() == had + 1 && song->clips().size() > clips;
    }
    std::vector<bl::BridgeWord> words (bl::AroundWatch::Reading around = {})
    {
        const auto w = rec->words (around);
        return { w.begin(), w.end() };
    }
    bool says (const char* what)
    {
        const auto all = words();
        return std::any_of (all.begin(), all.end(), [&] (const auto& w) { return bl::toJuce (w.says).contains (what); });
    }
    void tell() const
    {
        for (const auto& all : { lost, said, takes })
            for (const auto& x : all)
                std::cout << "  " << x << "\n";
    }
};
} // namespace

static void devicesThatGo()
{
    run ("trouble: an interface unplugged in a take keeps it, is used again when it's back, and you hear yourself again", []
    {
        Studio s;
        CHECK (s.record().isEmpty());
        CHECK (s.hearsMyself());
        CHECK (s.until ([&] { return s.heard() > 0.5; }));
        s.type->plug ("Desk", false);
        CHECK (s.until ([&] { return ! s.lost.isEmpty() && ! s.said.isEmpty() && ! s.takes.isEmpty(); }));
        CHECK (! s.rec->isRecording() && s.lost.size() == 1 && s.lost[0].contains ("kept"));
        CHECK (s.said[0] == "Desk was unplugged. Until it's back you're on Laptop");
        CHECK (s.open() == "Laptop");
        CHECK (s.song->clips().size() == 1 && ! s.takes[0].contains ("refused"));
        s.type->plug ("Desk", true);
        CHECK (s.until ([&] { return s.open() == "Desk" && s.said.size() == 2; }));
        CHECK (s.said[1] == "Desk is back and in use");
        // And everything is as it was.
        CHECK (s.takesAgain());
        CHECK (s.lost.size() == 1);
        s.tell();
    });

    run ("trouble: unplugged while the song plays, it plays on through what there is, and goes back only when it stops", []
    {
        Studio s;
        CHECK (s.play().isEmpty());
        CHECK (s.until ([&] { return s.heard() > 0.3; }));
        s.type->plug ("Desk", false);
        CHECK (s.until ([&] { return s.open() == "Laptop"; }));
        const auto at = s.heard();
        CHECK (s.until ([&] { return s.heard() > at + 0.3; }));
        s.type->plug ("Desk", true);
        s.ahead += 5000.0;
        s.wait (300);
        CHECK (s.open() == "Laptop" && s.transport->isBusy() && s.lost.isEmpty()); // not under a song
        s.transport->stop();
        CHECK (s.until ([&] { return s.open() == "Desk"; }));
        s.tell();
    });

    run ("trouble: unplugged without a word, as on Linux, it's noticed and used again when it's back", []
    {
        Studio s (false);
        CHECK (s.record().isEmpty());
        CHECK (s.until ([&] { return s.heard() > 0.3; }));
        s.type->plug ("Desk", false);
        CHECK (s.until ([&] { return ! s.said.isEmpty() && ! s.takes.isEmpty(); }));
        CHECK (s.lost.size() == 1 && s.lost[0].contains ("kept") && s.song->clips().size() == 1);
        CHECK (s.said[0].contains ("Desk was unplugged"));
        s.type->plug ("Desk", true);
        CHECK (s.until ([&] { return s.open() == "Desk"; }));
        CHECK (s.takesAgain());
        s.tell();
    });

    run ("trouble: taken by another program, it's tried a few times, said once, and never while it's in use", []
    {
        Studio s;
        s.desk.change ("Desk", [] (Desk::Box& b) { b.taken = true; });
        s.devices().closeAudioDevice();
        s.type->told();
        CHECK (s.until ([&] { return ! s.said.isEmpty(); }));
        CHECK (s.said[0].contains ("taken over or closed"));
        const int before = s.desk.opened;
        for (int i = 0; i < 40; ++i)
        {
            s.ahead += 5000.0;
            s.wait (10);
        }
        CHECK (s.desk.opened == before && s.said.size() == 2 && s.said[1].contains ("another program may have it"));
        // Picked by hand once it's free.
        s.desk.change ("Desk", [] (Desk::Box& b) { b.taken = false; });
        auto setup = s.devices().getAudioDeviceSetup();
        setup.inputDeviceName = setup.outputDeviceName = "Desk";
        CHECK (s.devices().setAudioDeviceSetup (setup, true).isEmpty());
        s.keeper->chosen();
        CHECK (s.open() == "Desk" && s.takesAgain());
        s.tell();
    });

    run ("trouble: another program changes the rate; it's set back once, and the second time it's followed", []
    {
        Studio s;
        const auto set = [&s] (double hz)
        {
            s.desk.change ("Desk", [hz] (Desk::Box& b) { b.rate = hz; });
            dynamic_cast<MadeUpInterface*> (s.devices().getCurrentAudioDevice())->follow (hz);
            s.type->told();
        };
        const auto now = [&s] { return s.devices().getCurrentAudioDevice()->getCurrentSampleRate(); };
        set (44100.0);
        CHECK (s.until ([&] { return ! s.said.isEmpty(); }) && s.until ([&] { return now() == rate; }));
        set (44100.0);
        CHECK (s.until ([&] { return s.said.size() == 2; }));
        s.wait (300);
        CHECK (now() == 44100.0 && s.said.size() == 2);
        CHECK (s.takesAgain());
        s.tell();
    });

    run ("trouble: a rate changed under a playing song doesn't stop it, and is set back when the song stops", []
    {
        Studio s;
        CHECK (s.play().isEmpty());
        CHECK (s.until ([&] { return s.heard() > 0.3; }));
        s.desk.change ("Desk", [] (Desk::Box& b) { b.rate = 44100.0; });
        dynamic_cast<MadeUpInterface*> (s.devices().getCurrentAudioDevice())->follow (44100.0);
        s.type->told();
        const auto at = s.heard();
        const auto from = nowMs();
        double stoppedAfter = -1;
        CHECK (s.until ([&]
        {
            if (stoppedAfter < 0 && ! s.transport->isBusy())
                stoppedAfter = nowMs() - from;
            return s.heard() > at + 0.5;
        }));
        if (stoppedAfter >= 0)
            std::cerr << "  stopped " << stoppedAfter << " ms after the change, at " << s.heard() << " s; it was at " << at << " s\n";
        CHECK (s.lost.isEmpty() && s.said.isEmpty() && s.transport->isBusy());
        s.transport->stop();
        CHECK (s.until ([&] { return s.devices().getCurrentAudioDevice()->getCurrentSampleRate() == rate; }));
        CHECK (s.said.size() == 1);
        s.tell();
    });

    run ("trouble: a device that gets stuck is started again, and the song plays on from there", []
    {
        Studio s;
        CHECK (s.play().isEmpty());
        CHECK (s.until ([&] { return s.heard() > 0.3; }));
        const int before = s.desk.opened;
        s.desk.stuck = true;
        const auto at = s.heard(), from = nowMs();
        CHECK (s.until ([&] { return s.heard() > at + 0.3; }));
        std::cout << "  silent for " << juce::roundToInt (nowMs() - from) << " ms\n";
        CHECK (s.desk.opened == before + 1 && s.lost.isEmpty() && s.transport->isBusy());
        // One that's stuck for good stops the song, in words, once.
        s.desk.change ("Desk", [] (Desk::Box& b) { b.taken = true; });
        CHECK (s.until ([&] { return ! s.lost.isEmpty(); }));
        CHECK (s.lost.size() == 1 && ! s.transport->isBusy());
        s.tell();
    });

    run ("trouble: the computer sleeps in the middle of a take; it's kept, and nothing sings into the gap", []
    {
        Studio s;
        double asleep = 0;
        s.transport->clock = [&] { return nowMs() + asleep; };
        CHECK (s.record().isEmpty());
        CHECK (s.until ([&] { return s.heard() > 0.5; }));
        CHECK (s.lost.isEmpty());
        asleep = 3600.0 * 1000.0;
        CHECK (s.until ([&] { return ! s.takes.isEmpty(); }));
        CHECK (s.lost.size() == 1 && s.lost[0].contains ("went to sleep") && s.lost[0].contains ("kept"));
        CHECK (s.song->clips().size() == 1 && ! s.transport->isBusy());
        CHECK (s.takesAgain());
        s.tell();
    });
}

static void busyWindow()
{
    run ("trouble: a window that's busy for six seconds in a looped take isn't a sleep, and the take goes on", []
    {
        Studio s;
        double ahead = 0;
        s.transport->clock = [&] { return nowMs() + ahead; };
        s.song->run_command ("cycle.set --from 0s --to 0.5s", 0);
        s.binder->rebuild (*s.song, {});
        CHECK (s.record().isEmpty());
        CHECK (s.until ([&] { return s.heard() > 0.2; }));
        // Nobody looks while the device goes on. It's faster than a real one.
        auto& dm = s.engine.getDeviceManager();
        const auto from = dm.getCurrentStreamTime(), t0 = nowMs();
        while (dm.getCurrentStreamTime() - from < 6.0 && nowMs() - t0 < 30000.0)
            juce::Thread::sleep (5);
        ahead = 6000.0 - (nowMs() - t0);
        s.wait (100);
        CHECK (s.lost.isEmpty() && s.rec->isRecording());
        s.stop();
        s.tell();
    });
}

static void saidInTime()
{
    run ("trouble: nothing coming in is said after two seconds, a shout and a dropout at once, and the take keeps the marks", []
    {
        Studio s;
        CHECK (s.words().empty());
        s.desk.sings = 0.0f;
        CHECK (s.record().isEmpty());
        CHECK (s.until ([&] { return s.heard() > 1.0; }));
        CHECK (s.words().empty()); // silence at the start is normal
        CHECK (s.until ([&] { return s.says ("Nothing is coming in on \"Vox\""); }));
        // The way out, if it's the system that keeps the sound away.
        const auto refused = s.words ({ -1, true });
        CHECK (refused.size() == 1 && bl::toJuce (refused[0].line) == "audio --allow");
        s.desk.sings = 0.25f;
        CHECK (s.until ([&] { return s.words().empty(); }));
        const auto full = s.words ({ (juce::int64) 150 << 20, false });
        CHECK (full.size() == 1 && bl::toJuce (full[0].says).contains ("room for"));
        s.desk.sings = 1.0f;
        CHECK (s.until ([&] { return s.says ("Too loud on \"Vox\""); }));
        s.desk.sings = 0.25f;
        ++s.desk.late;
        CHECK (s.until ([&] { return s.says ("dropped out once"); }));
        CHECK (s.rec->isRecording() && s.lost.isEmpty()); // it's only said
        s.stop();
        CHECK (s.words().empty() && s.takes.size() == 1);
        CHECK (s.takes[0].containsIgnoreCase ("too loud") && s.takes[0].containsIgnoreCase ("dropped out"));
        s.tell();
    });

    run ("trouble: a folder that's gone has no room, and the watch reads only when it's asked to", []
    {
        const auto d = juce::File::createTempFile ("around");
        CHECK (bl::AroundWatch::read (d).free == -1);
        d.createDirectory();
        CHECK (bl::AroundWatch::read (d).free > 0);
        bl::AroundWatch w;
        w.watch (d, false);
        std::optional<bl::AroundWatch::Reading> r;
        for (int i = 0; i < 500 && ! r; ++i)
        {
            juce::Thread::sleep (5);
            r = w.take();
        }
        CHECK (r && r->free > 0 && ! r->refused);
        w.watch ({}, false);
        juce::Thread::sleep (30);
        CHECK (! w.take());
        d.deleteRecursively();
    });

    run ("budget: looking after the device costs 5 us a tick, and the words 100 us", []
    {
        Studio s;
        s.wait (50);
        s.changed = false;
        auto t0 = nowMs();
        for (int i = 0; i < 10000; ++i)
            (void) s.keeper->look (false, t0 + i * 16.0, false);
        const auto look = (nowMs() - t0) / 10.0;
        CHECK (s.record().isEmpty() && s.until ([&] { return s.heard() > 0.2; }));
        t0 = nowMs();
        for (int i = 0; i < 1000; ++i)
            (void) s.words ({ 1 << 20, false });
        const auto words = nowMs() - t0;
        std::cout << "  " << look << " us a look, " << words << " us for the words\n";
        CHECK (look < 5.0 * perfSlack() && words < 100.0 * perfSlack());
    });
}

void troubleTests()
{
    devicesThatGo();
    busyWindow();
    saidInTime();
}
