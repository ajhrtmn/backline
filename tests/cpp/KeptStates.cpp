// Settings of an installed plugin that aren't there (ADR-0006): the song goes
// on naming them until they are, or until someone decides otherwise.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "Installed.h"
#include "KeptStates.h"
#include "SongFolder.h"

namespace
{
/** A song with an EQ on Vox, set to 7 dB by hand and kept, then opened again
    in an engine of its own. The engine's EQ stands in for an installed one. */
struct Kept
{
    Song s { "track.add audio Vox", "insert.add Vox eq", "track.add audio Other" };
    std::unique_ptr<te::Edit> edit;
    std::unique_ptr<bl::EditBinder> binder;
    const juce::String vox = s.id ("Vox");
    juce::String hash;
    juce::File file;

    Kept()
    {
        open();
        set (7.0);
        CHECK (bl::keepPluginStates (*s.song, *binder));
        s.song->save_to_disk();
        hash = named();
        file = states().getChildFile (hash + ".state");
        CHECK (hash.length() == 64 && file.existsAsFile());
    }
    juce::File folder() const { return s.dir.getChildFile ("Song.backline"); }
    juce::File states() const { return folder().getChildFile ("Plugin States"); }

    void open()
    {
        binder = nullptr;
        edit = bl::createBindableEdit (s.engine);
        binder = std::make_unique<bl::EditBinder> (*edit);
        binder->keepEngineEffectStates = true;
        binder->setStateLoader ([this] (const juce::String& h) { return bl::stateLoaderFor (*s.song) (h); });
        binder->rebuild (*s.song);
    }
    /** The song closed and opened, with whatever is in its folder. */
    void again()
    {
        s.song->close_session();
        s.song = bl::project_open_at (bl::toRust (folder().getFullPathName()));
        open();
    }
    te::Plugin* eq() const { return binder->keptPlugin (vox, 0); }
    void set (double db) { eq()->state.setProperty ("midGain1", db, nullptr); }
    double gain() const { return eq() != nullptr ? (double) eq()->state.getProperty ("midGain1", 0.0) : -999.0; }
    juce::String named() { return bl::toJuce (s.song->nodes()[0].inserts[0].state); }
    void save()
    {
        bl::keepPluginStates (*s.song, *binder);
        s.song->autosave (1);
        s.song->save_to_disk();
    }
    void does (const juce::String& line)
    {
        s.run (line);
        binder->apply (*s.song, [] (const juce::String&) { return juce::File(); });
    }
    bool isMarked() const { return binder->unloadedStates() == std::vector<bl::EditBinder::Place> { { vox, 0 } }; }
};
} // namespace

