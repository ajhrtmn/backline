// Backline — one-way binding from the CRDT project document to a Tracktion Edit.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "BacklineEngine.h"
#include "MeterPlugin.h"
#include "PreviewPlugin.h"

namespace bl
{

/** Builds and updates a Tracktion Edit from a Backline project.

    The CRDT document (Rust, bl-model) is the single source of truth. This class
    mirrors it into Tracktion's edit model: nested scopes become folder tracks
    (summing stacks become submix folders), tracks become audio tracks, and the
    mixer state (fader, pan, mute, solo) is copied across.

    It is one-way: edits made directly on the Edit are overwritten on the next
    rebuild. M1 adds incremental updates; M0 rebuilds the track tree.
*/
class EditBinder
{
public:
    explicit EditBinder (tracktion::Edit&);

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

    /** Replace the Edit's tracks with the project's scope tree, and place the
        project's clips whose assets `resolve` finds. Message thread only. */
    void rebuild (const Project&, const AssetResolver& resolve = {});

    size_t getNumBoundClips() const noexcept    { return numClips; }

    /** The Tracktion track for row `index` of Project::nodes(), or nullptr. */
    tracktion::Track* trackForNode (size_t index) const;
    /** The Tracktion track for the node with this id, or nullptr. */
    tracktion::Track* trackForNodeId (const juce::String& nodeId) const;

    /** The Tracktion fade curve for a model fade shape name (convex when unknown). */
    static tracktion::AudioFadeCurve::Type fadeCurve (const rust::String& shape);

    size_t getNumBoundTracks() const noexcept   { return tracks.size(); }

    /** The smart meter for row `index` of Project::nodes() (post-fader), and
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
    /** Low latency mode (plan §2; Alt+L): from the next rebuild, plugins
        that add delay are bypassed on the armed tracks, the stacks above
        them and the master (on every track when none is armed). */
    void setLowLatency (bool on) { lowLatency = on; }
    bool isLowLatency() const { return lowLatency; }
    /** What low latency mode changed at the last rebuild: the monitoring
        latency before and after (ms) and the plugins it bypassed
        ("Vox: Limiter"). Empty and zero when it's off. */
    struct LowLatencyReport { double beforeMs = 0, afterMs = 0; juce::StringArray changed; };
    const LowLatencyReport& getLowLatencyReport() const { return lowLatencyReport; }

    /** Freeze (plan §2): render track `index` through its plugins, before
        its fader and pan, to `out` (WAV) at `rate`. Its mute, solo and
        output don't matter; other tracks aren't heard. Message thread;
        takes as long as the song. Rebuild afterwards (it moves the fader).
        False with `error` set if it can't. */
    bool renderFreeze (size_t index, const juce::File& out, double rate, juce::String& error);

    /** A track's insert plugin in `slot` (null if none was made). */
    tracktion::Plugin* insertPlugin (size_t index, size_t slot) const;
    /** The browser's preview, heard after the master (never rendered). */
    const Preview& getPreview() const { return *preview->deck; }
    /** Forget peaks, holds and integrated loudness on every meter. */
    void resetMeters();

    /** Play (velocity > 0) or release a note now on the instrument of the
        node with this id (musical typing). False if it has none. */
    bool playLive (const juce::String& nodeId, int pitch, int velocity);

    /** A plain-text description of the Edit's track tree, used by golden tests
        and the project inspector. */
    static juce::String describe (tracktion::Edit&);

    //==============================================================================
    /** Installed plugins' own state (ADR-0006). Each rebuild keeps every
        installed plugin's state and open window across the rebuild; a slot
        with nothing in memory gets the state the song keeps (by hash), from
        this loader. An empty block means none. */
    using StateLoader = std::function<juce::MemoryBlock (const juce::String& hash)>;
    void setStateLoader (StateLoader l)   { stateLoader = std::move (l); }

    /** One installed plugin's state now, to keep in the song: its node id
        ("master" for the master), slot (-1 the instrument) and bytes. */
    struct PluginState { juce::String nodeId; int slot = 0; juce::MemoryBlock bytes; };
    std::vector<PluginState> collectPluginStates();
    /** After a state is kept in the song: the hash it was kept as, so the
        next rebuild knows the song and memory agree. */
    void noteKeptHash (const juce::String& nodeId, int slot, const juce::String& hash);

    /** Open an installed plugin's own window. False if that slot has none. */
    bool openPluginWindow (const juce::String& nodeId, int slot);

    /** The installed plugin in a slot, or nullptr (tests and windows). */
    tracktion::Plugin* keptPlugin (const juce::String& nodeId, int slot) const;
    size_t getNumKeptPlugins() const noexcept   { return keptSlots.size(); }

    /** Tests only: treat Tracktion's own effects like installed plugins, so
        the keep-and-restore path runs without a third-party plugin. */
    bool keepEngineEffectStates = false;

private:
    /** `hash` is the song's state the plugin's memory matches ("" none). */
    struct KeptSlot { juce::String key, nodeId; int slot = 0; tracktion::Plugin::Ptr plugin; juce::String hash; };
    struct Kept { juce::ValueTree tree; bool windowOpen = false; juce::String hash; };
    std::vector<KeptSlot> keptSlots;
    std::map<juce::String, Kept> kept;
    StateLoader stateLoader;
    bool isKept (const BridgeInsert& ins) const noexcept   { return ins.host == 2 || (keepEngineEffectStates && ins.host == 1); }
    void keepBeforeRebuild();
    void keepPlugin (tracktion::Plugin::Ptr, const BridgeInsert&, const juce::String& nodeId, int slot, const juce::String& key);

    tracktion::Edit& edit;
    std::vector<tracktion::Track::Ptr> tracks;
    /** Each row's insert plugins by slot (null where none was made). */
    std::vector<std::vector<tracktion::Plugin::Ptr>> inserts;
    /** Each row's node id and instrument (null where none was made). */
    std::vector<juce::String> nodeIds;
    std::vector<tracktion::Plugin::Ptr> instruments;
    bool lowLatency = false;
    LowLatencyReport lowLatencyReport;
    void applyLowLatency (const rust::Vec<BridgeNode>& nodes, const BridgeSettings& settings);
    /** The master's insert plugins by slot (null where none was made). */
    std::vector<tracktion::Plugin::Ptr> masterInserts;
    /** Slots 0..n-1 are the nodes, slot n the master. Shared with the meter
        plugins, so one still playing after a rebuild meters safely. */
    std::shared_ptr<MeterTap> meters;
    /** One for as long as the app runs: a rebuild doesn't stop a preview. */
    std::shared_ptr<PreviewDeck> preview { std::make_shared<PreviewDeck>() };

    /** Tracktion's aux busses are numbered 0–31; busses past that get no sends. */
    static constexpr size_t maxAuxBusses = 32;
    size_t numClips = 0;

    /** A MIDI clip and its notes on an instrument track. */
    void placeMidiClip (tracktion::AudioTrack&, const BridgeClip&, double rate);
};

/** An empty Edit with no tracks, for binding into. */
std::unique_ptr<tracktion::Edit> createBindableEdit (tracktion::Engine&);

} // namespace bl
