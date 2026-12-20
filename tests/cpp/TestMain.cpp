// Backline C++ tests: the Rust bridge, the CRDT → Tracktion binding (golden),
// the real-time allocation guard, the crash reporter and metrics.
// Run: BacklineTests [--update-golden]
// SPDX-License-Identifier: GPL-3.0-or-later

#include "BacklineEngine.h"
#include "CrashReporter.h"
#include "EditBinder.h"
#include "RealtimeGuard.h"
#include "SessionState.h"
#include "DevNotes.h"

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
        std::cout << "  wrote golden " << f.getFullPathName() << "\n----- golden begin -----\n" << actual << "----- golden end -----\n";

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

    run ("bridge: project folder save, crash, recover, save as", []
    {
        juce::TemporaryFile tmp (".backline");
        auto folder = tmp.getFile();
        auto path = folder.getFullPathName();

        auto p = bl::project_create_at (bl::toRust (path), "Song");
        CHECK (p->is_on_disk());
        CHECK (folder.getChildFile ("Audio Files").isDirectory());
        auto stack = p->add_node ("", "summing_stack", "Drums");
        p->add_node (rust::Str (stack.data(), stack.size()), "audio_track", "Kick");
        p->save_to_disk();

        bool threw = false;
        try { p->add_node ("", "kazoo", "x"); } catch (const std::exception&) { threw = true; }
        CHECK (threw); // Rust errors arrive as C++ exceptions

        juce::Thread::sleep (20);
        p->add_node ("", "audio_track", "Late idea");
        p->autosave (juce::Time::currentTimeMillis());

        // While it's open, a second copy of Backline is refused.
        bool refused = false;
        try { bl::project_open_at (bl::toRust (path)); } catch (const std::exception&) { refused = true; }
        CHECK (refused);

        p->abandon_session(); // simulate a crash: the OS drops the lock, the lock file stays

        auto q = bl::project_open_at (bl::toRust (path));
        CHECK (q->previous_session_unclean());
        auto autosave = q->newer_autosave();
        CHECK (! autosave.empty());
        CHECK (q->nodes().size() == 2);
        q->recover_autosave (rust::Str (autosave.data(), autosave.size()));
        CHECK (q->nodes().size() == 3);
        q->close_session();

        auto r = bl::project_open_at (bl::toRust (path));
        CHECK (! r->previous_session_unclean());
        CHECK (r->nodes().size() == 3);
        r->close_session();

        // Save As on an untitled project keeps its contents.
        juce::TemporaryFile tmp2 (".backline");
        auto demo = bl::project_demo();
        demo->save_as (bl::toRust (tmp2.getFile().getFullPathName()));
        CHECK (demo->is_on_disk());
        demo->close_session();
        CHECK (bl::project_open_at (bl::toRust (tmp2.getFile().getFullPathName()))->nodes().size() == 11);

        folder.deleteRecursively();
        tmp2.getFile().deleteRecursively();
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

    run ("binder: clip fades and gain reach the engine", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        auto edit = bl::createBindableEdit (engine);
        bl::EditBinder binder (*edit);

        auto p = bl::project_demo();
        const double rate = (double) p->sample_rate();
        p->run_command ("clip.fade \"Kick In#1\" in 4800 --shape linear", 0);
        p->run_command ("clip.fade \"Kick In#1\" out 9600 --shape s-curve", 0);
        p->run_command ("clip.gain \"Kick In#1\" -4", 0);

        // Thirty seconds of silence stands in for every asset.
        juce::TemporaryFile wav (".wav");
        {
            juce::WavAudioFormat format;
            std::unique_ptr<juce::AudioFormatWriter> w (format.createWriterFor (
                new juce::FileOutputStream (wav.getFile()), rate, 1, 16, {}, 0));
            CHECK (w != nullptr);
            juce::AudioBuffer<float> silence (1, (int) rate);
            silence.clear();
            for (int s = 0; s < 30; ++s)
                w->writeFromAudioSampleBuffer (silence, 0, silence.getNumSamples());
        }
        binder.rebuild (*p, [&] (const juce::String&) { return wav.getFile(); });
        CHECK (binder.getNumBoundClips() > 0);

        auto kick = dynamic_cast<te::AudioTrack*> (binder.trackForNode (1));
        CHECK (kick != nullptr && kick->getClips().size() >= 1);
        auto clip = dynamic_cast<te::AudioClipBase*> (kick->getClips().getFirst());
        CHECK (clip != nullptr);
        CHECK (std::abs (clip->getFadeIn().inSeconds() - 4800.0 / rate) < 1.0e-6);
        CHECK (std::abs (clip->getFadeOut().inSeconds() - 9600.0 / rate) < 1.0e-6);
        CHECK (clip->getFadeInType() == te::AudioFadeCurve::linear);
        CHECK (clip->getFadeOutType() == te::AudioFadeCurve::sCurve);
        CHECK (std::abs (clip->getGainDB() + 4.0f) < 1.0e-4f);

        CHECK (bl::EditBinder::fadeCurve ("convex") == te::AudioFadeCurve::convex);
        CHECK (bl::EditBinder::fadeCurve ("concave") == te::AudioFadeCurve::concave);
        CHECK (bl::EditBinder::fadeCurve ("") == te::AudioFadeCurve::convex);
        CHECK (bl::EditBinder::fadeCurve ("logarithmic?") == te::AudioFadeCurve::convex);
    });

    run ("session state survives a restart, tolerates bad files", []
    {
        bl::SessionState s;
        s.projectPath = "C:/Songs/My Song.backline";
        s.playheadSeconds = 83.25;
        s.pixelsPerSecond = 120.0;
        s.scroll = { 400, 88 };
        s.collapsedNodes = { "1@42", "3@7" };
        s.diagnosticsVisible = true;
        s.streamSafe = true;
        s.actionOverlay = true;
        s.windowState = "10 20 1280 800";
        s.writtenByVersion = "0.1.0";

        juce::TemporaryFile tmp (".json");
        CHECK (s.save (tmp.getFile()));
        CHECK (bl::SessionState::load (tmp.getFile()) == s);

        bl::SessionState out;
        CHECK (! bl::SessionState::fromJson ("not json", out));
        CHECK (out == bl::SessionState {});
        CHECK (bl::SessionState::load (juce::File()) == bl::SessionState {});

        // Bad values are clamped; unknown keys and wrong types are ignored.
        CHECK (bl::SessionState::fromJson (R"({"px_per_s": -5, "scroll_x": -9, "playhead_s": "x", "future_key": 1, "collapsed": [1, "a"]})", out));
        CHECK (out.pixelsPerSecond == 1.0);
        CHECK (out.scroll.x == 0);
        CHECK (out.playheadSeconds == 0.0);
        CHECK (out.collapsedNodes == juce::StringArray { "a" });
    });

    run ("bridge: commands run from C++ and mistakes arrive as exceptions", []
    {
        auto p = bl::project_new();
        auto said = p->run_command ("track.add audio \"Lead Vox\"", 0);
        CHECK (std::string (said).find ("Lead Vox") != std::string::npos);
        p->run_command ("fader.set \"Lead Vox\" -4.5", 0);
        CHECK (p->nodes()[0].fader_db == -4.5);

        bool threw = false;
        try { p->run_command ("fader.set Nobody 0", 0); }
        catch (const std::exception& e) { threw = std::string (e.what()).find ("Nobody") != std::string::npos; }
        CHECK (threw);

        CHECK (std::string (bl::command_help ("")).find ("fader.set") != std::string::npos);
        CHECK (std::string (p->command_log()).find ("fader.set") != std::string::npos);
    });

    run ("dev notes write a readable bundle", []
    {
        CHECK (bl::devNoteSlug ("The fader jumps when I undo!! twice") == "the-fader-jumps-when-i-undo");
        CHECK (bl::devNoteSlug ("???") == "note");

        auto dir = juce::File::createTempFile ("devnotes");
        bl::DevNote n;
        n.text = "Fader jumps after undo";
        n.buildVersion = "0.1.0";
        n.projectTitle = "Song";
        n.playheadSeconds = 75.5;
        n.recentLog = { "a", "b" };
        juce::Image img (juce::Image::RGB, 8, 8, true);
        auto f = bl::writeDevNote (dir, n, img);
        CHECK (f.isDirectory());
        auto md = f.getChildFile ("note.md").loadFileAsString();
        CHECK (md.contains ("Fader jumps after undo"));
        CHECK (md.contains ("1:15.500"));
        CHECK (md.contains ("(not saved)"));
        CHECK (f.getChildFile ("log.txt").loadFileAsString() == "a\nb\n");
        CHECK (f.getChildFile ("screen.png").getSize() > 0);
        auto g = bl::writeDevNote (dir, n);
        CHECK (g.isDirectory() && g != f); // same second: a second folder, not an overwrite
        dir.deleteRecursively();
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
