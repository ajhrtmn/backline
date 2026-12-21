// Backline — application entry point.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Usage:
//   Backline [path/to/Song.backline]   open a project folder at launch
//   Backline --fresh                   start without reopening the last session
//   Backline --smoke-test              open the demo, check every main view,
//                                      round-trip a project through disk, check
//                                      the diagnostics, then quit (0 = pass). CI.

#include "BacklineLookAndFeel.h"
#include "BuiltInPlugins.h"
#include "CanvasComponent.h"
#include "CrashReporter.h"
#include "EditBinder.h"
#include "MidiInputs.h"
#include "MainComponent.h"
#include "Recorder.h"
#include "RealtimeGuard.h"
#include "SessionState.h"
#include "DevNotes.h"
#include "VersionsPanel.h"

namespace te = tracktion;

namespace bl
{

juce::File getAppDataDirectory()
{
    return juce::File::getSpecialLocation (juce::File::userApplicationDataDirectory).getChildFile ("Backline");
}

juce::File getLogDirectory()  { return getAppDataDirectory().getChildFile ("Logs"); }

static juce::File defaultProjectsFolder()
{
    return juce::File::getSpecialLocation (juce::File::userDocumentsDirectory).getChildFile ("Backline");
}

static constexpr int autosaveIntervalMs = 2 * 60 * 1000;

/** Plugins are scanned in a child copy of the app, so one that crashes
    while being scanned can't take Backline down (it's skipped instead). */
struct BacklineBehaviour : EngineBehaviour
{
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
};

class MainWindow : public juce::DocumentWindow
{
public:
    MainWindow (MainComponent* content, juce::MenuBarModel* menu)
        : DocumentWindow ("Backline", Theme::colour (tokens::color::bg), DocumentWindow::allButtons)
    {
        setUsingNativeTitleBar (true);
       #if JUCE_MAC
        juce::MenuBarModel::setMacMainMenu (menu);
       #else
        setMenuBar (menu);
       #endif
        setContentOwned (content, false);
        setResizable (true, true);
        centreWithSize (1280, 800);
        setVisible (true);
        content->grabKeyboardFocus();
    }

    ~MainWindow() override
    {
       #if JUCE_MAC
        juce::MenuBarModel::setMacMainMenu (nullptr);
       #else
        setMenuBar (nullptr);
       #endif
    }

    void closeButtonPressed() override { juce::JUCEApplication::getInstance()->systemRequestedQuit(); }
};

class BacklineApplication : public juce::JUCEApplication,
                            public juce::MenuBarModel,
                            private juce::Timer
{
public:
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

        smokeTest = commandLine.contains ("--smoke-test");

        try { init_logging (toRust (getLogDirectory().getFullPathName())); }
        catch (const std::exception& e) { DBG ("logging failed: " << e.what()); }

        CrashReporter::install (getAppDataDirectory().getChildFile ("Crashes"));
        metrics_warm_up();
        log_info (toRust ("Backline " + getApplicationVersion() + " starting (" + toJuce (core_version()) + ")"));

        juce::LookAndFeel::setDefaultLookAndFeel (&lookAndFeel);

        engine = smokeTest ? std::make_unique<te::Engine> ("Backline", std::make_unique<BacklineUI>(), std::make_unique<HeadlessBehaviour>())
                           : std::make_unique<te::Engine> ("Backline", std::make_unique<BacklineUI>(), std::make_unique<BacklineBehaviour>());
        registerBuiltInPlugins (*engine);

        edit = createBindableEdit (*engine);
        binder = std::make_unique<EditBinder> (*edit);
        binder->setStateLoader ([this] (const juce::String& hash)
        {
            juce::MemoryBlock mb;
            try
            {
                const auto bytes = project->plugin_state (toRust (hash));
                mb.append (bytes.data(), bytes.size());
            }
            catch (const std::exception& e) { log_warn (toRust ("a plugin's kept state couldn't be read: " + juce::String (e.what()))); }
            return mb;
        });
        midiInputs = std::make_unique<MidiInputs> (*engine);
        stream_safe_from_env();
        openLibrary();
        project = project_demo();
        useLibrary();
        binder->rebuild (*project);
        recorder = std::make_unique<Recorder> (*edit, *binder);
        recorder->onTakes = [this] (std::vector<Recorder::Take> takes) { bringInTakes (std::move (takes)); };
        log_info (toRust ("demo project bound: " + juce::String ((int) binder->getNumBoundTracks()) + " tracks"));

        mainComponent = new MainComponent (*engine, *project, *binder);
        mainComponent->onNew  = [this] { newProject(); };
        mainComponent->onOpen = [this] { openProject(); };
        mainComponent->onSave = [this] { saveProject(); };
        mainComponent->onUndo = [this] { undo(); };
        mainComponent->onRedo = [this] { redo(); };
        mainComponent->onRestart = [this] { restartKeepingPlace(); };
        mainComponent->onPlayPause = [this] { playPause(); };
        mainComponent->onRecord = [this] { toggleRecord(); };
        mainComponent->getArrangeView().onArm = [this] (int node, bool on) { armTrack (node, on); };
        mainComponent->onVersions = [this] { showVersions(); };
        mainComponent->onDevNote = [this] { noteForDev(); };
        mainComponent->getCommandBar().onRun = [this] (const juce::String& line) { return runCommand (line); };
        mainComponent->onViewChanged = [this] { menuItemsChanged(); };
        mainComponent->onReturnToStart = [this] { edit->getTransport().setPosition (te::TimePosition()); };
        mainComponent->getArrangeView().onSeek = [this] (double s) { edit->getTransport().setPosition (te::TimePosition::fromSeconds (s)); };
        transportTimer.startTimerHz (30);
        mainComponent->onFilesDropped = [this] (const juce::StringArray& files, int node, int64_t start) { importAudio (files, node, start); };
        mainWindow = std::make_unique<MainWindow> (mainComponent, this);
        updateWindowTitle();

        autosaveTimer.startTimer (autosaveIntervalMs);

        if (smokeTest)
        {
            mainComponent->setDiagnosticsVisible (true);
            startTimer (1500);
            return;
        }

        if (commandLine.contains ("--canvas"))
            canvasWindow = std::make_unique<CanvasWindow> (*project, [this] { rebind(); },
            [this] (Canvas& c) { return feedCanvasMeters (c); }, [this] { if (binder) binder->resetMeters(); },
            [this] (const rust::Vec<BridgeLiveNote>& notes) { playLive (notes); });
        if (canvasWindow != nullptr)
            canvasWindow->view->onFrame = [this] (const CanvasFrame& f) { followMidi (f); };
        previewOnCanvas();

        offerPendingCrashReports();

        // Warm restart: put back the last project and view, unless a project
        // folder was passed on the command line (or by the OS) or --fresh.
        auto session = SessionState::load (sessionFile());
        auto arg = commandLine.unquoted().trim();
        if (arg.isNotEmpty() && ! arg.startsWith ("-") && juce::File::isAbsolutePath (arg))
            openProjectAt (juce::File (arg));
        else if (! commandLine.contains ("--fresh"))
            restoreSession (session);
        // With no song to come back to, the start page.
        if (canvasWindow != nullptr && ! project->is_on_disk())
            canvasWindow->view->showStart (true);

        lastSavedSession = captureSession();
        sessionTimer.startTimer (2000);
        startWatchingForNewBuild();
    }

