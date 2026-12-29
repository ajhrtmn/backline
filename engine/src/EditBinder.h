// Backline — one-way binding from the CRDT project document to a Tracktion Edit.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "BacklineEngine.h"
#include "Cycle.h"
#include "GuardPlugin.h"
#include "MatchPlugin.h"
#include "MeterPlugin.h"
#include "PreviewPlugin.h"

namespace bl
{

/** Keeps a Tracktion Edit the same as a Backline project.

    The CRDT document (Rust, bl-model) is the single source of truth. This class
    mirrors it into Tracktion's edit model: nested scopes become folder tracks
    (summing stacks become submix folders), tracks become audio tracks, and the
    mixer state (fader, pan, mute, solo) is copied across.

    `apply` changes only what changed since the last time (ADR-0010), so what
    isn't touched plays on. What has to change is worked out in Rust
    (bl-play steps.rs); this class carries the steps out. `rebuild` makes
    everything again from nothing, and both must end at the same edit.

    It is one-way: edits made directly on the Edit are not looked at.
*/
class EditBinder : private juce::ChangeListener
{
public:
    explicit EditBinder (tracktion::Edit&);
    ~EditBinder() override;

    /** The click sound written `db` louder (or quieter) than Tracktion's
        own, for levels outside the -14..0 dB its click volume plays. */
    static juce::File clickSoundFile (bool big, float db);
    /** Point the engine's click at sounds `db` away from its own (none
        when 0). Message thread. */
    static void setClickSounds (tracktion::Engine&, float db);
    /** The click sound file the engine plays ("" = its own). */
    static juce::String clickSound (tracktion::Engine&, bool big);

    /** Finds the file to play for an asset id (or an invalid File to skip the clip). */
    using AssetResolver = std::function<juce::File (const juce::String& assetId)>;

    /** Make the Edit what the project says, changing only what changed since
        the last time; clips play from the files `resolve` finds. Message
        thread only.
        `recording`: the nodes a take is going into now (empty: none). Then
        only what is safe during a take goes in, and true comes back if
        something is left to apply once it has ended.
        `mayWait`: the song is playing, and a clip under the playhead whose
        sound is only now being stretched would fall silent for a moment.
        Then nothing goes in yet, and true comes back too. */
    bool apply (const Project&, const AssetResolver& resolve = {}, const std::vector<juce::String>& recording = {},
                bool mayWait = false);

    /** The same from nothing: every track and plugin is made again. For
        another song, or after the Edit was changed by something else. */
    void rebuild (const Project&, const AssetResolver& resolve = {});
    /** The same for a copy of the song that isn't the one you hear (an
        export's): the project isn't told that the engine has changed over,
        so the quick copies the real one still plays stay. It has what's on
        the tracks, whatever take is being listened to. */
    void buildApart (rust::Box<EngineSong>, const AssetResolver& resolve);

    /** The song as the engine has it now. During a take it can be behind the
        project; rows (`index` below) are this one's. */
    const EngineSong& getSong() const noexcept  { return *song; }

    size_t getNumBoundClips() const noexcept;

    /** How many of its installed plugins aren't on this computer: the sound
        goes past them. */
    int getNumMissingPlugins() const;

    /** What the song cycles over, on the playhead. */
    Cycle& getCycle() noexcept  { return cycle; }

    /** The Tracktion track for row `index` of getSong().nodes(), or nullptr. */
    tracktion::Track* trackForNode (size_t index) const;
    /** The Tracktion track for the node with this id, or nullptr. */
    tracktion::Track* trackForNodeId (const juce::String& nodeId) const;
    /** These are recorded: they stay part of what's played, heard or not, so
        that nothing else is heard sooner or later when that changes. */
    void keepRecorded (const std::vector<juce::String>& nodeIds);

    /** The Tracktion fade curve for a model fade shape name (convex when unknown). */
    static tracktion::AudioFadeCurve::Type fadeCurve (const rust::String& shape);

    size_t getNumBoundTracks() const noexcept   { return rows.size(); }

