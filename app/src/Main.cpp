// Backline — application entry point.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Flags:
//   --smoke-test   open the demo project, check every main view builds and the
//                  diagnostics report no real-time violations, then quit
//                  (exit code 0 = pass). Used by CI.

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

struct HeadlessBehaviour : te::EngineBehaviour
{
    bool autoInitialiseDeviceManager() override { return false; }
};

class MainWindow : public juce::DocumentWindow
{
public:
    MainWindow (MainComponent* content)
        : DocumentWindow ("Backline", Theme::colour (tokens::color::bg), DocumentWindow::allButtons)
    {
        setUsingNativeTitleBar (true);
        setContentOwned (content, false);
        setResizable (true, true);
        centreWithSize (1280, 800);
        setVisible (true);
        content->grabKeyboardFocus();
    }

    void closeButtonPressed() override { juce::JUCEApplication::getInstance()->systemRequestedQuit(); }
};

class BacklineApplication : public juce::JUCEApplication, private juce::Timer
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

        project = project_demo();
        edit = createBindableEdit (*engine);
        binder = std::make_unique<EditBinder> (*edit);
        binder->rebuild (*project);
        log_info (toRust ("demo project bound: " + juce::String ((int) binder->getNumBoundTracks()) + " tracks"));

        mainComponent = new MainComponent (*engine, *project, *binder);
        mainWindow = std::make_unique<MainWindow> (mainComponent);

        if (smokeTest)
        {
            mainComponent->setDiagnosticsVisible (true);
            startTimer (1500);
        }
        else
        {
            offerPendingCrashReports();
        }
    }

    void shutdown() override
    {
        log_info ("shutting down");
        mainWindow = nullptr;
        binder = nullptr;
        edit = nullptr;
        engine = nullptr;
        juce::LookAndFeel::setDefaultLookAndFeel (nullptr);
    }

    void systemRequestedQuit() override { quit(); }
    void anotherInstanceStarted (const juce::String&) override {}

private:
    BacklineLookAndFeel lookAndFeel;
    std::unique_ptr<te::Engine> engine;
    std::unique_ptr<te::Edit> edit;
    rust::Box<Project> project = project_new();
    std::unique_ptr<EditBinder> binder;
    MainComponent* mainComponent = nullptr; // owned by the window
    std::unique_ptr<MainWindow> mainWindow;
    bool smokeTest = false;

    void offerPendingCrashReports()
    {
        auto reports = CrashReporter::pendingReports();
        if (reports.isEmpty())
            return;

        auto report = reports.getFirst();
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
        juce::ignoreUnused (report);
    }

    // Smoke test: runs once, after the window has had time to paint.
    void timerCallback() override
    {
        stopTimer();
        auto& arrange = mainComponent->getArrangeView();
        auto& diag = mainComponent->getDiagnostics();
        diag.refresh();
        const auto& s = diag.getStats();

        juce::StringArray failures;
        if (binder->getNumBoundTracks() != project->nodes().size()) failures.add ("binder track count != project nodes");
        if (arrange.getNumRows() != (int) project->nodes().size())   failures.add ("arrange rows != project nodes");
        if (! mainComponent->isDiagnosticsVisible())                  failures.add ("diagnostics panel not visible");
        if (s.rtViolations != 0)                                      failures.add ("real-time violations: " + juce::String ((juce::int64) s.rtViolations));
        if (s.uiFrameMs <= 0.0f)                                      failures.add ("no UI frame time reported (arrange never painted?)");

        auto summary = "smoke test: " + juce::String (failures.isEmpty() ? "PASS" : "FAIL " + failures.joinIntoString ("; "))
                     + " (rows=" + juce::String (arrange.getNumRows()) + ", frame=" + juce::String (s.uiFrameMs, 2) + " ms)";
        log_info (toRust (summary));
        std::fprintf (stdout, "%s\n", summary.toRawUTF8());
        std::fflush (stdout);

        setApplicationReturnValue (failures.isEmpty() ? 0 : 1);
        quit();
    }
};

} // namespace bl

START_JUCE_APPLICATION (bl::BacklineApplication)
