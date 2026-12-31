// SPDX-License-Identifier: GPL-3.0-or-later
#include "SmokeTest.h"
#include "BacklineApplication.h"

#include <iostream>

namespace bl
{

/** Pictures of what was tested, when BL_SCREENSHOT_DIR is set (CI uploads them). */
void saveImage (const juce::String& name, const juce::Image& img)
{
    auto dir = juce::SystemStats::getEnvironmentVariable ("BL_SCREENSHOT_DIR", {});
    if (dir.isEmpty() || ! img.isValid())
        return;
    juce::File folder (dir);
    folder.createDirectory();
    juce::FileOutputStream out (folder.getChildFile (name + ".png"));
    out.setPosition (0);
    out.truncate();
    juce::PNGImageFormat png;
    if (! (out.openedOk() && png.writeImageToStream (img, out)))
        log_warn (toRust ("screenshot failed: " + name));
}


static void screenshot (const juce::String& name, juce::Component& c)
{
    if (c.getWidth() > 0 && c.getHeight() > 0)
        saveImage (name, c.createComponentSnapshot (c.getLocalBounds(), true, 1.0f));
}

static void writeTestTone (const juce::File& f, double rate, int frames)
{
    juce::AudioBuffer<float> buf (1, frames);
    for (int i = 0; i < frames; ++i)
        buf.setSample (0, i, 0.25f * std::sin (juce::MathConstants<float>::twoPi * 440.0f * (float) i / (float) rate));
    juce::WavAudioFormat fmt;
    f.deleteFile();
    if (auto w = std::unique_ptr<juce::AudioFormatWriter> (fmt.createWriterFor (new juce::FileOutputStream (f), rate, 1, 24, {}, 0)))
        w->writeFromAudioSampleBuffer (buf, 0, frames);
}


//==============================================================================
/** An audio device with no hardware: blocks of silence at about the pace a
    real one would run them, from a thread of its own. */
struct SmokeTest::Device : juce::Thread
{
    explicit Device (te::Engine& e, SmokeTest& t) : juce::Thread ("smoke audio"), engine (e), test (t)
    {
        auto& dm = engine.getDeviceManager();
        te::HostedAudioDeviceInterface::Parameters p;
        p.sampleRate = 48000.0;
        p.blockSize = block;
        auto& io = dm.getHostedAudioDeviceInterface();
        io.initialise (p);
        io.prepareToPlay (p.sampleRate, p.blockSize);
        dm.dispatchPendingUpdates();
        for (auto in : dm.getWaveInputDevices())
            in->setEnabled (true);
        dm.dispatchPendingUpdates();
        startThread();
    }

    ~Device() override
    {
        stopThread (5000);
        engine.getDeviceManager().deviceManager.closeAudioDevice();
        engine.getDeviceManager().removeHostedAudioDeviceInterface();
    }

    void run() override
    {
        auto& io = engine.getDeviceManager().getHostedAudioDeviceInterface();
        juce::AudioBuffer<float> buf (2, block);
        // By the clock, like a real device: a wait that takes longer than
        // asked for (up to 20 ms on a CI Mac) is caught up with.
        constexpr double blockMs = 1000.0 * block / 48000.0;
        auto due = juce::Time::getMillisecondCounterHiRes();
        while (! threadShouldExit())
        {
            buf.clear();
            if (const auto in = test.whatIsPlayed(); in != nullptr && in->getNumSamples() > block)
            {
                const auto from = (int) (test.playedTo.fetch_add (block) % (in->getNumSamples() - block));
                for (int c = 0; c < buf.getNumChannels(); ++c)
                    buf.copyFrom (c, 0, *in, 0, from, block);
            }
            juce::MidiBuffer midi;
            io.processBlock (buf, midi);
            const auto peak = buf.getMagnitude (0, block);
            if (double none = 0.0; peak > 0.0003f)
                test.soundedAt.compare_exchange_strong (none, juce::Time::getMillisecondCounterHiRes());
            for (auto was = test.loudest.load(); peak > was && ! test.loudest.compare_exchange_weak (was, peak);) {}
            const auto now = juce::Time::getMillisecondCounterHiRes();
            due = juce::jmax (due + blockMs, now - 100.0);
            if (due > now)
                wait (juce::jmax (1, (int) (due - now)));
        }
    }