    /** The smart meter for row `index` (post-fader), and
        the master's. `live` is false until audio has run through it, or when
        this engine never registered Backline's plugins. */
    MeterReading meterForNode (size_t index) const;
    MeterReading masterMeter() const;
    /** Gain reduction now (dB, 0 or below) of row `index`'s insert in `slot`;
        0 for slots that don't reduce gain or weren't made. */
    float reductionFor (size_t index, size_t slot) const;
    /** The same for the master's insert in `slot`. */
    float masterReductionFor (size_t slot) const;
    /** Where the first `settings` settings of row `index`'s insert in
        `slot` (-1: its instrument) stand as its modulators move them, by
        setting: 0..1 of the travel, or -1 where nothing moves it. */
    std::vector<float> modulationFor (size_t index, int slot, size_t settings) const;
    /** The same for the master's insert in `slot`. */
    std::vector<float> masterModulationFor (size_t slot, size_t settings) const;
    /** Low latency mode (plan §2; Alt+L): from the next `apply`, plugins
        that add delay are bypassed on the armed tracks, the stacks above
        them and the master (on every track when none is armed). */
    void setLowLatency (bool on) { lowLatencyChanged = lowLatencyChanged || on != lowLatency; lowLatency = on; }
    bool isLowLatency() const { return lowLatency; }
    /** What low latency mode changes now: the delay plugins add to
        everything, before and after (ms), and the plugins it bypassed
        ("Vox: Limiter"). A plugin left on elsewhere still counts, since
        every track waits for the slowest. Empty and zero when it's off. */
    struct LowLatencyReport { double beforeMs = 0, afterMs = 0; juce::StringArray changed; };
    const LowLatencyReport& getLowLatencyReport() const { return lowLatencyReport; }

    /** A track's insert plugin in `slot` (null if none was made). */
    tracktion::Plugin* insertPlugin (size_t index, size_t slot) const;
    /** The browser's preview, heard after the master (never rendered). */
    const Preview& getPreview() const { return *preview->deck; }
    /** Compare by ear's deck, heard there too in place of the song. */
    const Hearing& getHearing() const { return *preview->hearing; }
    /** What all of it goes through at the device (DeviceEnd.h), and what the
        strips' guards are told apart by. */
    const Ears& getEars() const { return *ears; }
    /** Whether the guard of row `index` (-1 the master) keeps out something
        that isn't sound, or has the plugin `sick`. */
    bool isShut (int index, tracktion::EditItemID sick = {}) const;
    /** Forget peaks, holds and integrated loudness on every meter. */
    void resetMeters();

    /** Play (velocity > 0) or release a note now on the instrument of the
        node with this id (musical typing). False if it has none. */
    bool playLive (const juce::String& nodeId, int pitch, int velocity);

    /** A plain-text description of the Edit's track tree, used by golden tests
        and the project inspector. */
    static juce::String describe (tracktion::Edit&);
    /** The same with everything else the binder sets: plugin settings and
        whether they're on, busses, keys, clip offsets, loops, gains, fades
        and notes. What the fuzz test compares. */
    static juce::String describeAll (tracktion::Edit&);
    /** The tempo and meter changes plugins and the preview keep time with. */
    juce::String describeClock() const;

    //==============================================================================
    /** Installed plugins' own state (ADR-0006). A plugin that goes on
        playing keeps it. One that has to be made again (its track rebuilt,
        or put back by undo) gets the state and open window it last had; a
        slot with nothing in memory gets the state the song keeps (by hash),
        from this loader. An empty block means none. */
    using StateLoader = std::function<juce::MemoryBlock (const juce::String& hash)>;
    void setStateLoader (StateLoader l)   { stateLoader = std::move (l); }

    /** One installed plugin's state now, to keep in the song: its node id
        ("master" for the master), slot (-1 the instrument) and bytes. */
    struct PluginState { juce::String nodeId; int slot = 0; juce::MemoryBlock bytes; };
    /** Those that may be kept: not a plugin whose settings didn't load. */
    std::vector<PluginState> collectPluginStates();

    /** The plugins whose settings the song names but that couldn't be read:
        they play their defaults, and the song goes on naming the real ones
        until those are there (`loadAgain`), the person takes the plugin as
        it is (`keepAsItIs`), or turns something in its own window. */
    struct Place { juce::String nodeId; int slot = 0; bool operator== (const Place& o) const { return nodeId == o.nodeId && slot == o.slot; } };
    std::vector<Place> unloadedStates() const;
    /** True if its settings are there now, or were. */
    bool loadAgain (const juce::String& nodeId, int slot);
    /** False if there's no such plugin, or it isn't one of those. */
    bool keepAsItIs (const juce::String& nodeId, int slot);
    /** A hand in a plugin's window made it one the song may keep. */
    std::function<void()> onKeptAsItIs;
    /** After a state is kept in the song: the hash it was kept as, so the
        binder knows the song and memory agree. */
    void noteKeptHash (const juce::String& nodeId, int slot, const juce::String& hash);

    /** Open an installed plugin's own window. False if that slot has none. */
    bool openPluginWindow (const juce::String& nodeId, int slot);

