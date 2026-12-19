// Backline — application entry point.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Usage:
//   Backline [path/to/Song.backline]   open a project folder at launch
//   Backline --smoke-test              open the demo, check every main view,
//                                      round-trip a project through disk, check
//                                      the diagnostics, then quit (0 = pass). CI.

#include "BacklineLookAndFeel.h"
#include "CrashReporter.h"
#include "EditBinder.h"
#include "MainComponent.h"
#include "RealtimeGuard.h"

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

struct HeadlessBehaviour : te::EngineBehaviour
{
    bool autoInitialiseDeviceManager() override { return false; }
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
        smokeTest = commandLine.contains ("--smoke-test");

        try { init_logging (toRust (getLogDirectory().getFullPathName())); }
        catch (const std::exception& e) { DBG ("logging failed: " << e.what()); }

        CrashReporter::install (getAppDataDirectory().getChildFile ("Crashes"));
        metrics_warm_up();
        log_info (toRust ("Backline " + getApplicationVersion() + " starting (" + toJuce (core_version()) + ")"));

        juce::LookAndFeel::setDefaultLookAndFeel (&lookAndFeel);

        engine = smokeTest ? std::make_unique<te::Engine> ("Backline", nullptr, std::make_unique<HeadlessBehaviour>())
                           : std::make_unique<te::Engine> ("Backline");

        edit = createBindableEdit (*engine);
        binder = std::make_unique<EditBinder> (*edit);
        project = project_demo();
        binder->rebuild (*project);
        log_info (toRust ("demo project bound: " + juce::String ((int) binder->getNumBoundTracks()) + " tracks"));

        mainComponent = new MainComponent (*engine, *project, *binder);
        mainComponent->onNew  = [this] { newProject(); };
        mainComponent->onOpen = [this] { openProject(); };
        mainComponent->onSave = [this] { saveProject(); };
        mainComponent->onUndo = [this] { undo(); };
        mainComponent->onRedo = [this] { redo(); };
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

        offerPendingCrashReports();

        // A project folder passed on the command line (or by the OS) opens at launch.
        auto arg = commandLine.unquoted().trim();
        if (arg.isNotEmpty() && ! arg.startsWith ("-") && juce::File::isAbsolutePath (arg))
            openProjectAt (juce::File (arg));
    }

    void shutdown() override
    {
        log_info ("shutting down");
        autosaveTimer.stopTimer();
        closeCurrentSession();
        mainWindow = nullptr;
        binder = nullptr;
        edit = nullptr;
        engine = nullptr;
        juce::LookAndFeel::setDefaultLookAndFeel (nullptr);
    }

    void systemRequestedQuit() override { quit(); }
    void anotherInstanceStarted (const juce::String&) override {}

    //==============================================================================
    // Menu bar
    juce::StringArray getMenuBarNames() override { return { "File", "Edit", "View" }; }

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
            m.addItem (menuNew,  "New Project..." + juce::String ("\t") + mod + "+N");
            m.addItem (menuOpen, "Open Project..." + juce::String ("\t") + mod + "+O");
            m.addSeparator();
            m.addItem (menuSave, "Save" + juce::String ("\t") + mod + "+S");
            m.addItem (menuReveal, "Reveal Project Folder", project->is_on_disk());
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
        else
        {
            m.addItem (menuDiagnostics, "Diagnostics\t" + mod + "+Alt+D", true, mainComponent->isDiagnosticsVisible());
            m.addItem (menuLogs, "Reveal Logs");
        }
        return m;
    }

    void menuItemSelected (int id, int) override
    {
        switch (id)
        {
            case menuNew:         newProject(); break;
            case menuOpen:        openProject(); break;
            case menuSave:        saveProject(); break;
            case menuReveal:      juce::File (toJuce (project->root_path())).revealToUser(); break;
            case menuQuit:        systemRequestedQuit(); break;
            case menuUndo:        undo(); break;
            case menuRedo:        redo(); break;
            case menuDiagnostics: mainComponent->setDiagnosticsVisible (! mainComponent->isDiagnosticsVisible()); break;
            case menuLogs:        getLogDirectory().revealToUser(); break;
            default: break;
        }
    }