    void shutdown() override
    {
        if (scanChild)
            return;
        log_info ("shutting down");
        canvasPoll.reset();
        canvasWindow.reset(); // its GL context goes before anything else
        autosaveTimer.stopTimer();
        sessionTimer.stopTimer();
        transportTimer.stopTimer();
        buildWatcher.stopTimer();
        if (! smokeTest && ! restarting)
            saveSessionIfChanged();
        versionsPanel = nullptr;
        versionsWindow = nullptr;
        closeCurrentSession();
        mainWindow = nullptr;
        recorder = nullptr; // stops listening to the transport before the edit goes
        midiInputs = nullptr; // stops listening to the engine's devices
        binder = nullptr;
        edit = nullptr;
        engine = nullptr;
        juce::LookAndFeel::setDefaultLookAndFeel (nullptr);
    }

    void systemRequestedQuit() override { quit(); }
    void anotherInstanceStarted (const juce::String&) override {}

    //==============================================================================
    // Menu bar
    juce::StringArray getMenuBarNames() override { return { "File", "Edit", "Transport", "View" }; }

    juce::PopupMenu getMenuForIndex (int index, const juce::String&) override
    {
        juce::PopupMenu m;
       #if JUCE_MAC
        const juce::String mod ("Cmd");
       #else
        const juce::String mod ("Ctrl");
       #endif
        if (index == 0)
        {
            m.addItem (menuStart, "Start Page", canvasWindow != nullptr);
            m.addItem (menuNew,  "New Project..." + juce::String ("\t") + mod + "+N");
            m.addItem (menuOpen, "Open Project..." + juce::String ("\t") + mod + "+O");
            m.addSeparator();
            m.addItem (menuSave, "Save" + juce::String ("\t") + mod + "+S");
            m.addItem (menuReveal, "Reveal Project Folder", project->is_on_disk());
            m.addSeparator();
            m.addItem (menuVersions, "Versions...\t" + mod + "+Shift+V");
            m.addItem (menuAudioSettings, "Audio Settings...");
            m.addItem (menuPlugins, "Plugins...");
           #if ! JUCE_MAC
            m.addSeparator();
            m.addItem (menuQuit, "Quit");
           #endif
        }
        else if (index == 1)
        {
            m.addItem (menuUndo, "Undo\t" + mod + "+Z");
            m.addItem (menuRedo, "Redo\t" + mod + "+Shift+Z");
        }
        else if (index == 2)
        {
            const bool recording = recorder != nullptr && recorder->isRecording();
            m.addItem (menuPlay, juce::String (edit->getTransport().isPlaying() ? "Stop" : "Play") + "\tSpace");
            m.addItem (menuRecord, juce::String (recording ? "Stop Recording" : "Record") + "\tR", true, recording);
        }
        else
        {
            m.addItem (menuCommandBar, "Command Bar...\t" + mod + "+K");
            m.addItem (menuStreamSafe, "Stream-Safe Mode\t" + mod + "+Alt+S", true, mainComponent->isStreamSafe());
            m.addItem (menuActionOverlay, "Show Actions on Screen", true, mainComponent->isActionOverlayVisible());
            m.addSeparator();
            m.addItem (menuDiagnostics, "Diagnostics\t" + mod + "+Alt+D", true, mainComponent->isDiagnosticsVisible());
            m.addItem (menuLogs, "Reveal Logs");
            m.addSeparator();
            m.addItem (menuDevNote, "Note for Dev...\t" + mod + "+Alt+N");
            m.addItem (menuRestart, "Restart Backline (keep my place)\t" + mod + "+Alt+R");
        }
        return m;
    }

