// Backline — the application: the open song, the engine it plays in, and the
// window that shows it.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "BacklineLookAndFeel.h"
#include "BuiltInPlugins.h"
#include "CanvasWindow.h"
#include "SoundDelay.h"
#include "CrashReporter.h"
#include "NotAnswering.h"
#include "PluginWatch.h"
#include "PluginWindow.h"
#include "EditBinder.h"
#include "Folders.h"
#include "MidiInputs.h"
#include "DeviceEnd.h"
#include "DeviceKeeper.h"
#include "Microphone.h"
#include "Recorder.h"
#include "RealtimeGuard.h"
#include "SessionState.h"
#include "DevNotes.h"
#include "DiagnosticsPanel.h"
#include "SmokeTest.h"
#include "SongExport.h"
#include "SongHearing.h"
#include "SongPrint.h"
#include "Transport.h"
#include "Usage.h"
#include "VersionsPanel.h"

#include <deque>

namespace te = tracktion;

namespace bl
{

static constexpr int autosaveIntervalMs = 2 * 60 * 1000;

/** Plugins are scanned in a child copy of the app, so one that crashes
    while being scanned can't take Backline down (it's skipped instead). */
struct BacklineBehaviour : EngineBehaviour
{
    /** A Mac asks for the microphone as soon as an input opens. Backline has
        it asked when somebody first arms a track, with why. */
    bool shouldOpenAudioInputByDefault() override { return mayHear() != MayHear::notAsked; }
    bool canScanPluginsOutOfProcess() override { return true; }
};

struct HeadlessBehaviour : BacklineBehaviour
{
    bool autoInitialiseDeviceManager() override { return false; }
};

/** Tracktion's own messages go to Backline's log: its default shows each
    in a bubble window of its own (17 were left open at the end of the
    smoke test, Dec 21, 2026). Backline says what matters in its own words. */
struct BacklineUI : te::UIBehaviour
{
    void showInfoMessage (const juce::String& message) override
    {
        log_info (toRust ("engine: " + message));
    }