    static constexpr int block = 256;
    te::Engine& engine;
    SmokeTest& test;
};

//==============================================================================
SmokeTest::SmokeTest (BacklineApplication& a) : app (a)
{
    device = std::make_unique<Device> (*app.engine, *this);
    if (const auto tour = juce::SystemStats::getEnvironmentVariable ("BL_TOUR", {}); tour.isNotEmpty())
        addTour (juce::File (tour));
    else
        addCanvasSteps();
    startTimer (20);
}

SmokeTest::~SmokeTest()
{
    stopTimer();
    if (songFolder != juce::File())
        songFolder.deleteRecursively();
}

void SmokeTest::expect (bool ok, const juce::String& what)
{
    if (! ok)
        failures.add (what);
}

void SmokeTest::finish()
{
    stopTimer();
    if (app.transport != nullptr)
        app.transport->stop();
    app.closeCurrentSession(); // before its folder goes
    device.reset();
    if (app.canvasWindow != nullptr)
    {
        const auto c = app.canvasWindow->view->getStats();
        const auto line = app.canvasWindow->view->describeStats();
        log_info (toRust (line));
        std::cout << line << "\n";
        expect (c.failedFrames == 0, "canvas: " + juce::String (c.failedFrames) + " frames failed");
    }
    const auto summary = "smoke test: " + (failures.isEmpty() ? juce::String ("PASS") : "FAIL " + failures.joinIntoString ("; "));
    log_info (toRust (summary));
    std::cout << summary << std::endl;
    app.setApplicationReturnValue (failures.isEmpty() ? 0 : 1);
    app.quit();
}

void SmokeTest::timerCallback()
{
    runCanvasStep();
}

//==============================================================================
// What the shell around the window does.

void SmokeTest::checkShell()
{
    // What this test sets up isn't the player's.
    const auto settings = app.engine->getPropertyStorage().getAppPrefsFolder();
    expect (settings != getAppDataDirectory() && ! settings.isAChildOf (getAppDataDirectory()), "the smoke test uses the player's own settings");

    // Plugins are scanned out of process, with at least one format to scan.
    auto& pm = app.engine->getPluginManager();
    expect (app.engine->getEngineBehaviour().canScanPluginsOutOfProcess() && pm.usesSeparateProcessForScanning(),
            "plugins would be scanned in the app's own process");
    expect (pm.pluginFormatManager.getNumFormats() > 0, "no plugin formats to scan");
   #if JUCE_WINDOWS
    bool asio = false;
    for (auto* t : app.engine->getDeviceManager().deviceManager.getAvailableDeviceTypes())
        asio = asio || t->getTypeName() == "ASIO";
    expect (asio, "ASIO isn't offered on Windows");
   #endif

    // A new song from a stock template: every track plays in the engine.
    juce::TemporaryFile tmp (".backline");
    const auto from = tmp.getFile();
    expect (app.sounds.has_value(), "no library folder for templates");
    if (app.sounds.has_value())
    {
        try
        {
            app.adopt (project_create_from (toRust (from.getFullPathName()), "From Band", "Band", **app.sounds));
            expect (app.project->nodes().size() > 4, "the Band template made no tracks");
            expect (app.binder->getNumBoundTracks() == app.project->nodes().size(), "a template's tracks didn't reach the engine");
            app.adopt (project_demo());
        }
        catch (const std::exception& e) { failures.add (juce::String ("a song from a template threw: ") + e.what()); }
    }
    from.deleteRecursively();
}

//==============================================================================
// The canvas: one step after another, each with its own deadline.

void SmokeTest::step (const juce::String& what, std::function<void()> act, std::function<bool()> done, bool keepDrawing)
{
    steps.push_back ({ what, std::move (act), std::move (done), keepDrawing });
}

void SmokeTest::type (const juce::String& line, bool escape)
{
    auto* view = app.canvasWindow->view;
    using KP = juce::KeyPress;
    // The command bar takes the keyboard on the frame after its key, as in
    // egui anywhere, so each part waits for the one before to be drawn.
    step ("the command bar opens", [view] { view->keyPressed (KP ('k', juce::ModifierKeys::commandModifier, 'k')); }, {});
    step ("typing \"" + line + "\"", [view, line] { for (auto ch : line) view->keyPressed (KP ((int) ch, {}, ch)); }, {});
    step ("Enter", [view] { view->keyPressed (KP (KP::returnKey, {}, 0)); }, {});
    if (escape)
        step ("Escape", [view] { view->keyPressed (KP (KP::escapeKey, {}, 0)); }, {});
}

void SmokeTest::picture (const juce::String& name)
{
    auto* view = app.canvasWindow->view;
    step ("a picture of " + name, [this, view] { if (! noGl) view->requestSnapshot(); },
          [this, view, name]
          {
              if (noGl)
                  return true;
              auto img = view->takeSnapshot();
              saveImage (name, img);
              return img.isValid();
          });
}

void SmokeTest::runCanvasStep()
{
    auto* view = app.canvasWindow->view;
    const auto stats = view->getStats();
    const auto now = juce::Time::getMillisecondCounterHiRes();
    if (at >= steps.size())
        return finish();
    auto& s = steps[at];
    if (! acting)
    {
        acting = true;
        since = now;
        frameMark = stats.frames;
        if (s.act)
            s.act();
        return;
    }
    // Two frames on from the act, so what it queued has been laid out.
    const bool drawn = ! s.keepDrawing || stats.frames >= frameMark + 2;
    if (drawn && (! s.done || s.done()))
    {
        acting = false;
        ++at;
        return;
    }
    if (now - since > 10000.0)
    {
        failures.add ("canvas: \"" + s.what + "\" didn't happen in 10 s (the playhead is at "
                      + juce::String (app.transport->poll (app.songRate).position) + ", the window says: \"" + toJuce (view->gui().last_said()) + "\")");
        return finish();
    }
    // An idle GUI asks for no frames after it settles: ask, as input would.
    if (s.keepDrawing)
        view->requestFrame();
}

void SmokeTest::addCanvasSteps()
{
    auto* view = app.canvasWindow->view;
    using KP = juce::KeyPress;
    auto key = [view] (KP k) { return [view, k] { view->keyPressed (k); }; };
    auto said = [view] (const juce::String& text) { return toJuce (view->gui().last_said()).contains (text); };
    auto playing = [this] { return app.transport->poll (app.songRate).playing; };
    auto position = [this] { return app.transport->poll (app.songRate).position; };

    // CI runners without a GPU (Windows, the Intel Mac VM) have no usable
    // OpenGL. There, and only where BL_SMOKE_NO_GL=skip says so, painting
    // and pictures are skipped out loud. Frames are laid out without it, so
    // everything else is still tested. Anywhere else no OpenGL is a failure.
    step ("the window draws", {}, [this, view]
    {
        const auto c = view->getStats();
        if (c.painted >= 3)
            return true;
        const bool never = c.glError.isNotEmpty() || juce::Time::getMillisecondCounterHiRes() - since > 8000.0;
        if (never && juce::SystemStats::getEnvironmentVariable ("BL_SMOKE_NO_GL", {}) == "skip")
        {
            std::cout << "smoke test: painting SKIPPED, no usable OpenGL here (" << c.glError << ")\n";
            return noGl = true;
        }
        return false;
    });
    step ("the shell's own checks", [this] { checkShell(); }, {});
    picture ("1-demo");

    // A song in a folder, made, closed and opened again.
    step ("a song from a folder", [this]
    {
        // Only a name: a TemporaryFile would delete it when this step ends.
        songFolder = juce::File::createTempFile (".backline");
        try
        {
            auto created = project_create_at (toRust (songFolder.getFullPathName()), "Smoke");
            auto stack = created->add_node ("", "summing_stack", "Drums");
            created->add_node (rust::Str (stack.data(), stack.size()), "audio_track", "Kick");
            created->save_to_disk();
            created->close_session();
            app.openProjectAt (songFolder);
            expect (app.project->is_on_disk() && ! app.project->previous_session_unclean(), "a clean song didn't reopen cleanly");
        }
        catch (const std::exception& e) { failures.add (juce::String ("disk round trip threw: ") + e.what()); }
    }, [this, view] { return view->getStats().songNodes == 2 && app.binder->getNumBoundTracks() == 2; });

    // A typed command changes the one song the engine plays.
    type ("track.add audio Smoke");
    step ("the typed command adds a track", {}, [this, view]
    {
        return view->getStats().songNodes == 3 && app.project->nodes().size() == 3 && app.binder->getNumBoundTracks() == 3;
    });

    // A file let go on the first audio track, then undo and redo by key.
    step ("a dropped file becomes a clip", [this]
    {
        auto wav = songFolder.getSiblingFile (songFolder.getFileNameWithoutExtension() + "-tone.wav");
        writeTestTone (wav, 44100.0, 44100 * 4);
        dropped = wav;
        app.canvasWindow->view->filesDropped ({ wav.getFullPathName() }, app.canvasWindow->view->getWidth() / 2,
                                              app.canvasWindow->view->getHeight() * 2 / 3);
    }, [this] { return app.project->clips().size() == 1 && app.binder->getNumBoundClips() == 1; });
    step ("at the song's rate, with its copy in the cache", [this]
    {
        if (app.project->clips().size() == 1)
            expect (app.project->clips()[0].length == 48000 * 4, "clip length not in the song's samples");
        expect (songFolder.getChildFile ("Project/Cache").getNumberOfChildFiles (juce::File::findFiles, "*.wav") == 1,
                "no converted copy in the cache");
    }, {});
    const auto cmd = juce::ModifierKeys::commandModifier;
    step ("undo takes the clip away", key (KP ('z', cmd, 'z')), [this] { return app.binder->getNumBoundClips() == 0; });
    step ("redo brings it back", key (KP ('z', cmd | juce::ModifierKeys::shiftModifier, 'Z')),
          [this] { dropped.deleteFile(); return app.binder->getNumBoundClips() == 1; });

    // The transport, by key and by command.
    step ("Return goes to the start", key (KP (KP::returnKey, {}, 0)), [position] { return position() == 0; });
    step ("Space plays and the playhead moves", key (KP (KP::spaceKey, {}, ' ')),
          [playing, position] { return playing() && position() > 24000; });
    picture ("2-playing");
    step ("Space stops", key (KP (KP::spaceKey, {}, ' ')), [playing] { return ! playing(); });
    type ("transport.goto 3.1");
    // Two bars of 4/4 at 120: four seconds.
    step ("the playhead goes to bar 3", {}, [position] { return position() == 4 * 48000; });
    type ("transport.goto 0:01");
    step ("the playhead goes to a time", {}, [position] { return position() == 48000; });
    step ("R is refused with a reason", key (KP ('r', {}, 'r')),
          [this, said, playing] { return said ("Arm a track first") && ! app.recorder->isRecording() && ! playing(); });
    picture ("3-refused");
    step ("Return goes back", key (KP (KP::returnKey, {}, 0)), [position] { return position() == 0; });

    // A real take. An edit made meanwhile shows at once and reaches the
    // engine when recording stops; the take lands where the playhead was.
    type ("countin 0");
    type ("arm Kick");
    type ("transport.goto 2.1");
    step ("R records", key (KP ('r', {}, 'r')), [this, position] { return app.recorder->isRecording() && position() > 2 * 48000 + 24000; });
    type ("track.add audio Meanwhile");
    step ("an edit while recording doesn't stop it", {}, [this, view]
    {
        return app.recorder->isRecording() && view->getStats().songNodes == 5 && app.binder->getNumBoundTracks() == 4;
    });
    picture ("4-recording");
    step ("R stops, and the take is a clip", key (KP ('r', {}, 'r')), [this]
    {
        bool there = false;
        for (const auto& c : app.project->clips())
            there = there || (std::abs (c.start - 2 * 48000) < 4800 && c.length > 12000);
        return ! app.recorder->isRecording() && there && app.binder->getNumBoundClips() == 2 && app.binder->getNumBoundTracks() == 5;
    });

    // Opening another song in the middle of a take keeps it in its own.
    type ("transport.goto 9.1");
    step ("recording again", key (KP ('r', {}, 'r')), [this, position] { return app.recorder->isRecording() && position() > 16 * 48000 + 12000; });
    step ("another song opens meanwhile", [this]
    {
        app.adopt (project_demo());
        expect (! app.recorder->isRecording(), "recording went on into another song");
        app.openProjectAt (songFolder);
        expect (app.project->clips().size() == 3, "the take was lost when another song opened");
    }, [this, playing] { return ! playing() && app.binder->getNumBoundClips() == 3; });

    // Round a cycle: a take each time.
    type ("cycle.set --from 20.1 --to 20.3");
    type ("preroll 1");
    step ("R records into the cycle and round it", key (KP ('r', {}, 'r')), [this, position]
    {
        const auto at = position();
        rounds += app.recorder->isRecording() && at < lastPlace && at >= 38 * 48000 ? 1 : 0;
        lastPlace = at;
        return rounds >= 2 && app.binder->getCycle().isSet();
    });
    picture ("4-cycle");
    step ("each time round is a take", key (KP ('r', {}, 'r')), [this]
    {
        const auto takes = toJuce (app.project->run_command ("takes Kick", app.nowMs()));
        return ! app.recorder->isRecording() && takes.contains ("pass 2") && app.binder->getNumBoundClips() == 4;
    });
    type ("cycle.clear");

    // Punched in and out while it plays.
    type ("transport.goto 30.1");
    step ("playing again", key (KP (KP::spaceKey, {}, ' ')), [playing, position] { return playing() && position() > 58 * 48000 + 12000; });
    step ("R punches in", key (KP ('r', {}, 'r')), [this, playing] { return app.recorder->isPunchedIn() && playing(); });
    step ("a little is played", {}, [position] { return position() > 59 * 48000; });
    // Only what changed is painted: that has to give the same picture.
    step ("the playing window is painted right", [this, view] { if (! noGl) view->checkPainting(); },
          [this, view]
          {
              const auto c = view->getStats();
              // Apple's drivers round a soft edge otherwise when it's cut to an
              // area: 712 pixels of the playhead's by 3 at most, 8 by 5 on an
              // Intel. One that wasn't painted is off by much more.
             #if JUCE_MAC
              constexpr int rounding = 8;
             #else
              constexpr int rounding = 0;
             #endif
              if (c.furthest > rounding)
                  expect (false, juce::String (c.differing) + " pixels weren't painted when they changed, by up to "
                                     + juce::String (c.furthest) + " of 255, within " + c.where.toString());
              return noGl || c.differing >= 0;
          });
    step ("R punches out, and the song plays on", key (KP ('r', {}, 'r')), [this, playing]
    {
        return ! app.recorder->isRecording() && playing() && app.binder->getNumBoundClips() == 5;
    });
    step ("Space stops it", key (KP (KP::spaceKey, {}, ' ')), [playing] { return ! playing(); });
    // Still armed, with nothing on its input.
    step ("what's played into an armed track is remembered", {}, [this] { return app.recorder->getKept().first > 0.0; });
    type ("capture");
    step ("and there's nothing to keep of a silent input", {}, [said] { return said ("Nothing more was played"); });
    type ("arm Kick off");

    // Notes: R on an instrument track, then the computer's keys, then Space.
    type ("track.add instrument Typed");
    type ("transport.goto 40.1");
    step ("R records notes, with no input armed", key (KP ('r', {}, 'r')), [this, position]
    {
        return app.recorder->isRecording() && position() > 78 * 48000 + 12000; // past the pre-roll
    });
    step ("a key plays", key (KP ('a', {}, 'a')), {});
    picture ("5-typing-a-take");
    step ("Space stops, and what was typed is a clip", key (KP (KP::spaceKey, {}, ' ')), [this, playing]
    {
        return ! app.recorder->isRecording() && ! playing() && app.binder->getNumBoundClips() == 6;
    });
    type ("undo");
    type ("undo");
    step ("and undo takes it away", {}, [this] { return app.binder->getNumBoundClips() == 5 && app.binder->getNumBoundTracks() == 5; });

    type ("select.range 2.1 4.1 --tracks all", false); // Escape would drop it again
    picture ("5-time-selection");
    step ("nothing is selected again", key (KP (KP::escapeKey, {}, 0)), {});

    // Stopped and idle: not one frame asked for in half a second.
    step ("a stopped, idle window draws nothing", {}, [this, view]
    {
        const auto frames = view->getStats().frames;
        const auto now = juce::Time::getMillisecondCounterHiRes();
        if (frames != idleFrames)
        {
            idleFrames = frames;
            idleSince = now;
        }
        return now - idleSince > 500.0;
    }, false);

    // Where you were comes back after a restart.
    step ("a warm restart keeps your place", [this]
    {
        app.movePlayhead (216000);
        juce::TemporaryFile saved (".json");
        const auto before = app.captureSession();
        expect (before.save (saved.getFile()), "couldn't write the session file");
        app.adopt (project_demo());
        app.movePlayhead (0);
        app.canvasWindow->view->gui().apply_prefs ("tab=mixer\n");
        app.restoreSession (SessionState::load (saved.getFile()));
        const auto after = app.captureSession();
        expect (after.projectPath == before.projectPath, "warm restart didn't reopen the song");
        expect (std::abs (after.playheadSeconds - 4.5) < 1e-6, "warm restart lost the playhead");
        expect (after.canvasState == before.canvasState, "warm restart lost the view");
        expect (! app.project->previous_session_unclean(), "warm restart reported an unclean session");
    }, {});

    // The listening level: from the window to the device's end, and kept.
    type ("listening -20");
    step ("everything is heard 20 dB down", {}, [this] { return std::abs (app.binder->getEars().level() - 0.1f) < 1.0e-6f; });
    step ("and still is after a restart, whichever song opens", [this]
    {
        const auto kept = app.captureSession();
        auto& gui = app.canvasWindow->view->gui();
        gui.apply_prefs ("listen=0\n");
        expect (app.binder->getEars().level() == 1.0f, "0 dB isn't as it is");
        gui.apply_prefs_elsewhere (toRust (kept.canvasState));
        expect (std::abs (app.binder->getEars().level() - 0.1f) < 1.0e-6f, "the listening level was lost");
    }, {});
    type ("listening back");
    step ("one key back", {}, [this] { return app.binder->getEars().level() == 1.0f; });

    // Versions, a note for dev, and every menu.
    step ("Versions, notes and menus", [this]
    {
        app.showVersions();
        app.saveVersion ("smoke start");
        expect (app.versionsPanel != nullptr && app.versionsPanel->getNumVersions() == 1, "Versions didn't list the new Version");
        screenshot ("6-versions-window", *app.versionsWindow);
        app.versionsPanel = nullptr;
        app.versionsWindow = nullptr;

        // An Alternate, made and left while the song is open.
        const auto tracks = app.project->nodes().size();
        const auto inMain = toJuce (app.project->nodes()[0].name);
        for (const juce::String line : { "alt.new \"Radio edit\"", "track.add audio Only-here", "alt.switch Main", "alt.switch \"Radio edit\"" })
        {
            const auto r = app.runCommand (line);
            expect (r.ok, line + ": " + r.message);
            const bool more = toJuce (app.project->alternate_name()) == "Radio edit" && line != "alt.new \"Radio edit\"";
            expect (app.project->nodes().size() == tracks + (more ? 1u : 0u) && app.binder->getNumBoundTracks() == app.project->nodes().size(),
                    "after " + line + " the engine or the song has the wrong tracks");
        }
        expect (toJuce (app.project->nodes()[0].name) == inMain && app.canvasWindow->getName().contains ("Radio edit"), "the title doesn't say which Alternate is open");
    }, {});
    picture ("6b-alternate");
    step ("back in Main, notes and menus", [this]
    {
        expect (app.runCommand ("alt.switch Main").ok, "couldn't go back to Main");
        auto note = app.saveDevNote ("smoke test note");
        expect (note.getChildFile ("note.md").existsAsFile() && note.isAChildOf (songFolder.getChildFile ("Lyrics & Notes")),
                "dev note not in the song's folder");
        const auto names = app.getMenuBarNames();
        for (int i = 0; i < names.size(); ++i)
            expect (app.getMenuForIndex (i, names[i]).getNumItems() > 0, "the " + names[i] + " menu is empty");
        app.toggleDiagnostics();
    }, [this] { return app.diagnosticsWindow != nullptr; });
    // What's done is written on the picture, and nothing in it says who
    // or where you are (plan 2i).
    type ("actions.show on");
    step ("a Version is restored, stream-safe", [this]
    {
        app.toggleStreamSafe();
        const auto home = juce::File::getSpecialLocation (juce::File::userHomeDirectory).getFullPathName();
        expect (! toJuce (redact_text (toRust ("saved to " + home + "/Music/x"))).contains (home), "stream-safe mode left the home folder on screen");
        expect (app.captureSession().streamSafe && app.captureSession().canvasState.contains ("actions=true"), "the session doesn't remember them");
        expect (app.canvasWindow->getName().contains ("STREAM SAFE"), "the title doesn't say it's stream-safe");
        const auto was = app.project->nodes()[0].fader_db;
        app.saveVersion ("before the fader");
        const auto saved = app.project->versions();
        expect (app.runCommand ("fader.set " + toJuce (app.project->nodes()[0].id) + " -20").ok, "couldn't move a fader");
        app.restoreVersion (toJuce (saved.back().id), "before the fader");
        expect (app.project->nodes()[0].fader_db == was, "restore didn't bring the fader back");
        expect (app.project->versions().size() == saved.size() + 1, "restore didn't keep a safety Version");
        const auto bad = app.runCommand ("fader.set Nobody 0");
        expect (! bad.ok && bad.message.contains ("Nobody"), "a bad command wasn't refused readably");
    }, {});
    type ("mute Smoke on");
    picture ("6c-actions");
    step ("the song's settings reach the engine", [this]
    {
        for (const juce::String line : { "tempo 96", "song.meter 6/8", "click always" })
            expect (app.runCommand (line).ok, line + " failed");
        const auto* tempo = app.edit->tempoSequence.getTempo (0);
        const auto* meter = app.edit->tempoSequence.getTimeSig (0);
        expect (tempo != nullptr && std::abs (tempo->getBpm() - 96.0) < 1e-6, "tempo didn't reach the engine");
        expect (meter != nullptr && meter->numerator == 6 && meter->denominator == 8, "meter didn't reach the engine");
        expect (app.edit->clickTrackEnabled && ! app.edit->clickTrackRecordingOnly, "click setting didn't reach the engine");
        app.toggleStreamSafe();
    }, {});
    type ("actions.show off");

    // Musical typing: a key held down is a note held down.
    const auto choose = [view] (const juce::String& name)
    {
        const auto items = view->gui().menu_items (false);
        for (size_t i = 0; i < items.size(); ++i)
            if (toJuce (items[i].name) == name)
                view->gui().choose_item (i);
        view->requestFrame();
    };
    step ("a new instrument track", [choose] { choose ("New Instrument Track"); },
          [this] { return app.project->nodes().size() == 6 && app.binder->getNumBoundTracks() >= 5; });
    step ("musical typing from the menu", [this, view, choose]
    {
        choose ("Musical Typing");
        view->onLiveNotes = [this, play = view->onLiveNotes] (const rust::Vec<BridgeLiveNote>& notes)
        {
            for (const auto& n : notes)
                typed.push_back (n.velocity);
            play (notes);
        };
        view->isKeyDown = [] (int) { return true; };
    }, {});
    picture ("6d-keys");
    step ("a key is held, and repeats", [view]
    {
        for (int i = 0; i < 5; ++i)
            view->keyPressed (KP ('a', {}, 'a'));
    }, [this] { return ! typed.empty() && juce::Time::getMillisecondCounterHiRes() - since > 200.0; });
    step ("it comes up", [this, view]
    {
        expect (typed == std::vector<int> { 100 }, "a held key played " + juce::String ((int) typed.size()) + " times, or ended early");
        view->isKeyDown = [] (int) { return false; };
    }, [this] { return typed.size() > 1; });
    step ("the note ended once", [this, view, choose]
    {
        expect (typed == std::vector<int> { 100, 0 }, "a typed note didn't end with its key");
        view->isKeyDown = [] (int code) { return KP::isKeyCurrentlyDown (code); };
        choose ("Musical Typing");
    }, {});
    step ("diagnostics", [this]
    {
        expect (rt::getViolationCount() == 0, "real-time violations: " + juce::String ((juce::int64) rt::getViolationCount()));
        app.toggleDiagnostics();
        app.autosaveNow();
    }, {});

    // A song that can't be read says so, and the one that's open stays.
    step ("a damaged song", [this]
    {
        const auto broken = songFolder.getSiblingFile (songFolder.getFileNameWithoutExtension() + "-broken.backline");
        try
        {
            project_create_at (toRust (broken.getFullPathName()), "Broken")->close_session();
            broken.getChildFile ("Project/song.loro").replaceWithText ("loro, once");
            app.openProjectAt (broken);
            expect (juce::File (toJuce (app.project->root_path())) == songFolder, "a damaged song took the place of a whole one");
        }
        catch (const std::exception& e) { failures.add (juce::String ("a damaged song threw: ") + e.what()); }
    }, [this] { return app.canvasWindow->view->gui().mending_shows() > 0; });
    picture ("6c-damaged-song");
    step ("it's put away", [this]
    {
        songFolder.getSiblingFile (songFolder.getFileNameWithoutExtension() + "-broken.backline").deleteRecursively();
    }, {});

    // Sounds that went missing are found again, and the engine plays them.
    step ("a closed song's sounds can be moved", [this]
    {
        lost = songFolder.getSiblingFile (songFolder.getFileNameWithoutExtension() + "-lost");
        // One at the song's rate: it plays from its own file, where the others
        // may go on playing from copies in the cache.
        const auto wav = songFolder.getSiblingFile (songFolder.getFileNameWithoutExtension() + "-plain.wav");
        writeTestTone (wav, 48000.0, 48000);
        try { app.project->run_command (toRust ("audio.import Meanwhile " + toJuce (quoted_word (toRust (wav.getFullPathName())))), juce::Time::currentTimeMillis()); }
        catch (const std::exception& e) { failures.add (juce::String ("audio.import: ") + e.what()); }
        wav.deleteFile();
        app.rebind();
        clipsBefore = app.binder->getNumBoundClips();
        app.adopt (project_demo());
    }, [this] { return songFolder.getChildFile ("Audio Files").moveFileTo (lost); }); // Windows: once nobody has them open
    step ("it's opened without them", [this]
    {
        app.openProjectAt (songFolder);
        const auto left = app.binder->getNumBoundClips();
        expect (left < clipsBefore, "a clip plays that has no file: " + juce::String ((int) left) + " of " + juce::String ((int) clipsBefore));
    }, [this] { return app.canvasWindow->view->gui().mending_shows() > 0; });
    picture ("6d-missing-sounds");
    step ("they're found in a folder", [this]
    {
        try { app.project->run_command (toRust ("mend.find " + toJuce (quoted_word (toRust (lost.getFullPathName())))), juce::Time::currentTimeMillis()); }
        catch (const std::exception& e) { failures.add (juce::String ("mend.find: ") + e.what()); }
        app.rebind();
        lost.deleteRecursively();
    }, [this] { return app.binder->getNumBoundClips() == clipsBefore; });
    // It fades in, and looks through the song on a thread.
    step ("clean up", [this, choose]
    {
        choose (juce::String::fromUTF8 ("Clean Up\xe2\x80\xa6"));
        opened = juce::Time::getMillisecondCounter();
    }, [this] { return juce::Time::getMillisecondCounter() - opened > 700; });
    picture ("6e-clean-up");
    step ("clean up closed", [choose] { choose (juce::String::fromUTF8 ("Clean Up\xe2\x80\xa6")); }, {});

    addPluginSteps();

    // Small, narrow and tall windows still lay out.
    for (auto size : { juce::Point<int> (360, 640), juce::Point<int> (900, 420) })
    {
        step ("a window " + juce::String (size.x) + " by " + juce::String (size.y),
              [this, size] { app.canvasWindow->setSize (size.x, size.y); }, {});
        picture ("7-window-" + juce::String (size.x) + "x" + juce::String (size.y));
    }
    step ("back to size", [this] { app.canvasWindow->setSize (1280, 800); }, {});
    step ("the mixer", [view] { view->gui().apply_prefs ("tab=mixer\n"); }, {});
    picture ("8-mixer");
    step ("the start page", [view] { view->showStart (true); }, {});
    picture ("9-start-page");
}

} // namespace bl
