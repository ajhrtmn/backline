// Backline C++ tests: the Rust bridge, the CRDT → Tracktion binding (golden),
// the real-time allocation guard, the crash reporter and metrics.
// Run: BacklineTests [--update-golden]
// SPDX-License-Identifier: GPL-3.0-or-later

#include "BacklineEngine.h"
#include "CrashReporter.h"
#include "EditBinder.h"
#include "RealtimeGuard.h"

#include <functional>
#include <iostream>

namespace te = tracktion;

namespace
{
int failures = 0;
int checks = 0;
bool updateGolden = false;

void check (bool ok, const char* what, const char* file, int line)
{
    ++checks;
    if (! ok)
    {
        ++failures;
        std::cerr << "  FAIL " << file << ":" << line << ": " << what << "\n";
    }
}
#define CHECK(x) check ((x), #x, __FILE__, __LINE__)

void run (const char* name, const std::function<void()>& fn)
{
    std::cout << "[ RUN  ] " << name << "\n";
    const int before = failures;
    try { fn(); }
    catch (const std::exception& e) { ++failures; std::cerr << "  EXCEPTION: " << e.what() << "\n"; }
    std::cout << (failures == before ? "[  OK  ] " : "[ FAIL ] ") << name << "\n";
}

struct HeadlessBehaviour : te::EngineBehaviour
{
    bool autoInitialiseDeviceManager() override { return false; }
};

juce::File goldenDir()  { return juce::File (BL_GOLDEN_DIR); }

void compareGolden (const juce::String& name, const juce::String& actual)
{
    auto f = goldenDir().getChildFile (name);
    if (updateGolden || ! f.existsAsFile())
    {
        const bool missing = ! f.existsAsFile();
        f.replaceWithText (actual);
        std::cout << "  wrote golden " << f.getFullPathName() << "\n";

        // On CI a missing golden is a failure: review the uploaded file and commit it.
        if (missing && ! updateGolden && juce::SystemStats::getEnvironmentVariable ("CI", {}).isNotEmpty())
            check (false, "golden file exists (new one written; review and commit it)", __FILE__, __LINE__);
        return;
    }
    auto expected = f.loadFileAsString().replace ("\r\n", "\n");
    if (expected != actual)
    {
        std::cerr << "  golden mismatch for " << name << "\n--- expected\n" << expected << "--- actual\n" << actual;
        check (false, "golden matches", __FILE__, __LINE__);
    }
    else
    {
        check (true, "golden matches", __FILE__, __LINE__);
    }
}
} // namespace

int main (int argc, char** argv)
{
    for (int i = 1; i < argc; ++i)
        if (juce::String (argv[i]) == "--update-golden")
            updateGolden = true;

    juce::ScopedJuceInitialiser_GUI juceInit;
    bl::metrics_warm_up();

    run ("bridge: demo project round trip", []
    {
        auto p = bl::project_demo();
        auto nodes = p->nodes();
        CHECK (nodes.size() == 11);
        CHECK (bl::toJuce (nodes[0].name) == "Drums");
        CHECK (nodes[4].depth == 2 && nodes[4].parent == 3);

        p->set_fader_db (rust::Str (nodes[1].id.data(), nodes[1].id.size()), -6.0);
        p->save_version ("first", 1);
        auto bytes = p->save();
        auto q = bl::project_load (rust::Slice<const uint8_t> (bytes.data(), bytes.size()));
        CHECK (q->nodes()[1].fader_db == -6.0);
        CHECK (q->version_names().size() == 1);
        CHECK (q->undo() == false); // a freshly loaded project has no undo history for this user
    });

    run ("binder: demo project builds the expected Tracktion edit (golden)", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        auto edit = bl::createBindableEdit (engine);
        bl::EditBinder binder (*edit);

        auto p = bl::project_demo();
        auto nodes = p->nodes();
        p->set_fader_db (rust::Str (nodes[10].id.data(), nodes[10].id.size()), -3.5);
        binder.rebuild (*p);

        CHECK (binder.getNumBoundTracks() == 11);
        CHECK (dynamic_cast<te::FolderTrack*> (binder.trackForNode (0)) != nullptr);
        CHECK (dynamic_cast<te::FolderTrack*> (binder.trackForNode (0))->isSubmixFolder());
        CHECK (binder.trackForNode (4)->getParentFolderTrack() == binder.trackForNode (3));

        compareGolden ("demo_edit.txt", bl::EditBinder::describe (*edit));

        // Rebuilding is idempotent.
        auto first = bl::EditBinder::describe (*edit);
        binder.rebuild (*p);
        CHECK (bl::EditBinder::describe (*edit) == first);
    });

    run ("realtime guard catches allocations on the audio thread", []
    {
        if (! bl::rt::isEnabled())
        {
            std::cout << "  (guard compiled out in this configuration; skipped)\n";
            return;
        }
        bl::rt::setAssertOnViolation (false);
        auto before = bl::rt::getViolationCount();
        {
            auto* outside = new int (1);
            delete outside;
        }
        CHECK (bl::rt::getViolationCount() == before);
        {
            bl::rt::ScopedNoAlloc guard;
            auto* inside = new int (2);
            delete inside;
        }
        CHECK (bl::rt::getViolationCount() == before + 1);
    });

    run ("crash reporter writes a readable report", []
    {
        juce::TemporaryFile tmpDir;
        auto dir = tmpDir.getFile();
        dir.createDirectory();
        bl::CrashReporter::install (dir);
        bl::log_info ("before the crash");
        auto f = bl::CrashReporter::writeReport ("test", "frame 0\nframe 1");
        auto text = f.loadFileAsString();
        CHECK (text.contains ("Backline crash report"));
        CHECK (text.contains ("before the crash"));
        CHECK (bl::CrashReporter::pendingReports().size() == 1);
        bl::CrashReporter::markSeen (f);
        CHECK (bl::CrashReporter::pendingReports().isEmpty());
        dir.deleteRecursively();
    });

    run ("metrics: audio-thread reports reach the snapshot", []
    {
        auto before = bl::metrics_snapshot().xruns;
        bl::rt_xrun (1234);
        bl::rt_audio_load (0.25f);
        CHECK (bl::metrics_snapshot().xruns == before + 1);
        CHECK (bl::metrics_snapshot().audio_load == 0.25f);
    });

    std::cout << "\n" << checks << " checks, " << failures << " failed\n";
    return failures == 0 ? 0 : 1;
}