    std::unique_ptr<juce::Component> createPluginWindow (te::PluginWindowState& s) override { return PluginWindow::create (s); }
};

class BacklineApplication : public juce::JUCEApplication,
                            public juce::MenuBarModel
{
public:
    // The smoke test drives the app from outside, through its windows and
    // the same doors they use.
    friend struct SmokeTest;

    const juce::String getApplicationName() override    { return "Backline"; }
    const juce::String getApplicationVersion() override { return BL_VERSION; }
    bool moreThanOneInstanceAllowed() override          { return true; }

    void initialise (const juce::String& commandLine) override
    {
        // A child started to scan plugins: do only that, and nothing else.
        if (te::PluginManager::startChildProcessPluginScan (commandLine))
        {
            scanChild = true;
            return;
        }
        // One started to ask about a plugin that hangs: the same.
        if (const auto args = getCommandLineParameterArray(); args.size() == 3 && args[0] == NotAnswering::flag)
        {
            scanChild = true;
            juce::LookAndFeel::setDefaultLookAndFeel (&lookAndFeel);
            NotAnswering::show (args[1], args[2], [this] (int answer) { setApplicationReturnValue (answer); quit(); });
            return;
        }

        smokeTest = commandLine.contains ("--smoke-test");

        try { init_logging (toRust (getLogDirectory().getFullPathName())); }
        catch (const std::exception& e) { DBG ("logging failed: " << e.what()); }

        CrashReporter::install (getAppDataDirectory().getChildFile ("Crashes"));
        metrics_warm_up();
        log_info (toRust ("Backline " + getApplicationVersion() + " starting (" + toJuce (core_version()) + ")"));

        juce::LookAndFeel::setDefaultLookAndFeel (&lookAndFeel);

        if (smokeTest)
            smokeHome = juce::File::createTempFile ("smoke");
        const auto args = getCommandLineParameterArray();
        PluginWatch::start (smokeTest ? smokeHome.getChildFile ("Runs") : getAppDataDirectory().getChildFile ("Runs"),
                            args[args.indexOf ("--after") + 1].getIntValue());
        const bool asked = args.contains ("--safe") || (! smokeTest && juce::ModifierKeys::getCurrentModifiersRealtime().isShiftDown());
        if (! asked && ! smokeTest && PluginWatch::run()->offers_safe())
            return offerSafeStart (commandLine);
        open (commandLine, asked);
    }

    /** The last two starts ended before there was a song. */
    void offerSafeStart (const juce::String& commandLine)
    {
        juce::AlertWindow::showAsync (juce::MessageBoxOptions()
                                          .withIconType (juce::MessageBoxIconType::NoIcon)
                                          .withTitle ("Start safely?")
                                          .withMessage ("Backline didn't get to a song the last two times. A safe start has no plugins on, "
                                                        "and the standard sound device and window. Your songs and settings stay as they are.")
                                          .withButton ("Start safely")
                                          .withButton ("Start as usual"),
                                      [this, commandLine] (int result) { open (commandLine, result == 1); });
    }

    void open (const juce::String& commandLine, bool safe)
    {
        if (safe)
        {
            PluginWatch::run()->go_safe();
            log_info ("a safe start: no plugins, the standard device and window");
        }
        auto settings = smokeTest ? std::make_unique<bl::EngineSettings> ("Backline", smokeHome.getChildFile ("Settings"))
                                  : std::make_unique<bl::EngineSettings> ("Backline");
        settings->standardDevice = safe;
        engine = smokeTest ? std::make_unique<te::Engine> (std::move (settings), std::make_unique<BacklineUI>(), std::make_unique<HeadlessBehaviour>())
                           : std::make_unique<te::Engine> (std::move (settings), std::make_unique<BacklineUI>(), std::make_unique<BacklineBehaviour>());
        registerBuiltInPlugins (*engine);
        // Tracktion plays silence for a block when the last one took too
        // long, and loses that block of the input too. A late block is heard
        // as a click at worst; a take with a hole in it is lost.
        engine->getDeviceManager().setCpuLimitBeforeMuting (std::numeric_limits<double>::max());
        deviceWatch.changed = [this] { deviceChanged(); };
        engine->getDeviceManager().deviceManager.addChangeListener (&deviceWatch);

        edit = createBindableEdit (*engine);
        binder = std::make_unique<EditBinder> (*edit);
        guardDevice (*engine, binder->getEars());
        binder->onTouched = [this] (const juce::String& node, int slot, const juce::String& setting, float value)
        {
            if (canvasWindow == nullptr)
                return;
            canvasWindow->view->gui().note_touched (toRust (node), slot, toRust (setting), value);
            canvasWindow->view->requestFrame();
        };
        binder->onHand = [this] (const EditBinder::WindowHand& h) { followWindow (h); };
        binder->onKeptAsItIs = [this] { showLostSettings(); };
        binder->setStateLoader ([this] (const juce::String& hash) { return stateLoaderFor (*project) (hash); });
        midiInputs = std::make_unique<MidiInputs> (*engine);
        stream_safe_from_env();
        openLibrary();
        project = project_demo();
        useLibrary();
        binder->rebuild (*project);
        recorder = std::make_unique<Recorder> (*edit, *binder);
        recorder->onRecorded = [this] (rust::Box<Capture> recorded) { bringIn (std::move (recorded)); };
        log_info (toRust ("demo project bound: " + juce::String ((int) binder->getNumBoundTracks()) + " tracks"));

        transport = std::make_unique<Transport> (*edit, *recorder);
        loadReader = std::make_unique<LoadReader> (engine->getDeviceManager());
        transport->onLost = [this] (const juce::String& why) { tell ("Stopped", why); };
        if (! smokeTest)
        {
            deviceKeeper = std::make_unique<DeviceKeeper> (engine->getDeviceManager().deviceManager);
            transport->onStalled = [this] { deviceKeeper->doubt(); };
        }

        openCanvasWindow();
        transportTimer.startTimerHz (60);
        updateWindowTitle();

        autosaveTimer.startTimer (autosaveIntervalMs);

        if (smokeTest)
        {
            smoke = std::make_unique<SmokeTest> (*this);
            return;
        }

        offerPendingCrashReports();
        watchPlugins();

        // Warm restart: put back the last project and view, unless a project
        // folder was passed on the command line (or by the OS) or --fresh.
        auto session = SessionState::load (sessionFile());
        auto arg = commandLine.unquoted().trim();
        // What's this computer's own, whichever song opens now, or none.
        if (canvasWindow != nullptr && ! safe && session.canvasState.isNotEmpty() && ! commandLine.contains ("--fresh"))
            canvasWindow->view->gui().apply_prefs_elsewhere (toRust (session.canvasState));
        if (arg.isNotEmpty() && ! arg.startsWith ("-") && juce::File::isAbsolutePath (arg))
            openProjectAt (juce::File (arg));
        else if (! safe && ! commandLine.contains ("--fresh"))
            restoreSession (session);
        // With no song to come back to, the start page.
        if (canvasWindow != nullptr && ! project->is_on_disk())
            canvasWindow->view->showStart (true);

        lastSavedSession = captureSession();
        if (! safe) // where you were stays where you were
            sessionTimer.startTimer (2000);
        startWatchingForNewBuild();
        // It got here, and it's still there a while later.
        upTimer.startTimer (10000);
    }

    void shutdown() override
    {
        if (scanChild)
            return;
        if (engine == nullptr) // closed at the question before the start
            return PluginWatch::end();
        hangs = nullptr;
        if (canvasWindow != nullptr && ! smokeTest)
            log_info (toRust (canvasWindow->view->describeStats()));
        log_info ("shutting down");
        smoke.reset();
        canvasWindow.reset(); // its GL context goes before anything else
        autosaveTimer.stopTimer();
        soonTimer.stopTimer();
        upTimer.stopTimer();
        sessionTimer.stopTimer();
        transportTimer.stopTimer();
        buildWatcher.stopTimer();
        if (! smokeTest && ! restarting && ! isSafe())
            saveSessionIfChanged();
        versionsPanel = nullptr;
        versionsWindow = nullptr;
        closeCurrentSession();
        exporter = nullptr;
        printer = nullptr;
        hearing = nullptr;
        transport = nullptr;
        recorder = nullptr; // stops listening to the transport before the edit goes
        midiInputs = nullptr; // stops listening to the engine's devices
        engine->getDeviceManager().deviceManager.removeChangeListener (&deviceWatch);
        deviceKeeper = nullptr;
        loadReader = nullptr;
        memoryWatch.watch (false);
        binder = nullptr;
        edit = nullptr;
        engine = nullptr;
        PluginWatch::end();
        sounds.reset();
        if (smokeHome != juce::File())
            smokeHome.deleteRecursively();
        juce::LookAndFeel::setDefaultLookAndFeel (nullptr);
    }

    void systemRequestedQuit() override
    {
        const bool printing = printer != nullptr || ! printsWaiting.empty();
        if ((exporter == nullptr && ! printing) || smokeTest)
            return quit();
        const juce::String what = exporter != nullptr ? "export" : printing && printer != nullptr && printer->isFreeze() ? "freeze" : "bounce";
        juce::AlertWindow::showAsync (juce::MessageBoxOptions()
                                          .withIconType (juce::MessageBoxIconType::QuestionIcon)
                                          .withTitle ("Quit before the " + what + " is done?")
                                          .withMessage (exporter != nullptr ? "The song is still being exported. If you quit now, there won't be a file."
                                                                            : "It's still being made. If you quit now, the song stays as it was before it.")
                                          .withButton ("Keep going")
                                          .withButton ("Quit"),
                                      [this] (int result) { if (result != 1) quit(); });
    }
    void anotherInstanceStarted (const juce::String&) override {}

    //==============================================================================
    // Menu bar
    juce::StringArray getMenuBarNames() override
    {
        return { "File", "Edit", "Track", "Transport", "View", "Help" };
    }

    /** The canvas's own menus, with the shell's items (files, windows of
        their own) added where they belong. */
    juce::PopupMenu canvasMenu (const juce::String& menu)
    {
        juce::PopupMenu m;
       #if JUCE_MAC
        const bool mac = true;
       #else
        const bool mac = false;
       #endif
        auto shell = [&m] (int id, const juce::String& name, const juce::String& key = {}, bool on = true, bool ticked = false)
        {
            m.addItem (id, key.isEmpty() ? name : name + "\t" + key, on, ticked);
        };
        const auto items = canvasWindow->view->gui().menu_items (mac);
        for (size_t i = 0; i < items.size(); ++i)
        {
            const auto& item = items[i];
            if (toJuce (item.menu) != menu)
                continue;
            const auto name = toJuce (item.name);
            auto key = toJuce (item.key);
            if (name == "Close")
            {
                m.addSeparator();
                shell (menuPlugins, "Plugins...");
               #if ! JUCE_MAC
                m.addSeparator();
                shell (menuQuit, "Quit");
               #endif
                continue;
            }
            if (name.isEmpty())
            {
                m.addSeparator();
                continue;
            }
            if (name.startsWith ("New Song"))  key = shortcut ("N");
            if (name.startsWith ("Open Song")) key = shortcut ("O");
            if (name.startsWith ("Save a Version"))
            {
                shell (menuSave, "Save", shortcut ("S"));
                shell (menuReveal, "Reveal Song Folder", {}, project->is_on_disk());
                shell (menuVersions, "Versions...", shortcut ("Shift+V"));
            }
            shell (menuCanvas + (int) i, name, key, item.why_not.empty(), item.lit);
        }
        if (menu == "View")
        {
            m.addSeparator();
            shell (menuStreamSafe, "Stream-Safe Mode", shortcut ("Alt+S"), true, stream_safe());
        }
        else if (menu == "Help")
        {
            m.addSeparator();
            shell (menuDiagnostics, "Diagnostics", shortcut ("Alt+D"), true, diagnosticsWindow != nullptr && diagnosticsWindow->isVisible());
            shell (menuLogs, "Reveal Logs");
            shell (menuDevNote, "Note for Dev...", shortcut ("Alt+N"));
            shell (menuRestart, "Restart Backline (keep my place)", shortcut ("Alt+R"));
        }
        return m;
    }

    juce::PopupMenu getMenuForIndex (int, const juce::String& name) override
    {
        return canvasWindow != nullptr ? canvasMenu (name) : juce::PopupMenu();
    }

    void menuItemSelected (int id, int) override
    {
        if (id >= menuCanvas && canvasWindow != nullptr)
        {
            canvasWindow->view->gui().choose_item ((size_t) (id - menuCanvas));
            canvasWindow->view->requestFrame();
            return;
        }
        switch (id)
        {
            case menuSave:        saveProject(); break;
            case menuReveal:      juce::File (toJuce (project->root_path())).revealToUser(); break;
            case menuQuit:        systemRequestedQuit(); break;
            case menuStreamSafe:    toggleStreamSafe(); break;
            case menuDiagnostics: toggleDiagnostics(); break;
            case menuLogs:        getLogDirectory().revealToUser(); break;
            case menuRestart:     restartKeepingPlace(); break;
            case menuVersions:      showVersions(); break;
            case menuDevNote:       noteForDev(); break;
            case menuPlugins:       showPlugins(); break;
            default: break;
        }
    }

private:
    enum MenuIds { menuSave = 1, menuReveal, menuQuit, menuDiagnostics, menuLogs, menuRestart, menuVersions, menuDevNote, menuStreamSafe, menuPlugins, menuCanvas = 1000 };

    BacklineLookAndFeel lookAndFeel;
    std::unique_ptr<te::Engine> engine;
    std::unique_ptr<te::Edit> edit;
    rust::Box<Project> project = project_new();
    std::unique_ptr<EditBinder> binder;
    /** This computer's MIDI inputs, and the node live MIDI plays now. */
    std::unique_ptr<MidiInputs> midiInputs;
    juce::String listeningNode;
    int installedPluginsSent = -1;
    std::unique_ptr<Recorder> recorder;
    /** Recordings a crash cut short, being put right on a thread. */
    std::optional<rust::Box<Capture>> recovering;
    std::unique_ptr<Transport> transport;
    Transport::State transportState;
    double songRate = 48000.0;
    /** The song changed while recording: the engine follows once it stops,
        since a rebuild would take the track being recorded away. */
    bool rebindWanted = false;
    /** Stretched copies (followCopies): the version the engine has, when it
        got them, and since when an edit waits for some (0: none does). */
    uint64_t copiesSeen = 0;
    juce::uint32 copiesTaken = 0, waitingSince = 0;
    /** The export under way, or one that waits for the same: its file, and
        whether it may replace one. */
    std::unique_ptr<SongExport> exporter;
    std::optional<std::pair<juce::String, bool>> exportWaiting;
    int exportShown = -1;
    /** The bounce or freeze being made, and those that come after it, in
        order; and what the window shows of it (followPrints). */
    std::unique_ptr<SongPrint> printer;
    /** Compare by ear: its renders (followHearing). */
    std::unique_ptr<SongHearing> hearing;
    std::deque<BridgePrintJob> printsWaiting;
    std::tuple<bool, int, uint32_t> printShown { false, -2, 0 };
    static constexpr juce::uint32 mostWaitMs = 1000;
    std::unique_ptr<CanvasWindow> canvasWindow;
    std::unique_ptr<juce::FileChooser> chooser;
    std::optional<rust::Box<Sounds>> sounds;
    juce::File smokeHome;
    juce::TimedCallback autosaveTimer { [this] { autosaveNow(); } };
    /** What was just changed is safe a few seconds later. Plugins aren't asked
        for their settings then: that's for `autosaveTimer`. */
    juce::TimedCallback soonTimer { [this] { soonTimer.stopTimer(); autosaveSong(); } };
    juce::TimedCallback upTimer { [this] { upTimer.stopTimer(); if (auto* r = PluginWatch::run()) r->up(); } };
    std::unique_ptr<HangWatcher> hangs;
    juce::StringArray pluginWindowsTold;
    juce::TimedCallback sessionTimer { [this] { saveSessionIfChanged(); } };
    juce::TimedCallback buildWatcher { [this] { checkForNewBuild(); } };
    SoundDelay soundDelay;
    juce::TimedCallback transportTimer { [this] { tickTransport(); } };
    std::unique_ptr<juce::DialogWindow> diagnosticsWindow;
    std::unique_ptr<juce::DialogWindow> versionsWindow;
    VersionsPanel* versionsPanel = nullptr; // owned by versionsWindow
    SessionState lastSavedSession;
    juce::Time launchedBuildTime;
    bool newBuildOffered = false;
    bool restarting = false; // session already saved; the folder is closed
    bool smokeTest = false;
    std::unique_ptr<SmokeTest> smoke;
    std::unique_ptr<LoadReader> loadReader;
    MemoryWatch memoryWatch;
    std::unique_ptr<DeviceKeeper> deviceKeeper;
    bool devicesChanged = false;
    AroundWatch aroundWatch;
    AroundWatch::Reading around;
    double wordsAt = 0, watchedAt = 0;
    bool wordsShown = false;
    bool asking = false; // for the microphone, and the answer isn't in yet
    double metersFedAt = 0;
    bool takingShown = false; // the canvas draws a recording
    double rememberedAt = 0;  // when `followPlaying` last looked
    bool toldOfCapture = false;
    bool metersActive = false;
    // The Settings window's audio page (§2s): what was last sent; check
    // again soon; the last change's error.
    bool audioDirty = true;
    struct DeviceWatch : juce::ChangeListener
    {
        std::function<void()> changed;
        void changeListenerCallback (juce::ChangeBroadcaster*) override { if (changed) changed(); }
    };
    DeviceWatch deviceWatch;
    bool howls = false, hushed = false; // the speakers and a microphone in one room
    int audioCheck = 0;
    juce::String audioSig, audioError;
    bool scanChild = false; // this process only scans plugins for the main one

    //==============================================================================
    // Windows

    void openCanvasWindow()
    {
        canvasWindow = std::make_unique<CanvasWindow> (*project);
        auto& v = *canvasWindow->view;
        v.onSongChanged = [this] { rebind(); };
        v.onBeforeFrame = [this] (Canvas& c) { return feedCanvas (c); };
        v.onResetMeters = [this] { if (binder != nullptr) binder->resetMeters(); };
        v.onLiveNotes = [this] (const rust::Vec<BridgeLiveNote>& notes) { playLive (notes); };
        v.onFrame = [this] (const CanvasFrame& f) { followCanvas (f); };
        v.onShellKey = [this] (const juce::KeyPress& k) { return shellKey (k); };
        canvasWindow->useMenus (this);
        previewOnCanvas();
        v.gui().use_ears (binder->getEars());
        showPluginsOff (PluginWatch::run() != nullptr && (isSafe() || PluginWatch::run()->blamed() > 0));
        lostShown = true; // a new window knows of none
        showLostSettings();
    }

    /** Keys for the shell's own menu items; the canvas has the rest. */
    bool shellKey (const juce::KeyPress& k)
    {
        const auto cmd = juce::ModifierKeys::commandModifier, alt = juce::ModifierKeys::altModifier, shift = juce::ModifierKeys::shiftModifier;
        auto is = [&k] (char c, int mods) { return k == juce::KeyPress (c, mods, 0); };
        if (is ('n', cmd))              { newProject(); return true; }
        if (is ('o', cmd))              { openProject(); return true; }
        if (is ('s', cmd))              { saveProject(); return true; }
        if (is ('v', cmd | shift))      { showVersions(); return true; }
        if (is ('s', cmd | alt))        { toggleStreamSafe(); return true; }
        if (is ('d', cmd | alt))        { toggleDiagnostics(); return true; }
        if (is ('n', cmd | alt))        { noteForDev(); return true; }
        if (is ('r', cmd | alt))        { restartKeepingPlace(); return true; }
        return false;
    }

    void toggleStreamSafe()
    {
        set_stream_safe (! stream_safe());
        say (stream_safe() ? "Stream-safe mode is on: paths and names are hidden" : "Stream-safe mode is off");
        updateWindowTitle();
        menuItemsChanged();
    }

    void toggleDiagnostics()
    {
        if (diagnosticsWindow != nullptr && diagnosticsWindow->isVisible())
            return diagnosticsWindow.reset();
        auto* panel = new DiagnosticsPanel (*engine);
        panel->setSize (900, 320);
        juce::DialogWindow::LaunchOptions o;
        o.content.setOwned (panel);
        o.dialogTitle = "Diagnostics";
        o.dialogBackgroundColour = Theme::colour (tokens::color::panel);
        o.resizable = true;
        o.useNativeTitleBar = true;
        o.escapeKeyTriggersCloseButton = true;
        diagnosticsWindow.reset (o.create());
        diagnosticsWindow->setVisible (true);
    }

    //==============================================================================
    // Plugins that misbehave (alpha piece 6)

    static bool isSafe()  { return PluginWatch::run() != nullptr && PluginWatch::run()->safe(); }

    /** Which plugins are off here; `news` opens their list. */
    void showPluginsOff (bool news)
    {
        if (canvasWindow == nullptr || PluginWatch::run() == nullptr)
            return;
        const auto off = PluginWatch::run()->off();
        canvasWindow->view->gui().set_plugins_off (rust::Slice<const BridgeOff> (off.data(), off.size()), isSafe(), news);
        canvasWindow->view->requestFrame();
    }

    /** "Try it again", and a plugin somebody switches off. */
    void turnPlugins (const rust::Vec<BridgeTurn>& turns)
    {
        auto* watch = PluginWatch::run();
        if (turns.empty() || watch == nullptr || binder == nullptr)
            return;
        if (recorder != nullptr && recorder->isRecording())
            return say ("Stop recording first, then change which plugins are on", true);
        keepPluginStates(); // of one that goes, while it's still there
        bool any = false;
        for (const auto& t : turns)
            any = watch->turn (t.host, t.on) || any;
        showPluginsOff (false);
        if (! any)
            return;
        // It may go wrong at once: what's done so far comes back if it does.
        autosaveSong();
        binder->lookForPluginsAgain();
        rebind();
    }

    void watchPlugins()
    {
        hangs = std::make_unique<HangWatcher>();
        hangs->ask = NotAnswering::ask;
        hangs->asking = [this] (const juce::String& host)
        {
            otherWindowsToFront();
            say (host.fromFirstOccurrenceOf (":", false, false) + " is asking you something in a window of its own");
        };
        hangs->leave = [this]
        {
            // If it's only the sound that's stuck, the song can still be saved.
            if (hangs->stillFor() < 1000)
            {
                auto saved = std::make_shared<juce::WaitableEvent>();
                juce::MessageManager::callAsync ([this, saved] { autosaveSong(); saveSessionIfChanged(); saved->signal(); });
                saved->wait (5000);
            }
            const auto exe = juce::File::getSpecialLocation (juce::File::currentExecutableFile).getFullPathName();
            static juce::ChildProcess again; // not ended with this one
            again.start (juce::StringArray { exe, "--after", juce::String (PluginWatch::thisProcess()) }, 0);
            PluginWatch::endNow();
        };
        hangs->begin();
    }

    void autosaveSong()
    {
        if (! project->is_on_disk())
            return;
        try { project->autosave (nowMs()); }
        catch (const std::exception& e) { log_warn (toRust (juce::String ("autosave failed: ") + e.what())); }
    }

    /** Say something in the window, without a box to dismiss. */
    void say (const juce::String& text, bool refused = false)
    {
        if (canvasWindow == nullptr)
            return;
        canvasWindow->view->gui().say (redact_text (toRust (text)), refused);
        canvasWindow->view->requestFrame();
    }

    /** What the shell did, for View > Show Actions on Screen. */
    void showAction (const juce::String& what, const juce::String& keys = {})
    {
        if (canvasWindow == nullptr)
            return;
        canvasWindow->view->gui().show_action (toRust (what), toRust (keys));
        canvasWindow->view->requestFrame();
    }

    //==============================================================================
    // Projects

    static int64_t nowMs()  { return juce::Time::currentTimeMillis(); }

    void showError (const juce::String& what, const std::exception& e)
    {
        log_error (toRust (what + ": " + e.what()));
        if (smokeTest)
            return;
        juce::AlertWindow::showAsync (juce::MessageBoxOptions()
                                          .withIconType (juce::MessageBoxIconType::WarningIcon)
                                          .withTitle (what)
                                          .withMessage (toJuce (redact_text (e.what())))
                                          .withButton ("OK"),
                                      nullptr);
    }

    void updateWindowTitle()
    {
        auto* window = canvasWindow.get();
        if (window == nullptr)
            return;
        auto title = toJuce (project->title());
        if (const auto other = toJuce (project->alternate_name()); other.isNotEmpty())
            title << juce::String::fromUTF8 (" · ") << other;
        if (project->is_on_disk())
            title << juce::String::fromUTF8 ("  —  ") << juce::File (toJuce (project->root_path())).getFileName();
        else
            title << "  (not saved)";
        if (stream_safe())
            title << juce::String::fromUTF8 ("  ·  STREAM SAFE");
        window->setName (juce::String::fromUTF8 ("Backline  ·  ") + title);
    }

    /** Save and unlock the current project folder, if there is one. */
    void closeCurrentSession()
    {
        stopPrints(); // they're of this song, and write in its folder
        if (! project->is_on_disk())
            return;
        // What's being recorded belongs to this song, not the next one.
        if (transport != nullptr)
        {
            transport->stop();
            recorder->flush();
        }
        project->finish_writing (nowMs());
        if (auto r = std::exchange (recovering, {}))
            bringIn (std::move (*r));
        keepPluginStates(); // what was turned since the last autosave
        project->note_recent (nowMs());
        try { project->close_session(); }
        catch (const std::exception& e) { showError ("Couldn't save the project before closing", e); }
    }

    //==============================================================================
    // Warm restart (docs/plan.md §2e): the song lives in the project folder; the
    // session file remembers which project was open and how the window looked.

    static juce::File sessionFile()  { return getAppDataDirectory().getChildFile ("session.json"); }

    SessionState captureSession() const
    {
        SessionState s;
        s.writtenByVersion = BL_VERSION;
        if (project->is_on_disk())
            s.projectPath = toJuce (project->root_path());
        if (edit != nullptr)
            s.playheadSeconds = edit->getTransport().getPosition().inSeconds();
        s.streamSafe = stream_safe();
        if (canvasWindow != nullptr)
        {
            s.canvasState = toJuce (canvasWindow->view->gui().prefs());
            s.windowState = canvasWindow->getWindowStateAsString();
        }
        return s;
    }

    /** Apply the view parts of a session to whatever project is open. */
    void applyView (const SessionState& s)
    {
        if (auto* window = canvasWindow.get(); window != nullptr && s.windowState.isNotEmpty())
            window->restoreWindowStateFromString (s.windowState);
        // BACKLINE_STREAM_SAFE=1 wins over a session saved with it off.
        const bool safe = s.streamSafe || stream_safe();
        if (safe != stream_safe())
            set_stream_safe (safe);
        if (canvasWindow != nullptr && s.canvasState.isNotEmpty())
            canvasWindow->view->gui().apply_prefs (toRust (s.canvasState));
        movePlayhead ((int64_t) std::llround (s.playheadSeconds * songRate));
        updateWindowTitle();
    }

    void restoreSession (const SessionState& s)
    {
        if (s.projectPath.isNotEmpty())
        {
            juce::File folder (s.projectPath);
            if (! folder.isDirectory())
            {
                log_warn (toRust ("last project is gone: " + s.projectPath));
                return;
            }
            openProjectAt (folder);
            if (! project->is_on_disk())
                return; // couldn't open; the error was shown
        }
        applyView (s);
        log_info (toRust ("restored session" + (s.projectPath.isEmpty() ? juce::String() : " for " + s.projectPath)));
    }

    void saveSessionIfChanged()
    {
        if (smokeTest || canvasWindow == nullptr)
            return;
        auto s = captureSession();
        if (s == lastSavedSession)
            return;
        if (s.save (sessionFile()))
            lastSavedSession = s;
        else
            log_warn ("couldn't write session.json");
    }

    /** Save everything, mark a Version, and relaunch into the current build of
        the app, coming back to the same project and view. */
    void restartKeepingPlace()
    {
        log_info ("restarting to pick up a new build");
        if (project->is_on_disk())
        {
            try
            {
                keepPluginStates();
                project->save_version (toRust ("Before restart (" + juce::Time::getCurrentTime().formatted ("%H:%M") + ")"),
                                       juce::Time::currentTimeMillis());
                project->save_to_disk();
            }
            catch (const std::exception& e) { showError ("Couldn't save before restarting", e); return; }
        }
        auto s = captureSession();
        if (! s.save (sessionFile()))
            return tell ("Couldn't restart", "The session file couldn't be written, so Backline stayed open.");
        lastSavedSession = s;
        restarting = true;
        closeCurrentSession(); // release the folder's lock before the new copy opens it

        auto exe = juce::File::getSpecialLocation (juce::File::currentExecutableFile);
        juce::ChildProcess relaunch;
        if (! relaunch.start (juce::StringArray { exe.getFullPathName() }, 0))
        {
            restarting = false;
            tell ("Couldn't restart", "Backline couldn't start " + exe.getFullPathName() + ". Your work is saved; open it again by hand.");
            return;
        }
        quit();
    }

    /** In development the app's own executable is rebuilt underneath it. When
        it changes, offer a restart that keeps your place. */
    void startWatchingForNewBuild()
    {
        if (smokeTest)
            return;
        launchedBuildTime = juce::File::getSpecialLocation (juce::File::currentExecutableFile).getLastModificationTime();
        buildWatcher.startTimer (3000);
    }

    void checkForNewBuild()
    {
        auto exe = juce::File::getSpecialLocation (juce::File::currentExecutableFile);
        auto t = exe.getLastModificationTime();
        // Wait until the linker has been done for a few seconds.
        if (newBuildOffered || t <= launchedBuildTime || juce::Time::getCurrentTime() - t < juce::RelativeTime::seconds (3))
            return;
        newBuildOffered = true;
        log_info ("new build detected");
        say ("A new build of Backline is ready. Your song is saved; restarting keeps your place (Help > Restart Backline).");
    }

    //==============================================================================
    // Transport, audio settings, Versions

    /** Sixty times a second: where the playhead is, for the window. A
        stopped, idle song changes nothing, so nothing is drawn. */
    void tickTransport()
    {
        if (hangs != nullptr)
            if (const auto windows = PluginWindow::open(); windows != pluginWindowsTold)
                hangs->setWindows (pluginWindowsTold = windows);
        if (transport == nullptr)
            return;
        const auto now = transport->poll (songRate);
        followUsage (now.playing);
        followDevice();
        followRecording (now.recording);
        followPlaying (now);
        followKeys (now);
        if (recovering && (*recovering)->is_done())
        {
            auto r = std::move (*recovering);
            recovering.reset();
            bringIn (std::move (r));
        }
        if (now != transportState)
            project->copies_playhead (now.position, now.playing);
        followCopies (now);
        followHands (now);
        followExport();
        followPrints();
        followHearing (now);
        followEars();
        if (now == transportState)
            return;
        const bool changed = now.playing != transportState.playing || now.recording != transportState.recording;
        transportState = now;
        if (canvasWindow != nullptr)
            canvasWindow->view->requestFrame();
        if (changed)
            menuItemsChanged();
        if (changed && ! now.recording)
        {
            recorder->releaseInputs();
            rememberedAt = 0; // and what's played from here on
            if (std::exchange (rebindWanted, false))
                rebind();
        }
    }

    /** What's played on a MIDI keyboard sounds by itself (`routeMidi`); the
        window writes it down, for a recording and for Capture. */
    void followKeys (const Transport::State& now)
    {
        if (midiInputs == nullptr || canvasWindow == nullptr)
            return;
        const auto keys = midiInputs->takeKeys();
        if (keys.empty() || listeningNode.isEmpty())
            return;
        auto& gui = canvasWindow->view->gui();
        tellTransport (gui, now);
        // They play to what they hear, which left the engine a while ago.
        auto* device = engine->getDeviceManager().deviceManager.getCurrentAudioDevice();
        const auto late = device == nullptr || ! now.playing ? 0.0
                              : 1000.0 * (device->getOutputLatencyInSamples() + device->getCurrentBufferSizeSamples()) / juce::jmax (1.0, device->getCurrentSampleRate());
        const auto at = juce::Time::getMillisecondCounterHiRes();
        for (const auto& k : keys)
            gui.heard_key (listeningNode.toStdString(), k.pitch, k.velocity, (at - k.at + late) / 1000.0);
        canvasWindow->view->requestFrame();
    }

    /** Where the song is, and what's recorded. */
    void tellTransport (Canvas& c, const Transport::State& t)
    {
        c.set_transport (t.position, t.playing, t.recording, t.byHand);
        if (t.recording && ! c.is_recording_notes() && recorder != nullptr)
        {
            rust::Vec<rust::String> onto;
            for (const auto& n : recorder->getNoteNodes())
                onto.push_back (rust::String (n.toStdString()));
            c.will_record_notes (std::move (onto));
        }
        c.set_recorded (t.recordFrom, t.recordTo, t.countingIn);
    }

    /** What's played into armed tracks is remembered, recorded or not
        (`capture`); once, somebody who plays along unrecorded is told so. */
    void followPlaying (const Transport::State& now)
    {
        const auto at = juce::Time::getMillisecondCounterHiRes();
        if (recorder == nullptr || canvasWindow == nullptr || at - rememberedAt < 1000.0)
            return;
        rememberedAt = at;
        auto& gui = canvasWindow->view->gui();
        recorder->remember (*project, (int) gui.kept_minutes());
        const auto [seconds, bytes] = recorder->getKept();
        gui.set_kept (seconds, bytes);
        if (! toldOfCapture && now.playing && ! now.recording && recorder->hasPlayedAlong())
        {
            toldOfCapture = true;
            say ("You're playing, and it isn't being recorded. Capture keeps what you just played.");
        }
    }

    /** A track that screams, or makes something that isn't sound, is muted
        and named; the guard has silenced it by then (DeviceEnd.h). With
        nothing wrong, a few numbers read. */
    void followEars()
    {
        const auto blame = followGuard (*project, *binder, nowMs());
        if (blame.muted)
            rebind();
        if (! blame.said.empty())
        {
            log_warn ("the guard for the ears shut");
            say (toJuce (blame.said), true);
        }
    }

    /** An interface that went is used again when it's back; with nothing
        changed or missed, a flag read. */
    void followDevice()
    {
        if (deviceKeeper == nullptr)
            return;
        const auto word = deviceKeeper->look (transport->isBusy(), juce::Time::getMillisecondCounterHiRes(), std::exchange (devicesChanged, false));
        if (word.isEmpty())
            return;
        log_info (toRust (word));
        say (word);
    }

    /** What's said while somebody records, ten times a second, and drawn only
        when it's something else; and how much fits, for the Record button. */
    void followRecording (bool recording)
    {
        if (canvasWindow == nullptr)
            return;
        auto& view = *canvasWindow->view;
        const auto now = juce::Time::getMillisecondCounterHiRes();
        if (now - watchedAt >= 500.0)
        {
            watchedAt = now;
            aroundWatch.watch (project->is_on_disk() ? juce::File (toJuce (project->root_path())) : juce::File(), recording);
        }
        if (const auto r = aroundWatch.take(); r && ! (*r == around))
        {
            around = *r;
            showRoom();
        }
        if (recording ? now - wordsAt < 100.0 : ! wordsShown)
            return;
        wordsAt = now;
        const auto words = recorder->words (around);
        wordsShown = ! words.empty();
        if (view.gui().set_recording_words (words))
            view.requestFrame();
    }

    /** For the armed tracks' inputs, or for one. */
    void showRoom()
    {
        if (canvasWindow == nullptr)
            return;
        uint32_t channels = 0;
        try
        {
            for (const auto& h : project->inputs_of (onto().nodes))
                channels += h.channels;
        }
        catch (const std::exception&) {} // no input yet: Record says so
        const auto hz = engine->getDeviceManager().getSampleRate();
        canvasWindow->view->gui().set_recording_room (recording_room (around.free, (uint32_t) juce::jlimit (8000.0, 768000.0, hz), juce::jmax (1u, channels)));
    }

    /** A track was armed for sound: the first time, a Mac asks. */
    void askWhenArmed()
    {
        if (asking || smokeTest || mayHear() != MayHear::notAsked)
            return;
        const auto all = project->nodes();
        if (std::any_of (all.begin(), all.end(), [] (const auto& n) { return n.armed && n.kind == "audio_track"; }))
            (void) askForMicrophone();
    }

    /** Before the first take on a Mac: the system asks, once, and Backline
        says why just before. True while there's no answer yet. */
    bool askForMicrophone()
    {
        if (smokeTest || mayHear() != MayHear::notAsked)
            return false;
        if (std::exchange (asking, true))
            return true;
        say ("To record what you sing and play, Backline needs the microphone. It stays on this computer.");
        askToHear ([alive = juce::WeakReference<BacklineApplication> (this)] (bool yes)
        {
            juce::MessageManager::callAsync ([alive, yes]
            {
                if (alive != nullptr)
                    alive->microphoneAnswered (yes);
            });
        });
        return true;
    }

    void microphoneAnswered (bool yes)
    {
        asking = false;
        if (! yes)
            return say ("Backline can't hear the microphone. Type audio --allow, or press Record, to change that.", true);
        openInputs();
        say ("The microphone is on.");
    }

    /** It started without inputs: the usual one, beside the output in use. */
    void openInputs()
    {
        auto& dm = engine->getDeviceManager().deviceManager;
        auto setup = dm.getAudioDeviceSetup();
        auto* type = dm.getCurrentDeviceTypeObject();
        if (type == nullptr || transport->isBusy())
            return;
        if (setup.inputDeviceName.isEmpty())
            setup.inputDeviceName = type->getDeviceNames (true)[type->getDefaultDeviceIndex (true)];
        setup.useDefaultInputChannels = false;
        setup.inputChannels.setRange (0, 256, true);
        if (const auto why = dm.setAudioDeviceSetup (setup, true); why.isNotEmpty())
            say ("The microphone didn't open: " + why, true);
        if (deviceKeeper != nullptr)
            deviceKeeper->chosen();
        audioDirty = true;
    }

    /** Another device, by whoever's hand: how loud it may be, and whether
        its microphone would howl, can't wait for the next look. */
    void deviceChanged()
    {
        audioDirty = true;
        devicesChanged = true;
        if (canvasWindow == nullptr)
            return;
        feedAudioSetup (canvasWindow->view->gui());
        canvasWindow->view->requestFrame();
    }

    /** An open microphone isn't heard through the speakers beside it. */
    void followHush()
    {
        const bool hush = howls && ! canvasWindow->view->gui().hears_on_speakers();
        if (std::exchange (hushed, hush) == hush || recorder == nullptr)
            return;
        recorder->hushInputs (hush);
        recorder->followMonitors (*project);
    }

    /** The bars for the processor and the memory (plan §2q): a frame only
        when one of them would move. */
    void followUsage (bool playing)
    {
        if (canvasWindow == nullptr)
            return;
        auto& view = *canvasWindow->view;
        const bool shown = ! view.gui().usage_hidden();
        memoryWatch.watch (shown);
        if (! shown)
            return;
        bool moved = false;
        if (const auto r = loadReader->read (playing, juce::Time::getMillisecondCounterHiRes()))
            moved = view.gui().set_usage_load (r->load, r->worst, r->dropouts, r->playing);
        if (const auto m = memoryWatch.take())
            moved = view.gui().set_usage_memory (m->used, m->total, m->isShort) || moved;
        if (moved)
            view.requestFrame();
    }

    /** Hands on controls (ADR-0014): what they did is written into the lanes
        when they let go or the song stops. With no hand on anything and no
        strip writing, this is a few numbers read. */
    void followHands (const Transport::State& now)
    {
        if (project->follow_hands (now.playing, now.position, waitingSince == 0 && ! rebindWanted, nowMs()))
            rebind();
        if (binder != nullptr)
            binder->holdSettings (project->held_apart (binder->getSong()));
    }

    /** A hand on a setting in an installed plugin's own window. */
    void followWindow (const EditBinder::WindowHand& h)
    {
        try
        {
            if (h.on)
                project->touch_setting (toRust (h.nodeId), h.slot, toRust (h.setting), h.value, h.stood);
            else if (project->let_go_setting (toRust (h.nodeId), h.slot, toRust (h.setting), nowMs()))
                rebind();
            // Now, not at the next look at the clock: its line would pull
            // against the hand until then.
            binder->holdSettings (project->held_apart (binder->getSong()));
        }
        catch (const std::exception& e) { say (juce::String::fromUTF8 (e.what()), true); }
    }

    /** What hands wrote so far goes into the song, before it's rendered. */
    void finishWriting()
    {
        if (project->finish_writing (nowMs()))
            rebind();
    }

    /** Stretched copies come in as they're made (ADR-0012), and an export
        waits for the good ones. When none have, this is one number read. */
    void followCopies (const Transport::State& now)
    {
        const auto ms = juce::Time::getMillisecondCounter();
        const auto version = project->copies_version();
        const bool isNew = version != copiesSeen;
        // While the new tempo waits for its sound every millisecond counts;
        // after that a few times a second is soon enough.
        const bool soon = isNew && (waitingSince != 0 || ms - copiesTaken >= 200);
        // Quick copies that good ones took over from: clear them away, or at
        // once if the playhead went back to where neither may be.
        const auto over = binder != nullptr ? binder->getSong().hands_over() : -1;
        const bool past = over >= 0 && (! now.playing || now.position > over + (int64_t) (songRate / 2.0)
                                        || now.position < over - (int64_t) (songRate / 3.0));
        const bool due = soon || past;
        if (! due && ! (waitingSince != 0 && ms - waitingSince >= mostWaitMs))
            return;
        copiesSeen = version;
        copiesTaken = ms;
        bindEngine (false);
        if (canvasWindow != nullptr)
            canvasWindow->view->requestFrame(); // the count
        for (const auto& why : project->copies_problems())
            say (toJuce (why), true);
        if (const auto waiting = std::exchange (exportWaiting, std::nullopt))
            exportSong (waiting->first, waiting->second);
    }

    void refused (const juce::String& title, const juce::String& why)
    {
        if (why.isNotEmpty())
            tell (title, why);
    }

    void movePlayhead (int64_t sample)
    {
        refused ("The playhead stays", transport->moveTo (sample, songRate));
        tickTransport();
    }

    /** What Record goes onto (`Project::record_onto`); nothing, and why in
        `why`, when it can't. */
    BridgeOnto onto (const rust::String& on = {}, const rust::Vec<rust::String>& recent = {}, juce::String* why = nullptr) const
    {
        try { return project->record_onto (on, recent); }
        catch (const std::exception& e)
        {
            if (why != nullptr)
                *why = juce::String::fromUTF8 (e.what());
        }
        return {};
    }

    /** Record from the playhead, or punch in or out while it plays. Why
        not, in words, if it can't. */
    juce::String record (const rust::String& on = {}, const rust::Vec<rust::String>& recent = {})
    {
        juce::String why;
        const auto to = onto (on, recent, &why);
        if (why.isEmpty() && ! to.nodes.empty() && ! recorder->isRecording() && askForMicrophone())
            return {}; // it's said; they press Record again
        if (why.isEmpty())
            why = transport->record (*project, to.nodes, to.notes);
        if (why.isEmpty() && recorder->isRecording())
        {
            const auto on = project->monitored (to.nodes);
            const bool quiet = hushed && std::find (on.begin(), on.end(), true) != on.end();
            say (toJuce (to.said) + (quiet ? " You don't hear yourself, because the microphone would howl with the computer's own speakers. "
                                             "Use headphones, or switch it on in Settings."
                                           : ""));
        }
        return why;
    }

    /** Record into the armed tracks, or stop and keep the takes. */
    /** What the canvas asked of the transport this frame. */
    void followTransport (const CanvasFrame& f)
    {
        for (const auto& r : f.transport)
        {
            juce::String why;
            switch (r.what)
            {
                case TransportAsk::Play:   why = transport->play (*project, onto (r.on, r.recent).nodes); break;
                case TransportAsk::Stop:   transport->stop(); break;
                case TransportAsk::Goto:   why = transport->moveTo (r.position, songRate); break;
                case TransportAsk::Capture: why = recorder->captureKept (*project, r.position); break;
                case TransportAsk::Record:
                    // A track armed or added in this same frame.
                    if (f.song_changed)
                        rebind();
                    why = record (r.on, r.recent);
                    break;
                default: break;
            }
            if (why.isNotEmpty())
            {
                log_info (toRust ("transport: " + why));
                say (why, true);
            }
        }
        if (! f.transport.empty())
        {
            tickTransport();
            // Even when nothing changed: the canvas showed what it asked for.
            canvasWindow->view->requestFrame();
        }
    }

    /** A finished recording comes into the song: a take for each time round,
        one undo step for all of it. */
    void bringIn (rust::Box<Capture> recorded)
    {
        try
        {
            const auto said = toJuce (project->add_capture (std::move (recorded)));
            if (said.isEmpty())
                return; // nobody punched in
            log_info (toRust (said));
            say (said);
        }
        catch (const std::exception& e) { showError ("Couldn't keep the recording", e); }
        rebind();
        // The files are the song's now, so the song has to know them, even
        // if Backline is closed the next moment.
        autosaveNow();
    }

    /** The plugin list: scan for VST3 (and AU on macOS) plugins, out of
        process; the list is kept between runs. */
    void showPlugins()
    {
        auto& pm = engine->getPluginManager();
        // Once it's closed, the song tries again what it's missing.
        struct List : juce::PluginListComponent
        {
            using juce::PluginListComponent::PluginListComponent;
            ~List() override { if (closed) closed(); }
            std::function<void()> closed;
        };
        auto* list = new List (pm.pluginFormatManager, pm.knownPluginList,
                               getAppDataDirectory().getChildFile ("PluginScan.crashed"), nullptr);
        list->closed = [app = juce::WeakReference<BacklineApplication> (this)]
        {
            if (app != nullptr && app->binder != nullptr)
                app->binder->lookForPluginsAgain();
        };
        list->setSize (720, 520);
        juce::DialogWindow::LaunchOptions o;
        o.content.setOwned (list);
        o.dialogTitle = "Plugins";
        o.dialogBackgroundColour = Theme::colour (tokens::color::panel);
        o.resizable = true;
        o.launchAsync();
    }

    void refreshVersions()
    {
        if (versionsPanel != nullptr)
            versionsPanel->setVersions (project->versions());
    }

    void saveVersion (const juce::String& name)
    {
        try
        {
            keepPluginStates();
            if (! buttonCommand ("version.save " + quoted (name), "Couldn't save the Version"))
                return refreshVersions();
            if (project->is_on_disk())
                project->save_to_disk();
        }
        catch (const std::exception& e) { showError ("Couldn't save the Version", e); }
        refreshVersions();
    }

    void restoreVersion (const juce::String& id, const juce::String& name)
    {
        try
        {
            if (! buttonCommand ("version.restore " + quoted (id), "Couldn't restore the Version"))
                return refreshVersions();
            say ("Restored \"" + name + "\". Your previous state was saved as a Version; Undo also takes it back.");
        }
        catch (const std::exception& e) { showError ("Couldn't restore the Version", e); }
        refreshVersions();
    }

    void showVersions()
    {
        if (versionsWindow == nullptr)
        {
            auto* panel = new VersionsPanel();
            panel->onSave = [this] (const juce::String& name) { saveVersion (name); };
            panel->onRestore = [this] (const juce::String& id, const juce::String& name) { restoreVersion (id, name); };
            versionsPanel = panel;

            juce::DialogWindow::LaunchOptions o;
            o.content.setOwned (panel);
            o.dialogTitle = "Versions";
            o.dialogBackgroundColour = Theme::colour (tokens::color::panel);
            o.resizable = true;
            o.useNativeTitleBar = true;
            o.escapeKeyTriggersCloseButton = true;
            versionsWindow.reset (o.create());
        }
        refreshVersions();
        versionsWindow->setVisible (true);
        versionsWindow->toFront (true);
    }

    //==============================================================================
    // Note for dev (plan §2e): capture a thought without leaving the song.

    juce::File devNotesFolder() const
    {
        if (project->is_on_disk())
            return juce::File (toJuce (project->root_path())).getChildFile ("Lyrics & Notes").getChildFile ("Dev notes");
        return getAppDataDirectory().getChildFile ("Dev notes");
    }

    /** Write a note now. Returns the note's folder (invalid on failure). */
    juce::File saveDevNote (const juce::String& text)
    {
        DevNote n;
        n.text = text;
        n.buildVersion = BL_VERSION;
        n.projectTitle = toJuce (project->title());
        if (project->is_on_disk())
            n.projectPath = toJuce (project->root_path());
        n.playheadSeconds = edit->getTransport().getPosition().inSeconds();
        for (auto& line : recent_events (300))
            n.recentLog.add (toJuce (line));

        // Mark this moment in the song's history so the note can be replayed.
        try { n.versionId = toJuce (project->save_version (toRust ("Dev note: " + text.substring (0, 40)), juce::Time::currentTimeMillis())); }
        catch (const std::exception& e) { log_warn (toRust (juce::String ("dev note Version failed: ") + e.what())); }

        juce::Image shot;
        if (canvasWindow != nullptr)
            shot = canvasWindow->view->takeSnapshot(); // asked for as the note opened

        auto folder = writeDevNote (devNotesFolder(), n, shot);
        log_info (toRust ("dev note saved: " + folder.getFullPathName()));
        return folder;
    }

    void noteForDev()
    {
        if (canvasWindow != nullptr)
            canvasWindow->view->requestSnapshot();
        auto* w = new juce::AlertWindow ("Note for dev", "What did you notice? Backline keeps going; this is saved with a marker, the recent log and a screenshot.",
                                         juce::MessageBoxIconType::NoIcon);
        w->addTextEditor ("note", {}, {});
        w->addButton ("Save note", 1, juce::KeyPress (juce::KeyPress::returnKey));
        w->addButton ("Cancel", 0, juce::KeyPress (juce::KeyPress::escapeKey));
        w->enterModalState (true, juce::ModalCallbackFunction::create ([this, w] (int result)
        {
            auto text = w->getTextEditorContents ("note").trim();
            if (result != 1 || text.isEmpty())
                return;
            auto folder = saveDevNote (text);
            if (folder.isDirectory())
                say ("Note saved for the next batch of fixes: " + folder.getFileName());
            else
                tell ("Couldn't save the note", "The note folder couldn't be written: " + devNotesFolder().getFullPathName());
        }), true);
    }

    //==============================================================================
    // Commands (ADR-0004): the command bar, and later every button, run these.

    static juce::String shortcut (const juce::String& key)
    {
       #if JUCE_MAC
        return "Cmd+" + key;
       #else
        return "Ctrl+" + key;
       #endif
    }

    struct Ran { bool ok = true; juce::String message; };
    Ran runCommand (const juce::String& line)
    {
        try
        {
            if (needs_plugins (toRust (line)))
                keepPluginStates();
            auto said = toJuce (project->run_command (toRust (line), nowMs()));
            log_info (toRust ("command: " + line));
            rebind();
            updateWindowTitle();
            showAction (line);
            return { true, toJuce (redact_text (toRust (said))) };
        }
        catch (const std::exception& e)
        {
            return { false, toJuce (redact_text (e.what())) };
        }
    }

    /** Hand the canvas every strip's meter reading and the master's. True
        while any meter still shows signal, so the canvas keeps redrawing. */
    /** Musical typing: each note to its track's instrument, now. */
    void playLive (const rust::Vec<BridgeLiveNote>& notes)
    {
        if (binder == nullptr)
            return;
        for (const auto& n : notes)
            binder->playLive (juce::String (std::string (n.node_id)), n.pitch, n.velocity);
    }

    bool feedCanvas (Canvas& c)
    {
        tellTransport (c, transportState);
        // Meters keep their own pace (about 30 Hz) while the playhead runs
        // at the screen's.
        const auto now = juce::Time::getMillisecondCounterHiRes();
        if (now - metersFedAt >= 30.0)
        {
            metersFedAt = now;
            metersActive = feedCanvasMeters (c);
            // A take is drawn from here until it's in the song.
            const auto* taking = recorder != nullptr ? recorder->getShown() : nullptr;
            if (taking != nullptr)
                c.show_capture (*taking);
            else if (takingShown)
                c.hide_capture();
            takingShown = taking != nullptr;
        }
        return metersActive;
    }

    bool feedCanvasMeters (Canvas& c)
    {
        feedMidiInputs (c);
        feedInstalledPlugins (c);
        feedAudioSetup (c);
        if (binder != nullptr)
        {
            // What low latency mode changes now.
            const auto& r = binder->getLowLatencyReport();
            rust::Vec<rust::String> changed;
            for (const auto& s : r.changed)
                changed.push_back (rust::String (s.toStdString()));
            c.set_low_latency_report ((float) r.beforeMs, (float) r.afterMs,
                                      rust::Slice<const rust::String> (changed.data(), changed.size()));
            // The measured load, for the machine budget's notice (§2q).
            c.set_live_load ((float) engine->getDeviceManager().getCpuUsage(), edit->getTransport().isPlaying());
        }
        if (binder == nullptr)
        {
            c.clear_meters();
            return false;
        }
        bool active = false;
        auto note = [&] (const MeterReading& r) { active = active || (r.live && (r.peak_hold_db > -90.0 || r.rms_db > -90.0)); };
        // The song as the engine has it, already worked out: this runs 30
        // times a second, and during a take the project can be ahead.
        const auto& nodes = binder->getSong().nodes();
        // Where modulated knobs stand; only plugins that have modulators.
        auto show = [&c] (rust::Str id, int slot, const BridgeInsert& ins, auto&& read)
        {
            if (ins.modulators.empty())
                return;
            const std::vector<float> at = read (ins.values.size());
            c.set_modulation (id, slot, rust::Slice<const float> (at.data(), at.size()));
        };
        for (size_t i = 0; i < nodes.size(); ++i)
        {
            const auto r = binder->meterForNode (i);
            note (r);
            c.set_meter (nodes[i].id, r);
            for (size_t s = 0; s < nodes[i].inserts.size(); ++s)
            {
                c.set_reduction (nodes[i].id, (uint32_t) s, binder->reductionFor (i, s));
                show (nodes[i].id, (int) s, nodes[i].inserts[s],
                      [&] (size_t count) { return binder->modulationFor (i, (int) s, count); });
            }
            if (! nodes[i].instrument.empty())
                show (nodes[i].id, -1, nodes[i].instrument[0],
                      [&] (size_t count) { return binder->modulationFor (i, -1, count); });
        }
        const auto m = binder->masterMeter();
        note (m);
        c.set_master_meter (m);
        const auto& settings = binder->getSong().settings();
        for (size_t s = 0; s < settings.master_inserts.size(); ++s)
        {
            c.set_reduction ("master", (uint32_t) s, binder->masterReductionFor (s));
            show ("master", (int) s, settings.master_inserts[s],
                  [&] (size_t count) { return binder->masterModulationFor (s, count); });
        }
        return active;
    }

    /** Bring the engine and the window up to the project. Only what changed
        goes into the engine (ADR-0010), so the rest plays on; during a take
        only what can't harm it, and the rest when it has ended.
        `anotherSong`: from nothing instead. */
    void rebind (bool anotherSong = false)
    {
        if (anotherSong)
        {
            if (exportWaiting.has_value())
                stopExport();
            if (binder != nullptr)
                binder->getHearing().stop_hearing(); // that was of the last song
        }
        const bool alternate = project->take_switched() && ! anotherSong;
        if (! anotherSong && ! soonTimer.isTimerRunning())
            soonTimer.startTimer (5000);
        bindEngine (anotherSong);
        askWhenArmed();
        showRoom();
        showSong();
        if (alternate)
            followAlternate();
    }

    /** Another Alternate of the same song is open. What's under way (an
        export, a bounce) is of the one it began in and goes on. */
    void followAlternate()
    {
        if (exportWaiting.has_value()) // it would be of this one now
        {
            stopExport();
            say ("The export hadn't begun and was stopped: another Alternate is open", true);
        }
        updateWindowTitle();
        menuItemsChanged();
        refreshVersions();
        log_info (toRust ("now showing \"" + toJuce (project->title()) + "\", Alternate \"" + toJuce (project->alternate_name()) + "\""));
        offerRecovery (false);
    }

    /** Where the song's sounds are. */
    EditBinder::AssetResolver soundFiles()
    {
        return [this] (const juce::String& assetId)
        {
            if (! project->is_on_disk())
                return juce::File();
            try { return juce::File (toJuce (project->playable_path (toRust (assetId)))); }
            catch (const std::exception& e)
            {
                log_warn (toRust ("can't play asset " + assetId + ": " + e.what()));
                return juce::File();
            }
        };
    }

    void bindEngine (bool anotherSong)
    {
        songRate = juce::jmax (1.0, (double) project->sample_rate());
        const auto resolve = soundFiles();
        const auto recording = recorder != nullptr ? recorder->getRecordingNodes() : std::vector<juce::String>();
        if (recorder != nullptr && ! anotherSong)
            recorder->followMonitors (*project);
        if (recorder != nullptr && recorder->isRecording() && (anotherSong || recording.empty()))
        {
            rebindWanted = true; // never: a take always has a track
            return;
        }
        rebindWanted = false;
        const auto ms = juce::jmax ((juce::uint32) 1, juce::Time::getMillisecondCounter());
        const bool mayWait = ! anotherSong && recording.empty() && transport != nullptr && transport->isBusy()
                             && (waitingSince == 0 || ms - waitingSince < mostWaitMs);
        // Files a repair put back are read as if for the first time.
        const bool remade = project->take_remade();
        if (anotherSong || remade)
            binder->rebuild (*project, resolve);
        else if (binder->apply (*project, resolve, recording, mayWait))
        {
            if (recording.empty())
            {
                // The song plays on as it was until there's something to
                // hear at the playhead (followCopies).
                waitingSince = waitingSince != 0 ? waitingSince : ms;
                return;
            }
            rebindWanted = true;
        }
        waitingSince = 0;
        showLostSettings();
        if (recording.empty())
            routeMidi(); // the track it plays may be new
    }

    /** Which installed plugins' settings didn't load, for their slots. */
    void showLostSettings()
    {
        if (binder == nullptr || canvasWindow == nullptr)
            return;
        std::vector<rust::String> ids;
        std::vector<int32_t> slots;
        for (const auto& p : binder->unloadedStates())
        {
            ids.emplace_back (p.nodeId.toStdString());
            slots.push_back (p.slot);
        }
        if (ids.empty() && ! lostShown)
            return;
        lostShown = ! ids.empty();
        canvasWindow->view->gui().set_lost_settings (rust::Slice<const rust::String> (ids.data(), ids.size()),
                                                     rust::Slice<const int32_t> (slots.data(), slots.size()));
        canvasWindow->view->requestFrame();
    }

    /** "Try again" and "Start from defaults" on such a slot. */
    void followLostSettings (const rust::Vec<BridgeLostSettings>& asked)
    {
        if (asked.empty() || binder == nullptr)
            return;
        for (const auto& a : asked)
        {
            const auto node = toJuce (a.node_id);
            if (a.keep ? binder->keepAsItIs (node, a.slot) : binder->loadAgain (node, a.slot))
                continue;
            say ("Those settings still aren't in the song's folder (Plugin States)", true);
        }
        keepPluginStates(); // what was chosen is what the song has now
        showLostSettings();
    }
    bool lostShown = false;

    void showSong()
    {
        if (canvasWindow != nullptr)
            canvasWindow->view->setProject (*project);
    }

    /** File > Export as WAV, or `song.export`: where to, first. */
    void exportSong (const juce::String& path, bool replace)
    {
        if (exporter != nullptr)
            return say ("The song is being exported now", true);
        if (recorder != nullptr && recorder->isRecording())
            return say ("Stop recording first, then export the song", true);
        if (path.isNotEmpty())
            return exportTo (path, replace);
        auto folder = project->is_on_disk() ? juce::File (toJuce (project->root_path())).getParentDirectory() : juce::File::getSpecialLocation (juce::File::userMusicDirectory);
        chooser = std::make_unique<juce::FileChooser> ("Export the song as a WAV", folder.getChildFile (toJuce (project->export_name())), "*.wav");
        chooser->launchAsync (juce::FileBrowserComponent::saveMode | juce::FileBrowserComponent::canSelectFiles
                                  | juce::FileBrowserComponent::warnAboutOverwriting,
                              [this] (const juce::FileChooser& fc)
                              {
                                  if (const auto f = fc.getResult(); f != juce::File())
                                      exportTo (f.getFullPathName(), true);
                              });
    }

    void exportTo (const juce::String& path, bool replace)
    {
        if (binder == nullptr || exporter != nullptr)
            return;
        finishWriting();
        try
        {
            // Never from quick copies: it waits for the good ones.
            uint32_t missing = 0;
            const auto& song = binder->getSong();
            for (size_t i = 0; i < song.nodes().size(); ++i)
                missing += song.hurry (i) + (song.rough (i) ? 1 : 0);
            if (missing > 0)
            {
                exportWaiting.emplace (path, replace);
                showExport (0);
                return say ("It's exported once its clips are stretched");
            }
            keepPluginStates();
            const auto now = juce::Time::getCurrentTime();
            auto out = project->start_export (toRust (path), replace, toRust (now.formatted ("%Y-%m-%d")), toRust (now.formatted ("%H:%M:%S")));
            exporter = std::make_unique<SongExport> (*engine, *project, soundFiles(), std::move (out));
            showExport (0);
        }
        catch (const std::exception& e)
        {
            showExport (-1);
            say (juce::String::fromUTF8 (e.what()), true);
        }
    }

    void showExport (int percent)
    {
        if (std::exchange (exportShown, percent) == percent || canvasWindow == nullptr)
            return;
        canvasWindow->view->gui().set_exporting (percent);
        canvasWindow->view->requestFrame();
    }

    void stopExport()
    {
        exportWaiting.reset();
        exporter = nullptr;
        showExport (-1);
    }

    /** While it's made: how far it is, and what came of it. */
    void followExport()
    {
        if (exporter == nullptr)
            return;
        // A take is worth more than an export that's done sooner.
        exporter->setPaused (recorder != nullptr && recorder->isRecording());
        if (! exporter->isDone())
            return showExport ((int) (100.0f * exporter->getProgress()));
        const auto [said, failed] = exporter->finish();
        stopExport();
        if (! failed)
        {
            // The file is there whatever becomes of its mark.
            try { project->exported (nowMs()); rebind(); }
            catch (const std::exception& e) { log_warn (e.what()); }
        }
        failed ? log_warn (toRust (said)) : log_info (toRust (said));
        say (said, failed);
    }

    /** What Compare by ear plays, rendered while you go on working; nothing
        while nothing is compared. */
    void followHearing (const Transport::State& now)
    {
        if (binder == nullptr)
            return;
        if (hearing == nullptr)
            hearing = std::make_unique<SongHearing> (*engine, binder->getHearing());
        const auto& cycle = binder->getSong().settings();
        BridgeHearAt at;
        at.position = now.position;
        at.song_rate = (uint32_t) songRate;
        at.cycle = cycle.cycle_to > cycle.cycle_from ? cycle.cycle_from : -1;
        at.playing = now.playing;
        at.recording = now.recording;
        if (hearing->follow (*project, [this] { return SongRender::From { soundFiles(), stateLoaderFor (*project) }; }, at) && canvasWindow != nullptr)
            canvasWindow->view->requestFrame();
    }

    /** Give up the bounce or freeze being made, and those waiting: the
        song is as it was. */
    void stopPrints()
    {
        printsWaiting.clear();
        printer = nullptr;
        showPrint();
    }

    void showPrint()
    {
        const auto left = (uint32_t) printsWaiting.size();
        const bool any = printer != nullptr || left > 0;
        const bool waits = printer == nullptr || recording();
        const bool freeze = printer != nullptr ? printer->isFreeze() : left > 0 && printsWaiting.front().freeze;
        const auto percent = ! any ? -2 : waits ? -1 : (int) (100.0f * printer->getProgress());
        // One that hasn't begun is the one that's shown.
        const auto now = std::make_tuple (freeze, percent, printer == nullptr && left > 0 ? left - 1 : left);
        if (std::exchange (printShown, now) == now || canvasWindow == nullptr)
            return;
        auto& gui = canvasWindow->view->gui();
        any ? gui.set_printing (freeze, percent, std::get<2> (now)) : gui.clear_printing();
        canvasWindow->view->requestFrame();
    }

    bool recording() const  { return recorder != nullptr && recorder->isRecording(); }

    /** Bounces and freezes, one after the other, while you go on working.
        A take comes first: nothing begins, goes on or goes into the song
        while one is recorded. */
    void followPrints()
    {
        if (printer == nullptr && printsWaiting.empty())
            return;
        if (printer != nullptr)
            printer->setPaused (recording());
        if (binder == nullptr || recording())
            return showPrint();
        if (printer == nullptr)
        {
            const auto job = std::move (printsWaiting.front());
            printsWaiting.pop_front();
            finishWriting();
            keepPluginStates(); // it plays them as they are now
            try
            {
                printer = std::make_unique<SongPrint> (*engine, project->start_printing (job), SongRender::From { soundFiles(), stateLoaderFor (*project) });
            }
            catch (const std::exception& e) { say (juce::String::fromUTF8 (e.what()), true); }
        }
        else if (printer->follow (*project))
        {
            const auto [said, failed] = printer->finish (*project, nowMs());
            printer = nullptr;
            failed ? log_warn (toRust (said)) : log_info (toRust (said));
            if (! failed)
                rebind();
            say (said, failed);
        }
        showPrint();
    }

    /** The audio device as the Settings window shows it: sent when it
        changes (checked every half second or so, and after a change). */
    void feedAudioSetup (Canvas& c)
    {
        if (++audioCheck < 30 && ! audioDirty)
            return;
        audioCheck = 0;
        audioDirty = false;
        auto& dm = engine->getDeviceManager().deviceManager;
        BridgeAudioSetup s;
        auto names = [] (const juce::StringArray& a, rust::Vec<rust::String>& out)
        {
            for (const auto& n : a)
                out.push_back (rust::String (n.toStdString()));
        };
        for (auto* t : dm.getAvailableDeviceTypes())
            s.drivers.push_back (rust::String (t->getTypeName().toStdString()));
        s.driver = rust::String (dm.getCurrentAudioDeviceType().toStdString());
        if (auto* type = dm.getCurrentDeviceTypeObject())
        {
            names (type->getDeviceNames (true), s.inputs);
            names (type->getDeviceNames (false), s.outputs);
        }
        const auto setup = dm.getAudioDeviceSetup();
        s.input = rust::String (setup.inputDeviceName.toStdString());
        s.output = rust::String (setup.outputDeviceName.toStdString());
        if (! smokeTest)
            soundDelay.follow (dm.getCurrentAudioDevice());
        if (auto* dev = dm.getCurrentAudioDevice())
        {
            for (auto r : dev->getAvailableSampleRates())
                s.rates.push_back ((uint32_t) juce::jlimit (0.0, 1.0e6, r));
            for (auto b : dev->getAvailableBufferSizes())
                s.buffers.push_back ((uint32_t) juce::jmax (0, b));
            s.rate = (uint32_t) juce::jlimit (0.0, 1.0e6, dev->getCurrentSampleRate());
            s.buffer = (uint32_t) juce::jmax (0, dev->getCurrentBufferSizeSamples());
            names (dev->getInputChannelNames(), s.input_channels);
            names (dev->getOutputChannelNames(), s.output_channels);
            const auto rate = juce::jmax (1.0, dev->getCurrentSampleRate());
            const auto delay = soundDelay.get (*dev);
            s.output_ms = (float) delay.outputMs;
            s.held_ms = (float) delay.heldMs;
            s.held_by = rust::String (delay.by.toStdString());
            s.latency_ms = (float) (1000.0 * dev->getInputLatencyInSamples() / rate + delay.outputMs);
        }
        s.error = rust::String (audioError.toStdString());
        // Only when something changed: the window keeps what it has.
        juce::String sig;
        sig << toJuce (s.driver) << "|" << toJuce (s.input) << "|" << toJuce (s.output) << "|" << (int) s.rate << "|"
            << (int) s.buffer << "|" << (int) s.inputs.size() << "|" << (int) s.outputs.size() << "|"
            << (int) s.input_channels.size() << "|" << (int) s.output_channels.size() << "|" << audioError << "|"
            << juce::roundToInt (s.output_ms);
        if (sig == audioSig)
            return;
        audioSig = sig;
        c.set_audio_setup (s);
        howls = wouldHowl (*engine);
        followHush();
    }

    /** Apply the Settings window's audio changes, in order. */
    void applyAudio (const rust::Vec<BridgeAudioRequest>& asks)
    {
        if (asks.empty())
            return;
        auto& dm = engine->getDeviceManager().deviceManager;
        bool chose = false;
        audioError.clear();
        for (const auto& a : asks)
        {
            const auto what = toJuce (a.what);
            const auto value = toJuce (a.value);
            juce::String err;
            if (what == "tone")
            {
                binder->getEars().play_tone(); // the listening level is for it too
                continue;
            }
            if (what == "allow")
            {
                if (! askForMicrophone() && ! openMicrophoneSettings())
                    say ("This system has no such setting: Backline may hear every input.");
                continue;
            }
            chose = true;
            if (what == "driver")
            {
                dm.setCurrentAudioDeviceType (value, true);
                if (dm.getCurrentAudioDeviceType() != value)
                    err = "couldn't switch to " + value;
            }
            else
            {
                auto setup = dm.getAudioDeviceSetup();
                if (what == "output")
                    setup.outputDeviceName = value;
                else if (what == "input")
                    setup.inputDeviceName = value;
                else if (what == "rate")
                    setup.sampleRate = juce::jlimit (8000.0, 768000.0, value.getDoubleValue());
                else if (what == "buffer")
                    setup.bufferSize = juce::jlimit (16, 8192, value.getIntValue());
                else
                    continue;
                err = dm.setAudioDeviceSetup (setup, true);
            }
            if (err.isNotEmpty())
            {
                audioError = err;
                log_warn (toRust ("audio settings: " + err));
            }
        }
        if (chose && deviceKeeper != nullptr)
            deviceKeeper->chosen();
        audioDirty = true;
    }

    /** The start page's requests: begin or open a song, or read installed
        plugins' settings before something is saved. Opening waits for this
        frame to end: it replaces the project the canvas is drawing. */
    void followStartPage (const rust::Vec<BridgeSongRequest>& asked)
    {
        for (const auto& r : asked)
        {
            const auto what = toJuce (r.what), value = toJuce (r.value), version = toJuce (r.version);
            if (what == "stop_export")
            {
                stopExport();
                continue;
            }
            if (what == "keep_plugins")
            {
                keepPluginStates();
                canvasWindow->view->requestFrame();
                continue;
            }
            juce::MessageManager::callAsync ([alive = juce::WeakReference<BacklineApplication> (this), what, value, version]
            {
                if (alive == nullptr)
                    return;
                if (what == "new")
                    alive->newProject (value);
                else if (what == "look_in")
                    alive->chooseWhereToLook();
                else if (what == "export")
                    alive->exportSong (value, version == "replace");
                else if (what == "look_open")
                    alive->chooseLook();
                else if (what == "look_save")
                    alive->saveLook (value, version);
                else if (value.isEmpty())
                    alive->openProject();
                else
                    alive->leaveSong ([alive, value, version] { if (alive != nullptr) alive->openProjectAt (juce::File (value), version); });
            });
        }
    }

    /** Everything a frame of the canvas asked of the shell. */
    void followCanvas (const CanvasFrame& f)
    {
        followTransport (f);
        followStartPage (f.song_requests);
        applyAudio (f.audio_requests);
        followHush();
        if (f.choose_folder)
            chooseLibraryFolder();
        if (f.stop_printing)
            stopPrints();
        if (f.hear_begins)
            keepPluginStates(); // they're rendered as they are now
        for (const auto& job : f.prints)
            printsWaiting.push_back (job);
        // Low latency mode switched (or a track armed with auto on).
        if (binder != nullptr && f.low_latency != binder->isLowLatency())
        {
            binder->setLowLatency (f.low_latency);
            rebind();
        }
        for (const auto& w : f.plugin_settings)
        {
            std::vector<rust::String> ids, names;
            if (binder != nullptr)
                for (const auto& s : binder->pluginSettings (toJuce (w.node_id), w.slot))
                {
                    ids.push_back (rust::String::lossy (s.id.toStdString()));
                    names.push_back (rust::String::lossy (s.name.toStdString()));
                }
            canvasWindow->view->gui().set_plugin_settings (w.node_id, w.slot, rust::Slice<const rust::String> (ids.data(), ids.size()),
                                                           rust::Slice<const rust::String> (names.data(), names.size()));
            canvasWindow->view->requestFrame();
        }
        followLostSettings (f.lost_settings);
        turnPlugins (f.plugin_turns);
        if (! f.plugin_windows.empty())
            autosaveSong(); // some plugins fall over as their window opens
        for (const auto& w : f.plugin_windows)
            if (binder != nullptr && ! binder->openPluginWindow (toJuce (w.node_id), w.slot))
                log_info ("that plugin isn't installed on this computer, so it has no window here");
        if (midiInputs == nullptr)
            return;
        // Changing inputs makes the engine drop the take being recorded.
        const bool recording = recorder != nullptr && recorder->isRecording();
        if (recording && ! f.midi_requests.empty())
            say ("Stop recording first, then change the MIDI inputs", true);
        else
            for (const auto& r : f.midi_requests)
                midiInputs->apply ((int) r.device, r.on);
        const auto listen = toJuce (f.listen_node);
        if (listen != listeningNode || ! f.midi_requests.empty())
        {
            listeningNode = listen;
            routeMidi();
        }
    }

    void routeMidi()
    {
        if (midiInputs != nullptr && binder != nullptr && edit != nullptr)
            midiInputs->route (*edit, listeningNode.isEmpty() ? nullptr : binder->trackForNodeId (listeningNode));
    }

    /** The canvas's copy of the plugins the scan found, when it changed. */
    void feedInstalledPlugins (Canvas& c)
    {
        auto& known = engine->getPluginManager().knownPluginList;
        const auto types = known.getTypes();
        if (types.size() == installedPluginsSent)
            return;
        installedPluginsSent = types.size();
        std::vector<rust::String> names, formats;
        std::unique_ptr<bool[]> instrument (new bool[(size_t) juce::jmax (1, types.size())]);
        size_t n = 0;
        for (const auto& d : types)
        {
            names.emplace_back (d.name.toStdString());
            formats.emplace_back (d.pluginFormatName.toStdString());
            instrument[n++] = d.isInstrument;
        }
        c.set_installed_plugins (rust::Slice<const rust::String> (names.data(), n),
                                 rust::Slice<const rust::String> (formats.data(), n),
                                 rust::Slice<const bool> (instrument.get(), n));
    }

    /** The canvas's copy of this computer's MIDI inputs, when they changed. */
    void feedMidiInputs (Canvas& c)
    {
        if (midiInputs == nullptr || ! midiInputs->takeChanged())
            return;
        std::vector<rust::String> names;
        std::unique_ptr<bool[]> on (new bool[std::max<size_t> (1, midiInputs->list().size())]);
        size_t n = 0;
        for (auto& [name, enabled] : midiInputs->list())
        {
            names.emplace_back (name.toStdString());
            on[n++] = enabled;
        }
        c.set_midi_inputs (rust::Slice<const rust::String> (names.data(), names.size()),
                           rust::Slice<const bool> (on.get(), n));
    }

    /** A button's command: an error is shown as one. */
    bool buttonCommand (const juce::String& line, const juce::String& failTitle)
    {
        const auto r = runCommand (line);
        if (! r.ok)
            tell (failTitle, r.message);
        return r.ok;
    }

    /** A name as one command word. */
    static juce::String quoted (const juce::String& s)
    {
        return "\"" + s.replace ("\\", "\\\\").replace ("\"", "\\\"") + "\"";
    }

    void tell (const juce::String& title, const juce::String& message)
    {
        log_info (toRust (title + ": " + message));
        if (canvasWindow != nullptr)
            return say (title + ": " + message, true);
        if (! smokeTest)
            juce::AlertWindow::showAsync (juce::MessageBoxOptions().withIconType (juce::MessageBoxIconType::InfoIcon)
                                              .withTitle (title).withMessage (toJuce (redact_text (toRust (message)))).withButton ("OK"), nullptr);
    }

    /** The sound library (bl-library): one for the app, whatever song is
        open. Without it (a full disk, say) everything else still works. */
    void openLibrary()
    {
        // The smoke test keeps its own, so it never touches yours.
        const auto dir = (smokeTest ? smokeHome : getAppDataDirectory()).getChildFile ("Library");
        const auto home = smokeTest ? juce::String() : juce::File::getSpecialLocation (juce::File::userHomeDirectory).getFullPathName();
        try { sounds.emplace (library_open (toRust (dir.getFullPathName()), toRust (home))); }
        catch (const std::exception& e) { log_warn (toRust ("no sound library: " + juce::String (e.what()))); }
    }

    void useLibrary()
    {
        if (sounds.has_value())
            project->use_library (**sounds);
    }

    /** The canvas's browser plays its previews on the binder's deck. */
    void previewOnCanvas()
    {
        if (canvasWindow != nullptr && binder != nullptr)
        {
            canvasWindow->view->usePreview (binder->getPreview());
            canvasWindow->view->useHearing (binder->getHearing());
        }
    }

    /** The browser's "+ Folder": the system's own folder window. */
    /** `look.open`: which file. Rust reads it, and doubts all of it. */
    void chooseLook()
    {
        chooser = std::make_unique<juce::FileChooser> ("Open a look", juce::File::getSpecialLocation (juce::File::userDocumentsDirectory), "*.backline-look");
        chooser->launchAsync (juce::FileBrowserComponent::openMode | juce::FileBrowserComponent::canSelectFiles, [this] (const juce::FileChooser& fc)
        {
            const auto f = fc.getResult();
            if (f == juce::File() || canvasWindow == nullptr)
                return;
            canvasWindow->view->gui().open_look_file (toRust (f.getFullPathName()));
            canvasWindow->view->requestFrame();
        });
    }

    /** `look.share`: where to. */
    void saveLook (const juce::String& name, const juce::String& text)
    {
        chooser = std::make_unique<juce::FileChooser> ("Share this look", juce::File::getSpecialLocation (juce::File::userDocumentsDirectory).getChildFile (name), "*.backline-look");
        chooser->launchAsync (juce::FileBrowserComponent::saveMode | juce::FileBrowserComponent::canSelectFiles
                                  | juce::FileBrowserComponent::warnAboutOverwriting,
                              [this, text] (const juce::FileChooser& fc)
        {
            const auto f = fc.getResult();
            if (f == juce::File() || canvasWindow == nullptr)
                return;
            canvasWindow->view->gui().save_look_file (toRust (f.getFullPathName()), toRust (text));
            canvasWindow->view->requestFrame();
        });
    }

    void chooseLibraryFolder()
    {
        chooser = std::make_unique<juce::FileChooser> ("Add a folder of loops and samples", juce::File::getSpecialLocation (juce::File::userMusicDirectory));
        chooser->launchAsync (juce::FileBrowserComponent::openMode | juce::FileBrowserComponent::canSelectDirectories,
                              [this] (const juce::FileChooser& fc)
        {
            const auto dir = fc.getResult();
            if (dir == juce::File())
                return;
            try { project->run_command (toRust ("library.add " + toJuce (quoted_word (toRust (dir.getFullPathName())))), nowMs()); }
            catch (const std::exception& e) { showError ("Couldn't add " + dir.getFileName(), e); }
            if (canvasWindow != nullptr)
                canvasWindow->view->requestFrame();
        });
    }

    /** The folder in which the song's missing sounds are looked for. */
    void chooseWhereToLook()
    {
        chooser = std::make_unique<juce::FileChooser> ("Look for the song's missing sounds in", juce::File::getSpecialLocation (juce::File::userMusicDirectory));
        chooser->launchAsync (juce::FileBrowserComponent::openMode | juce::FileBrowserComponent::canSelectDirectories,
                              [this] (const juce::FileChooser& fc)
        {
            const auto dir = fc.getResult();
            if (dir == juce::File() || canvasWindow == nullptr)
                return;
            canvasWindow->view->gui().look_in (toRust (dir.getFullPathName()));
            canvasWindow->view->requestFrame();
        });
    }

    /** Make `next` the current project: bind it into the engine and show it. */
    void adopt (rust::Box<Project> next)
    {
        closeCurrentSession();
        project = std::move (next);
        useLibrary();
        rebind (true);
        updateWindowTitle();
        menuItemsChanged();
        project->note_recent (nowMs());
        if (canvasWindow != nullptr)
            {
            canvasWindow->view->showStart (false);
            canvasWindow->view->gui().look_over (*project, nowMs());
        }
        if (const auto trouble = toJuce (project->open_trouble()); trouble.isNotEmpty())
            tell ("Alternates", trouble);
        log_info (toRust ("now showing \"" + toJuce (project->title()) + "\" ("
                          + juce::String ((int) binder->getNumBoundTracks()) + " tracks)"));
    }

    static juce::File withProjectExtension (juce::File f)
    {
        return f.hasFileExtension ("backline") ? f : f.withFileExtension ("backline");
    }

    void chooseProjectLocation (const juce::String& title, std::function<void (juce::File)> then)
    {
        defaultProjectsFolder().createDirectory();
        chooser = std::make_unique<juce::FileChooser> (title, defaultProjectsFolder().getChildFile ("My Song.backline"), "*.backline");
        chooser->launchAsync (juce::FileBrowserComponent::saveMode | juce::FileBrowserComponent::canSelectFiles
                                  | juce::FileBrowserComponent::warnAboutOverwriting,
                              [then = std::move (then)] (const juce::FileChooser& fc)
                              {
                                  auto f = fc.getResult();
                                  if (f != juce::File())
                                      then (withProjectExtension (f));
                              });
    }

    /** Before another song replaces this one: a song that's in no folder yet
        would be lost, so ask first. Songs in a folder save as they close. */
    void leaveSong (std::function<void()> then)
    {
        // The log's first line is its heading.
        const bool changed = juce::StringArray::fromLines (toJuce (project->command_log()).trim()).size() > 1;
        if (project->is_on_disk() || ! changed)
            return then();
        juce::AlertWindow::showAsync (juce::MessageBoxOptions()
                                          .withIconType (juce::MessageBoxIconType::QuestionIcon)
                                          .withTitle ("Save this song first?")
                                          .withMessage ("\"" + toJuce (project->title()) + "\" isn't in a folder yet, so opening another song would lose it.")
                                          .withButton ("Save...")
                                          .withButton ("Don't save")
                                          .withButton ("Cancel"),
                                      [alive = juce::WeakReference<BacklineApplication> (this), then = std::move (then)] (int button)
                                      {
                                          if (alive == nullptr)
                                              return;
                                          if (button == 1)
                                              alive->saveProject (then);
                                          else if (button == 2)
                                              then();
                                      });
    }

    void newProject (const juce::String& fromTemplate = {})
    {
        leaveSong ([this, fromTemplate]
        {
            chooseProjectLocation ("New Backline project", [this, fromTemplate] (juce::File folder)
            {
                const auto path = toRust (folder.getFullPathName()), title = toRust (folder.getFileNameWithoutExtension());
                try
                {
                    adopt (fromTemplate.isEmpty() || ! sounds.has_value()
                               ? project_create_at (path, title)
                               : project_create_from (path, title, toRust (fromTemplate), **sounds));
                }
                catch (const std::exception& e) { showError ("Couldn't create the project", e); }
            });
        });
    }

    void openProject()
    {
        defaultProjectsFolder().createDirectory();
        chooser = std::make_unique<juce::FileChooser> ("Open a Backline project folder", defaultProjectsFolder());
        chooser->launchAsync (juce::FileBrowserComponent::openMode | juce::FileBrowserComponent::canSelectDirectories,
                              [this] (const juce::FileChooser& fc)
                              {
                                  auto f = fc.getResult();
                                  if (f != juce::File())
                                      leaveSong ([this, f] { openProjectAt (f); });
                              });
    }

    void openProjectAt (const juce::File& folder, const juce::String& version = {})
    {
        // The song that's open already only goes back to its Version.
        const bool here = project->is_on_disk() && juce::File (toJuce (project->root_path())) == folder;
        try
        {
            if (! here)
                adopt (project_open_at (toRust (folder.getFullPathName())));
            else if (canvasWindow != nullptr)
                canvasWindow->view->showStart (false);
            if (version.isNotEmpty())
                restoreVersion (version, versionName (version));
            if (! here)
                offerRecovery(); // then offerRecordings
        }
        catch (const std::exception& e)
        {
            if (canvasWindow == nullptr)
                return showError ("Couldn't open " + folder.getFileName(), e);
            // Said in a window of its own, with what mends it.
            log_warn (toRust ("couldn't open " + folder.getFileName() + ": " + e.what()));
            canvasWindow->view->gui().cant_open (toRust (folder.getFullPathName()), rust::String::lossy (e.what()));
            canvasWindow->view->requestFrame();
        }
    }

    juce::String versionName (const juce::String& id) const
    {
        for (const auto& v : project->versions())
            if (toJuce (v.id) == id)
                return toJuce (v.name);
        return id;
    }

    /** `then` runs once the song is safely in its folder. */
    void saveProject (std::function<void()> then = {})
    {
        showAction ("save", shortcut ("S"));
        if (project->is_on_disk())
        {
            try { keepPluginStates(); project->save_to_disk(); project->note_recent (nowMs()); log_info ("saved"); }
            catch (const std::exception& e) { showError ("Couldn't save", e); return; }
            if (then)
                then();
            return;
        }

        // An untitled project: choose a folder and keep everything in it.
        chooseProjectLocation ("Save Backline project", [this, then = std::move (then)] (juce::File folder)
        {
            try
            {
                project->save_as (toRust (folder.getFullPathName()));
                // Now there's a folder for installed plugins' states.
                if (keepPluginStates())
                    project->save_to_disk();
                project->note_recent (nowMs());
                updateWindowTitle();
                menuItemsChanged();
            }
            catch (const std::exception& e) { showError ("Couldn't save the project", e); return; }
            if (then)
                then();
        });
    }

    /** Keep every installed plugin's state in the song (ADR-0006), when
        the project has a folder. True if any changed. */
    bool keepPluginStates()
    {
        return binder != nullptr && bl::keepPluginStates (*project, *binder);
    }

    void autosaveNow()
    {
        if (! project->is_on_disk())
            return;
        try { keepPluginStates(); project->autosave (nowMs()); }
        catch (const std::exception& e) { log_warn (toRust (juce::String ("autosave failed: ") + e.what())); }
    }

    /** After opening: a recording Backline was closed in the middle of. */
    void offerRecordings()
    {
        const auto left = toJuce (project->unfinished_recordings());
        if (left.isEmpty())
            return;
        juce::AlertWindow::showAsync (juce::MessageBoxOptions()
                                          .withIconType (juce::MessageBoxIconType::QuestionIcon)
                                          .withTitle ("Keep the unfinished recording?")
                                          .withMessage ("Backline closed in the middle of recording " + left
                                                        + ". What was recorded up to then is still there. "
                                                          "Keeping it puts it on its track, as if you had pressed Stop.")
                                          .withButton ("Keep it")
                                          .withButton ("Delete it...")
                                          .withButton ("Ask me next time"), // The last is 0, as Escape is.
                                      [this, left, song = project->root_path()] (int result)
                                      {
                                          // Another song may be open by now.
                                          if (result == 0 || ! project->is_on_disk() || project->root_path() != song)
                                              return;
                                          if (result == 2)
                                              return discardRecordings (left);
                                          try { recovering.emplace (project->recover_recordings()); }
                                          catch (const std::exception& e) { showError ("Couldn't recover the recording", e); }
                                      });
    }

    /** Nobody wants what was recorded: sure? It can't be brought back. */
    void discardRecordings (const juce::String& left)
    {
        juce::AlertWindow::showAsync (juce::MessageBoxOptions()
                                          .withIconType (juce::MessageBoxIconType::WarningIcon)
                                          .withTitle ("Delete the unfinished recording?")
                                          .withMessage ("What was recorded of " + left + " is deleted for good. This can't be undone.")
                                          .withButton ("Delete it")
                                          .withButton ("Don't delete it"),
                                      [this, song = project->root_path()] (int result)
                                      {
                                          if (result != 1 || ! project->is_on_disk() || project->root_path() != song)
                                              return;
                                          try { project->discard_recordings(); }
                                          catch (const std::exception& e) { showError ("Couldn't delete the recording", e); }
                                      });
    }

    /** After opening: if the last session crashed and left newer work in an
        autosave, offer to bring it back. Recovery merges, so nothing is lost
        either way. An unfinished recording comes after it: its tracks may be
        in what's recovered. Each Alternate has its own autosave, offered when
        that one is opened (`opening` is false when the song was open). */
    void offerRecovery (bool opening = true)
    {
        auto autosave = toJuce (project->newer_autosave());
        if (autosave.isEmpty())
        {
            if (opening)
                offerRecordings();
            return;
        }

        auto message = juce::String (project->previous_session_unclean()
                                         ? "Backline didn't close properly last time. "
                                         : "")
                     + "There's an autosave with work newer than the last save. "
                       "Recovering merges it into the project, so nothing already saved is lost.";

        juce::AlertWindow::showAsync (juce::MessageBoxOptions()
                                          .withIconType (juce::MessageBoxIconType::QuestionIcon)
                                          .withTitle ("Recover unsaved work?")
                                          .withMessage (message)
                                          .withButton ("Recover")
                                          .withButton ("Not now"),
                                      [this, autosave, opening, song = project->root_path(), alternate = toJuce (project->alternate())] (int result)
                                      {
                                          // Another song may be open by now.
                                          if (! project->is_on_disk() || project->root_path() != song)
                                              return;
                                          // Or another Alternate: this one asks again when it's opened.
                                          if (result == 1 && alternate == toJuce (project->alternate()))
                                          {
                                              try
                                              {
                                                  project->recover_autosave (toRust (autosave));
                                                  rebind();
                                              }
                                              catch (const std::exception& e) { showError ("Couldn't recover the autosave", e); }
                                          }
                                          if (opening)
                                              offerRecordings();
                                      });
    }

    void offerPendingCrashReports()
    {
        auto reports = CrashReporter::pendingReports();
        // A plugin did it: that's said in the window, with what to do.
        if (PluginWatch::run() != nullptr && PluginWatch::run()->blamed() > 0)
            for (auto& r : std::exchange (reports, {}))
                CrashReporter::markSeen (r);
        if (reports.isEmpty())
            return;

        auto options = juce::MessageBoxOptions()
                           .withIconType (juce::MessageBoxIconType::WarningIcon)
                           .withTitle ("Backline closed unexpectedly")
                           .withMessage ("A crash report was saved on this computer. Nothing has been sent anywhere. "
                                         "You can open it to attach to a bug report.")
                           .withButton ("Show report")
                           .withButton ("Dismiss");

        juce::AlertWindow::showAsync (options, [reports] (int result)
        {
            if (result == 1)
                reports.getFirst().revealToUser();
            for (auto& r : reports)
                CrashReporter::markSeen (r);
        });
    }

    JUCE_DECLARE_WEAK_REFERENCEABLE (BacklineApplication)
};

} // namespace bl