    /** A setting of an installed plugin that a lane can move. */
    struct Setting { juce::String id, name; };
    std::vector<Setting> pluginSettings (const juce::String& nodeId, int slot) const;
    /** Told, on the message thread, which setting someone has just moved in
        an installed plugin's own window. */
    std::function<void (const juce::String& nodeId, int slot, const juce::String& setting, float value)> onTouched;
    /** Whether that window is open; anything moved without it (a song being
        loaded) isn't someone's hand. Tests have no windows. */
    std::function<bool (tracktion::Plugin&)> isWindowOpen;

    /** Someone's hand on a setting in an installed plugin's own window:
        `on` while they hold it, at `value`; it was at `stood` when they
        took hold. */
    struct WindowHand { juce::String nodeId; int slot = 0; juce::String setting; float value = 0, stood = 0; bool on = false; };
    /** Told, on the message thread, of every such hand as it moves. */
    std::function<void (const WindowHand&)> onHand;
    /** What hands hold of the settings Tracktion moves itself: those leave
        their lines and are where the hand has them. One that's no longer
        among them does again what the song says. Call it as often as the
        song's clock is looked at; with no hands it costs nothing. */
    void holdSettings (const rust::Vec<BridgeHeld>& held);

    /** A scan may have found plugins the song is missing, or one that
        couldn't be loaded may be mended: the next edit tries them again. */
    void lookForPluginsAgain() { typesSeen = -1; }

    /** The installed plugin in a slot, or nullptr (tests and windows). */
    tracktion::Plugin* keptPlugin (const juce::String& nodeId, int slot) const;
    size_t getNumKeptPlugins() const;

    /** Tests only: treat Tracktion's own effects like installed plugins, so
        the keep-and-restore path runs without a third-party plugin. */
    bool keepEngineEffectStates = false;

private:
    /** An insert (or instrument) on a strip. `plugin` is null when this
        computer can't make it. The match pair sits around plugins Backline
        doesn't run itself. `hash` is the song's state the plugin's memory
        matches ("" none). */
    struct Slot
    {
        tracktion::Plugin::Ptr plugin, tap, trim;
        std::shared_ptr<MatchShared> shared;
        /** The kept state it has, or should have had (`unloaded`). */
        mutable juce::String hash;
        mutable bool unloaded = false;
    };
    /** `clip` is null while its file is missing. */
    struct PlacedClip
    {
        tracktion::Clip::Ptr clip;
        tracktion::Plugin::Ptr line;
        std::vector<juce::ValueTree> notes;
    };
    /** Everything the binder made for one track, or for the master. */
    struct Row
    {
        juce::String id;
        tracktion::Track::Ptr track;
        std::vector<Slot> inserts;
        Slot instrument;
        tracktion::Plugin::Ptr seam, returns, midiFx, mono, meter;
        /** Before the first send that leaves ahead of the fader, if any. */
        tracktion::Plugin::Ptr guard;
        std::vector<tracktion::Plugin::Ptr> sends;
        /** Beside each send, what puts its level on when automation rides it. */
        struct Ride { tracktion::Plugin::Ptr on, off; };
        std::vector<Ride> rides;
        /** Shared with the meter plugin, so one still playing after its
            track has gone meters safely. */
        std::shared_ptr<MeterTap> tap;
        std::vector<PlacedClip> clips;
        /** Ours (GainPlugin); a plain folder has none. */
        tracktion::Plugin::Ptr fader;
        /** The master's only. */
        tracktion::Plugin::Ptr preview;
    };

    void changeListenerCallback (juce::ChangeBroadcaster*) override;
    /** Whether a setting isn't where it was last seen, for plugins whose
        window has been open: some say everything again when one thing
        changes. */
    bool reallyMoved (tracktion::Plugin&, const tracktion::AutomatableParameter&);
    std::map<tracktion::EditItemID, std::vector<float>> seenAt;

    /** Hands in one installed plugin's window. */
    struct Watch;
    std::vector<std::unique_ptr<Watch>> watches;
    void watch (tracktion::Plugin&);
    /** A setting (or, without one, a send's level) a hand holds now. */
    struct Holding
    {
        tracktion::Plugin::Ptr plugin;
        tracktion::AutomatableParameter::Ptr param;
        /** Its own value from before the hand came. */
        float was = 0.0f;
        bool operator== (const Holding& o) const   { return plugin == o.plugin && param == o.param; }
    };
    std::vector<Holding> holding;
    /** Whatever the song says of what's in this plugin, again. */
    void asInSong (tracktion::Plugin&);