    void menuItemSelected (int id, int) override
    {
        switch (id)
        {
            case menuStart:   if (canvasWindow != nullptr) { canvasWindow->setVisible (true); canvasWindow->toFront (true); canvasWindow->view->showStart (true); } break;
            case menuNew:         newProject(); break;
            case menuOpen:        openProject(); break;
            case menuSave:        saveProject(); break;
            case menuReveal:      juce::File (toJuce (project->root_path())).revealToUser(); break;
            case menuQuit:        systemRequestedQuit(); break;
            case menuUndo:        undo(); break;
            case menuRedo:        redo(); break;
            case menuCommandBar:    mainComponent->openCommandBar(); break;
            case menuStreamSafe:    mainComponent->setStreamSafe (! mainComponent->isStreamSafe()); menuItemsChanged(); break;
            case menuActionOverlay: mainComponent->setActionOverlayVisible (! mainComponent->isActionOverlayVisible()); menuItemsChanged(); break;
            case menuDiagnostics: mainComponent->setDiagnosticsVisible (! mainComponent->isDiagnosticsVisible()); break;
            case menuLogs:        getLogDirectory().revealToUser(); break;
            case menuRestart:     restartKeepingPlace(); break;
            case menuVersions:      showVersions(); break;
            case menuDevNote:       noteForDev(); break;
            case menuAudioSettings:
                // The canvas window draws its own Settings (§2s); the
                // classic window keeps the stock dialog until it goes.
                if (canvasWindow != nullptr)
                {
                    wantSettings = true;
                    canvasWindow->view->requestFrame();
                }
                else
                {
                    showAudioSettings();
                }
                break;
            case menuPlugins:       showPlugins(); break;
            case menuPlay:          playPause(); break;
            case menuRecord:        toggleRecord(); break;
            default: break;
        }
    }

private:
    enum MenuIds { menuNew = 1, menuOpen, menuSave, menuReveal, menuQuit, menuUndo, menuRedo, menuDiagnostics, menuLogs, menuRestart, menuVersions, menuAudioSettings, menuDevNote, menuCommandBar, menuStreamSafe, menuActionOverlay, menuPlay, menuRecord, menuPlugins, menuStart };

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
    MainComponent* mainComponent = nullptr; // owned by the window
    std::unique_ptr<MainWindow> mainWindow;
    std::unique_ptr<juce::FileChooser> chooser;
    std::optional<rust::Box<Sounds>> sounds;
    juce::File smokeLibrary;
    juce::TimedCallback autosaveTimer { [this] { autosaveNow(); } };
    juce::TimedCallback sessionTimer { [this] { saveSessionIfChanged(); } };
    juce::TimedCallback buildWatcher { [this] { checkForNewBuild(); } };
    juce::TimedCallback transportTimer { [this] { mainComponent->setTransportInfo (edit->getTransport().getPosition().inSeconds(), edit->getTransport().isPlaying(),
                                                                                         recorder != nullptr && recorder->isRecording()); } };
    std::unique_ptr<juce::DialogWindow> versionsWindow;
    VersionsPanel* versionsPanel = nullptr; // owned by versionsWindow
    SessionState lastSavedSession;
    juce::Time launchedBuildTime;
    bool newBuildOffered = false;
    bool restarting = false; // session already saved; the folder is closed
    bool smokeTest = false;
    bool scanChild = false; // this process only scans plugins for the main one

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
        if (mainWindow == nullptr)
            return;
        auto title = toJuce (project->title());
        if (project->is_on_disk())
            title << "  —  " << juce::File (toJuce (project->root_path())).getFileName();
        else
            title << "  (not saved)";
        mainWindow->setName ("Backline  ·  " + title);
    }

    /** Save and unlock the current project folder, if there is one. */
    void closeCurrentSession()
    {
        if (! project->is_on_disk())
            return;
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
        if (mainComponent != nullptr)
        {
            auto& arrange = mainComponent->getArrangeView();
            s.pixelsPerSecond = arrange.getPixelsPerSecond();
            s.scroll = mainComponent->getScroll();
            s.collapsedNodes = arrange.getCollapsedNodeIds();
            s.diagnosticsVisible = mainComponent->isDiagnosticsVisible();
            s.streamSafe = mainComponent->isStreamSafe();
            s.actionOverlay = mainComponent->isActionOverlayVisible();
        }
        if (mainWindow != nullptr)
            s.windowState = mainWindow->getWindowStateAsString();
        return s;
    }

    /** Apply the view parts of a session to whatever project is open. */
    void applyView (const SessionState& s)
    {
        if (mainWindow != nullptr && s.windowState.isNotEmpty())
            mainWindow->restoreWindowStateFromString (s.windowState);
        auto& arrange = mainComponent->getArrangeView();
        arrange.setPixelsPerSecond (s.pixelsPerSecond);
        arrange.setCollapsedNodeIds (s.collapsedNodes);
        mainComponent->setDiagnosticsVisible (s.diagnosticsVisible);
        // BACKLINE_STREAM_SAFE=1 wins over a session saved with it off.
        mainComponent->setStreamSafe (s.streamSafe || stream_safe());
        mainComponent->setActionOverlayVisible (s.actionOverlay);
        mainComponent->resized();
        mainComponent->setScroll (s.scroll);
        edit->getTransport().setPosition (te::TimePosition::fromSeconds (s.playheadSeconds));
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
        if (smokeTest || mainComponent == nullptr)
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
        mainComponent->showNotice ("  A new build of Backline is ready. Your song is saved; restarting keeps your place.",
                                   "Restart into new build", [this] { restartKeepingPlace(); });
    }

    //==============================================================================
    // Transport, audio settings, Versions

    void playPause()
    {
        auto& t = edit->getTransport();
        mainComponent->showAction (t.isPlaying() ? "stop" : "play", "Space");
        if (t.isPlaying())
            t.stop (false, false);
        else
            t.play (false);
    }

    /** Record into the armed tracks, or stop and keep the takes. */
    void toggleRecord()
    {
        if (recorder->isRecording())
        {
            mainComponent->showAction ("stop recording", "R");
            recorder->stop(); // takes arrive in bringInTakes
            return;
        }
        auto why = recorder->start (*project);
        if (why.isNotEmpty())
            return tell ("Can't record yet", why);
        mainComponent->showAction ("record", "R");
        log_info ("recording");
    }

    /** Each finished take becomes a clip on its track (stamped, moved into
        Audio Files), as one undoable step per take. */
    void bringInTakes (std::vector<Recorder::Take> takes)
    {
        int kept = 0;
        for (auto& t : takes)
        {
            try
            {
                project->add_recorded_take (toRust (t.nodeId), toRust (t.file.getFullPathName()), t.startSample,
                                            toRust (t.date), toRust (t.time));
                ++kept;
            }
            catch (const std::exception& e) { showError ("Couldn't keep a take", e); }
        }
        if (kept > 0)
        {
            rebind();
            log_info (toRust ("kept " + juce::String (kept) + " take(s)"));
        }
    }

    /** The arm button on a track header: the same as the `arm` command. */
    void armTrack (int node, bool on)
    {
        auto id = mainComponent->getArrangeView().nodeId (node);
        auto r = runCommand ("arm " + id + (on ? " on" : " off"));
        if (! r.ok)
            tell ("Can't arm that", r.message);
    }

    /** The plugin list: scan for VST3 (and AU on macOS) plugins, out of
        process; the list is kept between runs. */
    void showPlugins()
    {
        auto& pm = engine->getPluginManager();
        auto* list = new juce::PluginListComponent (pm.pluginFormatManager, pm.knownPluginList,
                                                    getAppDataDirectory().getChildFile ("PluginScan.crashed"), nullptr);
        list->setSize (720, 520);
        juce::DialogWindow::LaunchOptions o;
        o.content.setOwned (list);
        o.dialogTitle = "Plugins";
        o.dialogBackgroundColour = Theme::colour (tokens::color::panel);
        o.resizable = true;
        o.launchAsync();
    }

    void showAudioSettings()
    {
        auto* selector = new juce::AudioDeviceSelectorComponent (engine->getDeviceManager().deviceManager,
                                                                 0, 256, 0, 256, true, true, true, false);
        selector->setSize (560, 520);
        juce::DialogWindow::LaunchOptions o;
        o.content.setOwned (selector);
        o.dialogTitle = "Audio Settings";
        o.dialogBackgroundColour = Theme::colour (tokens::color::panel);
        o.resizable = true;
        o.useNativeTitleBar = true;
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
            if (! buttonCommand ("version.save " + quoted (name), {}, "Couldn't save the Version"))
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
            if (! buttonCommand ("version.restore " + quoted (id), {}, "Couldn't restore the Version"))
                return refreshVersions();
            mainComponent->showNotice ("  Restored \"" + name + "\". Your previous state was saved as a Version; Undo also takes it back.",
                                       "OK", [this] { mainComponent->hideNotice(); });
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
        if (mainWindow != nullptr && ! smokeTest)
            shot = mainWindow->createComponentSnapshot (mainWindow->getLocalBounds());

        auto folder = writeDevNote (devNotesFolder(), n, shot);
        log_info (toRust ("dev note saved: " + folder.getFullPathName()));
        return folder;
    }

    void noteForDev()
    {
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
                mainComponent->showNotice ("  Note saved for the next batch of fixes.", "Show note",
                                           [this, folder] { folder.revealToUser(); mainComponent->hideNotice(); });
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

    CommandBar::Result runCommand (const juce::String& line)
    {
        try
        {
            if (line.contains (".save")) // a strip, patch or template keeps installed plugins' settings
                keepPluginStates();
            auto said = toJuce (project->run_command (toRust (line), nowMs()));
            log_info (toRust ("command: " + line));
            rebind();
            updateWindowTitle();
            mainComponent->showAction (line);
            return { true, toJuce (redact_text (toRust (said))) };
        }
        catch (const std::exception& e)
        {
            return { false, toJuce (redact_text (e.what())) };
        }
    }

    /** Mirror the project into the engine (tracks and clips) and the UI. */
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

    bool feedCanvasMeters (Canvas& c)
    {
        feedMidiInputs (c);
        feedInstalledPlugins (c);
        feedAudioSetup (c);
        if (std::exchange (wantSettings, false))
            c.open_settings();
        if (binder != nullptr)
        {
            // What low latency mode changed at the last rebuild.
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
        const auto nodes = project->nodes();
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
        const auto settings = project->settings();
        for (size_t s = 0; s < settings.master_inserts.size(); ++s)
        {
            c.set_reduction ("master", (uint32_t) s, binder->masterReductionFor (s));
            show ("master", (int) s, settings.master_inserts[s],
                  [&] (size_t count) { return binder->masterModulationFor (s, count); });
        }
        return active;
    }

    void rebind()
    {
        binder->rebuild (*project, [this] (const juce::String& assetId)
        {
            if (! project->is_on_disk())
                return juce::File();
            try { return juce::File (toJuce (project->playable_path (toRust (assetId)))); }
            catch (const std::exception& e)
            {
                log_warn (toRust ("can't play asset " + assetId + ": " + e.what()));
                return juce::File();
            }
        });
        if (mainComponent != nullptr)
            mainComponent->setProject (*project);
        if (canvasWindow != nullptr)
            canvasWindow->view->setProject (*project);
        routeMidi(); // the rebuild made new tracks
    }

    /** Live MIDI input (M4): switch inputs the canvas asked for, and send
        them to the track it says is listening. */
    /** Freeze one track (the canvas asked): render it, keep the file in
        the song, play that from now on. */
    void freezeTrack (const juce::String& nodeId)
    {
        if (binder == nullptr || ! project->is_on_disk())
        {
            log_warn ("save the song to a folder before freezing");
            return;
        }
        const auto nodes = project->nodes();
        size_t index = nodes.size();
        for (size_t i = 0; i < nodes.size(); ++i)
            if (toJuce (nodes[i].id) == nodeId)
                index = i;
        if (index == nodes.size())
            return;
        const auto tmp = juce::File::createTempFile (".wav");
        juce::String error;
        const bool ok = binder->renderFreeze (index, tmp, (double) project->sample_rate(), error);
        try
        {
            if (ok)
                project->freeze_track (toRust (nodeId), toRust (tmp.getFullPathName()));
            else
                log_warn (toRust ("couldn't freeze: " + error));
        }
        catch (const std::exception& e)
        {
            log_warn (toRust (juce::String ("couldn't keep the freeze: ") + e.what()));
        }
        tmp.deleteFile();
        rebind(); // the render moved the fader; the song may have changed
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
            s.latency_ms = (float) (1000.0 * (dev->getInputLatencyInSamples() + dev->getOutputLatencyInSamples()) / rate);
        }
        s.error = rust::String (audioError.toStdString());
        // Only when something changed: the window keeps what it has.
        juce::String sig;
        sig << toJuce (s.driver) << "|" << toJuce (s.input) << "|" << toJuce (s.output) << "|" << (int) s.rate << "|"
            << (int) s.buffer << "|" << (int) s.inputs.size() << "|" << (int) s.outputs.size() << "|"
            << (int) s.input_channels.size() << "|" << (int) s.output_channels.size() << "|" << audioError;
        if (sig == audioSig)
            return;
        audioSig = sig;
        c.set_audio_setup (s);
    }

    /** Apply the Settings window's audio changes, in order. */
    void applyAudio (const rust::Vec<BridgeAudioRequest>& asks)
    {
        if (asks.empty())
            return;
        auto& dm = engine->getDeviceManager().deviceManager;
        audioError.clear();
        for (const auto& a : asks)
        {
            const auto what = toJuce (a.what);
            const auto value = toJuce (a.value);
            juce::String err;
            if (what == "tone")
            {
                dm.playTestSound();
                continue;
            }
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
                else if (value.isEmpty())
                    alive->openProject();
                else
                    alive->leaveSong ([alive, value, version] { if (alive != nullptr) alive->openProjectAt (juce::File (value), version); });
            });
        }
    }

    void followMidi (const CanvasFrame& f)
    {
        followStartPage (f.song_requests);
        applyAudio (f.audio_requests);
        if (f.choose_folder)
            chooseLibraryFolder();
        for (const auto& id : f.freeze_requests)
            freezeTrack (toJuce (id));
        // Low latency mode switched (or a track armed with auto on): rebuild.
        if (binder != nullptr && f.low_latency != binder->isLowLatency())
        {
            binder->setLowLatency (f.low_latency);
            rebind();
        }
        for (const auto& w : f.plugin_windows)
            if (binder != nullptr && ! binder->openPluginWindow (toJuce (w.node_id), w.slot))
                log_info ("that plugin isn't installed on this computer, so it has no window here");
        if (midiInputs == nullptr)
            return;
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

    // The buttons and menu run the same commands as the command bar (M1 gap).
    void undo() { buttonCommand ("undo", shortcut ("Z"), "Undo failed"); }
    void redo() { buttonCommand ("redo", shortcut ("Shift+Z"), "Redo failed"); }

    /** A button's command: shown like a typed one, an error shown as one. */
    bool buttonCommand (const juce::String& line, const juce::String& keys, const juce::String& failTitle)
    {
        const auto r = runCommand (line);
        if (keys.isNotEmpty())
            mainComponent->showAction (line, keys);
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
        if (! smokeTest)
            juce::AlertWindow::showAsync (juce::MessageBoxOptions().withIconType (juce::MessageBoxIconType::InfoIcon)
                                              .withTitle (title).withMessage (toJuce (redact_text (toRust (message)))).withButton ("OK"), nullptr);
    }

    /** Import WAV files onto a track, one after another from `start`. */
    void importAudio (const juce::StringArray& files, int nodeIndex, int64_t start)
    {
        auto& arrange = mainComponent->getArrangeView();
        if (! project->is_on_disk())
            return tell ("Save the project first", "Audio is copied into the project folder, so save the project (Ctrl/Cmd+S) before importing.");
        if (! arrange.nodeHoldsClips (nodeIndex))
            return tell ("Drop onto a track", "Drop audio files onto an audio track's lane, not a stack.");

        auto trackId = arrange.nodeId (nodeIndex);
        int imported = 0;
        for (auto& f : files)
        {
            try
            {
                auto clip = project->import_audio (toRust (trackId), toRust (f), start);
                start += clip.length;
                ++imported;
            }
            catch (const std::exception& e) { showError ("Couldn't import " + juce::File (f).getFileName(), e); }
        }
        if (imported > 0)
            rebind();
    }

    /** The sound library (bl-library): one for the app, whatever song is
        open. Without it (a full disk, say) everything else still works. */
    void openLibrary()
    {
        // The smoke test keeps its own, so it never touches yours.
        const auto dir = smokeTest ? juce::File::createTempFile ("library") : getAppDataDirectory().getChildFile ("Library");
        smokeLibrary = smokeTest ? dir : juce::File();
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
            canvasWindow->view->usePreview (binder->getPreview());
    }

    /** The browser's "+ Folder": the system's own folder window. */
    void chooseLibraryFolder()
    {
        chooser = std::make_unique<juce::FileChooser> ("Add a folder of loops and samples", juce::File::getSpecialLocation (juce::File::userMusicDirectory));
        chooser->launchAsync (juce::FileBrowserComponent::openMode | juce::FileBrowserComponent::canSelectDirectories,
                              [this] (const juce::FileChooser& fc)
        {
            const auto dir = fc.getResult();
            if (dir == juce::File())
                return;
            try { project->run_command (toRust ("library.add " + dir.getFullPathName().replace ("\\", "\\\\").replace ("\"", "\\\"").quoted()), nowMs()); }
            catch (const std::exception& e) { showError ("Couldn't add " + dir.getFileName(), e); }
            if (canvasWindow != nullptr)
                canvasWindow->view->requestFrame();
        });
    }

    /** Make `next` the current project: bind it into the engine and show it. */
    void adopt (rust::Box<Project> next)
    {
        closeCurrentSession();
        project = std::move (next);
        useLibrary();
        rebind();
        updateWindowTitle();
        menuItemsChanged();
        project->note_recent (nowMs());
        if (canvasWindow != nullptr)
            canvasWindow->view->showStart (false);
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
                offerRecovery();
        }
        catch (const std::exception& e) { showError ("Couldn't open " + folder.getFileName(), e); }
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
        mainComponent->showAction ("save", shortcut ("S"));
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
        if (binder == nullptr || ! project->is_on_disk())
            return false;
        bool changed = false;
        for (const auto& s : binder->collectPluginStates())
        {
            try
            {
                const auto hash = project->save_plugin_state (toRust (s.nodeId), s.slot,
                    rust::Slice<const std::uint8_t> ((const std::uint8_t*) s.bytes.getData(), s.bytes.getSize()));
                binder->noteKeptHash (s.nodeId, s.slot, toJuce (hash));
                changed = true;
            }
            catch (const std::exception& e) { log_warn (toRust ("a plugin's state wasn't kept: " + juce::String (e.what()))); }
        }
        return changed;
    }

    void autosaveNow()
    {
        if (! project->is_on_disk())
            return;
        try { keepPluginStates(); project->autosave (nowMs()); }
        catch (const std::exception& e) { log_warn (toRust (juce::String ("autosave failed: ") + e.what())); }
    }

    /** After opening: if the last session crashed and left newer work in an
        autosave, offer to bring it back. Recovery merges, so nothing is lost
        either way. */
    void offerRecovery()
    {
        auto autosave = toJuce (project->newer_autosave());
        if (autosave.isEmpty())
            return;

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
                                      [this, autosave] (int result)
                                      {
                                          if (result != 1)
                                              return;
                                          try
                                          {
                                              project->recover_autosave (toRust (autosave));
                                              rebind();
                                          }
                                          catch (const std::exception& e) { showError ("Couldn't recover the autosave", e); }
                                      });
    }

    void offerPendingCrashReports()
    {
        auto reports = CrashReporter::pendingReports();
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

    //==============================================================================
    /** Smoke test only: save a picture of a component when BL_SCREENSHOT_DIR is set (CI uploads them). */
    static void screenshot (const juce::String& name, juce::Component& c)
    {
        auto dir = juce::SystemStats::getEnvironmentVariable ("BL_SCREENSHOT_DIR", {});
        if (dir.isEmpty() || c.getWidth() <= 0 || c.getHeight() <= 0)
            return;
        juce::File folder (dir);
        folder.createDirectory();
        auto img = c.createComponentSnapshot (c.getLocalBounds(), true, 1.0f);
        juce::FileOutputStream out (folder.getChildFile (name + ".png"));
        out.setPosition (0);
        out.truncate();
        juce::PNGImageFormat png;
        if (! (out.openedOk() && png.writeImageToStream (img, out)))
            log_warn (toRust ("screenshot failed: " + name));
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

    // Smoke test: runs once, after the window has had time to paint.
    void timerCallback() override
    {
        stopTimer();
        juce::StringArray failures;
        auto expect = [&failures] (bool ok, const juce::String& what) { if (! ok) failures.add (what); };

        auto& arrange = mainComponent->getArrangeView();
        auto& diag = mainComponent->getDiagnostics();

        // 1. The demo project is bound and shown.
        expect (binder->getNumBoundTracks() == project->nodes().size(), "binder track count != project nodes");
        expect (arrange.getNumRows() == (int) project->nodes().size(), "arrange rows != project nodes");
        expect (mainComponent->isDiagnosticsVisible(), "diagnostics panel not visible");

        screenshot ("1-demo-arrange", *mainWindow);

        // 2. A project round-trips through a folder on disk and into the UI.
        juce::TemporaryFile tmp (".backline");
        auto folder = tmp.getFile();
        try
        {
            auto created = project_create_at (toRust (folder.getFullPathName()), "Smoke");
            auto stack = created->add_node ("", "summing_stack", "Drums");
            created->add_node (rust::Str (stack.data(), stack.size()), "audio_track", "Kick");
            created->save_to_disk();
            created->close_session();

            adopt (project_open_at (toRust (folder.getFullPathName())));
            expect (project->is_on_disk(), "reopened project not on disk");
            expect (! project->previous_session_unclean(), "clean close reported as unclean");
            expect (project->nodes().size() == 2, "reopened project lost tracks");
            expect (arrange.getNumRows() == 2, "arrange didn't switch to the reopened project");
            expect (binder->getNumBoundTracks() == 2, "binder didn't switch to the reopened project");

            // Import a 44.1 kHz file into the 48 kHz project by dropping it on "Kick".
            auto wav = folder.getSiblingFile (folder.getFileNameWithoutExtension() + "-tone.wav");
            writeTestTone (wav, 44100.0, 44100);
            importAudio ({ wav.getFullPathName() }, 1, 48000);
            wav.deleteFile();
            expect (project->clips().size() == 1, "import didn't add a clip");
            expect (binder->getNumBoundClips() == 1, "imported clip not placed in the engine");
            screenshot ("2-imported-audio", *mainWindow);
            if (project->clips().size() == 1)
                expect (project->clips()[0].length == 48000, "clip length not in project samples");
            expect (folder.getChildFile ("Project/Cache").getNumberOfChildFiles (juce::File::findFiles, "*.wav") == 1,
                    "no converted copy in the cache");
            undo();
            expect (project->clips().empty() && binder->getNumBoundClips() == 0, "undo didn't remove the clip");
            redo();
            expect (binder->getNumBoundClips() == 1, "redo didn't restore the clip");

            // Warm restart: remember the view, close, restore, compare.
            auto drumsId = arrange.nodeId (0);
            arrange.setCollapsedNodeIds ({ drumsId });
            arrange.setPixelsPerSecond (123.0);
            edit->getTransport().setPosition (te::TimePosition::fromSeconds (4.5));
            juce::TemporaryFile sessionTmp (".json");
            expect (captureSession().save (sessionTmp.getFile()), "couldn't write the session file");
            closeCurrentSession();
            arrange.setCollapsedNodeIds ({});
            arrange.setPixelsPerSecond (40.0);
            edit->getTransport().setPosition (te::TimePosition());
            restoreSession (SessionState::load (sessionTmp.getFile()));
            expect (project->is_on_disk() && juce::File (toJuce (project->root_path())) == folder, "warm restart didn't reopen the project");
            expect (arrange.getCollapsedNodeIds() == juce::StringArray { drumsId }, "warm restart lost collapsed stacks");
            expect (arrange.getPixelsPerSecond() == 123.0, "warm restart lost the zoom");
            expect (std::abs (edit->getTransport().getPosition().inSeconds() - 4.5) < 1e-6, "warm restart lost the playhead");
            expect (! project->previous_session_unclean(), "warm restart reported an unclean session");

            // Versions: save, change, restore through the panel's handlers.
            showVersions();
            saveVersion ("smoke start");
            expect (versionsPanel != nullptr && versionsPanel->getNumVersions() == 1, "Versions panel didn't list the new Version");
            auto kickId = arrange.nodeId (1);
            project->set_fader_db (toRust (kickId), -20.0);
            rebind();
            auto vs = project->versions();
            restoreVersion (toJuce (vs[0].id), "smoke start");
            expect (project->nodes()[1].fader_db == 0.0, "restore didn't bring the fader back");
            expect (versionsPanel->getNumVersions() == 2, "restore didn't keep a safety Version");
            screenshot ("3-versions-window", *versionsWindow);
            screenshot ("4-after-restore", *mainWindow);
            versionsWindow = nullptr;
            versionsPanel = nullptr;

            // Note for dev: lands in the project's Lyrics & Notes/Dev notes with a Version mark.
            auto noteFolder = saveDevNote ("smoke test note");
            expect (noteFolder.getChildFile ("note.md").existsAsFile(), "dev note not written");
            expect (noteFolder.isAChildOf (folder.getChildFile ("Lyrics & Notes")), "dev note not in the project folder");
            expect (toJuce (project->versions().back().name).startsWith ("Dev note: "), "dev note didn't mark a Version");

            // Command bar, action overlay and stream-safe mode (ADR-0004, plan §2i).
            {
                auto before = project->nodes().size();
                mainComponent->setActionOverlayVisible (true);
                mainComponent->setStreamSafe (true);
                mainComponent->openCommandBar();
                auto& bar = mainComponent->getCommandBar();
                expect (bar.runLine ("track.add audio \"Smoke Bass\"").ok, "command bar couldn't add a track");
                expect (bar.runLine ("fader.set \"Smoke Bass\" -6").ok, "command bar couldn't set a fader");
                expect (project->nodes().size() == before + 1, "command didn't add a node");
                expect (binder->getNumBoundTracks() == project->nodes().size(), "command didn't rebind the engine");
                auto bad = bar.runLine ("fader.set Nobody 0");
                expect (! bad.ok && bad.message.contains ("Nobody"), "a bad command wasn't refused readably");
                expect (mainComponent->getActionOverlay().getNumShown() == 2, "overlay didn't show the two commands");
                expect (mainComponent->getActionOverlay().getLatest().startsWith ("fader.set"), "overlay shows the wrong command");
                auto home = juce::File::getSpecialLocation (juce::File::userHomeDirectory).getFullPathName();
                expect (! toJuce (redact_text (toRust ("saved to " + home + "/Music/x")) ).contains (home), "stream-safe mode left the home folder on screen");
                expect (captureSession().streamSafe && captureSession().actionOverlay, "session doesn't remember stream-safe/overlay");
                mainComponent->resized();
                screenshot ("5-command-bar-and-overlay", *mainWindow);
                mainComponent->getCommandBar().close();
                mainComponent->setStreamSafe (false);
                mainComponent->setActionOverlayVisible (false);
            }

            // Recording: refused readably with nothing armed; arming, settings
            // and the arm button reach the engine.
            {
                for (auto& n : project->nodes())
                    if (n.armed) project->run_command (toRust ("arm " + toJuce (n.id) + " off"), nowMs());
                auto why = recorder->whyNot (*project);
                expect (why.isNotEmpty(), "recording with nothing armed wasn't refused");
                expect (! recorder->isRecording(), "recorder says it's recording with nothing armed");
                auto& bar = mainComponent->getCommandBar();
                expect (bar.runLine ("tempo 96").ok && bar.runLine ("song.meter 6/8").ok && bar.runLine ("click always").ok
                            && bar.runLine ("countin 2").ok, "song settings commands failed");
                auto* tempo = edit->tempoSequence.getTempo (0);
                auto* sig = edit->tempoSequence.getTimeSig (0);
                expect (tempo != nullptr && std::abs (tempo->getBpm() - 96.0) < 1e-6, "tempo didn't reach the engine");
                expect (sig != nullptr && sig->numerator == 6 && sig->denominator == 8, "meter didn't reach the engine");
                expect (edit->clickTrackEnabled && ! edit->clickTrackRecordingOnly, "click setting didn't reach the engine");
                int track = -1;
                for (int i = 0; i < (int) project->nodes().size(); ++i)
                    if (arrange.nodeHoldsClips (i)) track = i; // the last one, so it isn't hidden in a collapsed stack
                expect (track >= 0, "no audio track to arm");
                if (track >= 0)
                {
                    arrange.onArm (track, true);
                    expect (project->nodes()[(size_t) track].armed, "the arm button didn't arm the track");
                    mainComponent->repaint();
                    screenshot ("6-armed-track", *mainWindow);
                    arrange.onArm (track, false);
                    expect (! project->nodes()[(size_t) track].armed, "the arm button didn't disarm the track");
                }
            }

            // Plugins are scanned out of process, with at least one format to scan.
            {
                auto& pm = engine->getPluginManager();
                expect (engine->getEngineBehaviour().canScanPluginsOutOfProcess() && pm.usesSeparateProcessForScanning(),
                        "plugins would be scanned in the app's own process");
                expect (pm.pluginFormatManager.getNumFormats() > 0, "no plugin formats to scan");
            }
           #if JUCE_WINDOWS
            {
                bool asio = false;
                for (auto* t : engine->getDeviceManager().deviceManager.getAvailableDeviceTypes())
                    asio = asio || t->getTypeName() == "ASIO";
                expect (asio, "ASIO isn't offered on Windows");
            }
           #endif

            // Transport: seek from the ruler and return to start.
            arrange.onSeek (2.0);
            expect (std::abs (edit->getTransport().getPosition().inSeconds() - 2.0) < 1e-6, "ruler seek didn't move the transport");
            mainComponent->onReturnToStart();
            expect (edit->getTransport().getPosition().inSeconds() == 0.0, "return to start didn't");
            autosaveNow();
            closeCurrentSession();

            // A new song from a stock template: every track plays in the engine.
            juce::TemporaryFile tmp2 (".backline");
            const auto from = tmp2.getFile();
            expect (sounds.has_value(), "no library folder for templates");
            if (sounds.has_value())
            {
                adopt (project_create_from (toRust (from.getFullPathName()), "From Band", "Band", **sounds));
                expect (project->nodes().size() > 4, "the Band template made no tracks");
                expect (binder->getNumBoundTracks() == project->nodes().size(), "a template's tracks didn't reach the engine");
                closeCurrentSession();
                adopt (project_open_at (toRust (folder.getFullPathName())));
                closeCurrentSession();
            }
            from.deleteRecursively();
        }
        catch (const std::exception& e) { failures.add (juce::String ("disk round trip threw: ") + e.what()); }
        folder.deleteRecursively();

        // 3. Diagnostics are live and nothing broke the real-time rules.
        diag.refresh();
        const auto& s = diag.getStats();
        expect (s.rtViolations == 0, "real-time violations: " + juce::String ((juce::int64) s.rtViolations));
        expect (s.uiFrameMs > 0.0f, "no UI frame time reported (arrange never painted?)");

        checkCanvas (failures, s.uiFrameMs);
    }

    //==============================================================================
    /** The canvas GUI in a window of its own (ADR-0005): the M3 spike, opened
        by `--canvas` and by the smoke test. */
    struct CanvasWindow : juce::DocumentWindow
    {
        CanvasWindow (Project& project, std::function<void()> songChanged,
                      std::function<bool (Canvas&)> beforeFrame, std::function<void()> resetMeters,
                      std::function<void (const rust::Vec<BridgeLiveNote>&)> liveNotes)
            : juce::DocumentWindow ("Backline (canvas)", juce::Colours::black, juce::DocumentWindow::allButtons)
        {
            view = new CanvasComponent (project);
            view->onSongChanged = std::move (songChanged);
            view->onBeforeFrame = std::move (beforeFrame);
            view->onResetMeters = std::move (resetMeters);
            view->onLiveNotes = std::move (liveNotes);
            view->setSize (1280, 800);
            setContentOwned (view, true);
            setUsingNativeTitleBar (true);
            setResizable (true, false);
            centreWithSize (getWidth(), getHeight());
            setVisible (true);
            // In front, so macOS doesn't treat it as hidden and pause its drawing.
            toFront (true);
            view->grabKeyboardFocus();
        }
        void closeButtonPressed() override { setVisible (false); }
        CanvasComponent* view = nullptr;
    };
    std::unique_ptr<CanvasWindow> canvasWindow;
    // The Settings window's audio page (§2s): open it at the next frame;
    // what was last sent; check again soon; the last change's error.
    bool wantSettings = false, audioDirty = true;
    int audioCheck = 0;
    juce::String audioSig, audioError;

    struct Poll : juce::Timer
    {
        std::function<void()> fn;
        void timerCallback() override { fn(); }
    };
    std::unique_ptr<Poll> canvasPoll;

    static void saveImage (const juce::String& name, const juce::Image& img)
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

    /** Smoke test, last step: the canvas draws real frames with OpenGL, JUCE
        key events reach it (a typed command adds a track to its song), and a
        frame reads back as a picture. Then report and quit. */
    void checkCanvas (juce::StringArray failures, float arrangeFrameMs)
    {
        canvasWindow = std::make_unique<CanvasWindow> (*project, [this] { rebind(); },
            [this] (Canvas& c) { return feedCanvasMeters (c); }, [this] { if (binder) binder->resetMeters(); },
            [this] (const rust::Vec<BridgeLiveNote>& notes) { playLive (notes); });
        if (canvasWindow != nullptr)
            canvasWindow->view->onFrame = [this] (const CanvasFrame& f) { followMidi (f); };
        previewOnCanvas();
        canvasPoll = std::make_unique<Poll>();
        auto* view = canvasWindow->view;
        const double t0 = juce::Time::getMillisecondCounterHiRes();
        struct State { int stage = 0; double since = 0; juce::uint32 nodesBefore = 0; juce::uint64 frameMark = 0; };
        auto st = std::make_shared<State>();
        st->since = t0;

        auto finish = [this, failures, arrangeFrameMs, view] (juce::StringArray extra) mutable
        {
            canvasPoll->stopTimer();
            failures.addArray (extra);
            const auto c = view->getStats();
            const auto canvasLine = "canvas: " + juce::String ((juce::int64) c.frames) + " frames laid out (mean "
                                  + juce::String (c.meanLayoutMs, 2) + " ms, worst " + juce::String (c.worstLayoutMs, 2)
                                  + "), " + juce::String ((juce::int64) c.painted) + " painted (mean "
                                  + juce::String (c.meanPaintMs, 2) + " ms, worst " + juce::String (c.worstPaintMs, 2)
                                  + "), " + juce::String ((int) c.triangles) + " triangles";
            log_info (toRust (canvasLine));
            std::fprintf (stdout, "%s\n", canvasLine.toRawUTF8());

            auto summary = "smoke test: " + juce::String (failures.isEmpty() ? "PASS" : "FAIL " + failures.joinIntoString ("; "))
                         + " (frame=" + juce::String (arrangeFrameMs, 2) + " ms)";
            log_info (toRust (summary));
            std::fprintf (stdout, "%s\n", summary.toRawUTF8());
            std::fflush (stdout);
            setApplicationReturnValue (failures.isEmpty() ? 0 : 1);
            quit();
        };

        canvasPoll->fn = [this, view, st, finish] () mutable
        {
            const auto c = view->getStats();
            const double now = juce::Time::getMillisecondCounterHiRes();
            const bool late = now - st->since > 10000.0;

            // CI runners without a GPU (Windows, the Intel Mac VM) have no
            // usable OpenGL. There, and only where BL_SMOKE_NO_GL=skip says
            // so, the canvas step is skipped out loud instead of failing;
            // the canvas is still tested by bl-webui's GUI tests and the
            // web smoke test. Anywhere else no OpenGL is a failure.
            auto noGl = [finish] (const juce::String& why) mutable
            {
                if (juce::SystemStats::getEnvironmentVariable ("BL_SMOKE_NO_GL", {}) == "skip")
                {
                    std::cout << "smoke test: canvas SKIPPED, no usable OpenGL here (" << why << ")\n";
                    return finish ({});
                }
                return finish ({ "canvas: " + why });
            };
            if (st->stage == 0) // a few real frames
            {
                if (c.glError.isNotEmpty())
                    return noGl (c.glError);
                if (late)
                    return noGl ("no frames in 10 s (no OpenGL 3.2 context?)");
                if (c.painted < 3)
                {
                    // An idle GUI asks for no more frames after it settles:
                    // ask for them, as input would.
                    view->requestFrame();
                    return;
                }
                st->nodesBefore = c.songNodes;
                // Ctrl/Cmd+K opens the command bar. Focus moves on the next
                // frame, as in egui anywhere, so each step waits for frames.
                view->grabKeyboardFocus();
                view->keyPressed (juce::KeyPress ('k', juce::ModifierKeys::commandModifier, 'k'));
                st->stage = 10;
                st->frameMark = c.frames;
                st->since = now;
            }
            else if (st->stage == 10 || st->stage == 11) // type, then Enter, a few frames apart
            {
                if (late)
                    return finish ({ "canvas: stopped drawing while typing" });
                if (c.frames < st->frameMark + 1 || now - st->since < 200.0)
                    return;
                if (st->stage == 10)
                    for (auto ch : juce::String ("track.add audio Smoke"))
                        view->keyPressed (juce::KeyPress ((int) ch, {}, ch));
                else
                    view->keyPressed (juce::KeyPress (juce::KeyPress::returnKey));
                st->stage = st->stage == 10 ? 11 : 1;
                st->frameMark = c.frames;
                st->since = now;
            }
            else if (st->stage == 1) // the command reached the GUI's song
            {
                if (c.songNodes == st->nodesBefore + 1)
                {
                    // The same project the engine plays: the binder has it too.
                    if (project->nodes().size() != (size_t) c.songNodes || binder->getNumBoundTracks() != project->nodes().size())
                        return finish ({ "canvas: the new track didn't reach the project and engine ("
                                         + juce::String ((int) project->nodes().size()) + " nodes, "
                                         + juce::String ((int) binder->getNumBoundTracks()) + " bound)" });
                    view->requestSnapshot();
                    st->stage = 2;
                    st->since = now;
                }
                else if (late)
                    return finish ({ "canvas: typed command didn't reach the GUI (tracks "
                                     + juce::String ((int) st->nodesBefore) + " -> " + juce::String ((int) c.songNodes) + ")" });
            }
            else if (st->stage == 3) // the start page has been laid out
            {
                if (late)
                    return finish ({ "canvas: the start page never drew" });
                view->requestFrame();
                if (c.frames < st->frameMark + 3)
                    return;
                view->requestSnapshot();
                st->stage = 4;
                st->since = now;
            }
            else if (st->stage == 2 || st->stage == 4) // a frame reads back
            {
                auto img = view->takeSnapshot();
                if (img.isValid())
                {
                    saveImage (st->stage == 2 ? "7-canvas" : "8-start-page", img);
                    // Then the start page, drawn the same way.
                    if (st->stage == 2)
                    {
                        view->showStart (true);
                        st->stage = 3;
                        st->frameMark = c.frames;
                        st->since = now;
                        return;
                    }
                    juce::StringArray extra;
                    if (c.failedFrames > 0)
                        extra.add ("canvas: " + juce::String (c.failedFrames) + " frames failed");
                    return finish (extra);
                }
                if (late)
                    return finish ({ "canvas: no frame read back in 10 s" });
            }
        };
        canvasPoll->startTimer (50);
    }

    JUCE_DECLARE_WEAK_REFERENCEABLE (BacklineApplication)
};

} // namespace bl

START_JUCE_APPLICATION (bl::BacklineApplication)