private:
    enum MenuIds { menuNew = 1, menuOpen, menuSave, menuReveal, menuQuit, menuUndo, menuRedo, menuDiagnostics, menuLogs };

    BacklineLookAndFeel lookAndFeel;
    std::unique_ptr<te::Engine> engine;
    std::unique_ptr<te::Edit> edit;
    rust::Box<Project> project = project_new();
    std::unique_ptr<EditBinder> binder;
    MainComponent* mainComponent = nullptr; // owned by the window
    std::unique_ptr<MainWindow> mainWindow;
    std::unique_ptr<juce::FileChooser> chooser;
    juce::TimedCallback autosaveTimer { [this] { autosaveNow(); } };
    bool smokeTest = false;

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
                                          .withMessage (e.what())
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
        try { project->close_session(); }
        catch (const std::exception& e) { showError ("Couldn't save the project before closing", e); }
    }

    /** Mirror the project into the engine (tracks and clips) and the UI. */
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
    }

    void undo() { try { if (project->undo()) rebind(); } catch (const std::exception& e) { showError ("Undo failed", e); } }
    void redo() { try { if (project->redo()) rebind(); } catch (const std::exception& e) { showError ("Redo failed", e); } }

    void tell (const juce::String& title, const juce::String& message)
    {
        log_info (toRust (title + ": " + message));
        if (! smokeTest)
            juce::AlertWindow::showAsync (juce::MessageBoxOptions().withIconType (juce::MessageBoxIconType::InfoIcon)
                                              .withTitle (title).withMessage (message).withButton ("OK"), nullptr);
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

    /** Make `next` the current project: bind it into the engine and show it. */
    void adopt (rust::Box<Project> next)
    {
        closeCurrentSession();
        project = std::move (next);
        rebind();
        updateWindowTitle();
        menuItemsChanged();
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

    void newProject()
    {
        chooseProjectLocation ("New Backline project", [this] (juce::File folder)
        {
            try { adopt (project_create_at (toRust (folder.getFullPathName()), toRust (folder.getFileNameWithoutExtension()))); }
            catch (const std::exception& e) { showError ("Couldn't create the project", e); }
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
                                      openProjectAt (f);
                              });
    }

    void openProjectAt (const juce::File& folder)
    {
        try
        {
            adopt (project_open_at (toRust (folder.getFullPathName())));
            offerRecovery();
        }
        catch (const std::exception& e) { showError ("Couldn't open " + folder.getFileName(), e); }
    }

    void saveProject()
    {
        if (project->is_on_disk())
        {
            try { project->save_to_disk(); log_info ("saved"); }
            catch (const std::exception& e) { showError ("Couldn't save", e); }
            return;
        }

        // An untitled project: choose a folder and keep everything in it.
        chooseProjectLocation ("Save Backline project", [this] (juce::File folder)
        {
            try
            {
                project->save_as (toRust (folder.getFullPathName()));
                updateWindowTitle();
                menuItemsChanged();
            }
            catch (const std::exception& e) { showError ("Couldn't save the project", e); }
        });
    }

    void autosaveNow()
    {
        if (! project->is_on_disk())
            return;
        try { project->autosave (nowMs()); }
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
            if (project->clips().size() == 1)
                expect (project->clips()[0].length == 48000, "clip length not in project samples");
            expect (folder.getChildFile ("Project/Cache").getNumberOfChildFiles (juce::File::findFiles, "*.wav") == 1,
                    "no converted copy in the cache");
            undo();
            expect (project->clips().empty() && binder->getNumBoundClips() == 0, "undo didn't remove the clip");
            redo();
            expect (binder->getNumBoundClips() == 1, "redo didn't restore the clip");
            autosaveNow();
            closeCurrentSession();
        }
        catch (const std::exception& e) { failures.add (juce::String ("disk round trip threw: ") + e.what()); }
        folder.deleteRecursively();

        // 3. Diagnostics are live and nothing broke the real-time rules.
        diag.refresh();
        const auto& s = diag.getStats();
        expect (s.rtViolations == 0, "real-time violations: " + juce::String ((juce::int64) s.rtViolations));
        expect (s.uiFrameMs > 0.0f, "no UI frame time reported (arrange never painted?)");

        auto summary = "smoke test: " + juce::String (failures.isEmpty() ? "PASS" : "FAIL " + failures.joinIntoString ("; "))
                     + " (frame=" + juce::String (s.uiFrameMs, 2) + " ms)";
        log_info (toRust (summary));
        std::fprintf (stdout, "%s\n", summary.toRawUTF8());
        std::fflush (stdout);

        setApplicationReturnValue (failures.isEmpty() ? 0 : 1);
        quit();
    }
};

} // namespace bl

START_JUCE_APPLICATION (bl::BacklineApplication)