    tracktion::Edit& edit;
    Cycle cycle { edit };
    /** The song the edit is now, and what was made for each of its rows. */
    rust::Box<EngineSong> song { engine_song_blank() };
    std::vector<Row> rows;
    Row master;
    /** One for as long as the app runs: a rebuild doesn't stop a preview. */
    std::shared_ptr<PreviewDeck> preview { std::make_shared<PreviewDeck>() };
    /** The guards and the listening level: for as long as the app runs too. */
    rust::Box<Ears> ears { ears_new() };
    bool lowLatency = false, lowLatencyChanged = false, settleWaits = false;
    LowLatencyReport lowLatencyReport;
    int typesSeen = 0;
    /** Files found while one change is carried out. */
    std::map<juce::String, juce::File> files;
    /** What a new clip of each file is, before anything is set on it. */
    std::map<juce::String, juce::ValueTree> newClips;

    void carryOut (rust::Box<EngineSong> next, const BridgePlan&, const AssetResolver&, bool recording);
    void build (rust::Box<EngineSong> wanted, const AssetResolver& resolve);
    void clearAll();
    void setTempo();
    void removeRow (size_t row);
    void addTrack (size_t row, int parentRow, int afterRow);
    void putTrack (size_t row, int parentRow, int afterRow);
    tracktion::Track* siblingBefore (tracktion::Track* parent, int afterRow) const;
    void setFader (size_t row);
    void setSwitches (size_t row);
    void setOutput (size_t row, int toRow);
    void settleOutputs();
    void setKey (size_t row, size_t slot, int fromRow);

    static std::vector<tracktion::Plugin::Ptr> pluginsOf (const Row&);
    void makeInserts (Row&, const rust::Vec<BridgeInsert>& want, const rust::Vec<int32_t>& keep,
                      const rust::Vec<BridgeInsert>* had, const juce::String& nodeId, int row);
    void arrangeTrack (size_t row, const BridgeStep&, const BridgeNode* had);
    void arrangeMaster (const BridgeStep&, const EngineSong& had);
    void setMasterFader();
    /** Our fader, with a guard of its own. */
    tracktion::Plugin::Ptr makeFader();
    void setInsert (Slot&, const BridgeInsert&, int row, int slot, bool lanes);
    /** The lanes the song has for what's in this slot (-1 the instrument)
        of this row (-1 the master). */
    void followLanes (tracktion::Plugin*, int row, int slot);
    void setInstrument (size_t row, bool lanes);
    void setSend (size_t row, size_t slot);
    bool tryMissingPlugins();
    /** False if some of it has to wait for the take to end. */
    bool settlePlugins (bool recording);
    void setClickLevel (double db);

    void changeClips (size_t row, const rust::Vec<BridgeClipChange>&, const AssetResolver&);
    juce::File fileOf (const BridgeClip&, const AssetResolver&);
    /** Playing, and this clip is heard now or in a moment: open its file
        here. Tracktion does it on a thread of its own, up to a few blocks
        late, and is silent until then. */
    void openIfSoon (const BridgeClip&, const juce::File&) const;
    void placeClip (size_t row, size_t index, const BridgeClip&, const AssetResolver&);
    tracktion::WaveAudioClip::Ptr insertWave (tracktion::AudioTrack&, const BridgeClip&, const juce::File&);
    static tracktion::ClipPosition positionOf (const BridgeClip&, double rate);
    void setWaveClip (tracktion::WaveAudioClip&, PlacedClip&, const BridgeClip&, bool placed, bool line);
    void setMidiClip (tracktion::MidiClip&, PlacedClip&, const BridgeClip&, const BridgeClipChange&);
    bool foreignClips() const;
    void tidyClips (const AssetResolver&);

    /** States of plugins that went, newest `maxKept`, by slotKey. */
    struct Kept { juce::ValueTree tree; bool windowOpen = false; juce::String hash; bool unloaded = false; uint64_t age = 0; };
    static constexpr size_t maxKept = 256;
    std::map<juce::String, Kept> kept;
    /** The Alternate whose settings are being kept: each has its own. */
    juce::String stashFor;
    uint64_t keptAge = 0;
    StateLoader stateLoader;
    bool isKept (const BridgeInsert& ins) const noexcept   { return ins.host == 2 || (keepEngineEffectStates && ins.host == 1); }
    static juce::String slotKey (const rust::Vec<BridgeInsert>&, size_t slot);
    void stash (Slot&, const BridgeInsert&, const juce::String& key);
    void stashInserts (Row&, const juce::String& nodeId, const rust::Vec<BridgeInsert>&);
    void stashRow (size_t row);
    void unstash (Slot&, const BridgeInsert&, const juce::String& key);
    void loadState (const Slot&, const juce::String& hash) const;
    void movedByHand (tracktion::Plugin&);
    template <typename Fn> void forEachKept (Fn&&) const;
};

/** An empty Edit with no tracks, for binding into. */
std::unique_ptr<tracktion::Edit> createBindableEdit (tracktion::Engine&);

} // namespace bl