void keptStateTests()
{
    run ("each Alternate has its own settings of the same plugin, and the song's names never cross", []
    {
        Kept k;
        auto keep = [&] { return bl::keepPluginStates (*k.s.song, *k.binder); };
        k.does ("alt.new B");
        CHECK (k.gain() == 7.0);
        k.set (3.0);
        CHECK (keep());
        const auto inB = k.named();
        CHECK (inB != k.hash);
        k.does ("alt.switch Main");
        CHECK (k.named() == k.hash && k.gain() == 7.0);

        // The same for a Version restored just after a save.
        k.does ("version.save seven");
        k.set (5.0);
        CHECK (keep());
        k.does ("version.restore seven");
        CHECK (k.named() == k.hash && k.gain() == 7.0);

        // The song has gone to B, the engine hasn't yet: what it plays is
        // Main's, and isn't B's to have.
        k.s.run ("alt.switch B");
        k.set (9.0);
        CHECK (! keep());
        CHECK (k.named() == inB);
        k.does ("undo"); // whatever it does, the engine follows
        k.does ("redo");
        CHECK (k.named() == inB && k.gain() == 3.0);

        // The window's place for a plugin taken out is one Alternate's own.
        k.does ("insert.remove Vox 1");
        k.does ("alt.switch Main");
        CHECK (k.gain() == 7.0);
        k.does ("insert.remove Vox 1");
        k.does ("undo");
        CHECK (k.gain() == 7.0);
        k.does ("alt.switch B");
        k.does ("undo");
        CHECK (k.gain() == 3.0);
        k.save();
        k.again();
        CHECK (k.gain() == 3.0);
        k.does ("alt.switch Main");
        CHECK (k.gain() == 7.0 && ! k.isMarked());
    });

    run ("exit test: settings that are missing or damaged are never replaced by a save, and load once they're there", []
    {
        for (const juce::String harm : { "missing", "cut short", "another file's", "too big", "a folder" })
        {
            Kept k;
            const auto aside = k.s.dir.getChildFile ("aside");
            CHECK (k.file.moveFileTo (aside));
            if (harm == "cut short")
            {
                juce::MemoryBlock b;
                aside.loadFileAsData (b);
                b.setSize (b.getSize() / 2);
                k.file.replaceWithData (b.getData(), b.getSize());
            }
            else if (harm == "another file's")
                k.file.replaceWithText ("not these settings");
            else if (harm == "too big")
            {
                juce::FileOutputStream o (k.file);
                o.setPosition ((64 << 20) + 1);
                o.writeByte (0);
            }
            else if (harm == "a folder")
                k.file.createDirectory();

            k.again();
            const auto same = [&] (const char* when)
            {
                if (k.named() != k.hash)
                    std::cout << "  " << harm << ", " << when << ": the song forgot its settings\n";
                CHECK (k.named() == k.hash);
            };
            CHECK (std::abs (k.gain()) < 0.01);
            CHECK (k.isMarked());
            k.save();
            same ("saved");
            // Edits, with its track made anew and its slot moved and undone.
            k.does ("insert.add Vox utility 1");
            CHECK (k.binder->unloadedStates().size() == 1);
            k.does ("undo");
            k.does ("insert.remove Vox 1");
            CHECK (k.binder->unloadedStates().empty());
            k.does ("undo");
            CHECK (k.isMarked());
            k.binder->rebuild (*k.s.song);
            CHECK (k.isMarked());
            k.save();
            same ("saved after edits");
            // Closed and opened while they're still away.
            k.again();
            CHECK (k.isMarked());
            k.save();
            same ("opened twice");
            CHECK (! k.binder->loadAgain (k.vox, 0));
            CHECK (k.isMarked());
            // And back.
            k.file.deleteRecursively();
            CHECK (aside.copyFileTo (k.file));
            CHECK (k.binder->loadAgain (k.vox, 0));
            CHECK (std::abs (k.gain() - 7.0) < 0.01);
            CHECK (k.binder->unloadedStates().empty());
            k.save();
            same ("loaded");
            // From here on it's kept like any other.
            k.set (3.0);
            k.save();
            CHECK (k.named() != k.hash);
            k.again();
            CHECK (std::abs (k.gain() - 3.0) < 0.01);
        }
    });

    run ("settings that come while the song is shut are there when it's opened, and starting from defaults replaces them", []
    {
        Kept k;
        const auto aside = k.s.dir.getChildFile ("aside");
        k.file.moveFileTo (aside);
        k.again();
        k.save();
        aside.copyFileTo (k.file);
        k.again();
        CHECK (k.binder->unloadedStates().empty() && std::abs (k.gain() - 7.0) < 0.01);
        CHECK (! k.binder->keepAsItIs (k.vox, 0)); // nothing to decide

        k.file.deleteFile();
        k.again();
        CHECK (! k.binder->keepAsItIs (k.vox, 1) && ! k.binder->keepAsItIs ("nobody", 0));
        CHECK (! k.binder->loadAgain (k.vox, 5) && ! k.binder->loadAgain ("nobody", -1));
        CHECK (k.isMarked());
        CHECK (k.binder->keepAsItIs (k.vox, 0));
        k.save();
        CHECK (k.named() != k.hash && k.named().length() == 64);
        k.again();
        CHECK (k.binder->unloadedStates().empty() && std::abs (k.gain()) < 0.01);
    });

    run ("a folder that can't be written to leaves the song naming the settings it had", []
    {
        Kept k;
        const auto aside = k.s.dir.getChildFile ("aside");
        CHECK (k.states().moveFileTo (aside));
        k.states().replaceWithText ("a file where the folder should be");
        k.set (9.0);
        k.save();
        CHECK (k.named() == k.hash);
        CHECK (std::abs (k.gain() - 9.0) < 0.01); // what's playing isn't touched
        k.states().deleteFile();
        CHECK (aside.moveFileTo (k.states()));
        k.save();
        CHECK (k.named() != k.hash);
    });

    run ("a knob turned in the plugin's own window is a decision; a plugin that changes itself isn't", []
    {
        Stage s;
        install (s);
        s.run ("insert.add Tone \"ext:BLTest:Test Gain\"");
        const auto id = bl::toJuce (s.song->nodes()[0].id);
        int told = 0;
        // The song names settings nobody has.
        juce::TemporaryFile dir;
        s.song->save_as (bl::toRust (dir.getFile().getFullPathName()));
        s.bind();
        CHECK (bl::keepPluginStates (*s.song, *s.binder));
        s.binder = nullptr;
        s.edit = bl::createBindableEdit (s.engine);
        s.binder = std::make_unique<bl::EditBinder> (*s.edit);
        s.binder->setStateLoader ([] (const juce::String&) { return juce::MemoryBlock(); });
        s.binder->onKeptAsItIs = [&] { ++told; };
        s.bind();
        CHECK (s.binder->unloadedStates().size() == 1);
        CHECK (s.binder->openPluginWindow (id, 0));
        auto* const gain = dynamic_cast<te::ExternalPlugin&> (*s.binder->insertPlugin (0, 0)).getAudioPluginInstance()->getParameters()[0];
        gain->setValueNotifyingHost (0.9f);
        messages();
        CHECK (told == 0 && s.binder->unloadedStates().size() == 1);
        // Touched, not turned.
        gain->beginChangeGesture();
        gain->endChangeGesture();
        messages();
        CHECK (told == 0 && s.binder->unloadedStates().size() == 1);
        gain->beginChangeGesture();
        gain->setValueNotifyingHost (0.4f);
        messages();
        gain->endChangeGesture();
        messages();
        CHECK (told == 1 && s.binder->unloadedStates().empty());
        CHECK (s.binder->collectPluginStates().size() == 1);
        s.song->close_session();
        dir.getFile().deleteRecursively();
    });
}
